//! Authoritative CPU debris entities (leave-world).

use voxel_blocks::BlockId;
use voxel_bricks::VoxelPos;

use crate::snapshot::DebrisInstance;

/// Stable handle for one debris cube inside a [`DebrisStore`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DebrisId(u32);

impl DebrisId {
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Flight / settle state ([PHYSICS.md] debris table).
///
/// [PHYSICS.md]: ../../../../../docs/architecture/PHYSICS.md
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DebrisState {
    /// In the air; integrate velocity. Must **not** write world bricks.
    Flying,
    /// Low velocity + support; waiting for pile stamp (WP-P01). Still leave-world.
    Settling,
    /// Reserved for GPU flight plans (WP-P02). Treated like Flying for CPU draw.
    Planned,
}

/// One leave-world cube.
#[derive(Debug, Clone, PartialEq)]
pub struct DebrisCube {
    pub id: DebrisId,
    pub block_id: BlockId,
    /// Cube centre in voxel units (same space as the player / marcher).
    pub pos: [f32; 3],
    /// Velocity in voxel units per second.
    pub vel: [f32; 3],
    pub state: DebrisState,
    /// Optional consolidation cell for later pile upsert (WP-P01).
    pub land_pile: Option<VoxelPos>,
}

/// Dense store of leave-world debris cubes.
#[derive(Debug, Default)]
pub struct DebrisStore {
    cubes: Vec<DebrisCube>,
    next_id: u32,
}

impl DebrisStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.cubes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cubes.is_empty()
    }

    pub fn airborne_count(&self) -> usize {
        self.cubes
            .iter()
            .filter(|c| matches!(c.state, DebrisState::Flying | DebrisState::Planned))
            .count()
    }

    pub fn cubes(&self) -> &[DebrisCube] {
        &self.cubes
    }

    pub fn cubes_mut(&mut self) -> &mut [DebrisCube] {
        &mut self.cubes
    }

    /// Spawns one cube already outside the world (no brick edit).
    pub fn spawn(&mut self, block_id: BlockId, pos: [f32; 3], vel: [f32; 3]) -> DebrisId {
        let id = DebrisId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        self.cubes.push(DebrisCube {
            id,
            block_id,
            pos,
            vel,
            state: DebrisState::Flying,
            land_pile: None,
        });
        id
    }

    /// Spawns many cubes with the same block id. Positions / velocities are parallel.
    pub fn spawn_many(
        &mut self,
        block_id: BlockId,
        positions: &[[f32; 3]],
        velocities: &[[f32; 3]],
    ) -> usize {
        assert_eq!(
            positions.len(),
            velocities.len(),
            "spawn_many: positions and velocities length mismatch"
        );
        let before = self.cubes.len();
        for (pos, vel) in positions.iter().zip(velocities.iter()) {
            self.spawn(block_id, *pos, *vel);
        }
        self.cubes.len() - before
    }

    /// Draw / channel snapshot: one instance per live cube.
    pub fn instances(&self) -> Vec<DebrisInstance> {
        self.cubes
            .iter()
            .map(|c| DebrisInstance {
                pos: c.pos,
                block_id: c.block_id,
            })
            .collect()
    }

    /// Removes cubes that match `pred`. Returns how many were removed.
    pub fn retain<F>(&mut self, mut pred: F) -> usize
    where
        F: FnMut(&DebrisCube) -> bool,
    {
        let before = self.cubes.len();
        self.cubes.retain(|c| pred(c));
        before - self.cubes.len()
    }
}
