//! Sparse field-column state. Unworked columns are absent and keep stock voxels.

use std::collections::{HashMap, VecDeque};

use voxel_blocks::{AIR, BlockId, BlockTable};
use voxel_bricks::{BRICK_VOXELS, BrickMap, VoxelPos};

use crate::crop::{CropKind, CropPalette};
use crate::stamp::stamp_column;

/// Field cover for one XZ column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Cover {
    Growing = 1,
    Harvested = 2,
    Ploughed = 3,
    Harrowed = 4,
    Mud = 5,
}

impl Cover {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Growing),
            2 => Some(Self::Harvested),
            3 => Some(Self::Ploughed),
            4 => Some(Self::Harrowed),
            5 => Some(Self::Mud),
            _ => None,
        }
    }
}

/// One registered field column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldCell {
    pub crop: CropKind,
    pub cover: Cover,
    /// Last stamped ground top (solid Y). `i32::MIN` if never stamped.
    pub ground_y: i32,
}

/// Result of a load-time field scan.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanStats {
    pub bricks: usize,
    pub columns: usize,
}

/// Per-tick stamp caps so large harvests do not rewrite the whole field in one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StampBudget {
    pub max_columns: usize,
}

impl Default for StampBudget {
    fn default() -> Self {
        Self { max_columns: 1024 }
    }
}

/// Columns stamped this tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StampStats {
    pub stamped: usize,
    pub remaining: usize,
}

/// Sparse overlay of field columns. Missing key = not a field / unworked stock look.
#[derive(Debug, Clone)]
pub struct FieldMap {
    cells: HashMap<(i32, i32), FieldCell>,
    dirty: VecDeque<(i32, i32)>,
    palette: CropPalette,
}

impl FieldMap {
    pub fn new(palette: CropPalette) -> Self {
        Self {
            cells: HashMap::new(),
            dirty: VecDeque::new(),
            palette,
        }
    }

    pub fn from_builtin() -> Self {
        Self::new(CropPalette::from_table(BlockTable::builtin()))
    }

    pub fn palette(&self) -> &CropPalette {
        &self.palette
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    pub fn dirty_len(&self) -> usize {
        self.dirty.len()
    }

    pub fn cell(&self, x: i32, z: i32) -> Option<FieldCell> {
        self.cells.get(&(x, z)).copied()
    }

    pub fn cover(&self, x: i32, z: i32) -> Option<Cover> {
        self.cell(x, z).map(|c| c.cover)
    }

    /// Register a field column. Growing columns are recorded but not stamped,
    /// so the stock crop look stays until harvest.
    pub fn register_column(&mut self, x: i32, z: i32, crop: CropKind, cover: Cover) {
        self.cells.entry((x, z)).or_insert(FieldCell {
            crop,
            cover,
            ground_y: i32::MIN,
        });
    }

    pub fn assign_crop(&mut self, x: i32, z: i32, crop: CropKind) {
        if let Some(cell) = self.cells.get_mut(&(x, z)) {
            cell.crop = crop;
        } else {
            self.register_column(x, z, crop, Cover::Growing);
        }
    }

    /// Discover field columns from a built world. Does not stamp or rewrite stock voxels.
    pub fn scan_world(&mut self, world: &BrickMap) -> ScanStats {
        let mut stats = ScanStats::default();
        let mut cells_buf = [AIR; BRICK_VOXELS];
        for (bpos, brick) in world.iter_bricks() {
            stats.bricks += 1;
            brick.copy_cells(&mut cells_buf);
            let min = bpos.min_voxel();
            for lz in 0..8 {
                for lx in 0..8 {
                    let x = min.x + lx;
                    let z = min.z + lz;
                    let mut crop = None;
                    let mut field_surface = false;
                    for ly in 0..8 {
                        let id = cells_buf
                            [voxel_bricks::voxel_index_in_brick([lx as u32, ly as u32, lz as u32])];
                        if let Some(kind) = self.palette.crop_kind(id) {
                            crop = Some(kind);
                        }
                        if self.palette.is_field_surface(id) {
                            field_surface = true;
                        }
                    }
                    if let Some(kind) = crop {
                        if let Some(cell) = self.cells.get_mut(&(x, z)) {
                            cell.crop = kind;
                        } else {
                            self.register_column(x, z, kind, Cover::Growing);
                            stats.columns += 1;
                        }
                        continue;
                    }
                    if self.cells.contains_key(&(x, z)) {
                        continue;
                    }
                    if field_surface {
                        // Confirm the column is a field: crop above, or tilled
                        // soil as the solid top (furrows). Dirt tracks stay out.
                        if let Some(kind) = self.infer_crop(world, x, z) {
                            self.register_column(x, z, kind, Cover::Growing);
                            stats.columns += 1;
                        } else if self.solid_top_is_field(world, x, z) {
                            self.register_column(x, z, CropKind::Wheat, Cover::Growing);
                            stats.columns += 1;
                        }
                    }
                }
            }
        }
        stats
    }

    fn infer_crop(&self, world: &BrickMap, x: i32, z: i32) -> Option<CropKind> {
        let top = world.max_solid_y(x, z)?;
        for y in (top + 1)..=(top + 48) {
            if let Some(kind) = self.palette.crop_kind(world.get(VoxelPos::new(x, y, z))) {
                return Some(kind);
            }
        }
        None
    }

    fn solid_top_is_field(&self, world: &BrickMap, x: i32, z: i32) -> bool {
        let Some(top) = world.max_solid_y(x, z) else {
            return false;
        };
        self.palette
            .is_field_surface(world.get(VoxelPos::new(x, top, z)))
    }

    /// Harvest every registered growing column. Cheap: marks dirty; stamp is budgeted.
    pub fn harvest_all_growing(&mut self) -> usize {
        let keys: Vec<(i32, i32)> = self
            .cells
            .iter()
            .filter(|(_, c)| c.cover == Cover::Growing)
            .map(|(k, _)| *k)
            .collect();
        let n = keys.len();
        for key in keys {
            self.set_cover(key.0, key.1, Cover::Harvested);
        }
        n
    }

    pub fn harvest_column(&mut self, x: i32, z: i32) -> bool {
        match self.cells.get(&(x, z)).map(|c| c.cover) {
            Some(Cover::Growing) => {
                self.set_cover(x, z, Cover::Harvested);
                true
            }
            _ => false,
        }
    }

    pub fn set_cover(&mut self, x: i32, z: i32, cover: Cover) -> bool {
        let Some(cell) = self.cells.get_mut(&(x, z)) else {
            return false;
        };
        if cell.cover == cover {
            return false;
        }
        cell.cover = cover;
        self.dirty.push_back((x, z));
        true
    }

    /// Stamp up to `budget.max_columns` dirty field columns into `world`.
    pub fn stamp_budgeted(&mut self, world: &mut BrickMap, budget: StampBudget) -> StampStats {
        let mut stamped = 0;
        while stamped < budget.max_columns {
            let Some((x, z)) = self.dirty.pop_front() else {
                break;
            };
            let Some(cell) = self.cells.get(&(x, z)).copied() else {
                continue;
            };
            if cell.cover == Cover::Growing {
                continue;
            }
            let ground = stamp_column(world, &self.palette, x, z, cell);
            if let Some(slot) = self.cells.get_mut(&(x, z)) {
                slot.ground_y = ground;
            }
            stamped += 1;
        }
        StampStats {
            stamped,
            remaining: self.dirty.len(),
        }
    }

    /// Stamp every dirty column. For load / capture, not the per-frame path.
    pub fn stamp_all(&mut self, world: &mut BrickMap) -> StampStats {
        let mut total = 0;
        loop {
            let stats = self.stamp_budgeted(world, StampBudget { max_columns: 4096 });
            total += stats.stamped;
            if stats.remaining == 0 || stats.stamped == 0 {
                return StampStats {
                    stamped: total,
                    remaining: stats.remaining,
                };
            }
        }
    }

    pub fn count_cover(&self, cover: Cover) -> usize {
        self.cells.values().filter(|c| c.cover == cover).count()
    }

    /// True when every registered column has `cover`. Empty maps return false.
    pub fn all_worked(&self, cover: Cover) -> bool {
        !self.cells.is_empty() && self.cells.values().all(|c| c.cover == cover)
    }

    pub fn iter_cells(&self) -> impl Iterator<Item = ((i32, i32), FieldCell)> + '_ {
        self.cells.iter().map(|(&k, &v)| (k, v))
    }
}

/// Deterministic 0..1 hash for residue / uneven plough.
pub fn hash01(x: i32, z: i32, salt: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (z as u32).wrapping_mul(0x85EB_CA6B)
        ^ salt.wrapping_mul(0xC2B2_AE35);
    n ^= n >> 16;
    n = n.wrapping_mul(0x7FEB_352D);
    n ^= n >> 15;
    n = n.wrapping_mul(0x846C_A68B);
    n ^= n >> 16;
    (n as f32) / (u32::MAX as f32)
}

pub fn surface_id(palette: &CropPalette, cover: Cover) -> BlockId {
    match cover {
        Cover::Growing | Cover::Harvested => palette.soil_tilled,
        Cover::Ploughed => palette.soil_ploughed,
        Cover::Harrowed => palette.soil_harrowed,
        Cover::Mud => palette.soil_mud,
    }
}
