//! Per-column max solid Y (WP-E03).
//!
//! One sample per 1×1 cube column ([`ColumnPos`]). Missing entries mean the
//! column has no solid voxels. Canopy min/max and streaming mips are out of
//! scope (later / E07).
//!
//! Storage is tiled by brick XZ (8×8 columns per tile) so large solid fills
//! touch one hash entry per brick column instead of one per cube column.
//!
//! The map is maintained by [`BrickMap`](crate::BrickMap) on every solid
//! write/clear so ray skip and physics helpers can query
//! [`BrickMap::max_solid_y`](crate::BrickMap::max_solid_y) without scanning
//! bricks.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::{Hash, Hasher};

use crate::coords::{BRICK_SHIFT, BRICK_SIZE, PosHasher};

type TileHasher = std::hash::BuildHasherDefault<PosHasher>;

/// World-space XZ of one 1×1 cube column (Y varies).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct ColumnPos {
    pub x: i32,
    pub z: i32,
}

impl ColumnPos {
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    #[inline]
    const fn brick_xz(self) -> (i32, i32) {
        (self.x >> BRICK_SHIFT, self.z >> BRICK_SHIFT)
    }

    #[inline]
    const fn local_bit(self) -> usize {
        let lx = (self.x & (BRICK_SIZE - 1)) as usize;
        let lz = (self.z & (BRICK_SIZE - 1)) as usize;
        lx + 8 * lz
    }
}

impl Hash for ColumnPos {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(mix2(self.x, self.z));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct TileKey {
    x: i32,
    z: i32,
}

impl TileKey {
    const fn new(bx: i32, bz: i32) -> Self {
        Self { x: bx, z: bz }
    }
}

impl Hash for TileKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(mix2(self.x, self.z));
    }
}

fn mix2(x: i32, z: i32) -> u64 {
    let mut h = (x as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h = (h ^ (z as u32 as u64)).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^ (h >> 32)
}

/// 8×8 max-Y samples for one brick XZ.
#[derive(Clone)]
struct HeightTile {
    /// Valid only where the corresponding `mask` bit is set.
    max_y: [i32; 64],
    mask: u64,
}

impl HeightTile {
    const fn empty() -> Self {
        Self {
            max_y: [0; 64],
            mask: 0,
        }
    }

    #[inline]
    const fn is_empty(&self) -> bool {
        self.mask == 0
    }

    #[inline]
    const fn get(&self, bit: usize) -> Option<i32> {
        if self.mask & (1u64 << bit) == 0 {
            None
        } else {
            Some(self.max_y[bit])
        }
    }

    #[inline]
    fn raise(&mut self, bit: usize, y: i32) {
        let bit_mask = 1u64 << bit;
        if self.mask & bit_mask == 0 {
            self.mask |= bit_mask;
            self.max_y[bit] = y;
        } else if y > self.max_y[bit] {
            self.max_y[bit] = y;
        }
    }

    #[inline]
    fn set(&mut self, bit: usize, max_y: Option<i32>) {
        let bit_mask = 1u64 << bit;
        match max_y {
            Some(y) => {
                self.mask |= bit_mask;
                self.max_y[bit] = y;
            }
            None => {
                self.mask &= !bit_mask;
            }
        }
    }

    /// Raises every occupied-or-new cell in the local XZ box to at least `y`.
    fn raise_local_box(&mut self, lx0: u32, lx1: u32, lz0: u32, lz1: u32, y: i32) {
        for lz in lz0..lz1 {
            for lx in lx0..lx1 {
                self.raise((lx + 8 * lz) as usize, y);
            }
        }
    }

    fn column_count(&self) -> u32 {
        self.mask.count_ones()
    }
}

/// Sparse max-solid-Y samples: one `i32` Y per occupied column.
///
/// Y is the highest solid voxel coordinate in that column (the cube that
/// fills `[y, y+1)`). Empty columns are omitted.
#[derive(Clone, Default)]
pub struct HeightMap {
    tiles: HashMap<TileKey, HeightTile, TileHasher>,
}

impl std::fmt::Debug for HeightMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeightMap")
            .field("columns", &self.column_count())
            .field("tiles", &self.tiles.len())
            .finish_non_exhaustive()
    }
}

impl HeightMap {
    pub fn new() -> Self {
        Self {
            tiles: HashMap::with_hasher(TileHasher::default()),
        }
    }

    /// Number of columns that currently hold at least one solid.
    pub fn column_count(&self) -> usize {
        self.tiles
            .values()
            .map(|tile| tile.column_count() as usize)
            .sum()
    }

    /// Highest solid Y in column `(x, z)`, or `None` when the column is empty.
    #[inline]
    pub fn max_solid_y(&self, x: i32, z: i32) -> Option<i32> {
        self.max_solid_y_at(ColumnPos::new(x, z))
    }

    /// Same as [`max_solid_y`](Self::max_solid_y) with a [`ColumnPos`].
    #[inline]
    pub fn max_solid_y_at(&self, column: ColumnPos) -> Option<i32> {
        let (bx, bz) = column.brick_xz();
        self.tiles
            .get(&TileKey::new(bx, bz))
            .and_then(|tile| tile.get(column.local_bit()))
    }

    /// Every occupied column. Order is unspecified.
    pub fn iter(&self) -> impl Iterator<Item = (ColumnPos, i32)> + '_ {
        self.tiles.iter().flat_map(|(key, tile)| {
            let min_x = key.x << BRICK_SHIFT;
            let min_z = key.z << BRICK_SHIFT;
            (0..64usize).filter_map(move |bit| {
                let y = tile.get(bit)?;
                let lx = (bit & 7) as i32;
                let lz = (bit >> 3) as i32;
                Some((ColumnPos::new(min_x + lx, min_z + lz), y))
            })
        })
    }

    pub(crate) fn clear(&mut self) {
        self.tiles.clear();
    }

    /// Sets the stored max, or removes the column when `max_y` is `None`.
    pub(crate) fn set_max(&mut self, column: ColumnPos, max_y: Option<i32>) {
        let (bx, bz) = column.brick_xz();
        let key = TileKey::new(bx, bz);
        let bit = column.local_bit();
        match max_y {
            Some(y) => {
                self.tiles
                    .entry(key)
                    .or_insert_with(HeightTile::empty)
                    .set(bit, Some(y));
            }
            None => {
                let Entry::Occupied(mut slot) = self.tiles.entry(key) else {
                    return;
                };
                slot.get_mut().set(bit, None);
                if slot.get().is_empty() {
                    slot.remove();
                }
            }
        }
    }

    /// Raises the stored max to at least `y`, inserting the column if needed.
    pub(crate) fn raise(&mut self, column: ColumnPos, y: i32) {
        let (bx, bz) = column.brick_xz();
        self.tiles
            .entry(TileKey::new(bx, bz))
            .or_insert_with(HeightTile::empty)
            .raise(column.local_bit(), y);
    }

    /// Raises the 64 cube columns of brick column `(bx, bz)` at once:
    /// `tops[bit]` (bit = lx + 8·lz), `i32::MIN` = leave alone. One map
    /// lookup instead of one per cube column.
    pub(crate) fn raise_brick_column(&mut self, bx: i32, bz: i32, tops: &[i32; 64]) {
        if tops.iter().all(|&y| y == i32::MIN) {
            return;
        }
        let tile = self
            .tiles
            .entry(TileKey::new(bx, bz))
            .or_insert_with(HeightTile::empty);
        for (bit, &y) in tops.iter().enumerate() {
            if y != i32::MIN {
                tile.raise(bit, y);
            }
        }
    }

    /// Stored tops of brick column `(bx, bz)` (`None` = empty cube column).
    pub(crate) fn brick_column_tops(&self, bx: i32, bz: i32) -> Option<[Option<i32>; 64]> {
        let tile = self.tiles.get(&TileKey::new(bx, bz))?;
        Some(std::array::from_fn(|bit| tile.get(bit)))
    }

    /// Writes cube-column tops of brick column `(bx, bz)` in one lookup:
    /// `(bit, max)` pairs, `None` = now empty. Drops the tile when empty.
    pub(crate) fn set_brick_column(&mut self, bx: i32, bz: i32, updates: &[(usize, Option<i32>)]) {
        if updates.is_empty() {
            return;
        }
        let Entry::Occupied(mut slot) = self.tiles.entry(TileKey::new(bx, bz)) else {
            // Only raises can create a tile.
            let mut tile = HeightTile::empty();
            for &(bit, y) in updates {
                tile.set(bit, y);
            }
            if !tile.is_empty() {
                self.tiles.insert(TileKey::new(bx, bz), tile);
            }
            return;
        };
        for &(bit, y) in updates {
            slot.get_mut().set(bit, y);
        }
        if slot.get().is_empty() {
            slot.remove();
        }
    }

    /// Raises every column in the half-open XZ rectangle to at least `y`.
    /// Used by solid [`BrickMap::fill`](crate::BrickMap::fill).
    pub(crate) fn raise_rect(&mut self, min_x: i32, max_x: i32, min_z: i32, max_z: i32, y: i32) {
        if min_x >= max_x || min_z >= max_z {
            return;
        }
        let bx0 = min_x >> BRICK_SHIFT;
        let bx1 = (max_x - 1) >> BRICK_SHIFT;
        let bz0 = min_z >> BRICK_SHIFT;
        let bz1 = (max_z - 1) >> BRICK_SHIFT;
        let tiles_x = (bx1 - bx0 + 1) as usize;
        let tiles_z = (bz1 - bz0 + 1) as usize;
        self.tiles.reserve(tiles_x.saturating_mul(tiles_z));

        let mut bz = bz0;
        while bz <= bz1 {
            let tile_z0 = bz << BRICK_SHIFT;
            let tile_z1 = tile_z0 + BRICK_SIZE;
            let lz0 = (min_z.max(tile_z0) - tile_z0) as u32;
            let lz1 = (max_z.min(tile_z1) - tile_z0) as u32;
            let mut bx = bx0;
            while bx <= bx1 {
                let tile_x0 = bx << BRICK_SHIFT;
                let tile_x1 = tile_x0 + BRICK_SIZE;
                let lx0 = (min_x.max(tile_x0) - tile_x0) as u32;
                let lx1 = (max_x.min(tile_x1) - tile_x0) as u32;
                self.tiles
                    .entry(TileKey::new(bx, bz))
                    .or_insert_with(HeightTile::empty)
                    .raise_local_box(lx0, lx1, lz0, lz1, y);
                bx += 1;
            }
            bz += 1;
        }
    }

    /// Incremental note after one voxel's solidity changed.
    ///
    /// - Solid appeared → raise (or insert).
    /// - Solid at the stored max cleared → caller must rescan (`needs_rescan`).
    /// - Solid below the max cleared → no-op.
    pub(crate) fn note_solid_change(
        &mut self,
        column: ColumnPos,
        y: i32,
        was_solid: bool,
        now_solid: bool,
    ) -> HeightNote {
        if was_solid == now_solid {
            return HeightNote::Unchanged;
        }
        if now_solid {
            self.raise(column, y);
            return HeightNote::Raised;
        }
        // Cleared a solid.
        match self.max_solid_y_at(column) {
            Some(max) if max == y => HeightNote::NeedsRescan,
            Some(_) => HeightNote::Unchanged,
            None => HeightNote::Unchanged,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeightNote {
    Unchanged,
    Raised,
    NeedsRescan,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raise_and_clear() {
        let mut map = HeightMap::new();
        let col = ColumnPos::new(1, -2);
        assert_eq!(map.max_solid_y(1, -2), None);
        map.raise(col, 3);
        assert_eq!(map.max_solid_y(1, -2), Some(3));
        map.raise(col, 1);
        assert_eq!(map.max_solid_y(1, -2), Some(3));
        map.raise(col, 10);
        assert_eq!(map.max_solid_y(1, -2), Some(10));
        map.set_max(col, None);
        assert_eq!(map.max_solid_y(1, -2), None);
        assert_eq!(map.column_count(), 0);
        assert_eq!(map.tiles.len(), 0);
    }

    #[test]
    fn raise_rect_covers_partial_tiles() {
        let mut map = HeightMap::new();
        map.raise_rect(-2, 10, -1, 3, 5);
        assert_eq!(map.column_count(), 12 * 4);
        assert_eq!(map.max_solid_y(-2, -1), Some(5));
        assert_eq!(map.max_solid_y(9, 2), Some(5));
        assert_eq!(map.max_solid_y(10, 0), None);
        assert_eq!(map.max_solid_y(0, 3), None);
        map.raise_rect(0, 1, 0, 1, 8);
        assert_eq!(map.max_solid_y(0, 0), Some(8));
        assert_eq!(map.max_solid_y(1, 0), Some(5));
    }

    #[test]
    fn note_solid_change_requests_rescan_only_at_max() {
        let mut map = HeightMap::new();
        let col = ColumnPos::new(0, 0);
        map.raise(col, 5);
        assert_eq!(
            map.note_solid_change(col, 3, true, false),
            HeightNote::Unchanged
        );
        assert_eq!(map.max_solid_y(0, 0), Some(5));
        assert_eq!(
            map.note_solid_change(col, 5, true, false),
            HeightNote::NeedsRescan
        );
        assert_eq!(
            map.note_solid_change(col, 8, false, true),
            HeightNote::Raised
        );
        assert_eq!(map.max_solid_y(0, 0), Some(8));
    }
}
