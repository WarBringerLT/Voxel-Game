//! Field state for open-world chunks that are built and dropped while the
//! player drives (`voxel_walkable_map::build_frontier_chunk`).
//!
//! A chunk's field columns are registered when its bricks arrive
//! ([`FieldMap::scan_positions`]), given stock growth
//! ([`FieldMap::seed_stock_growth_in`]) and any saved work restored
//! ([`FieldMap::apply_pending_in`]). When the chunk is dropped,
//! [`FieldMap::evict_region`] keeps the tiles the player changed as
//! *pending* (they go into the save and come back with the chunk) and
//! forgets the rest, so memory follows the player instead of the explored
//! area.

use std::collections::HashMap;

use crate::CropKind;
use crate::growth::{GrowthNow, SHOWN_UNKNOWN, Sowing, is_mown, stock_sowing};
use crate::map::{Cover, FieldMap, NO_GROUND, TILE, TILE_COLS};

/// A saved tile whose ground is not built at the moment.
#[derive(Debug, Clone)]
pub(crate) struct PendingTile {
    pub(crate) meta: [u8; TILE_COLS],
    pub(crate) residue: [u8; TILE_COLS],
    pub(crate) mown_at: Option<f64>,
    pub(crate) sowing: Option<Sowing>,
}

/// Per-tile counts for field status reports (multiplayer world status).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileSummary {
    /// Tile key (16 × 16 columns; column `key * 16 ..`).
    pub key: (i32, i32),
    /// Field columns in the tile.
    pub columns: u32,
    /// Columns per [`Cover`] (index = `Cover as u8`).
    pub covers: [u32; 8],
    pub fertilized: u32,
    /// Most common crop.
    pub crop: Option<CropKind>,
    /// The tile's sowing (sown / growing columns).
    pub sowing: Option<Sowing>,
    /// Changed since the map was generated.
    pub touched: bool,
}

/// Columns per side of a field tile.
pub const FIELD_TILE: i32 = TILE;

/// True when 16 × 16 tile `key` overlaps any of `rects` (`[x0, z0, x1, z1]`, half-open cubes).
fn tile_in(key: (i32, i32), rects: &[[i32; 4]]) -> bool {
    let (x0, z0) = (key.0 * TILE, key.1 * TILE);
    rects
        .iter()
        .any(|r| x0 < r[2] && r[0] < x0 + TILE && z0 < r[3] && r[1] < z0 + TILE)
}

/// Keys of `map`'s entries whose tile overlaps `rects`, sorted. Walks the
/// tiles inside `rects` (a chunk: ~1 k) rather than every tile of the map,
/// unless the rects hold more tiles than the map.
fn keys_in<V>(map: &HashMap<(i32, i32), V>, rects: &[[i32; 4]]) -> Vec<(i32, i32)> {
    let area: i64 = rects
        .iter()
        .map(|r| {
            let w = i64::from((r[2] - 1).div_euclid(TILE) - r[0].div_euclid(TILE) + 1);
            let d = i64::from((r[3] - 1).div_euclid(TILE) - r[1].div_euclid(TILE) + 1);
            w.max(0) * d.max(0)
        })
        .sum();
    let mut keys: Vec<(i32, i32)> = if area > map.len() as i64 {
        map.keys()
            .filter(|k| tile_in(**k, rects))
            .copied()
            .collect()
    } else {
        let mut keys = Vec::new();
        for r in rects.iter().filter(|r| r[0] < r[2] && r[1] < r[3]) {
            for tx in r[0].div_euclid(TILE)..=(r[2] - 1).div_euclid(TILE) {
                for tz in r[1].div_euclid(TILE)..=(r[3] - 1).div_euclid(TILE) {
                    if map.contains_key(&(tx, tz)) {
                        keys.push((tx, tz));
                    }
                }
            }
        }
        keys
    };
    keys.sort_unstable();
    keys.dedup();
    keys
}

fn same_sowing(a: &Sowing, b: &Sowing) -> bool {
    a.crop == b.crop
        && a.stock == b.stock
        && a.factor.to_bits() == b.factor.to_bits()
        && a.sown_elapsed.to_bits() == b.sown_elapsed.to_bits()
        && a.sown_day.to_bits() == b.sown_day.to_bits()
}

impl FieldMap {
    /// Index (0-based) of a sowing equal to `s`, adding it when new.
    fn intern_sowing(&mut self, s: Sowing) -> usize {
        if let Some(i) = self.growth.sowings.iter().rposition(|o| same_sowing(o, &s)) {
            return i;
        }
        self.growth.sowings.push(s);
        self.growth.tiles_of.push(Vec::new());
        self.growth.sowings.len() - 1
    }

    /// [`seed_stock_growth`](Self::seed_stock_growth) for tiles inside
    /// `rects` only, reusing stock sowings already made (a chunk's fields
    /// grow on the same calendar as the farm's). Returns tiles given one.
    pub fn seed_stock_growth_in(
        &mut self,
        rects: &[[i32; 4]],
        start: GrowthNow,
        stage_at: impl Fn(i32, i32, CropKind) -> Option<u32>,
    ) -> usize {
        let mut keys = keys_in(&self.tiles, rects);
        keys.retain(|k| self.tiles[k].sowing == 0);
        let mut n = 0;
        for key in keys {
            let mut votes = [0u32; 8];
            for &m in &self.tiles[&key].meta {
                if m != 0 && (m >> 3) & 7 == Cover::Growing as u8 {
                    votes[(m & 7) as usize] += 1;
                }
            }
            let Some(crop) = (1..8)
                .max_by_key(|&k| votes[k])
                .filter(|&k| votes[k] > 0)
                .and_then(|k| CropKind::from_u8(k as u8))
            else {
                continue;
            };
            let (cx, cz) = (key.0 * TILE + TILE / 2, key.1 * TILE + TILE / 2);
            let Some(stage) = stage_at(cx, cz, crop) else {
                continue;
            };
            let idx = self.intern_sowing(stock_sowing(crop, stage.min(3), start));
            let shown = self.growth.sowings[idx].stage;
            if let Some(tile) = self.tiles.get_mut(&key) {
                tile.sowing = idx as u32 + 1;
                tile.shown = shown;
            }
            self.growth.tiles_of[idx].push(key);
            self.growth.fresh.push(key);
            n += 1;
        }
        n
    }

    /// Restores saved work on tiles inside `rects` whose ground has just
    /// been scanned. Returns the tiles restored.
    pub fn apply_pending_in(&mut self, rects: &[[i32; 4]]) -> usize {
        let mut keys = keys_in(&self.pending, rects);
        keys.retain(|k| self.tiles.contains_key(k));
        let mut restored = 0;
        let mut with_residue = Vec::new();
        for key in keys {
            let Some(saved) = self.pending.remove(&key) else {
                continue;
            };
            if saved.residue.iter().any(|&b| b != 0) {
                with_residue.push(key);
            }
            let sowing = saved.sowing.map(|s| self.intern_sowing(s));
            let Some(tile) = self.tiles.get_mut(&key) else {
                continue;
            };
            let mut worked = false;
            for i in 0..TILE_COLS {
                let m = saved.meta[i];
                if m == 0 || tile.meta[i] == 0 || Cover::from_u8((m >> 3) & 7).is_none() {
                    continue;
                }
                if CropKind::from_u8(m & 7).is_none() {
                    continue;
                }
                tile.meta[i] = m;
                tile.ground[i] = NO_GROUND;
                tile.residue[i] = saved.residue[i];
                if (m >> 3) & 7 != Cover::Growing as u8 {
                    let x = key.0 * TILE + i as i32 % TILE;
                    let z = key.1 * TILE + i as i32 / TILE;
                    self.dirty.push_back((x, z));
                    worked = true;
                }
            }
            tile.touched = true;
            tile.shown = SHOWN_UNKNOWN;
            tile.mown_at = saved.mown_at;
            let mown = tile.meta.iter().any(|&m| is_mown(m));
            if let Some(idx) = sowing {
                tile.sowing = idx as u32 + 1;
                self.growth.tiles_of[idx].push(key);
            }
            if mown {
                self.growth.mown.insert(key);
            }
            if worked {
                self.queue_fill_around(key);
            }
            self.growth.fresh.push(key);
            restored += 1;
        }
        if !with_residue.is_empty() {
            self.bump_residue_generation();
            for key in with_residue {
                self.sync_residue_tile(key);
            }
        }
        restored
    }

    /// Forgets the tiles inside `rects` (their bricks were dropped). Tiles
    /// the player changed are kept as pending and saved. Returns the tiles
    /// dropped.
    pub fn evict_region(&mut self, rects: &[[i32; 4]]) -> usize {
        let keys = keys_in(&self.tiles, rects);
        if keys.is_empty() {
            return 0;
        }
        // Only tiles holding residue are in the residue snapshot; dropping
        // others must not force its rebuild (that walks every field tile in
        // the world: 150 ms hitches while driving).
        let mut with_residue = Vec::new();
        for key in &keys {
            let Some(tile) = self.tiles.remove(key) else {
                continue;
            };
            if tile.residue.iter().any(|&b| b != 0) {
                with_residue.push(*key);
            }
            let columns = tile.meta.iter().filter(|&&m| m != 0).count();
            self.len = self.len.saturating_sub(columns);
            if tile.touched {
                let sowing = (tile.sowing != 0)
                    .then(|| self.growth.sowings.get(tile.sowing as usize - 1).copied())
                    .flatten();
                self.pending.insert(
                    *key,
                    PendingTile {
                        meta: tile.meta,
                        residue: tile.residue,
                        mown_at: tile.mown_at,
                        sowing,
                    },
                );
            }
            self.growth.mown.remove(key);
            self.growth.hollowed.remove(key);
            self.growth.detailed.remove(key);
            self.growth.trim.remove(key);
            self.filled.remove(key);
        }
        let gone: std::collections::HashSet<(i32, i32)> = keys.iter().copied().collect();
        let col_gone =
            |&(x, z): &(i32, i32)| gone.contains(&(x.div_euclid(TILE), z.div_euclid(TILE)));
        self.dirty.retain(|c| !col_gone(c));
        self.residue_dirty.retain(|c| !col_gone(c));
        self.growth.regrown.retain(|c| !col_gone(c));
        self.fill_queue.retain(|k| !gone.contains(k));
        if !with_residue.is_empty() {
            self.bump_residue_generation();
            for key in with_residue {
                self.sync_residue_tile(key);
            }
        }
        keys.len()
    }

    /// Counts of every registered tile (for field status reports).
    pub fn tile_summaries(&self) -> Vec<TileSummary> {
        let mut out = Vec::with_capacity(self.tiles.len());
        for (&key, t) in &self.tiles {
            let mut covers = [0u32; 8];
            let mut crops = [0u32; 8];
            let mut fertilized = 0;
            let mut columns = 0;
            for &m in &t.meta {
                if m == 0 {
                    continue;
                }
                columns += 1;
                covers[((m >> 3) & 7) as usize] += 1;
                crops[(m & 7) as usize] += 1;
                if m & crate::map::FERTILIZED != 0 {
                    fertilized += 1;
                }
            }
            let crop = (1..8)
                .max_by_key(|&k| crops[k])
                .filter(|&k| crops[k] > 0)
                .and_then(|k| CropKind::from_u8(k as u8));
            let sowing = (t.sowing != 0)
                .then(|| self.growth.sowings.get(t.sowing as usize - 1).copied())
                .flatten();
            out.push(TileSummary {
                key,
                columns,
                covers,
                fertilized,
                crop,
                sowing,
                touched: t.touched,
            });
        }
        out
    }

    /// Keys of saved tiles waiting for their chunk.
    pub fn pending_keys(&self) -> Vec<(i32, i32)> {
        self.pending.keys().copied().collect()
    }

    /// Saved tiles waiting for their chunk.
    pub fn pending_tiles(&self) -> usize {
        self.pending.len()
    }
}

#[cfg(test)]
mod residue_cache_tests {
    use crate::{Cover, CropKind, FieldMap};

    #[test]
    fn dropping_land_keeps_the_residue_snapshot_and_patches_it() {
        let mut f = FieldMap::from_builtin();
        for z in 0..32 {
            for x in 0..64 {
                f.register_column(x, z, CropKind::Wheat, Cover::Growing);
            }
        }
        assert!(f.set_residue(40, 5, 3));
        let before = f.residue_tiles();
        let generation = f.residue_generation();
        assert_eq!(before.len(), 1);
        // Land without residue: snapshot and generation untouched (no
        // rebuild over every field tile).
        assert_eq!(f.evict_region(&[[0, 0, 32, 32]]), 4);
        assert_eq!(f.residue_generation(), generation);
        assert!(std::sync::Arc::ptr_eq(&before, &f.residue_tiles()));
        // Land with residue: the tile leaves the snapshot.
        assert_eq!(f.evict_region(&[[32, 0, 64, 32]]), 4);
        assert_ne!(f.residue_generation(), generation);
        assert!(f.residue_tiles().is_empty());
    }
}
