//! Tiles waiting for a growth re-stamp, handed out nearest the player first.
//!
//! The focus is read on every pop, so walking or driving re-orders the work
//! without re-sorting the queue. Tiles are bucketed so a pop only looks at
//! the buckets and then at one bucket's tiles, even with the whole map queued.

use std::collections::HashMap;

use crate::map::TILE;

/// Tiles per bucket side (16 tiles = 256 cubes, about 6.5 m).
const BUCKET: i32 = 16;

#[derive(Debug, Clone, Default)]
pub(crate) struct NearQueue {
    buckets: HashMap<(i32, i32), Vec<(i32, i32)>>,
    len: usize,
}

/// Squared distance in cubes from `focus` to the middle of a square.
fn distance2(cell: (i32, i32), side: i32, focus: [f32; 2]) -> f32 {
    let dx = (cell.0 * side + side / 2) as f32 - focus[0];
    let dz = (cell.1 * side + side / 2) as f32 - focus[1];
    dx * dx + dz * dz
}

impl NearQueue {
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// Adds `key`. The caller keeps duplicates out (`Tile::queued`).
    pub(crate) fn push(&mut self, key: (i32, i32)) {
        let bucket = (key.0.div_euclid(BUCKET), key.1.div_euclid(BUCKET));
        self.buckets.entry(bucket).or_default().push(key);
        self.len += 1;
    }

    fn nearest_bucket(&self, focus: [f32; 2]) -> Option<(i32, i32)> {
        self.buckets.keys().copied().min_by(|&a, &b| {
            distance2(a, BUCKET * TILE, focus)
                .total_cmp(&distance2(b, BUCKET * TILE, focus))
                .then(a.cmp(&b))
        })
    }

    /// Removes the tile nearest `focus` (cubes).
    pub(crate) fn pop(&mut self, focus: [f32; 2]) -> Option<(i32, i32)> {
        let bucket = self.nearest_bucket(focus)?;
        let list = self.buckets.get_mut(&bucket)?;
        let (at, _) = list.iter().enumerate().min_by(|(_, a), (_, b)| {
            distance2(**a, TILE, focus)
                .total_cmp(&distance2(**b, TILE, focus))
                .then(a.cmp(b))
        })?;
        let key = list.swap_remove(at);
        if list.is_empty() {
            self.buckets.remove(&bucket);
        }
        self.len -= 1;
        Some(key)
    }

    /// Whether some queued tile may lie within `radius` cubes of `focus`.
    pub(crate) fn any_within(&self, focus: [f32; 2], radius: f32) -> bool {
        self.nearest_bucket(focus)
            .is_some_and(|b| distance2(b, BUCKET * TILE, focus) <= radius * radius)
    }
}
