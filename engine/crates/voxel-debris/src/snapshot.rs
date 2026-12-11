//! Instance records for the debris draw path (ENGINE entity table).

use voxel_blocks::BlockId;

/// GPU / overlay instance: continuous cube centre + material.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebrisInstance {
    pub pos: [f32; 3],
    pub block_id: BlockId,
}

impl DebrisInstance {
    pub const fn new(pos: [f32; 3], block_id: BlockId) -> Self {
        Self { pos, block_id }
    }
}
