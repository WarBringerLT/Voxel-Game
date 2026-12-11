//! Coordinates, units and memory order.
//!
//! **Every axis assumption of this crate is in this module.** The rest of the
//! crate only goes through the constants and functions defined here, so a
//! change of convention is an edit to [`AXIS_EAST`], [`AXIS_UP`] and
//! [`AXIS_NORTH`] and nothing else.
//!
//! # Spaces
//!
//! | Space | Type | Unit |
//! |---|---|---|
//! | Voxel grid | [`VoxelPos`] | 1 voxel (1 inch, 2.54 cm) |
//! | Brick grid | [`BrickPos`] | 1 brick = 8 voxels; `brick = voxel >> 3` |
//! | Chunk grid | [`ChunkPos`] | 1 chunk = 16 bricks = 128 voxels; `chunk = voxel >> 7` |
//! | World (continuous) | `[f32; 3]`, [`Aabb`] | 1.0 = one voxel edge |
//!
//! Voxel `(x, y, z)` fills the half-open cube `[x, x+1) × [y, y+1) × [z, z+1)`
//! of world space. Divisions round toward negative infinity, so voxel `-1`
//! is in brick `-1` and chunk `-1`.
//!
//! World positions are in **voxel units, not metres**. Multiply by
//! [`VOXEL_SIZE_M`] for metres (see [`meters_to_voxels`]).
//!
//! # Axes
//!
//! +X east, +Y up, +Z north; **left-handed**; the origin is the map centre
//! (`homestead_01` spans ±640 m on X and Z). Floor division is toward
//! −∞ (`>>` / `&` for power-of-two sizes), so voxel −1 is in brick −1.
//!
//! # Memory order
//!
//! Linear indices (voxels in a brick, bricks in a chunk, cells of a dense
//! box) run fastest along east (X), then north (Z), then up (Y):
//! `index = x + n * (z + n * y)`. One horizontal layer of a brick is therefore
//! one `u64` of a [`BrickMask`](crate::BrickMask).

use std::hash::{Hash, Hasher};

use voxel_blocks::BlockId;

/// Index of the east axis in an `[x, y, z]` triple.
pub const AXIS_EAST: usize = 0;
/// Index of the up axis in an `[x, y, z]` triple.
pub const AXIS_UP: usize = 1;
/// Index of the north axis in an `[x, y, z]` triple.
pub const AXIS_NORTH: usize = 2;

/// Axes from fastest to slowest varying in every linear index of this crate.
pub const LINEAR_AXIS_ORDER: [usize; 3] = [AXIS_EAST, AXIS_NORTH, AXIS_UP];

const ROW: usize = LINEAR_AXIS_ORDER[0];
const COLUMN: usize = LINEAR_AXIS_ORDER[1];
const LAYER: usize = LINEAR_AXIS_ORDER[2];

/// Edge of one voxel in metres (exactly one inch).
pub const VOXEL_SIZE_M: f32 = 0.0254;

/// `voxel >> BRICK_SHIFT` is the brick coordinate.
pub const BRICK_SHIFT: u32 = 3;
/// Voxels along one brick edge (locked at 8).
pub const BRICK_SIZE: i32 = 1 << BRICK_SHIFT;
/// Voxels in one brick.
pub const BRICK_VOXELS: usize = 512;

/// `brick >> CHUNK_BRICK_SHIFT` is the chunk coordinate.
pub const CHUNK_BRICK_SHIFT: u32 = 4;
/// Bricks along one chunk edge.
pub const CHUNK_BRICKS: i32 = 1 << CHUNK_BRICK_SHIFT;
/// Bricks in one chunk.
pub const CHUNK_BRICK_COUNT: usize = 4096;

/// `voxel >> CHUNK_SHIFT` is the chunk coordinate.
pub const CHUNK_SHIFT: u32 = BRICK_SHIFT + CHUNK_BRICK_SHIFT;
/// Voxels along one chunk edge.
pub const CHUNK_SIZE: i32 = 1 << CHUNK_SHIFT;

/// Converts a length in metres to voxel units.
pub fn meters_to_voxels(meters: f32) -> f32 {
    meters / VOXEL_SIZE_M
}

/// Converts a length in voxel units to metres.
pub fn voxels_to_meters(voxels: f32) -> f32 {
    voxels * VOXEL_SIZE_M
}

macro_rules! grid_pos {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
        pub struct $name {
            pub x: i32,
            pub y: i32,
            pub z: i32,
        }

        impl $name {
            pub const fn new(x: i32, y: i32, z: i32) -> Self {
                Self { x, y, z }
            }

            pub const fn to_array(self) -> [i32; 3] {
                [self.x, self.y, self.z]
            }

            pub const fn from_array(a: [i32; 3]) -> Self {
                Self::new(a[0], a[1], a[2])
            }
        }

        impl From<[i32; 3]> for $name {
            fn from(a: [i32; 3]) -> Self {
                Self::from_array(a)
            }
        }

        impl From<$name> for [i32; 3] {
            fn from(p: $name) -> Self {
                p.to_array()
            }
        }
    };
}

grid_pos!(
    /// Integer position of one voxel.
    VoxelPos
);
grid_pos!(
    /// Position of one 8³ brick: `voxel >> 3` on each axis.
    BrickPos
);
grid_pos!(
    /// Position of one chunk of 16³ bricks: `voxel >> 7` on each axis.
    ChunkPos
);

impl Hash for VoxelPos {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(mix3(self.x, self.y, self.z));
    }
}

impl Hash for BrickPos {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(mix3(self.x, self.y, self.z));
    }
}

impl Hash for ChunkPos {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(mix3(self.x, self.y, self.z));
    }
}

/// Mixes three coordinates into one well-spread 64-bit value.
fn mix3(x: i32, y: i32, z: i32) -> u64 {
    let mut h = (x as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h = (h ^ (y as u32 as u64)).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h = (h ^ (z as u32 as u64)).wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^ (h >> 32)
}

/// Hasher for maps keyed by a position type of this module. The positions
/// already hash to one mixed `u64`, so this passes it through.
#[derive(Debug, Default, Clone, Copy)]
pub struct PosHasher(u64);

impl Hasher for PosHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x0000_0100_0000_01B3);
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
}

impl VoxelPos {
    /// The voxel that contains a world position (voxel units). A point on a
    /// voxel face belongs to the voxel on the positive side. Components
    /// outside the `i32` range clamp to it; NaN maps to 0.
    pub fn from_world(p: [f32; 3]) -> Self {
        Self::new(
            p[0].floor() as i32,
            p[1].floor() as i32,
            p[2].floor() as i32,
        )
    }

    /// World position of the voxel's minimum corner.
    pub fn min_corner(self) -> [f32; 3] {
        [self.x as f32, self.y as f32, self.z as f32]
    }

    /// World position of the voxel's centre.
    pub fn center(self) -> [f32; 3] {
        [
            self.x as f32 + 0.5,
            self.y as f32 + 0.5,
            self.z as f32 + 0.5,
        ]
    }

    /// The brick that contains this voxel.
    pub const fn brick(self) -> BrickPos {
        BrickPos::new(
            self.x >> BRICK_SHIFT,
            self.y >> BRICK_SHIFT,
            self.z >> BRICK_SHIFT,
        )
    }

    /// The chunk that contains this voxel.
    pub const fn chunk(self) -> ChunkPos {
        ChunkPos::new(
            self.x >> CHUNK_SHIFT,
            self.y >> CHUNK_SHIFT,
            self.z >> CHUNK_SHIFT,
        )
    }

    /// Index of this voxel inside its brick, `0..512`. See
    /// [`voxel_index_in_brick`].
    pub const fn index_in_brick(self) -> usize {
        voxel_index_in_brick([
            (self.x & (BRICK_SIZE - 1)) as u32,
            (self.y & (BRICK_SIZE - 1)) as u32,
            (self.z & (BRICK_SIZE - 1)) as u32,
        ])
    }

    /// This position moved by `(dx, dy, dz)`.
    pub const fn offset(self, dx: i32, dy: i32, dz: i32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.z + dz)
    }
}

impl BrickPos {
    /// The chunk that contains this brick.
    pub const fn chunk(self) -> ChunkPos {
        ChunkPos::new(
            self.x >> CHUNK_BRICK_SHIFT,
            self.y >> CHUNK_BRICK_SHIFT,
            self.z >> CHUNK_BRICK_SHIFT,
        )
    }

    /// The brick's voxel with the smallest coordinates.
    pub const fn min_voxel(self) -> VoxelPos {
        VoxelPos::new(
            self.x << BRICK_SHIFT,
            self.y << BRICK_SHIFT,
            self.z << BRICK_SHIFT,
        )
    }

    /// The 8³ voxels of this brick.
    pub const fn voxel_box(self) -> VoxelBox {
        VoxelBox::from_min_size(self.min_voxel(), [BRICK_SIZE; 3])
    }

    /// The voxel at `index` (`0..512`, see [`voxel_index_in_brick`]).
    pub const fn voxel_at(self, index: usize) -> VoxelPos {
        let local = voxel_local_in_brick(index);
        let min = self.min_voxel();
        VoxelPos::new(
            min.x + local[0] as i32,
            min.y + local[1] as i32,
            min.z + local[2] as i32,
        )
    }

    /// Index of this brick inside its chunk, `0..4096`. See
    /// [`brick_index_in_chunk`].
    pub const fn index_in_chunk(self) -> usize {
        brick_index_in_chunk([
            (self.x & (CHUNK_BRICKS - 1)) as u32,
            (self.y & (CHUNK_BRICKS - 1)) as u32,
            (self.z & (CHUNK_BRICKS - 1)) as u32,
        ])
    }
}

impl ChunkPos {
    /// The chunk's voxel with the smallest coordinates.
    pub const fn min_voxel(self) -> VoxelPos {
        VoxelPos::new(
            self.x << CHUNK_SHIFT,
            self.y << CHUNK_SHIFT,
            self.z << CHUNK_SHIFT,
        )
    }

    /// The chunk's brick with the smallest coordinates.
    pub const fn min_brick(self) -> BrickPos {
        BrickPos::new(
            self.x << CHUNK_BRICK_SHIFT,
            self.y << CHUNK_BRICK_SHIFT,
            self.z << CHUNK_BRICK_SHIFT,
        )
    }

    /// The 128³ voxels of this chunk.
    pub const fn voxel_box(self) -> VoxelBox {
        VoxelBox::from_min_size(self.min_voxel(), [CHUNK_SIZE; 3])
    }

    /// The brick at `index` (`0..4096`, see [`brick_index_in_chunk`]).
    pub const fn brick_at(self, index: usize) -> BrickPos {
        let local = brick_local_in_chunk(index);
        let min = self.min_brick();
        BrickPos::new(
            min.x + local[0] as i32,
            min.y + local[1] as i32,
            min.z + local[2] as i32,
        )
    }
}

/// Index of a voxel inside its brick from its local `[x, y, z]` (each `0..8`).
///
/// With the default axes this is `x + 8 * z + 64 * y`. Bit `index` of a
/// [`BrickMask`](crate::BrickMask) is word `index >> 6`, bit `index & 63`.
pub const fn voxel_index_in_brick(local: [u32; 3]) -> usize {
    (local[ROW] | local[COLUMN] << BRICK_SHIFT | local[LAYER] << (2 * BRICK_SHIFT)) as usize
}

/// Inverse of [`voxel_index_in_brick`]: local `[x, y, z]` of voxel `index`.
pub const fn voxel_local_in_brick(index: usize) -> [u32; 3] {
    let mask = (BRICK_SIZE - 1) as usize;
    let mut local = [0u32; 3];
    local[ROW] = (index & mask) as u32;
    local[COLUMN] = ((index >> BRICK_SHIFT) & mask) as u32;
    local[LAYER] = ((index >> (2 * BRICK_SHIFT)) & mask) as u32;
    local
}

/// Index of a brick inside its chunk from its local `[x, y, z]` (each
/// `0..16`). With the default axes this is `x + 16 * z + 256 * y`.
pub const fn brick_index_in_chunk(local: [u32; 3]) -> usize {
    (local[ROW] | local[COLUMN] << CHUNK_BRICK_SHIFT | local[LAYER] << (2 * CHUNK_BRICK_SHIFT))
        as usize
}

/// Inverse of [`brick_index_in_chunk`]: local `[x, y, z]` of brick `index`.
pub const fn brick_local_in_chunk(index: usize) -> [u32; 3] {
    let mask = (CHUNK_BRICKS - 1) as usize;
    let mut local = [0u32; 3];
    local[ROW] = (index & mask) as u32;
    local[COLUMN] = ((index >> CHUNK_BRICK_SHIFT) & mask) as u32;
    local[LAYER] = ((index >> (2 * CHUNK_BRICK_SHIFT)) & mask) as u32;
    local
}

/// Mask of the voxels of one brick inside the local box `lo..hi` (each
/// component `0..=8`, `lo < hi`).
pub(crate) fn box_mask(lo: [u32; 3], hi: [u32; 3]) -> [u64; 8] {
    let row = ((1u64 << (hi[ROW] - lo[ROW])) - 1) << lo[ROW];
    let mut layer = 0u64;
    for column in lo[COLUMN]..hi[COLUMN] {
        layer |= row << (column * BRICK_SIZE as u32);
    }
    let mut mask = [0u64; 8];
    for word in &mut mask[lo[LAYER] as usize..hi[LAYER] as usize] {
        *word = layer;
    }
    mask
}

/// One brick's share of a chunk-local voxel box.
pub(crate) struct BrickSpan {
    /// Brick position inside the chunk, each `0..16`.
    pub brick: [u32; 3],
    /// The covered part of the brick, local to the brick: `lo..hi`, each `0..=8`.
    pub lo: [u32; 3],
    pub hi: [u32; 3],
    /// True when the whole brick is covered.
    pub full: bool,
}

/// Calls `f` for every brick that the chunk-local voxel box `lo..hi` (each
/// component `0..=128`, `lo < hi`) overlaps, in ascending brick index order.
/// Stops early when `f` returns `Break`.
pub(crate) fn for_each_brick_span(
    lo: [u32; 3],
    hi: [u32; 3],
    mut f: impl FnMut(BrickSpan) -> std::ops::ControlFlow<()>,
) -> std::ops::ControlFlow<()> {
    let first = lo.map(|v| v >> BRICK_SHIFT);
    let end = hi.map(|v| (v + BRICK_SIZE as u32 - 1) >> BRICK_SHIFT);
    let mut brick = [0u32; 3];
    for layer in first[LAYER]..end[LAYER] {
        brick[LAYER] = layer;
        for column in first[COLUMN]..end[COLUMN] {
            brick[COLUMN] = column;
            for row in first[ROW]..end[ROW] {
                brick[ROW] = row;
                let mut span = BrickSpan {
                    brick,
                    lo: [0; 3],
                    hi: [0; 3],
                    full: true,
                };
                for axis in 0..3 {
                    let base = brick[axis] << BRICK_SHIFT;
                    span.lo[axis] = lo[axis].max(base) - base;
                    span.hi[axis] = hi[axis].min(base + BRICK_SIZE as u32) - base;
                    span.full &= span.lo[axis] == 0 && span.hi[axis] == BRICK_SIZE as u32;
                }
                f(span)?;
            }
        }
    }
    std::ops::ControlFlow::Continue(())
}

/// Calls `f` with every local position of the box `lo..hi` and its position
/// in linear order (fastest axis innermost).
pub(crate) fn for_each_local(lo: [u32; 3], hi: [u32; 3], mut f: impl FnMut([u32; 3])) {
    let mut p = [0u32; 3];
    for layer in lo[LAYER]..hi[LAYER] {
        p[LAYER] = layer;
        for column in lo[COLUMN]..hi[COLUMN] {
            p[COLUMN] = column;
            for row in lo[ROW]..hi[ROW] {
                p[ROW] = row;
                f(p);
            }
        }
    }
}

/// Axis-aligned box of voxels: `min` inclusive, `max` exclusive.
///
/// A box with `max <= min` on any axis is empty. Coordinates up to about
/// ±2³⁰ are supported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VoxelBox {
    pub min: VoxelPos,
    pub max: VoxelPos,
}

impl VoxelBox {
    /// The box `min..max` (`max` exclusive).
    pub const fn new(min: VoxelPos, max: VoxelPos) -> Self {
        Self { min, max }
    }

    /// The box that starts at `min` and spans `size` voxels per axis.
    pub const fn from_min_size(min: VoxelPos, size: [i32; 3]) -> Self {
        Self {
            min,
            max: VoxelPos::new(
                min.x.saturating_add(size[0]),
                min.y.saturating_add(size[1]),
                min.z.saturating_add(size[2]),
            ),
        }
    }

    /// The box that holds exactly one voxel.
    pub const fn single(pos: VoxelPos) -> Self {
        Self::from_min_size(pos, [1; 3])
    }

    pub const fn is_empty(&self) -> bool {
        self.max.x <= self.min.x || self.max.y <= self.min.y || self.max.z <= self.min.z
    }

    /// Voxels along each axis; 0 on every axis of an empty box.
    pub const fn size(&self) -> [u32; 3] {
        if self.is_empty() {
            return [0; 3];
        }
        [
            self.max.x.abs_diff(self.min.x),
            self.max.y.abs_diff(self.min.y),
            self.max.z.abs_diff(self.min.z),
        ]
    }

    /// Number of voxels in the box.
    pub const fn volume(&self) -> u64 {
        let size = self.size();
        // Three factors below 2^32 can exceed u64; saturate rather than wrap.
        (size[0] as u64 * size[1] as u64).saturating_mul(size[2] as u64)
    }

    pub const fn contains(&self, pos: VoxelPos) -> bool {
        pos.x >= self.min.x
            && pos.x < self.max.x
            && pos.y >= self.min.y
            && pos.y < self.max.y
            && pos.z >= self.min.z
            && pos.z < self.max.z
    }

    /// The part common to both boxes, which may be empty.
    pub fn intersection(&self, other: &VoxelBox) -> VoxelBox {
        VoxelBox {
            min: VoxelPos::new(
                self.min.x.max(other.min.x),
                self.min.y.max(other.min.y),
                self.min.z.max(other.min.z),
            ),
            max: VoxelPos::new(
                self.max.x.min(other.max.x),
                self.max.y.min(other.max.y),
                self.max.z.min(other.max.z),
            ),
        }
    }

    /// Position of `pos` in a dense array that holds this box in linear
    /// order (see the [module docs](self)). `pos` must be inside the box.
    pub fn linear_index(&self, pos: VoxelPos) -> usize {
        debug_assert!(self.contains(pos));
        let size = self.size();
        let d = [
            pos.x.abs_diff(self.min.x) as usize,
            pos.y.abs_diff(self.min.y) as usize,
            pos.z.abs_diff(self.min.z) as usize,
        ];
        d[ROW] + size[ROW] as usize * (d[COLUMN] + size[COLUMN] as usize * d[LAYER])
    }

    /// Every voxel of the box in linear order, so that the `n`-th item has
    /// [`linear_index`](Self::linear_index) `n`.
    pub fn positions(&self) -> impl Iterator<Item = VoxelPos> + use<> {
        let b = *self;
        let (min, max) = (b.min.to_array(), b.max.to_array());
        let empty = b.is_empty();
        (min[LAYER]..max[LAYER])
            .flat_map(move |l| (min[COLUMN]..max[COLUMN]).map(move |c| (l, c)))
            .flat_map(move |(l, c)| (min[ROW]..max[ROW]).map(move |r| (l, c, r)))
            .filter(move |_| !empty)
            .map(|(l, c, r)| {
                let mut p = [0i32; 3];
                p[LAYER] = l;
                p[COLUMN] = c;
                p[ROW] = r;
                VoxelPos::from_array(p)
            })
    }

    /// Chunk-local part of this box inside `chunk` as `(lo, hi)` with each
    /// component in `0..=128`, or `None` when they do not overlap.
    pub(crate) fn clip_to_chunk(&self, chunk: ChunkPos) -> Option<([u32; 3], [u32; 3])> {
        let origin = chunk.min_voxel().to_array();
        let (min, max) = (self.min.to_array(), self.max.to_array());
        let mut lo = [0u32; 3];
        let mut hi = [0u32; 3];
        for axis in 0..3 {
            let o = origin[axis] as i64;
            let l = (min[axis] as i64 - o).clamp(0, CHUNK_SIZE as i64);
            let h = (max[axis] as i64 - o).clamp(0, CHUNK_SIZE as i64);
            if h <= l {
                return None;
            }
            lo[axis] = l as u32;
            hi[axis] = h as u32;
        }
        Some((lo, hi))
    }

    /// Inclusive range of chunks this (non-empty) box overlaps.
    pub(crate) fn chunk_range(&self) -> (ChunkPos, ChunkPos) {
        debug_assert!(!self.is_empty());
        let last = VoxelPos::new(self.max.x - 1, self.max.y - 1, self.max.z - 1);
        (self.min.chunk(), last.chunk())
    }
}

/// Number of chunk positions in the inclusive range `min..=max`.
pub(crate) fn chunk_range_len(min: ChunkPos, max: ChunkPos) -> u128 {
    let span = |a: i32, b: i32| (b as i64 - a as i64 + 1).max(0) as u128;
    span(min.x, max.x) * span(min.y, max.y) * span(min.z, max.z)
}

/// Axis-aligned box in world space (voxel units, `f32`).
///
/// The box is the open region between `min` and `max`: it overlaps a voxel
/// only when it reaches into the voxel's interior, so a box that rests
/// exactly on top of a voxel does not overlap it. A box with `max <= min` on
/// any axis, or with a NaN component, is empty.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Aabb {
    pub const fn new(min: [f32; 3], max: [f32; 3]) -> Self {
        Self { min, max }
    }

    /// The box centred on `center` that extends `half_extents` to each side.
    pub fn from_center_half_extents(center: [f32; 3], half_extents: [f32; 3]) -> Self {
        Self {
            min: std::array::from_fn(|i| center[i] - half_extents[i]),
            max: std::array::from_fn(|i| center[i] + half_extents[i]),
        }
    }

    /// This box moved by `delta`.
    pub fn translated(&self, delta: [f32; 3]) -> Self {
        Self {
            min: std::array::from_fn(|i| self.min[i] + delta[i]),
            max: std::array::from_fn(|i| self.max[i] + delta[i]),
        }
    }

    /// The voxels whose interior this box overlaps, or `None` for an empty
    /// box.
    pub fn voxel_box(&self) -> Option<VoxelBox> {
        let mut lo = [0i32; 3];
        let mut hi = [0i32; 3];
        for axis in 0..3 {
            // NaN on either side is incomparable → empty.
            if self.max[axis]
                .partial_cmp(&self.min[axis])
                .is_none_or(|o| o != std::cmp::Ordering::Greater)
            {
                return None;
            }
            lo[axis] = self.min[axis].floor() as i32;
            hi[axis] = self.max[axis].ceil() as i32;
        }
        let voxels = VoxelBox::new(VoxelPos::from_array(lo), VoxelPos::from_array(hi));
        (!voxels.is_empty()).then_some(voxels)
    }
}

/// Reads one row of `out`/`ids` style dense storage: the offset of the first
/// cell of the row that starts at box-relative `d` (row component 0).
pub(crate) fn dense_row_offset(size: [u32; 3], d: [u32; 3]) -> usize {
    d[ROW] as usize
        + size[ROW] as usize * (d[COLUMN] as usize + size[COLUMN] as usize * d[LAYER] as usize)
}

/// Copies the 8³ ids of the brick whose minimum corner is at box-relative
/// `origin` out of a dense box array, into brick linear order.
pub(crate) fn gather_brick(
    ids: &[BlockId],
    size: [u32; 3],
    origin: [u32; 3],
    out: &mut [BlockId; BRICK_VOXELS],
) {
    let n = BRICK_SIZE as usize;
    let mut d = origin;
    for layer in 0..n {
        d[LAYER] = origin[LAYER] + layer as u32;
        for column in 0..n {
            d[COLUMN] = origin[COLUMN] + column as u32;
            d[ROW] = origin[ROW];
            let src = dense_row_offset(size, d);
            let dst = (layer * n + column) * n;
            out[dst..dst + n].copy_from_slice(&ids[src..src + n]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_division_on_negative_coordinates() {
        assert_eq!(VoxelPos::new(-1, -8, -9).brick(), BrickPos::new(-1, -1, -2));
        assert_eq!(
            VoxelPos::new(-1, -128, -129).chunk(),
            ChunkPos::new(-1, -1, -2)
        );
        assert_eq!(VoxelPos::new(7, 8, 127).brick(), BrickPos::new(0, 1, 15));
        assert_eq!(VoxelPos::new(127, 128, 0).chunk(), ChunkPos::new(0, 1, 0));
        assert_eq!(
            BrickPos::new(-1, -16, -17).chunk(),
            ChunkPos::new(-1, -1, -2)
        );
        assert_eq!(
            BrickPos::new(-1, 0, 2).min_voxel(),
            VoxelPos::new(-8, 0, 16)
        );
        assert_eq!(
            ChunkPos::new(-1, 0, 2).min_voxel(),
            VoxelPos::new(-128, 0, 256)
        );
        assert_eq!(
            ChunkPos::new(-1, 0, 2).min_brick(),
            BrickPos::new(-16, 0, 32)
        );
    }

    #[test]
    fn voxel_index_is_x_then_z_then_y() {
        assert_eq!(voxel_index_in_brick([1, 0, 0]), 1);
        assert_eq!(voxel_index_in_brick([0, 0, 1]), 8);
        assert_eq!(voxel_index_in_brick([0, 1, 0]), 64);
        assert_eq!(voxel_index_in_brick([7, 7, 7]), 511);
        assert_eq!(VoxelPos::new(-1, -1, -1).index_in_brick(), 511);
        assert_eq!(VoxelPos::new(-8, 9, 18).index_in_brick(), 64 + 16);
        for index in 0..BRICK_VOXELS {
            assert_eq!(voxel_index_in_brick(voxel_local_in_brick(index)), index);
        }
    }

    #[test]
    fn brick_index_is_x_then_z_then_y() {
        assert_eq!(brick_index_in_chunk([1, 0, 0]), 1);
        assert_eq!(brick_index_in_chunk([0, 0, 1]), 16);
        assert_eq!(brick_index_in_chunk([0, 1, 0]), 256);
        assert_eq!(BrickPos::new(-1, -1, -1).index_in_chunk(), 4095);
        for index in 0..CHUNK_BRICK_COUNT {
            assert_eq!(brick_index_in_chunk(brick_local_in_chunk(index)), index);
        }
    }

    #[test]
    fn positions_round_trip_through_indices() {
        let brick = BrickPos::new(-3, 2, -1);
        for index in [0, 1, 63, 64, 300, 511] {
            let voxel = brick.voxel_at(index);
            assert_eq!(voxel.brick(), brick);
            assert_eq!(voxel.index_in_brick(), index);
        }
        let chunk = ChunkPos::new(-2, 0, 5);
        for index in [0, 1, 255, 256, 2000, 4095] {
            let b = chunk.brick_at(index);
            assert_eq!(b.chunk(), chunk);
            assert_eq!(b.index_in_chunk(), index);
        }
    }

    #[test]
    fn box_mask_matches_per_voxel_test() {
        for (lo, hi) in [
            ([0, 0, 0], [8, 8, 8]),
            ([1, 2, 3], [2, 3, 4]),
            ([0, 7, 0], [8, 8, 8]),
            ([3, 0, 5], [8, 4, 6]),
        ] {
            let mask = box_mask(lo, hi);
            for index in 0..BRICK_VOXELS {
                let p = voxel_local_in_brick(index);
                let inside = (0..3).all(|a| p[a] >= lo[a] && p[a] < hi[a]);
                assert_eq!(mask[index >> 6] >> (index & 63) & 1 == 1, inside);
            }
        }
    }

    #[test]
    fn voxel_box_basics() {
        let b = VoxelBox::new(VoxelPos::new(-2, 0, 3), VoxelPos::new(1, 2, 4));
        assert_eq!(b.size(), [3, 2, 1]);
        assert_eq!(b.volume(), 6);
        assert!(b.contains(VoxelPos::new(-2, 0, 3)));
        assert!(b.contains(VoxelPos::new(0, 1, 3)));
        assert!(!b.contains(VoxelPos::new(1, 1, 3)));
        assert!(!b.contains(VoxelPos::new(0, 2, 3)));

        let empty = VoxelBox::new(VoxelPos::new(0, 0, 0), VoxelPos::new(5, 0, 5));
        assert!(empty.is_empty());
        assert_eq!(empty.volume(), 0);
        assert_eq!(empty.positions().count(), 0);

        let positions: Vec<VoxelPos> = b.positions().collect();
        assert_eq!(positions.len(), 6);
        assert_eq!(positions[0], VoxelPos::new(-2, 0, 3));
        assert_eq!(positions[1], VoxelPos::new(-1, 0, 3));
        assert_eq!(positions[3], VoxelPos::new(-2, 1, 3));
        for (n, p) in positions.iter().enumerate() {
            assert_eq!(b.linear_index(*p), n);
        }

        let c = VoxelBox::new(VoxelPos::new(0, -5, 0), VoxelPos::new(10, 1, 10));
        assert_eq!(
            b.intersection(&c),
            VoxelBox::new(VoxelPos::new(0, 0, 3), VoxelPos::new(1, 1, 4))
        );
    }

    #[test]
    fn clip_to_chunk_handles_negative_and_far_boxes() {
        let b = VoxelBox::new(VoxelPos::new(-5, 120, 0), VoxelPos::new(5, 130, 128));
        assert_eq!(
            b.clip_to_chunk(ChunkPos::new(-1, 0, 0)),
            Some(([123, 120, 0], [128, 128, 128]))
        );
        assert_eq!(
            b.clip_to_chunk(ChunkPos::new(0, 1, 0)),
            Some(([0, 0, 0], [5, 2, 128]))
        );
        assert_eq!(b.clip_to_chunk(ChunkPos::new(1, 0, 0)), None);
        assert_eq!(
            b.chunk_range(),
            (ChunkPos::new(-1, 0, 0), ChunkPos::new(0, 1, 0))
        );
        assert_eq!(
            chunk_range_len(ChunkPos::new(-1, 0, 0), ChunkPos::new(0, 1, 0)),
            4
        );

        let huge = VoxelBox::new(
            VoxelPos::new(i32::MIN, i32::MIN, i32::MIN),
            VoxelPos::new(i32::MAX, i32::MAX, i32::MAX),
        );
        assert_eq!(
            huge.clip_to_chunk(ChunkPos::new(3, -7, 0)),
            Some(([0; 3], [128; 3]))
        );
    }

    #[test]
    fn world_to_voxel_floors() {
        assert_eq!(
            VoxelPos::from_world([0.0, 0.999, 1.0]),
            VoxelPos::new(0, 0, 1)
        );
        assert_eq!(
            VoxelPos::from_world([-0.001, -1.0, -1.001]),
            VoxelPos::new(-1, -1, -2)
        );
        assert_eq!(VoxelPos::new(-1, 2, 3).center(), [-0.5, 2.5, 3.5]);
        assert_eq!(meters_to_voxels(0.0254), 1.0);
        assert_eq!(voxels_to_meters(100.0), 2.54);
    }

    #[test]
    fn aabb_covers_voxels_it_reaches_into() {
        let on_grid = Aabb::new([0.0, 1.0, -2.0], [2.0, 3.0, -1.0]);
        assert_eq!(
            on_grid.voxel_box(),
            Some(VoxelBox::new(
                VoxelPos::new(0, 1, -2),
                VoxelPos::new(2, 3, -1)
            ))
        );
        let off_grid = Aabb::new([0.5, 0.999, -0.5], [1.5, 1.001, 0.5]);
        assert_eq!(
            off_grid.voxel_box(),
            Some(VoxelBox::new(
                VoxelPos::new(0, 0, -1),
                VoxelPos::new(2, 2, 1)
            ))
        );
        assert_eq!(Aabb::new([0.0; 3], [1.0, 0.0, 1.0]).voxel_box(), None);
        assert_eq!(Aabb::new([0.0; 3], [1.0, -1.0, 1.0]).voxel_box(), None);
        assert_eq!(Aabb::new([0.0; 3], [1.0, f32::NAN, 1.0]).voxel_box(), None);
        assert_eq!(
            Aabb::from_center_half_extents([0.0, 1.0, 0.0], [0.5, 1.0, 0.25])
                .translated([1.0, 0.0, 0.0]),
            Aabb::new([0.5, 0.0, -0.25], [1.5, 2.0, 0.25])
        );
    }

    #[test]
    fn gather_brick_reads_dense_order() {
        let b = VoxelBox::from_min_size(VoxelPos::new(0, 0, 0), [16, 8, 8]);
        let ids: Vec<BlockId> = (0..b.volume() as u16).collect();
        let mut out = [0; BRICK_VOXELS];
        gather_brick(&ids, b.size(), [8, 0, 0], &mut out);
        let brick = BrickPos::new(1, 0, 0);
        for (index, id) in out.iter().enumerate() {
            assert_eq!(*id as usize, b.linear_index(brick.voxel_at(index)));
        }
    }
}
