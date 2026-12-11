//! Batched cut → leave-world spawn (PHYSICS.md CutQuery).

use voxel_blocks::{AIR, BlockFlags, BlockId, BlockTable};
use voxel_bricks::{BrickMap, VoxelBox, VoxelPos};

use crate::store::DebrisStore;

/// What triggered the cut (tool vs implement). Informational for later gameplay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CutCause {
    Tool,
    Implement,
}

/// Shape of a [`CutQuery`]. Stage 1 implements axis-aligned boxes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CutShape {
    /// Inclusive min / exclusive max voxel AABB (same as [`VoxelBox`]).
    Box(VoxelBox),
}

/// One cut request: enumerate cuttable solids, remove once, spawn debris.
#[derive(Debug, Clone)]
pub struct CutQuery {
    pub shape: CutShape,
    /// Required flags (default: CUTTABLE). Empty = any non-air.
    pub filter: BlockFlags,
    pub max_cubes: u32,
    pub cause: CutCause,
}

impl CutQuery {
    pub fn box_cuttable(region: VoxelBox, max_cubes: u32) -> Self {
        Self {
            shape: CutShape::Box(region),
            filter: BlockFlags::CUTTABLE,
            max_cubes,
            cause: CutCause::Tool,
        }
    }
}

/// Result of one [`DebrisStore::cut_and_leave`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CutStats {
    /// Solids removed from the brick map.
    pub removed: u32,
    /// Debris entities spawned (≤ removed; capped by `max_cubes`).
    pub spawned: u32,
    /// Solids removed but not spawned as visuals (mass path remainder).
    pub surplus: u32,
}

impl DebrisStore {
    /// Removes matching solids from `world` **once**, then spawns leave-world cubes.
    ///
    /// Each removed cell is dirtied at most once here. Flight after this call must
    /// not call [`BrickMap::set`] — that is the WP-E09 contract.
    pub fn cut_and_leave(
        &mut self,
        world: &mut BrickMap,
        blocks: &BlockTable,
        query: &CutQuery,
        initial_vel: [f32; 3],
    ) -> CutStats {
        let CutShape::Box(region) = query.shape;
        if region.is_empty() || query.max_cubes == 0 {
            return CutStats::default();
        }

        let mut hits: Vec<(VoxelPos, BlockId)> = Vec::new();
        let [sx, sy, sz] = region.size();
        'outer: for dy in 0..sy {
            for dz in 0..sz {
                for dx in 0..sx {
                    let pos = VoxelPos::new(
                        region.min.x + dx as i32,
                        region.min.y + dy as i32,
                        region.min.z + dz as i32,
                    );
                    let id = world.get(pos);
                    if id == AIR {
                        continue;
                    }
                    if !query.filter.is_empty() {
                        let Some(row) = blocks.get(id) else {
                            continue;
                        };
                        if !row.flags.contains(query.filter) {
                            continue;
                        }
                    }
                    hits.push((pos, id));
                    if hits.len() as u32 >= query.max_cubes.saturating_mul(4).max(query.max_cubes) {
                        // Soft scan cap: stop enumerating far past spawn budget.
                        break 'outer;
                    }
                }
            }
        }

        let spawn_budget = query.max_cubes as usize;
        let mut removed = 0u32;
        let mut spawned = 0u32;
        for (i, (pos, id)) in hits.iter().enumerate() {
            let prev = world.set(*pos, AIR);
            if prev == AIR {
                continue;
            }
            removed += 1;
            if i < spawn_budget {
                let centre = [pos.x as f32 + 0.5, pos.y as f32 + 0.5, pos.z as f32 + 0.5];
                // Mild outward scatter so cubes do not stack perfectly.
                let j = i as f32;
                let vel = [
                    initial_vel[0] + (j * 0.37).sin() * 2.0,
                    initial_vel[1] + (j * 0.19).cos().abs() * 1.5,
                    initial_vel[2] + (j * 0.53).cos() * 2.0,
                ];
                self.spawn(*id, centre, vel);
                spawned += 1;
            }
        }

        CutStats {
            removed,
            spawned,
            surplus: removed.saturating_sub(spawned),
        }
    }
}
