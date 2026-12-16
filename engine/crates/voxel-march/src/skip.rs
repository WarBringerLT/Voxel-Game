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

/// Euclidean `v mod n` as an index (`n > 0`). The shader's `wrap_index`.
#[inline]
pub(crate) fn wrap_index(v: i32, n: u32) -> usize {
    v.rem_euclid(n as i32) as usize
}

/// Logical `[lo, hi)` (`hi - lo ≤ n`) as at most two physical runs in a ring
/// of `n` slots. Empty runs have `start == end`.
pub(crate) fn wrap_runs(lo: i32, hi: i32, n: u32) -> [(usize, usize); 2] {
    debug_assert!(hi >= lo && (hi - lo) as u32 <= n);
    if hi <= lo {
        return [(0, 0), (0, 0)];
    }
    let a = wrap_index(lo, n);
    let len = (hi - lo) as usize;
    if a + len <= n as usize {
        [(a, a + len), (0, 0)]
    } else {
        [(a, n as usize), (0, a + len - n as usize)]
    }
}

/// Cells of a `size_x × size_z` window that change owner when its origin
/// moves from `old` to `new`, as logical rects `[x0, z0, x1, z1)` in the new
/// window. Every other cell keeps its physical (mod-indexed) slot.
pub(crate) fn window_entering(
    old: (i32, i32),
    new: (i32, i32),
    size_x: u32,
    size_z: u32,
) -> Vec<[i32; 4]> {
    let (sx, sz) = (size_x as i32, size_z as i32);
    let full = vec![[new.0, new.1, new.0 + sx, new.1 + sz]];
    let (dx, dz) = (new.0 - old.0, new.1 - old.1);
    if dx.abs() >= sx || dz.abs() >= sz {
        return full;
    }
    let mut out = Vec::with_capacity(2);
    // Columns that entered in X span the whole new Z range.
    if dx > 0 {
        out.push([old.0 + sx, new.1, new.0 + sx, new.1 + sz]);
    } else if dx < 0 {
        out.push([new.0, new.1, old.0, new.1 + sz]);
    }
    // Rows that entered in Z, over the X range both windows share.
    let (ox0, ox1) = (new.0.max(old.0), new.0.min(old.0) + sx);
    if dz > 0 {
        out.push([ox0, old.1 + sz, ox1, new.1 + sz]);
    } else if dz < 0 {
        out.push([ox0, new.1, ox1, old.1]);
    }
    out.retain(|r| r[0] < r[2] && r[1] < r[3]);
    out
}

/// Height/canopy grid over brick columns, plus a coarse max-Y tile mip so
/// long rays can cross open air 64 cubes at a time.
///
/// The grid is a fixed-size **toroidal window**: brick column `(bx, bz)` is
/// stored at physical slot `(bx mod size_x, bz mod size_z)` and is part of
/// the grid while it lies in the logical rect
/// `[origin, origin + size)`. Moving the window ([`Self::move_origin`]) only
/// rewrites the columns that enter / leave; the GPU buffer never re-lays.
/// Sizes are multiples of [`TILE_BRICKS`] and the origin is tile-aligned, so
/// a physical tile never straddles the wrap seam.
#[derive(Debug, Clone)]
pub struct ColumnSkipGrid {
    /// Logical origin (brick columns, multiple of [`TILE_BRICKS`]).
    pub origin_bx: i32,
    pub origin_bz: i32,
    /// Window size (brick columns, multiple of [`TILE_BRICKS`]). Fixed.
    pub size_x: u32,
    pub size_z: u32,
    /// Physical slots, row-major.
    columns: Vec<ColumnSkip>,
    pub tiles_x: u32,
    pub tiles_z: u32,
    /// Max solid Y per physical tile (`i32::MIN` when empty).
    tiles: Vec<i32>,
    /// GPU copy is stale everywhere (only before the first write).
    dirty_all: bool,
    /// Per physical row: bitset of physical tile columns with a dirty column.
    dirty_bits: Vec<u64>,
    /// `u64`s per row in `dirty_bits`.
    row_words: usize,
    /// Rows with any dirty bit, unordered, no duplicates.
    dirty_row_list: Vec<u32>,
    /// Tiles to recompute before the next GPU write.
    dirty_tiles: Vec<u32>,
    /// Tiles whose GPU word changed since the last GPU write.
    changed_tiles: Vec<u32>,
}

/// A run of `i32` words of [`ColumnSkipGrid::gpu_words`] to rewrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridWordRange {
    pub start: usize,
    pub end: usize,
}

impl ColumnSkipGrid {
    /// One empty tile at the origin.
    pub fn empty() -> Self {
        Self::window(TILE_BRICKS as u32, TILE_BRICKS as u32, 0, 0)
    }

    /// An empty toroidal window of `size_x × size_z` brick columns (rounded
    /// up to whole tiles) whose logical origin is `(origin_bx, origin_bz)`
    /// rounded down to a tile.
    pub fn window(size_x: u32, size_z: u32, origin_bx: i32, origin_bz: i32) -> Self {
        let t = TILE_BRICKS as u32;
        let size_x = size_x.max(1).div_ceil(t) * t;
        let size_z = size_z.max(1).div_ceil(t) * t;
        let (tiles_x, tiles_z) = (size_x / t, size_z / t);
        let row_words = (tiles_x as usize).div_ceil(64);
        Self {
            origin_bx: tile_floor(origin_bx),
            origin_bz: tile_floor(origin_bz),
            size_x,
            size_z,
            columns: vec![ColumnSkip::EMPTY; size_x as usize * size_z as usize],
            tiles_x,
            tiles_z,
            tiles: vec![i32::MIN; tiles_x as usize * tiles_z as usize],
            dirty_all: true,
            dirty_bits: vec![0; row_words * size_z as usize],
            row_words,
            dirty_row_list: Vec::new(),
            dirty_tiles: Vec::new(),
            changed_tiles: Vec::new(),
        }
    }

    /// Physical slot of brick column `(bx, bz)` (valid for any column; only
    /// meaningful while [`Self::contains`]).
    #[inline]
    pub fn slot(&self, bx: i32, bz: i32) -> usize {
        wrap_index(bz, self.size_z) * self.size_x as usize + wrap_index(bx, self.size_x)
    }

    /// Moves the logical rect so its origin is `(origin_bx, origin_bz)`
    /// rounded down to a tile. Columns that leave are cleared; returns the
    /// logical rects `[x0, z0, x1, z1)` that entered (now empty), for the
    /// caller to fill with [`Self::set_column`]. Cost is proportional to the
    /// columns that changed owner, and only non-empty ones reach the GPU.
    pub fn move_origin(&mut self, origin_bx: i32, origin_bz: i32) -> Vec<[i32; 4]> {
        let new = (tile_floor(origin_bx), tile_floor(origin_bz));
        let old = (self.origin_bx, self.origin_bz);
        if new == old {
            return Vec::new();
        }
        let rects = window_entering(old, new, self.size_x, self.size_z);
        self.origin_bx = new.0;
        self.origin_bz = new.1;
        let t = TILE_BRICKS as usize;
        for r in &rects {
            for bz in r[1]..r[3] {
                let pz = wrap_index(bz, self.size_z);
                for (a, b) in wrap_runs(r[0], r[2], self.size_x) {
                    if a == b {
                        continue;
                    }
                    let row = pz * self.size_x as usize;
                    let mut any = false;
                    for c in &mut self.columns[row + a..row + b] {
                        if *c != ColumnSkip::EMPTY {
                            *c = ColumnSkip::EMPTY;
                            any = true;
                        }
                    }
                    if any {
                        // Runs are tile-aligned (origin and size are).
                        self.mark_row_tiles(pz as u32, a / t, b.div_ceil(t));
                    }
                }
            }
            // Every tile of the rect gets recomputed (they are whole tiles).
            for tz in r[1].div_euclid(TILE_BRICKS)..r[3].div_euclid(TILE_BRICKS) {
                let ptz = wrap_index(tz, self.tiles_z);
                let (tx0, tx1) = (r[0].div_euclid(TILE_BRICKS), r[2].div_euclid(TILE_BRICKS));
                for (a, b) in wrap_runs(tx0, tx1, self.tiles_x) {
                    for ptx in a..b {
                        self.dirty_tiles
                            .push((ptz * self.tiles_x as usize + ptx) as u32);
                    }
                }
            }
        }
        rects
    }

    fn mark_row_tiles(&mut self, pz: u32, t0: usize, t1: usize) {
        let base = pz as usize * self.row_words;
        let row = &mut self.dirty_bits[base..base + self.row_words];
        if row.iter().all(|&w| w == 0) {
            self.dirty_row_list.push(pz);
        }
        for tx in t0..t1 {
            row[tx / 64] |= 1u64 << (tx % 64);
        }
    }

    /// Refreshes tiles touched since the last call and returns the GPU word
    /// runs to rewrite (`None` ⇒ rewrite everything; only the first time).
    pub fn take_gpu_dirty(&mut self) -> Option<Vec<GridWordRange>> {
        self.flush_tiles();
        if std::mem::take(&mut self.dirty_all) {
            for &row in &self.dirty_row_list {
                let base = row as usize * self.row_words;
                self.dirty_bits[base..base + self.row_words].fill(0);
            }
            self.dirty_row_list.clear();
            self.changed_tiles.clear();
            return None;
        }
        let mut out: Vec<GridWordRange> = Vec::with_capacity(self.dirty_row_list.len() + 4);
        let push = |out: &mut Vec<GridWordRange>, start: usize, end: usize| match out.last_mut() {
            Some(last) if last.end == start => last.end = end,
            _ => out.push(GridWordRange { start, end }),
        };
        let mut rows = std::mem::take(&mut self.dirty_row_list);
        rows.sort_unstable();
        let t = TILE_BRICKS as usize;
        let tiles_x = self.tiles_x as usize;
        for row in rows {
            let base = row as usize * self.row_words;
            let bits = &mut self.dirty_bits[base..base + self.row_words];
            let row_col = row as usize * self.size_x as usize;
            let mut tx = 0;
            while tx < tiles_x {
                if bits[tx / 64] & (1u64 << (tx % 64)) == 0 {
                    tx += 1;
                    continue;
                }
                let t0 = tx;
                while tx < tiles_x && bits[tx / 64] & (1u64 << (tx % 64)) != 0 {
                    tx += 1;
                }
                push(&mut out, (row_col + t0 * t) * 2, (row_col + tx * t) * 2);
            }
            bits.fill(0);
        }
        if !self.changed_tiles.is_empty() {
            let mut tiles = std::mem::take(&mut self.changed_tiles);
            tiles.sort_unstable();
            tiles.dedup();
            let base = self.columns.len() * 2;
            for tile in tiles {
                let w = base + tile as usize;
                push(&mut out, w, w + 1);
            }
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
                self.changed_tiles.push(t);
            }
        }
    }

    /// True when brick column `(bx, bz)` lies inside the logical rect.
    pub fn contains(&self, bx: i32, bz: i32) -> bool {
        let ix = bx.wrapping_sub(self.origin_bx);
        let iz = bz.wrapping_sub(self.origin_bz);
        ix >= 0 && iz >= 0 && (ix as u32) < self.size_x && (iz as u32) < self.size_z
    }

    /// Recomputes one column from the bricks stacked in it (incremental path).
    /// Columns outside the logical rect are ignored.
    pub fn set_column<'a>(
        &mut self,
        bx: i32,
        bz: i32,
        stack: impl IntoIterator<Item = (BrickPos, &'a BrickMask)>,
    ) {
        if !self.contains(bx, bz) {
            return;
        }
        let mut col = ColumnSkip::EMPTY;
        let mut layers: Vec<(i32, [u64; 8])> = Vec::new();
        for (pos, mask) in stack {
            fold_brick(&mut col, pos, mask);
            layers.push((pos.y, *mask.words()));
        }
        col.overhang = column_overhang(&mut layers);
        let px = wrap_index(bx, self.size_x);
        let pz = wrap_index(bz, self.size_z);
        let slot = &mut self.columns[pz * self.size_x as usize + px];
        if *slot == col {
            return;
        }
        *slot = col;
        let ptx = px / TILE_BRICKS as usize;
        self.mark_row_tiles(pz as u32, ptx, ptx + 1);
        let t = (pz / TILE_BRICKS as usize) * self.tiles_x as usize + ptx;
        self.dirty_tiles.push(t as u32);
    }

    /// Recomputes physical tile `(tx, tz)` (tile-aligned: no wrap inside).
    fn refresh_tile(&mut self, tx: u32, tz: u32) {
        let mut top = i32::MIN;
        let t = TILE_BRICKS as usize;
        let (x0, z0) = (tx as usize * t, tz as usize * t);
        for iz in z0..z0 + t {
            let row = iz * self.size_x as usize;
            for c in &self.columns[row + x0..row + x0 + t] {
                if !c.is_empty() {
                    top = top.max(c.max_solid_y);
                }
            }
        }
        self.tiles[(tz * self.tiles_x + tx) as usize] = top;
    }

    fn rebuild_tiles(&mut self) {
        for tz in 0..self.tiles_z {
            for tx in 0..self.tiles_x {
                self.refresh_tile(tx, tz);
            }
        }
    }

    /// Builds a grid from brick positions + masks (CPU resident mirror):
    /// a window just covering the bricks (+1 column, rounded to tiles), so
    /// mod-indexing is a bijection over it.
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
        let (ox, oz) = (tile_floor(min_bx - 1), tile_floor(min_bz - 1));
        let size_x = (max_bx + 2 - ox) as u32;
        let size_z = (max_bz + 2 - oz) as u32;
        let mut grid = Self::window(size_x, size_z, ox, oz);

        // Column order so each brick stack is contiguous (overhang needs it).
        list.sort_unstable_by_key(|(p, _)| (p.z, p.x, p.y));
        let mut layers: Vec<(i32, [u64; 8])> = Vec::new();
        let mut i = 0;
        while i < list.len() {
            let (x, z) = (list[i].0.x, list[i].0.z);
            let slot = grid.slot(x, z);
            let col = &mut grid.columns[slot];
            layers.clear();
            while i < list.len() && list[i].0.x == x && list[i].0.z == z {
                let (pos, mask) = list[i];
                fold_brick(col, pos, mask);
                layers.push((pos.y, *mask.words()));
                i += 1;
            }
            col.overhang = column_overhang(&mut layers);
        }
        grid.rebuild_tiles();
        grid
    }

    /// Column `(bx, bz)`; empty outside the logical rect. Same lookup as the
    /// shader's `column_at`.
    pub fn column(&self, bx: i32, bz: i32) -> ColumnSkip {
        if !self.contains(bx, bz) {
            return ColumnSkip::EMPTY;
        }
        self.columns[self.slot(bx, bz)]
    }

    /// Highest solid cube Y over every column (`None` when the grid is empty).
    /// Rays climbing above this can never hit anything.
    pub fn max_solid_y(&self) -> Option<i32> {
        // Tiles hold each 8×8 block's max: far fewer values than columns.
        // Callers read this after `take_gpu_dirty` (tiles flushed); a stale
        // tile only ever errs high for a frame, never hides geometry.
        self.tiles.iter().copied().filter(|&t| t != i32::MIN).max()
    }

    /// Physical column slots (see [`Self::slot`]).
    pub fn columns(&self) -> &[ColumnSkip] {
        &self.columns
    }

    /// Max solid Y per physical coarse tile (`i32::MIN` = empty), row-major.
    /// Absolute tile `(tx, tz)` lives at `(tx mod tiles_x, tz mod tiles_z)`.
    pub fn tiles(&self) -> &[i32] {
        &self.tiles
    }

    /// Length of [`Self::gpu_words`] (fixed for the grid's lifetime).
    pub fn gpu_word_count(&self) -> usize {
        self.columns.len() * 2 + self.tiles.len()
    }

    /// Words `start..end` of [`Self::gpu_words`] appended to `out`.
    pub fn gpu_words_range(&self, start: usize, end: usize, out: &mut Vec<i32>) {
        let col_words = self.columns.len() * 2;
        out.reserve(end.saturating_sub(start));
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

    /// GPU storage: two i32s per physical column (min, max), then one i32
    /// per physical tile.
    pub fn gpu_words(&self) -> Vec<i32> {
        let mut out = Vec::with_capacity(self.gpu_word_count());
        for c in &self.columns {
            out.push(c.gpu_min_word());
            out.push(c.max_solid_y);
        }
        out.extend_from_slice(&self.tiles);
        out
    }
}

/// `v` rounded down to a multiple of [`TILE_BRICKS`].
fn tile_floor(v: i32) -> i32 {
    v.div_euclid(TILE_BRICKS) * TILE_BRICKS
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
        // from_bricks pads ±1 brick (-1..=16) and snaps to whole tiles:
        // -8..24 → 32 columns → 4 tiles.
        assert_eq!(grid.origin_bx, -8);
        assert_eq!(grid.size_x, 32);
        assert_eq!(grid.tiles_x, 4);
        assert_eq!(grid.tiles_z, 4);
        assert_eq!(grid.tiles().len(), 16);
        assert!(grid.tiles().iter().any(|&t| t >= 0));
    }

    #[test]
    fn window_entering_covers_exactly_the_new_cells() {
        let (sx, sz) = (24u32, 16u32);
        for (old, new) in [
            ((0, 0), (8, 0)),
            ((0, 0), (-16, 8)),
            ((5, -3), (13, -11)),
            ((0, 0), (100, 0)),
            ((0, 0), (0, 0)),
        ] {
            let rects = window_entering(old, new, sx, sz);
            for z in new.1..new.1 + sz as i32 {
                for x in new.0..new.0 + sx as i32 {
                    let in_old =
                        x >= old.0 && x < old.0 + sx as i32 && z >= old.1 && z < old.1 + sz as i32;
                    let hits = rects
                        .iter()
                        .filter(|r| x >= r[0] && x < r[2] && z >= r[1] && z < r[3])
                        .count();
                    assert_eq!(hits, usize::from(!in_old), "{old:?}->{new:?} ({x},{z})");
                }
            }
        }
        assert_eq!(wrap_runs(-3, 5, 16), [(13, 16), (0, 5)]);
        assert_eq!(wrap_runs(16, 20, 16), [(0, 4), (0, 0)]);
    }

    /// Moving the window wraps physical slots: dirty ranges keep a GPU
    /// mirror exact, the size never changes and nothing is re-laid.
    #[test]
    fn moving_window_wraps_without_relayout() {
        let mask = BrickMask::FULL;
        let mut grid = ColumnSkipGrid::window(32, 32, 0, 0);
        assert!(grid.take_gpu_dirty().is_none(), "first flush is whole");
        let mut mirror = grid.gpu_words();
        let words = grid.gpu_word_count();
        for step in 0..40 {
            let o = step * 8 - 100;
            for r in grid.move_origin(o, -o / 2) {
                for bz in r[1]..r[3] {
                    for bx in r[0]..r[2] {
                        if (bx + bz) % 3 == 0 {
                            grid.set_column(
                                bx,
                                bz,
                                [(BrickPos::new(bx, bx.rem_euclid(5), bz), &mask)],
                            );
                        }
                    }
                }
            }
            let ranges = grid.take_gpu_dirty().expect("never a whole rewrite");
            let mut scratch = Vec::new();
            for r in ranges {
                scratch.clear();
                grid.gpu_words_range(r.start, r.end, &mut scratch);
                mirror[r.start..r.end].copy_from_slice(&scratch);
            }
            assert_eq!(grid.gpu_word_count(), words);
            assert_eq!(mirror, grid.gpu_words(), "step {step}");
            for bz in grid.origin_bz..grid.origin_bz + 32 {
                for bx in grid.origin_bx..grid.origin_bx + 32 {
                    let c = grid.column(bx, bz);
                    if (bx + bz) % 3 == 0 {
                        assert_eq!(c.max_solid_y, bx.rem_euclid(5) * 8 + 7, "({bx},{bz})");
                    } else {
                        assert!(c.is_empty());
                    }
                }
            }
            assert!(grid.column(grid.origin_bx - 1, grid.origin_bz).is_empty());
        }
    }
}
