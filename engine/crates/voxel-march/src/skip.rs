//! Acceleration for primary rays (WP-E07): empty-brick, height-map, canopy skips.
//!
//! Height samples are a dense brick-column min/max solid Y grid derived from
//! resident bricks (complements WP-E03 [`voxel_bricks::HeightMap`] per-cube
//! queries). Above-max air uses **XZ macro jumps** so sky rays do not crawl
//! empty Y stacks. Canopy uses per-brick solid AABBs so thin foliage bricks
//! skip empty local space. LOD rings: WP-E08.

use voxel_bricks::{BRICK_SIZE, BrickMask, BrickPos};

/// Which skip layers are active (GPU uniforms + CPU reference).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkipFlags {
    /// Page-table miss → advance one brick without cube DDA (E06 baseline).
    pub empty_brick: bool,
    /// Height-map air: jump down onto column max, or XZ-skip when above / empty.
    pub height: bool,
    /// Ray↔local solid AABB before cube DDA (canopy / sparse brick).
    pub canopy: bool,
}

impl SkipFlags {
    pub const ALL: Self = Self {
        empty_brick: true,
        height: true,
        canopy: true,
    };

    /// E06-style brick DDA only (empty page-table miss, no height/canopy).
    pub const BASELINE: Self = Self {
        empty_brick: true,
        height: false,
        canopy: false,
    };

    pub const NONE: Self = Self {
        empty_brick: false,
        height: false,
        canopy: false,
    };

    pub fn pack(self) -> u32 {
        let mut bits = 0u32;
        if self.empty_brick {
            bits |= 1;
        }
        if self.height {
            bits |= 2;
        }
        if self.canopy {
            bits |= 4;
        }
        bits
    }

    pub fn from_packed(bits: u32) -> Self {
        Self {
            empty_brick: bits & 1 != 0,
            height: bits & 2 != 0,
            canopy: bits & 4 != 0,
        }
    }
}

impl Default for SkipFlags {
    fn default() -> Self {
        Self::ALL
    }
}

/// Inclusive local solid AABB inside an 8³ brick (`max < min` ⇒ empty).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrickLocalAabb {
    pub min: [u8; 3],
    pub max: [u8; 3],
}

impl BrickLocalAabb {
    pub const EMPTY: Self = Self {
        min: [255, 255, 255],
        max: [0, 0, 0],
    };

    pub fn from_mask(mask: &BrickMask) -> Self {
        if mask.is_empty() {
            return Self::EMPTY;
        }
        let mut min = [7u8, 7u8, 7u8];
        let mut max = [0u8, 0u8, 0u8];
        for y in 0..8u8 {
            let word = mask.words()[y as usize];
            if word == 0 {
                continue;
            }
            for z in 0..8u8 {
                for x in 0..8u8 {
                    let bit = (x as u64) + (z as u64) * 8;
                    if (word >> bit) & 1 == 0 {
                        continue;
                    }
                    min[0] = min[0].min(x);
                    min[1] = min[1].min(y);
                    min[2] = min[2].min(z);
                    max[0] = max[0].max(x);
                    max[1] = max[1].max(y);
                    max[2] = max[2].max(z);
                }
            }
        }
        Self { min, max }
    }

    pub fn is_empty(self) -> bool {
        self.max[0] < self.min[0] || self.max[1] < self.min[1] || self.max[2] < self.min[2]
    }
}

/// Per brick-column solid Y range (cube units). Empty ⇒ `min > max`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColumnSkip {
    pub min_solid_y: i32,
    pub max_solid_y: i32,
}

impl ColumnSkip {
    pub const EMPTY: Self = Self {
        min_solid_y: i32::MAX,
        max_solid_y: i32::MIN,
    };

    pub fn is_empty(self) -> bool {
        self.min_solid_y > self.max_solid_y
    }

    pub fn include_y(&mut self, y: i32) {
        self.min_solid_y = self.min_solid_y.min(y);
        self.max_solid_y = self.max_solid_y.max(y);
    }
}

/// Brick columns per side of a coarse skip tile (8 × 8 bricks = 64 × 64 cubes).
/// Must match `TILE_BRICKS` in `shaders/march.wgsl`.
///
/// Kept at 8: 16×16 tiles got poisoned by sparse tall props (trees), so open
/// grass rays stopped skipping and standing farm views got *slower*.
pub const TILE_BRICKS: i32 = 8;

/// Dense height/canopy grid over brick columns covering the resident set,
/// plus a coarse max-Y tile mip so long rays can cross open air 64 cubes at a
/// time instead of one brick column at a time.
#[derive(Debug, Clone)]
pub struct ColumnSkipGrid {
    pub origin_bx: i32,
    pub origin_bz: i32,
    pub size_x: u32,
    pub size_z: u32,
    columns: Vec<ColumnSkip>,
    pub tiles_x: u32,
    pub tiles_z: u32,
    /// Max solid Y per tile (`i32::MIN` when empty).
    tiles: Vec<i32>,
}

impl ColumnSkipGrid {
    pub fn empty() -> Self {
        Self {
            origin_bx: 0,
            origin_bz: 0,
            size_x: 1,
            size_z: 1,
            columns: vec![ColumnSkip::EMPTY],
            tiles_x: 1,
            tiles_z: 1,
            tiles: vec![i32::MIN],
        }
    }

    /// True when brick column `(bx, bz)` lies inside the grid.
    pub fn contains(&self, bx: i32, bz: i32) -> bool {
        let ix = bx - self.origin_bx;
        let iz = bz - self.origin_bz;
        ix >= 0 && iz >= 0 && (ix as u32) < self.size_x && (iz as u32) < self.size_z
    }

    /// Recomputes one column from the bricks stacked in it (incremental path).
    /// Caller must ensure [`Self::contains`].
    pub fn set_column<'a>(
        &mut self,
        bx: i32,
        bz: i32,
        stack: impl IntoIterator<Item = (BrickPos, &'a BrickMask)>,
    ) {
        let mut col = ColumnSkip::EMPTY;
        for (pos, mask) in stack {
            fold_brick(&mut col, pos, mask);
        }
        let ix = (bx - self.origin_bx) as u32;
        let iz = (bz - self.origin_bz) as u32;
        self.columns[(iz * self.size_x + ix) as usize] = col;
        self.refresh_tile(ix / TILE_BRICKS as u32, iz / TILE_BRICKS as u32);
    }

    fn refresh_tile(&mut self, tx: u32, tz: u32) {
        let mut top = i32::MIN;
        let x0 = tx * TILE_BRICKS as u32;
        let z0 = tz * TILE_BRICKS as u32;
        for iz in z0..(z0 + TILE_BRICKS as u32).min(self.size_z) {
            for ix in x0..(x0 + TILE_BRICKS as u32).min(self.size_x) {
                let c = self.columns[(iz * self.size_x + ix) as usize];
                if !c.is_empty() {
                    top = top.max(c.max_solid_y);
                }
            }
        }
        self.tiles[(tz * self.tiles_x + tx) as usize] = top;
    }

    fn rebuild_tiles(&mut self) {
        self.tiles_x = self.size_x.div_ceil(TILE_BRICKS as u32);
        self.tiles_z = self.size_z.div_ceil(TILE_BRICKS as u32);
        self.tiles = vec![i32::MIN; (self.tiles_x * self.tiles_z) as usize];
        for tz in 0..self.tiles_z {
            for tx in 0..self.tiles_x {
                self.refresh_tile(tx, tz);
            }
        }
    }

    /// Builds a grid from brick positions + masks (CPU resident mirror).
    pub fn from_bricks<'a>(bricks: impl IntoIterator<Item = (BrickPos, &'a BrickMask)>) -> Self {
        let mut list: Vec<(BrickPos, &BrickMask)> = bricks.into_iter().collect();
        if list.is_empty() {
            return Self::empty();
        }
        let mut min_bx = i32::MAX;
        let mut max_bx = i32::MIN;
        let mut min_bz = i32::MAX;
        let mut max_bz = i32::MIN;
        for (pos, _) in &list {
            min_bx = min_bx.min(pos.x);
            max_bx = max_bx.max(pos.x);
            min_bz = min_bz.min(pos.z);
            max_bz = max_bz.max(pos.z);
        }
        // Pad one brick so edge rays still query the grid.
        min_bx -= 1;
        max_bx += 1;
        min_bz -= 1;
        max_bz += 1;
        let size_x = (max_bx - min_bx + 1) as u32;
        let size_z = (max_bz - min_bz + 1) as u32;
        let mut columns = vec![ColumnSkip::EMPTY; (size_x * size_z) as usize];

        for (pos, mask) in list.drain(..) {
            let ix = (pos.x - min_bx) as u32;
            let iz = (pos.z - min_bz) as u32;
            fold_brick(&mut columns[(iz * size_x + ix) as usize], pos, mask);
        }

        let mut grid = Self {
            origin_bx: min_bx,
            origin_bz: min_bz,
            size_x,
            size_z,
            columns,
            tiles_x: 1,
            tiles_z: 1,
            tiles: Vec::new(),
        };
        grid.rebuild_tiles();
        grid
    }

    pub fn column(&self, bx: i32, bz: i32) -> ColumnSkip {
        let ix = bx - self.origin_bx;
        let iz = bz - self.origin_bz;
        if ix < 0 || iz < 0 || ix as u32 >= self.size_x || iz as u32 >= self.size_z {
            return ColumnSkip::EMPTY;
        }
        self.columns[(iz as u32 * self.size_x + ix as u32) as usize]
    }

    /// Highest solid cube Y over every column (`None` when the grid is empty).
    /// Rays climbing above this can never hit anything.
    pub fn max_solid_y(&self) -> Option<i32> {
        self.columns()
            .iter()
            .filter(|c| !c.is_empty())
            .map(|c| c.max_solid_y)
            .max()
    }

    pub fn columns(&self) -> &[ColumnSkip] {
        &self.columns
    }

    /// Max solid Y per coarse tile (`i32::MIN` = empty), row-major.
    pub fn tiles(&self) -> &[i32] {
        &self.tiles
    }

    /// GPU storage: two i32s per column (min, max), then one i32 per tile.
    pub fn gpu_words(&self) -> Vec<i32> {
        let mut out = Vec::with_capacity(self.columns.len() * 2 + self.tiles.len());
        for c in &self.columns {
            out.push(c.min_solid_y);
            out.push(c.max_solid_y);
        }
        out.extend_from_slice(&self.tiles);
        out
    }
}

/// Folds one brick's occupied layers into a column's min/max solid Y.
fn fold_brick(col: &mut ColumnSkip, pos: BrickPos, mask: &BrickMask) {
    let aabb = BrickLocalAabb::from_mask(mask);
    if aabb.is_empty() {
        return;
    }
    col.include_y(pos.y * BRICK_SIZE + aabb.min[1] as i32);
    col.include_y(pos.y * BRICK_SIZE + aabb.max[1] as i32);
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_bricks::BrickMask;

    #[test]
    fn aabb_from_full_mask() {
        let aabb = BrickLocalAabb::from_mask(&BrickMask::FULL);
        assert_eq!(aabb.min, [0, 0, 0]);
        assert_eq!(aabb.max, [7, 7, 7]);
    }

    #[test]
    fn aabb_from_single_bit() {
        let mut mask = BrickMask::EMPTY;
        // index = x + 8z + 64y → (3,5,2)
        mask.set(3 + 8 * 2 + 64 * 5, true);
        let aabb = BrickLocalAabb::from_mask(&mask);
        assert_eq!(aabb.min, [3, 5, 2]);
        assert_eq!(aabb.max, [3, 5, 2]);
    }

    #[test]
    fn column_grid_tracks_height() {
        let mut mask = BrickMask::EMPTY;
        for x in 0..8 {
            for z in 0..8 {
                mask.set(x + 8 * z + 64 * 2, true);
            }
        }
        let grid = ColumnSkipGrid::from_bricks([(BrickPos::new(1, 0, 2), &mask)]);
        let col = grid.column(1, 2);
        assert_eq!(col.min_solid_y, 2);
        assert_eq!(col.max_solid_y, 2);
        assert!(grid.column(99, 99).is_empty());
    }

    #[test]
    fn coarse_tiles_cover_64_cube_spans() {
        assert_eq!(TILE_BRICKS, 8);
        let mask = BrickMask::FULL;
        let mut bricks = Vec::with_capacity(16 * 16);
        for z in 0..16 {
            for x in 0..16 {
                bricks.push((BrickPos::new(x, 0, z), &mask));
            }
        }
        let grid = ColumnSkipGrid::from_bricks(bricks);
        // from_bricks pads ±1 brick, so 16 → 18 columns → ceil(18/8) = 3 tiles.
        assert_eq!(grid.size_x, 18);
        assert_eq!(grid.tiles_x, 3);
        assert_eq!(grid.tiles_z, 3);
        assert_eq!(grid.tiles().len(), 9);
        assert!(grid.tiles().iter().any(|&t| t >= 0));
    }
}
