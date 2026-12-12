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
        let (min, max) = voxel_upload::mask_aabb(mask.words());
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
    /// Cube columns (of the 64 in a brick column) that have air under a
    /// solid cube somewhere above the column's lowest brick: tree crowns,
    /// roofs, leaves. See [`ColumnSkip::heightfield_safe`].
    pub overhang: u8,
}

/// Most overhanging cube columns a brick column may have and still be drawn
/// as a solid heightfield by the far field proxy (a quarter: crop leaves and
/// sunflower heads pass, tree crowns and roofs do not).
pub const PROXY_MAX_OVERHANG: u8 = 16;

/// Added (negatively) to the GPU min word of heightfield-safe columns. The
/// shader only compares min against max for emptiness, so a biased min
/// keeps every old test working; `min < -PROXY_SAFE_BIAS / 2` ⇒ safe.
/// Must match `PROXY_SAFE_BIAS` in `shaders/march.wgsl`.
pub const PROXY_SAFE_BIAS: i32 = 1 << 28;

impl ColumnSkip {
    pub const EMPTY: Self = Self {
        min_solid_y: i32::MAX,
        max_solid_y: i32::MIN,
        overhang: 0,
    };

    /// The column reads as a solid heightfield from far away (no big air
    /// pockets under its top), so the far proxy may draw it as one prism.
    pub fn heightfield_safe(self) -> bool {
        !self.is_empty() && self.overhang <= PROXY_MAX_OVERHANG
    }

    /// GPU min word (see [`PROXY_SAFE_BIAS`]).
    pub fn gpu_min_word(self) -> i32 {
        if self.heightfield_safe() {
            self.min_solid_y.saturating_sub(PROXY_SAFE_BIAS)
        } else {
            self.min_solid_y
        }
    }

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
    /// A tile value changed since the last GPU write.
    tiles_touched: bool,
    /// GPU copy is stale everywhere (new layout).
    dirty_all: bool,
    /// Per grid row: dirty column span `[lo, hi]` (`lo > hi` ⇒ clean).
    dirty_rows: Vec<(u32, u32)>,
    /// Rows with a dirty span, unordered.
    dirty_row_list: Vec<u32>,
    /// Tiles to refresh before the next GPU write.
    dirty_tiles: Vec<u32>,
}

/// A run of `i32` words of [`ColumnSkipGrid::gpu_words`] to rewrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridWordRange {
    pub start: usize,
    pub end: usize,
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
            tiles_touched: true,
            dirty_all: true,
            dirty_rows: vec![(u32::MAX, 0)],
            dirty_row_list: Vec::new(),
            dirty_tiles: Vec::new(),
        }
    }

    /// Grows the grid (keeping every column) so brick columns
    /// `bx0..=bx1 × bz0..=bz1` fit, with `margin` spare columns on each
    /// side. No-op when they already fit. Growth re-lays the GPU buffer, so
    /// callers pass a generous margin to grow rarely.
    pub fn ensure_contains(&mut self, bx0: i32, bz0: i32, bx1: i32, bz1: i32, margin: i32) {
        if self.contains(bx0, bz0) && self.contains(bx1, bz1) && self.size_x > 1 {
            return;
        }
        let empty = self.size_x <= 1 && self.size_z <= 1;
        let (ox, oz) = (self.origin_bx, self.origin_bz);
        let (ex, ez) = (ox + self.size_x as i32 - 1, oz + self.size_z as i32 - 1);
        let (nx0, nz0, nx1, nz1) = if empty {
            (bx0 - margin, bz0 - margin, bx1 + margin, bz1 + margin)
        } else {
            (
                if bx0 < ox { bx0 - margin } else { ox },
                if bz0 < oz { bz0 - margin } else { oz },
                if bx1 > ex { bx1 + margin } else { ex },
                if bz1 > ez { bz1 + margin } else { ez },
            )
        };
        let size_x = (nx1 - nx0 + 1) as u32;
        let size_z = (nz1 - nz0 + 1) as u32;
        let mut columns = vec![ColumnSkip::EMPTY; (size_x * size_z) as usize];
        if !empty {
            for iz in 0..self.size_z {
                let src = (iz * self.size_x) as usize;
                let dz = (oz + iz as i32 - nz0) as u32;
                let dx = (ox - nx0) as u32;
                let dst = (dz * size_x + dx) as usize;
                columns[dst..dst + self.size_x as usize]
                    .copy_from_slice(&self.columns[src..src + self.size_x as usize]);
            }
        }
        self.origin_bx = nx0;
        self.origin_bz = nz0;
        self.size_x = size_x;
        self.size_z = size_z;
        self.columns = columns;
        self.dirty_rows = vec![(u32::MAX, 0); size_z as usize];
        self.dirty_row_list.clear();
        self.dirty_tiles.clear();
        self.rebuild_tiles();
        self.dirty_all = true;
    }

    /// Refreshes tiles touched since the last call and returns the GPU word
    /// runs to rewrite (`None` ⇒ rewrite everything).
    pub fn take_gpu_dirty(&mut self) -> Option<Vec<GridWordRange>> {
        self.flush_tiles();
        if std::mem::take(&mut self.dirty_all) {
            for &row in &self.dirty_row_list {
                self.dirty_rows[row as usize] = (u32::MAX, 0);
            }
            self.dirty_row_list.clear();
            return None;
        }
        let mut out = Vec::with_capacity(self.dirty_row_list.len() + 4);
        let mut rows = std::mem::take(&mut self.dirty_row_list);
        rows.sort_unstable();
        for row in rows {
            let (lo, hi) = std::mem::replace(&mut self.dirty_rows[row as usize], (u32::MAX, 0));
            if lo > hi {
                continue;
            }
            let base = (row * self.size_x) as usize * 2;
            out.push(GridWordRange {
                start: base + lo as usize * 2,
                end: base + hi as usize * 2 + 2,
            });
        }
        // Tiles are small: rewrite the whole tile block when any changed.
        if self.tiles_touched {
            self.tiles_touched = false;
            let base = self.columns.len() * 2;
            out.push(GridWordRange {
                start: base,
                end: base + self.tiles.len(),
            });
        }
        Some(out)
    }

    fn flush_tiles(&mut self) {
        if self.dirty_tiles.is_empty() {
            return;
        }
        let mut tiles = std::mem::take(&mut self.dirty_tiles);
        tiles.sort_unstable();
        tiles.dedup();
        for t in tiles {
            let before = self.tiles[t as usize];
            self.refresh_tile(t % self.tiles_x, t / self.tiles_x);
            if self.tiles[t as usize] != before {
                self.tiles_touched = true;
            }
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
        let mut layers: Vec<(i32, [u64; 8])> = Vec::new();
        for (pos, mask) in stack {
            fold_brick(&mut col, pos, mask);
            layers.push((pos.y, *mask.words()));
        }
        col.overhang = column_overhang(&mut layers);
        let ix = (bx - self.origin_bx) as u32;
        let iz = (bz - self.origin_bz) as u32;
        let slot = &mut self.columns[(iz * self.size_x + ix) as usize];
        if *slot == col {
            return;
        }
        *slot = col;
        let span = &mut self.dirty_rows[iz as usize];
        if span.0 > span.1 {
            self.dirty_row_list.push(iz);
            *span = (ix, ix);
        } else {
            span.0 = span.0.min(ix);
            span.1 = span.1.max(ix);
        }
        let t = (iz / TILE_BRICKS as u32) * self.tiles_x + ix / TILE_BRICKS as u32;
        self.dirty_tiles.push(t);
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

        // Column order so each brick stack is contiguous (overhang needs it).
        list.sort_unstable_by_key(|(p, _)| (p.z, p.x, p.y));
        let mut layers: Vec<(i32, [u64; 8])> = Vec::new();
        let mut i = 0;
        while i < list.len() {
            let (x, z) = (list[i].0.x, list[i].0.z);
            let slot = &mut columns[((z - min_bz) as u32 * size_x + (x - min_bx) as u32) as usize];
            layers.clear();
            while i < list.len() && list[i].0.x == x && list[i].0.z == z {
                let (pos, mask) = list[i];
                fold_brick(slot, pos, mask);
                layers.push((pos.y, *mask.words()));
                i += 1;
            }
            slot.overhang = column_overhang(&mut layers);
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
            tiles_touched: true,
            dirty_all: true,
            dirty_rows: vec![(u32::MAX, 0); size_z as usize],
            dirty_row_list: Vec::new(),
            dirty_tiles: Vec::new(),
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
        // Tiles hold each 8×8 block's max: far fewer values than columns.
        // Callers read this after `take_gpu_dirty` (tiles flushed); a stale
        // tile only ever errs high for a frame, never hides geometry.
        self.tiles.iter().copied().filter(|&t| t != i32::MIN).max()
    }

    pub fn columns(&self) -> &[ColumnSkip] {
        &self.columns
    }

    /// Max solid Y per coarse tile (`i32::MIN` = empty), row-major.
    pub fn tiles(&self) -> &[i32] {
        &self.tiles
    }

    /// Length of [`Self::gpu_words`].
    pub fn gpu_word_count(&self) -> usize {
        self.columns.len() * 2 + self.tiles.len()
    }

    /// Words `start..end` of [`Self::gpu_words`] appended to `out`.
    pub fn gpu_words_range(&self, start: usize, end: usize, out: &mut Vec<i32>) {
        let col_words = self.columns.len() * 2;
        for w in start..end {
            if w < col_words {
                let c = self.columns[w / 2];
                out.push(if w % 2 == 0 {
                    c.gpu_min_word()
                } else {
                    c.max_solid_y
                });
            } else {
                out.push(self.tiles[w - col_words]);
            }
        }
    }

    /// GPU storage: two i32s per column (min, max), then one i32 per tile.
    pub fn gpu_words(&self) -> Vec<i32> {
        let mut out = Vec::with_capacity(self.columns.len() * 2 + self.tiles.len());
        for c in &self.columns {
            out.push(c.gpu_min_word());
            out.push(c.max_solid_y);
        }
        out.extend_from_slice(&self.tiles);
        out
    }
}

/// Counts cube columns with air directly under a solid cube, above the
/// lowest brick of the stack (`layers` = brick Y + its eight layer words, any
/// order). A whole missing brick inside the stack (a crown or roof floating
/// over air) makes the column unsafe outright: returns 64.
fn column_overhang(layers: &mut Vec<(i32, [u64; 8])>) -> u8 {
    layers.retain(|l| l.1.iter().any(|&w| w != 0));
    layers.sort_unstable_by_key(|l| l.0);
    let mut over = 0u64;
    // Cube columns that already met a solid lower down: only air *above*
    // such a solid is an overhang (a column's lowest cube is its ground).
    let mut seen = 0u64;
    let mut prev = 0u64;
    for i in 0..layers.len() {
        let (by, w) = layers[i];
        if i > 0 && layers[i - 1].0 != by - 1 {
            return 64;
        }
        for &layer in &w {
            over |= layer & !prev & seen;
            seen |= layer;
            prev = layer;
        }
    }
    over.count_ones() as u8
}

/// Folds one brick's occupied layers into a column's min/max solid Y.
/// Only the Y extent matters, so read the eight layer words directly.
fn fold_brick(col: &mut ColumnSkip, pos: BrickPos, mask: &BrickMask) {
    let words = mask.words();
    let Some(lo) = words.iter().position(|&w| w != 0) else {
        return;
    };
    let hi = words.iter().rposition(|&w| w != 0).unwrap_or(lo);
    col.include_y(pos.y * BRICK_SIZE + lo as i32);
    col.include_y(pos.y * BRICK_SIZE + hi as i32);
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
    fn overhang_marks_crowns_not_fields() {
        // Field: solid floor brick, sparse stalks above it.
        let floor = BrickMask::FULL;
        let mut stalks = BrickMask::EMPTY;
        for xz in (0..64).step_by(4) {
            for y in 0..5 {
                stalks.set(xz + 64 * y, true);
            }
        }
        let grid = ColumnSkipGrid::from_bricks([
            (BrickPos::new(0, 0, 0), &floor),
            (BrickPos::new(0, 1, 0), &stalks),
        ]);
        let field = grid.column(0, 0);
        assert_eq!(field.overhang, 0);
        assert!(field.heightfield_safe());
        assert!(field.gpu_min_word() < -PROXY_SAFE_BIAS / 2);

        // Tree crown edge: a few leaves two bricks above the ground, air
        // under them (a whole empty brick in between ⇒ unsafe however few).
        let mut crown = BrickMask::EMPTY;
        for xz in 0..3 {
            crown.set(xz + 64 * 3, true);
        }
        let grid = ColumnSkipGrid::from_bricks([
            (BrickPos::new(0, 0, 0), &floor),
            (BrickPos::new(0, 2, 0), &crown),
        ]);
        let tree = grid.column(0, 0);
        assert_eq!(tree.overhang, 64);
        assert!(!tree.heightfield_safe());
        assert_eq!(tree.gpu_min_word(), tree.min_solid_y);
        // The incremental path agrees with the bulk build.
        let mut g2 = grid.clone();
        g2.set_column(
            0,
            0,
            [
                (BrickPos::new(0, 2, 0), &crown),
                (BrickPos::new(0, 0, 0), &floor),
            ],
        );
        assert_eq!(g2.column(0, 0), tree);
        assert!(ColumnSkip::EMPTY.gpu_min_word() > ColumnSkip::EMPTY.max_solid_y);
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
