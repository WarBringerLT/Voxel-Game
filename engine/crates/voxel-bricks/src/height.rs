//! Per-column max solid Y (WP-E03).
//!
//! One sample per 1×1 cube column (`ColumnPos`). Missing entries mean the
//! column has no solid voxels. Canopy min/max and streaming mips are out of
//! scope (later / E07).
//!
//! The map is maintained by [`BrickMap`](crate::BrickMap) on every solid
//! write/clear so ray skip and physics helpers can query
//! [`BrickMap::max_solid_y`](crate::BrickMap::max_solid_y) without scanning
//! bricks.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::{Hash, Hasher};

use crate::coords::PosHasher;

type ColumnHasher = std::hash::BuildHasherDefault<PosHasher>;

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
}

impl Hash for ColumnPos {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(mix2(self.x, self.z));
    }
}

fn mix2(x: i32, z: i32) -> u64 {
    let mut h = (x as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h = (h ^ (z as u32 as u64)).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^ (h >> 32)
}

/// Sparse max-solid-Y samples: one `i32` Y per occupied column.
///
/// Y is the highest solid voxel coordinate in that column (the cube that
/// fills `[y, y+1)`). Empty columns are omitted.
#[derive(Clone, Default)]
pub struct HeightMap {
    columns: HashMap<ColumnPos, i32, ColumnHasher>,
}

impl std::fmt::Debug for HeightMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeightMap")
            .field("columns", &self.columns.len())
            .finish_non_exhaustive()
    }
}

impl HeightMap {
    pub fn new() -> Self {
        Self {
            columns: HashMap::with_hasher(ColumnHasher::default()),
        }
    }

    /// Number of columns that currently hold at least one solid.
    pub fn column_count(&self) -> usize {
        self.columns.len()
    }

    /// Highest solid Y in column `(x, z)`, or `None` when the column is empty.
    #[inline]
    pub fn max_solid_y(&self, x: i32, z: i32) -> Option<i32> {
        self.columns.get(&ColumnPos::new(x, z)).copied()
    }

    /// Same as [`max_solid_y`](Self::max_solid_y) with a [`ColumnPos`].
    #[inline]
    pub fn max_solid_y_at(&self, column: ColumnPos) -> Option<i32> {
        self.columns.get(&column).copied()
    }

    /// Every occupied column. Order is unspecified.
    pub fn iter(&self) -> impl Iterator<Item = (ColumnPos, i32)> + '_ {
        self.columns.iter().map(|(&c, &y)| (c, y))
    }

    pub(crate) fn clear(&mut self) {
        self.columns.clear();
    }

    /// Sets the stored max, or removes the column when `max_y` is `None`.
    pub(crate) fn set_max(&mut self, column: ColumnPos, max_y: Option<i32>) {
        match max_y {
            Some(y) => {
                self.columns.insert(column, y);
            }
            None => {
                self.columns.remove(&column);
            }
        }
    }

    /// Raises the stored max to at least `y`, inserting the column if needed.
    pub(crate) fn raise(&mut self, column: ColumnPos, y: i32) {
        match self.columns.entry(column) {
            Entry::Vacant(slot) => {
                slot.insert(y);
            }
            Entry::Occupied(mut slot) => {
                if y > *slot.get() {
                    *slot.get_mut() = y;
                }
            }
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
        match self.columns.get(&column).copied() {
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
