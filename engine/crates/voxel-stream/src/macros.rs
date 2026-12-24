//! Coarse macro summaries: a heightfield per 64 × 64 cube-column block.
//!
//! The far render tiers (GPU coarse buffer, T2.3/T2.4) need one cheap
//! "how high does the land stand here" sample per ~64 m region without
//! touching the fine brick atlas. This module keeps exactly that: a
//! [`MacroWindow`] of [`MacroBlock`]s derived from the same CPU data the
//! fine tier uploads from — [`BrickMap`]'s per-cube-column height table
//! (WP-E03) — so there is ONE summary pipeline and no second world scan.
//! (The march shader's field proxy is already data-driven the same way:
//! `proxy_safe` reads per-column min/max words, not a procedural field.)
//!
//! # Layout
//!
//! A macro block covers [`MACRO_BLOCK_BRICKS`] (8) fine bricks per side =
//! 64 × 64 cube columns and the FULL world Y range (the key is 2D; a
//! u16-per-column heightfield is inherently full-height, and the plan's
//! "8³" describes the far-LOD box footprint). Heights are stored as `u16`
//! = world Y + [`MACRO_Y_BIAS`], sentinel [`MACRO_HEIGHT_EMPTY`] where no
//! solid stands. An extra `u64` keeps one occupancy bit per fine-brick
//! column (derivable from the heightfield, stored explicit per plan §P2.1
//! for cheap "anything here?" checks), plus a cached `max_y` (the block's
//! GPU word, T2.3). One block: 8,208 bytes.
//!
//! # Residency
//!
//! The window is frontier-driven (T2.2): chunks mount their 8 × 8 macro
//! blocks as they insert, the frontier evicts them again as it drops the
//! chunk, and player edits propagate through [`MacroWindow::sync_dirty`]
//! from the brick dirty queue. Land the frontier never inserts (the
//! designed farm) is bootstrapped once with [`MacroWindow::seed`].
//!
//! # Containers (T2.3)
//!
//! Two containers, on purpose: the full 8 KB [`MacroBlock`] payloads stay
//! in a `HashMap` (a dense grid of whole blocks would be ~2 GiB of RAM at
//! the worst preset — the frontier iterates chunk spans, not random
//! blocks, so the map costs nothing), while the GPU upload snapshot is a
//! dense **toroidal word grid**: one `i32` per block — the block's max
//! solid world Y, [`i32::MIN`] where empty — in `side²` slots. Slots are
//! absolute world-mod (`(kx mod side) · side + (kz mod side)`), so the
//! grid never re-lays when the player moves or the focus re-centres;
//! residency follows the frontier's mount/evict. [`MacroWindow::
//! take_macro_dirty`] drains changed slots as plain data (the game wires
//! them into `voxel-upload`'s `MacroWordBatch` channel).
//!
//! # Non-scope
//!
//! - Shader sampling → T2.4
//! - Per-brick colour summaries (already exist: `brick_summary`)

use std::collections::{HashMap, HashSet};

use voxel_bricks::{BRICK_SIZE, BrickMap, DirtyBrick};

/// Fine bricks per macro-block side. A brick is `BRICK_SIZE` (8) cube
/// columns wide, so one block covers 64 × 64 cube columns.
pub const MACRO_BLOCK_BRICKS: i32 = 8;

/// Cube columns per macro-block side.
pub const MACRO_BLOCK_CUBES: i32 = MACRO_BLOCK_BRICKS * BRICK_SIZE;

/// Stored height = world Y + this bias. Covers the world's Y range
/// (`MAP_BOUNDS` Y ∈ [-64, 900]) inside a `u16` with room to spare.
pub const MACRO_Y_BIAS: i32 = 64;

/// Height sentinel: the cube column holds no solid.
pub const MACRO_HEIGHT_EMPTY: u16 = u16::MAX;

/// Resident bytes of one [`MacroBlock`] (heightfield + occupancy).
pub const MACRO_BLOCK_BYTES: usize = std::mem::size_of::<MacroBlock>();

/// Macro-block key: `(div_euclid(bx, 8), div_euclid(bz, 8))` in fine-brick
/// coordinates. 2D — a block spans the full world Y.
pub type MacroBlockKey = (i32, i32);

/// One 64 × 64 cube-column region: per-column solid heights plus one
/// occupancy bit per fine-brick column and a cached max-Y word. 8,208
/// bytes resident.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroBlock {
    /// `heights[cx + 64 · cz]` = `max_solid_y + MACRO_Y_BIAS` as `u16`
    /// (`MACRO_HEIGHT_EMPTY` where no solid); `cx`/`cz` are the cube-column
    /// offsets inside the block.
    heights: [u16; (MACRO_BLOCK_CUBES * MACRO_BLOCK_CUBES) as usize],
    /// Bit `blx + 8 · blz` set when fine-brick column `(blx, blz)` (block
    /// local) holds a solid.
    occupancy: u64,
    /// Max solid world Y over the whole block, [`i32::MIN`] when empty —
    /// the block's coarse GPU word (T2.3). Kept exact by
    /// [`MacroBlock::recompute_max_y`] whenever a sync could lower it.
    max_y: i32,
}

impl MacroBlock {
    /// A block where no cube column holds a solid.
    pub fn new() -> Self {
        Self {
            heights: [MACRO_HEIGHT_EMPTY; (MACRO_BLOCK_CUBES * MACRO_BLOCK_CUBES) as usize],
            occupancy: 0,
            max_y: i32::MIN,
        }
    }

    /// The block's coarse GPU word: max solid world Y, [`i32::MIN`] when
    /// empty. A ray above the word misses; below it, a hit is possible
    /// (conservative silhouette — T2.4 sampling order).
    pub fn word(&self) -> i32 {
        self.max_y
    }

    /// Re-derives [`MacroBlock::max_y`] from the heightfield (O(4096),
    /// only when a sync could have lowered the cached max).
    fn recompute_max_y(&mut self) {
        self.max_y = self
            .heights
            .iter()
            .map(|&h| {
                if h == MACRO_HEIGHT_EMPTY {
                    i32::MIN
                } else {
                    decode_height(h)
                }
            })
            .max()
            .unwrap_or(i32::MIN);
    }
}

impl Default for MacroBlock {
    fn default() -> Self {
        Self::new()
    }
}

/// World Y → stored `u16`. Saturates into the representable range; the
/// world's Y ∈ [-64, 900] encodes to 0..=964, far from the sentinel.
fn encode_height(y: i32) -> u16 {
    (y + MACRO_Y_BIAS).clamp(0, MACRO_HEIGHT_EMPTY as i32 - 1) as u16
}

/// Stored `u16` → world Y (only meaningful when not
/// [`MACRO_HEIGHT_EMPTY`]).
fn decode_height(stored: u16) -> i32 {
    stored as i32 - MACRO_Y_BIAS
}

/// [`MacroWindow`] counters (tests, stats reporting).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MacroStats {
    /// Resident blocks.
    pub blocks: usize,
    /// Resident payload bytes (`blocks × MACRO_BLOCK_BYTES`; the HashMap's
    /// own bookkeeping is not counted).
    pub bytes: usize,
    /// Blocks mounted since start (chunk inserts, seeds, re-syncs).
    pub mounts: u64,
    /// Blocks evicted since start.
    pub evicts: u64,
    /// Brick-column syncs applied.
    pub resyncs: u64,
    /// Word-grid slots two resident blocks aliased (T2.3). Must stay 0:
    /// the grid-side sizing rule (`game/src/frontier.rs::macro_grid_side`)
    /// keeps the resident disc inside the grid with margin.
    pub aliases: u64,
}

/// Plain-data snapshot of coarse-grid words for the upload channel (T2.3):
/// `voxel-upload`'s `MacroWordBatch` mirrors this (the game converts — the
/// two crates must not depend on each other).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MacroGridUpdate {
    /// Toroidal grid side; slots = `side²`.
    pub side: usize,
    /// True: rewrite the whole buffer — `words` is the full `side²` grid
    /// (the side changed or the grid was configured for the first time).
    pub whole: bool,
    /// Dirty slot indices, sorted and deduplicated (ignored when `whole`).
    pub slots: Vec<u32>,
    /// One word per slot: the block's max solid world Y, [`i32::MIN`]
    /// where empty. With `whole`: the full row-major grid.
    pub words: Vec<i32>,
}

/// Frontier-driven residency window of macro blocks (T2.2).
///
/// Chunks mount their 8 × 8 blocks as they insert, the frontier evicts
/// them again as it drops the chunk, and player edits propagate through
/// [`MacroWindow::sync_dirty`]. The GPU snapshot is a dense toroidal word
/// grid (T2.3) over the resident blocks; [`MacroWindow::take_macro_dirty`]
/// drains changed words as plain data.
#[derive(Debug, Default)]
pub struct MacroWindow {
    blocks: HashMap<MacroBlockKey, MacroBlock>,
    /// Toroidal word grid: `grid_side²` slots, slot of block `(kx, kz)`
    /// = `(kx mod side) · side + (kz mod side)` (absolute world-mod — the
    /// grid never re-lays when the player moves). [`i32::MIN`] = empty.
    grid: Vec<i32>,
    /// Grid side; 0 = unconfigured (no grid, no dirty tracking).
    grid_side: usize,
    /// Slot → owning block key (first writer wins). Aliasing two resident
    /// blocks onto one slot is counted, never fatal — the sizing rule
    /// keeps it from happening.
    slot_owner: HashMap<usize, MacroBlockKey>,
    /// Slots whose word changed since the last drain.
    dirty: HashSet<usize>,
    /// The grid was (re)configured: the next drain rewrites the whole
    /// buffer.
    whole: bool,
    stats: MacroStats,
}

impl MacroWindow {
    /// An empty window.
    pub fn new() -> Self {
        Self::default()
    }

    /// Counters for tests / stats reporting. `blocks`/`bytes` are derived
    /// from the map; the rest are cumulative counters.
    pub fn stats(&self) -> MacroStats {
        MacroStats {
            blocks: self.blocks.len(),
            bytes: self.bytes(),
            mounts: self.stats.mounts,
            evicts: self.stats.evicts,
            resyncs: self.stats.resyncs,
            aliases: self.stats.aliases,
        }
    }

    /// Resident blocks.
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// Resident payload bytes (`block_count × MACRO_BLOCK_BYTES`).
    pub fn bytes(&self) -> usize {
        self.blocks.len() * MACRO_BLOCK_BYTES
    }

    /// Whether block `key` is resident.
    pub fn is_mounted(&self, key: MacroBlockKey) -> bool {
        self.blocks.contains_key(&key)
    }

    /// Configures (or re-configures) the toroidal word grid (T2.3):
    /// `side²` slots, side a multiple of 8 (chunk span). A side change
    /// re-derives every resident block's word into the new layout and
    /// marks the next drain whole — resize is tiny (≤ 2 MiB) and rare
    /// (view-distance changes only). A no-op when the side is unchanged.
    pub fn set_grid_side(&mut self, side: usize) {
        let side = side.max(8);
        if side == self.grid_side {
            return;
        }
        self.grid_side = side;
        self.grid = vec![i32::MIN; side * side];
        self.slot_owner.clear();
        self.dirty.clear();
        for (key, block) in &self.blocks {
            let slot = self.slot_of(*key);
            self.grid[slot] = block.max_y;
            if self.slot_owner.insert(slot, *key).is_some() {
                self.stats.aliases += 1;
            }
        }
        self.whole = true;
    }

    /// The grid side (0 = unconfigured).
    pub fn grid_side(&self) -> usize {
        self.grid_side
    }

    /// Slot of block `key` in the configured grid (absolute world-mod:
    /// re-centring never moves data). Callers guard `grid_side > 0`.
    fn slot_of(&self, key: MacroBlockKey) -> usize {
        let n = self.grid_side as i32;
        let sx = key.0.rem_euclid(n);
        let sz = key.1.rem_euclid(n);
        (sx * n + sz) as usize
    }

    /// Records block `key`'s new word (mount, sync): claims its slot
    /// (first writer wins; a squatter is counted, never fatal), writes
    /// the word and dirties the slot. No-op until the grid is configured.
    fn note_word(&mut self, key: MacroBlockKey, word: i32) {
        if self.grid_side == 0 {
            return;
        }
        let slot = self.slot_of(key);
        match self.slot_owner.get(&slot) {
            Some(owner) if *owner == key => {}
            Some(_) => self.stats.aliases += 1,
            None => {
                self.slot_owner.insert(slot, key);
            }
        }
        // Only a real change dirties: chunk mounts of empty blocks
        // (MIN → MIN) must not spam the dirty set.
        if self.grid[slot] != word {
            self.grid[slot] = word;
            self.dirty.insert(slot);
        }
    }

    /// Drops a block's grid claim on eviction: the slot resets to empty
    /// only when this block owns it (a squatter's eviction leaves the
    /// owner's word standing).
    fn forget_word(&mut self, key: MacroBlockKey) {
        if self.grid_side == 0 {
            return;
        }
        let slot = self.slot_of(key);
        if self.slot_owner.get(&slot) == Some(&key) {
            self.slot_owner.remove(&slot);
            if self.grid[slot] != i32::MIN {
                self.grid[slot] = i32::MIN;
                self.dirty.insert(slot);
            }
        }
    }

    /// Drains the words that changed since the last drain (T2.3): `None`
    /// when the grid is unconfigured or nothing changed. A grid
    /// (re)configuration yields `whole = true` with the full grid. The
    /// drain is the render side's only source — words are gathered now,
    /// so later syncs never race an in-flight batch.
    pub fn take_macro_dirty(&mut self) -> Option<MacroGridUpdate> {
        if self.grid_side == 0 {
            self.dirty.clear();
            return None;
        }
        if std::mem::take(&mut self.whole) {
            self.dirty.clear();
            return Some(MacroGridUpdate {
                side: self.grid_side,
                whole: true,
                slots: Vec::new(),
                words: self.grid.clone(),
            });
        }
        if self.dirty.is_empty() {
            return None;
        }
        let mut slots: Vec<u32> = self.dirty.iter().copied().map(|s| s as u32).collect();
        slots.sort_unstable();
        let words: Vec<i32> = slots.iter().map(|&s| self.grid[s as usize]).collect();
        self.dirty.clear();
        Some(MacroGridUpdate {
            side: self.grid_side,
            whole: false,
            slots,
            words,
        })
    }

    /// Block key of fine-brick column `(bx, bz)`.
    pub fn key_of_brick(bx: i32, bz: i32) -> MacroBlockKey {
        (
            bx.div_euclid(MACRO_BLOCK_BRICKS),
            bz.div_euclid(MACRO_BLOCK_BRICKS),
        )
    }

    /// Mounts the `span × span` blocks covering fine-brick columns
    /// `[bx0, bx0 + span · 8) × [bz0, bz0 + span · 8)`. A 512-cube
    /// frontier chunk (64 bricks) mounts exactly `span = 8` blocks per
    /// side; `bx0`/`bz0` are expected block-aligned (chunk origins are).
    pub fn mount_span(&mut self, bx0: i32, bz0: i32, span: i32) {
        let (kx0, kz0) = Self::key_of_brick(bx0, bz0);
        for kx in kx0..kx0 + span {
            for kz in kz0..kz0 + span {
                let key = (kx, kz);
                self.block_mut(key);
                let word = self.blocks[&key].max_y;
                self.note_word(key, word);
            }
        }
    }

    /// Evicts the `span × span` blocks covering fine-brick columns
    /// `[bx0, bx0 + span · 8) × [bz0, bz0 + span · 8)` (see
    /// [`MacroWindow::mount_span`]).
    pub fn evict_span(&mut self, bx0: i32, bz0: i32, span: i32) {
        let (kx0, kz0) = Self::key_of_brick(bx0, bz0);
        for kx in kx0..kx0 + span {
            for kz in kz0..kz0 + span {
                let key = (kx, kz);
                if self.blocks.remove(&key).is_some() {
                    self.stats.evicts += 1;
                    self.forget_word(key);
                }
            }
        }
    }

    /// Re-derives fine-brick column `(bx, bz)` from the world's height
    /// table and OVERWRITES the owning block's 64 cube columns + the
    /// occupancy bit (mounting the block if needed). Correct for inserts
    /// (the height table already holds the max), edits and removals
    /// alike: it never merges, so a lowered or emptied column comes back
    /// down.
    pub fn sync_brick_column(&mut self, map: &BrickMap, bx: i32, bz: i32) {
        let block = self.block_mut(Self::key_of_brick(bx, bz));
        let blx = bx.rem_euclid(MACRO_BLOCK_BRICKS);
        let blz = bz.rem_euclid(MACRO_BLOCK_BRICKS);
        let bit = (blx + MACRO_BLOCK_BRICKS * blz) as u32;
        // The tops index is `lx + 8·lz` within the brick (the layout
        // HeightMap::brick_column_tops uses).
        let col_max = match map.brick_column_tops(bx, bz) {
            None => {
                for lz in 0..BRICK_SIZE {
                    for lx in 0..BRICK_SIZE {
                        let cx = blx * BRICK_SIZE + lx;
                        let cz = blz * BRICK_SIZE + lz;
                        block.heights[cx as usize + MACRO_BLOCK_CUBES as usize * cz as usize] =
                            MACRO_HEIGHT_EMPTY;
                    }
                }
                block.occupancy &= !(1u64 << bit);
                i32::MIN
            }
            Some(tops) => {
                for (i, top) in tops.iter().enumerate() {
                    let cx = blx * BRICK_SIZE + (i & 7) as i32;
                    let cz = blz * BRICK_SIZE + (i >> 3) as i32;
                    block.heights[cx as usize + MACRO_BLOCK_CUBES as usize * cz as usize] =
                        top.map_or(MACRO_HEIGHT_EMPTY, encode_height);
                }
                block.occupancy |= 1u64 << bit;
                tops.into_iter().flatten().max().unwrap_or(i32::MIN)
            }
        };
        // The cached word (T2.3): raising is O(64), lowering needs the
        // full re-scan (the lowered column may have held the block max).
        if col_max > block.max_y {
            block.max_y = col_max;
        } else if col_max < block.max_y {
            block.recompute_max_y();
        }
        let word = block.max_y;
        self.stats.resyncs += 1;
        let key = Self::key_of_brick(bx, bz);
        self.note_word(key, word);
    }

    /// Applies brick dirty entries (player edits, machinery): re-derives
    /// every touched brick column from the (already updated) height
    /// table. Idempotent; a column touched twice in one batch is synced
    /// once.
    pub fn sync_dirty(&mut self, map: &BrickMap, dirty: &[DirtyBrick]) {
        let mut seen: HashSet<(i32, i32)> = HashSet::new();
        for d in dirty {
            if seen.insert((d.pos.x, d.pos.z)) {
                self.sync_brick_column(map, d.pos.x, d.pos.z);
            }
        }
    }

    /// One-shot bootstrap: syncs every occupied brick column of `map`.
    /// Covers land the frontier never inserts (the designed farm lies
    /// outside the frontier's chunk rects) and world state restored from
    /// a save. O(bricks) — call once at load, after the world is fully
    /// built, not per tick.
    pub fn seed(&mut self, map: &BrickMap) {
        let mut seen: HashSet<(i32, i32)> = HashSet::new();
        for (pos, _) in map.iter_bricks() {
            if seen.insert((pos.x, pos.z)) {
                self.sync_brick_column(map, pos.x, pos.z);
            }
        }
    }

    /// World Y of the solid top of cube column `(cx, cz)` (block-local
    /// offsets) of block `key`, or `None` when empty or the block is not
    /// resident.
    pub fn height_at(&self, key: MacroBlockKey, cx: i32, cz: i32) -> Option<i32> {
        let block = self.blocks.get(&key)?;
        let stored = block.heights[cx as usize + MACRO_BLOCK_CUBES as usize * cz as usize];
        (stored != MACRO_HEIGHT_EMPTY).then(|| decode_height(stored))
    }

    /// Whether fine-brick column `(bx, bz)` (absolute) holds a solid per
    /// the occupancy summary. `false` when the block is not resident.
    pub fn brick_occupied(&self, bx: i32, bz: i32) -> bool {
        let Some(block) = self.blocks.get(&Self::key_of_brick(bx, bz)) else {
            return false;
        };
        let blx = bx.rem_euclid(MACRO_BLOCK_BRICKS);
        let blz = bz.rem_euclid(MACRO_BLOCK_BRICKS);
        block.occupancy & (1u64 << (blx + MACRO_BLOCK_BRICKS * blz)) != 0
    }

    /// Mounts (or fetches) block `key`, counting fresh mounts.
    fn block_mut(&mut self, key: MacroBlockKey) -> &mut MacroBlock {
        if !self.blocks.contains_key(&key) {
            self.stats.mounts += 1;
        }
        self.blocks.entry(key).or_default()
    }
}

#[cfg(test)]
mod tests {
    use voxel_bricks::{BRICK_VOXELS, Brick, BrickMap, BrickPos, DirtyBrick};

    use super::*;

    const STONE: u16 = 3;

    fn solid_brick() -> Brick {
        Brick::from_cells(&[STONE; BRICK_VOXELS]).unwrap()
    }

    /// Inserts solid bricks `(bx, lo..=hi, bz)` through the same path the
    /// frontier uses.
    fn column(map: &mut BrickMap, bx: i32, bz: i32, lo: i32, hi: i32) {
        let bricks: Vec<(BrickPos, Brick)> = (lo..=hi)
            .map(|by| (BrickPos::new(bx, by, bz), solid_brick()))
            .collect();
        map.insert_column_bricks(bricks);
    }

    #[test]
    fn insert_round_trips_against_the_height_table() {
        let mut map = BrickMap::new();
        // A few brick columns at different heights, inside one block and
        // across a block boundary (block (0, 0) covers bricks 0..8).
        column(&mut map, 1, 2, -3, 5);
        column(&mut map, 2, 1, 0, 12);
        column(&mut map, 9, 3, -1, 1); // neighbour block (1, 0)

        let mut window = MacroWindow::new();
        window.seed(&map);

        // Every cube column of every synced brick column matches
        // BrickMap::max_solid_y, and empty columns stay empty.
        for bx in 0..10 {
            for bz in 0..5 {
                let key = MacroWindow::key_of_brick(bx, bz);
                if !window.is_mounted(key) {
                    continue;
                }
                let (blx, blz) = (bx.rem_euclid(8), bz.rem_euclid(8));
                for lz in 0..8 {
                    for lx in 0..8 {
                        let cx = blx * 8 + lx;
                        let cz = blz * 8 + lz;
                        assert_eq!(
                            window.height_at(key, cx, cz),
                            map.max_solid_y(bx * 8 + lx, bz * 8 + lz),
                            "cube column ({}, {})",
                            bx * 8 + lx,
                            bz * 8 + lz
                        );
                    }
                }
                assert_eq!(window.brick_occupied(bx, bz), map.column_has_solids(bx, bz));
            }
        }
        // Only the two blocks holding bricks are resident: seed syncs
        // occupied columns, it does not mount the whole disc.
        assert_eq!(window.block_count(), 2);
    }

    #[test]
    fn edits_and_removals_propagate_through_sync() {
        let mut map = BrickMap::new();
        column(&mut map, 2, 2, 0, 8);
        let mut window = MacroWindow::new();
        window.seed(&map);
        let key = MacroWindow::key_of_brick(2, 2);
        // Cube column (16, 16) sits in brick (2, 2)'s corner.
        assert_eq!(window.height_at(key, 16, 16), map.max_solid_y(16, 16));
        assert!(window.brick_occupied(2, 2));

        // Remove the top brick: the dirty path must bring the height down.
        let mut removed = Vec::new();
        let mut freed = Vec::new();
        map.remove_column_bricks(2, 2, 8, 8, &mut removed, &mut freed);
        window.sync_dirty(
            &map,
            &[DirtyBrick {
                pos: BrickPos::new(2, 8, 2),
                revision: 0,
            }],
        );
        assert_eq!(window.height_at(key, 16, 16), map.max_solid_y(16, 16));
        assert!(window.brick_occupied(2, 2)); // bricks 0..7 remain

        // Remove the rest: the column empties and loses its occupancy bit.
        map.remove_column_bricks(2, 2, 0, 7, &mut removed, &mut freed);
        window.sync_dirty(
            &map,
            &[DirtyBrick {
                pos: BrickPos::new(2, 7, 2),
                revision: 0,
            }],
        );
        assert_eq!(window.height_at(key, 16, 16), None);
        assert!(!window.brick_occupied(2, 2));

        // A fresh brick on top raises it again (insert + dirty entry).
        map.insert_column_bricks(vec![(BrickPos::new(2, 20, 2), solid_brick())]);
        window.sync_dirty(
            &map,
            &[DirtyBrick {
                pos: BrickPos::new(2, 20, 2),
                revision: 1,
            }],
        );
        assert_eq!(window.height_at(key, 16, 16), map.max_solid_y(16, 16));
        assert!(window.brick_occupied(2, 2));
    }

    #[test]
    fn mount_and_evict_span_follow_chunk_bounds() {
        let mut map = BrickMap::new();
        column(&mut map, 40, 44, 0, 4);
        let mut window = MacroWindow::new();
        // A 512-cube chunk = 64 bricks = 8 × 8 macro blocks.
        window.mount_span(0, 0, 8);
        assert_eq!(window.block_count(), 64);
        // Sync into an already-mounted block does not grow the window.
        window.sync_brick_column(&map, 40, 44);
        assert_eq!(window.block_count(), 64);
        // Evict the chunk's blocks again.
        window.evict_span(0, 0, 8);
        assert_eq!(window.block_count(), 0);
        assert!(!window.is_mounted((5, 5)));
        // Re-mount + re-sync restores the summary (the chunk-cache path
        // when the player drives back).
        window.mount_span(0, 0, 8);
        window.sync_brick_column(&map, 40, 44);
        let key = MacroWindow::key_of_brick(40, 44); // (5, 5), blz = 4
        for (lx, lz) in [(0, 0), (7, 7), (3, 5)] {
            assert_eq!(
                window.height_at(key, lx, 32 + lz),
                map.max_solid_y(40 * 8 + lx, 44 * 8 + lz)
            );
        }
    }

    #[test]
    fn negative_coords_use_floor_division() {
        let mut map = BrickMap::new();
        column(&mut map, -3, -1, 0, 2);
        let mut window = MacroWindow::new();
        window.seed(&map);
        assert_eq!(MacroWindow::key_of_brick(-3, -1), (-1, -1));
        assert_eq!(window.block_count(), 1);
        // Brick (-3, -1): block-local (5, 7) → cube column local
        // (40, 56) ↔ world (-24, -8).
        assert_eq!(window.height_at((-1, -1), 40, 56), map.max_solid_y(-24, -8));
        assert!(window.brick_occupied(-3, -1));
    }

    #[test]
    fn bytes_account_for_payload_only() {
        let mut window = MacroWindow::new();
        assert_eq!(window.bytes(), 0);
        window.mount_span(0, 0, 2);
        assert_eq!(window.bytes(), 4 * MACRO_BLOCK_BYTES);
        assert_eq!(window.stats().bytes, window.bytes());
        // 4,096 u16 heights + u64 occupancy + i32 max_y + 4 B tail padding
        // (pinned for the RAM math: ~8.2 KB/block, T2.2 budget).
        assert_eq!(MACRO_BLOCK_BYTES, 4096 * 2 + 16);
        assert_eq!(MACRO_BLOCK_BYTES, 8_208);
    }

    #[test]
    fn height_encoding_covers_the_world_range() {
        // MAP_BOUNDS Y ∈ [-64, 900] must round-trip through the u16 and
        // stay away from the sentinel.
        for y in [-64, -1, 0, 899, 900] {
            assert_eq!(decode_height(encode_height(y)), y);
        }
        assert_ne!(encode_height(900), MACRO_HEIGHT_EMPTY);
    }

    #[test]
    fn sync_dirty_is_idempotent_and_dedupes() {
        let mut map = BrickMap::new();
        column(&mut map, 1, 1, 0, 3);
        let mut window = MacroWindow::new();
        window.seed(&map);
        let resyncs = window.stats().resyncs;
        // Three bricks, two distinct brick columns → two syncs, not three
        // (dedup is per batch; re-applying a batch is harmless).
        let dirty = vec![
            DirtyBrick {
                pos: BrickPos::new(1, 0, 1),
                revision: 1,
            },
            DirtyBrick {
                pos: BrickPos::new(1, 3, 1),
                revision: 1,
            },
            DirtyBrick {
                pos: BrickPos::new(1, 1, 2),
                revision: 1,
            },
        ];
        window.sync_dirty(&map, &dirty);
        assert_eq!(window.stats().resyncs, resyncs + 2);
        window.sync_dirty(&map, &dirty);
        assert_eq!(window.stats().resyncs, resyncs + 4);
        window.sync_dirty(&map, &[]);
        assert_eq!(window.stats().resyncs, resyncs + 4);
        // Heights still match the world after the repeat.
        let key = MacroWindow::key_of_brick(1, 1);
        assert_eq!(window.height_at(key, 8, 8), map.max_solid_y(8, 8));
    }

    /// Max solid world Y over block `(kx, kz)`'s 64 × 64 cube columns
    /// straight from the world (`i32::MIN` where nothing stands).
    fn block_word(map: &BrickMap, kx: i32, kz: i32) -> i32 {
        let mut max = i32::MIN;
        for lx in 0..MACRO_BLOCK_CUBES {
            for lz in 0..MACRO_BLOCK_CUBES {
                if let Some(y) =
                    map.max_solid_y(kx * MACRO_BLOCK_CUBES + lx, kz * MACRO_BLOCK_CUBES + lz)
                {
                    max = max.max(y);
                }
            }
        }
        max
    }

    #[test]
    fn word_grid_round_trips_against_the_world() {
        let mut map = BrickMap::new();
        column(&mut map, 1, 2, -3, 5);
        column(&mut map, 2, 1, 0, 12);
        column(&mut map, 9, 3, -1, 1); // neighbouring block (1, 0)
        column(&mut map, -5, -5, 0, 3); // negative quadrant, block (-1, -1)

        let mut window = MacroWindow::new();
        window.set_grid_side(16);
        window.seed(&map);

        // The first drain after configuring is the whole grid.
        let update = window.take_macro_dirty().expect("whole grid");
        assert!(update.whole);
        assert_eq!(update.side, 16);
        assert_eq!(update.words.len(), 16 * 16);
        assert!(window.take_macro_dirty().is_none(), "drain empties");

        // Every slot matches the world: resident blocks carry their max
        // solid Y, unmounted slots stay empty.
        for kx in -3..4i32 {
            for kz in -3..4i32 {
                let slot = (kx.rem_euclid(16) * 16 + kz.rem_euclid(16)) as usize;
                let want = if window.is_mounted((kx, kz)) {
                    block_word(&map, kx, kz)
                } else {
                    i32::MIN
                };
                assert_eq!(update.words[slot], want, "block ({kx}, {kz})");
            }
        }
        assert_eq!(window.stats().aliases, 0, "16² fits the resident disc");
    }

    #[test]
    fn dirty_drain_tracks_mounts_edits_and_evicts_exactly() {
        let mut map = BrickMap::new();
        column(&mut map, 4, 4, 0, 6);
        let mut window = MacroWindow::new();
        window.set_grid_side(16);
        assert!(window.take_macro_dirty().unwrap().whole);
        let slot = 0u32; // block (0, 0) → slot 0 at side 16

        // One brick-column sync dirties exactly its block's slot.
        window.sync_brick_column(&map, 4, 4);
        let update = window.take_macro_dirty().expect("one dirty slot");
        assert!(!update.whole);
        assert_eq!(update.slots, vec![slot]);
        assert_eq!(update.words, vec![block_word(&map, 0, 0)]);
        assert!(window.take_macro_dirty().is_none());

        // An edit that lowers the column re-dirties the same slot.
        let mut removed = Vec::new();
        let mut freed = Vec::new();
        map.remove_column_bricks(4, 4, 4, 6, &mut removed, &mut freed);
        window.sync_dirty(
            &map,
            &[DirtyBrick {
                pos: BrickPos::new(4, 6, 4),
                revision: 0,
            }],
        );
        let update = window.take_macro_dirty().unwrap();
        assert_eq!(update.slots, vec![slot]);
        assert_eq!(update.words, vec![block_word(&map, 0, 0)]);

        // Eviction resets the slot to empty (the window, not the map).
        window.evict_span(0, 0, 1);
        let update = window.take_macro_dirty().unwrap();
        assert_eq!(update.slots, vec![slot]);
        assert_eq!(update.words, vec![i32::MIN]);
        assert!(window.take_macro_dirty().is_none());
        assert_eq!(window.stats().aliases, 0);
    }

    #[test]
    fn resize_remaps_slots_and_rewrites_whole() {
        let mut map = BrickMap::new();
        column(&mut map, -3, -1, 0, 2);
        let mut window = MacroWindow::new();
        window.set_grid_side(8);
        window.seed(&map);
        let first = window.take_macro_dirty().unwrap();
        assert!(first.whole);
        assert_eq!(first.side, 8);
        // Block (-1, -1) at side 8: slot (7 · 8 + 7) = 63.
        assert_eq!(first.words[63], block_word(&map, -1, -1));

        window.set_grid_side(16);
        let second = window.take_macro_dirty().unwrap();
        assert!(second.whole, "a side change rewrites the whole grid");
        assert_eq!(second.side, 16);
        // Block (-1, -1) at side 16: slot (15 · 16 + 15) = 255.
        assert_eq!(second.words[255], block_word(&map, -1, -1));
        // The old slot is empty again (the grid was reallocated).
        assert_eq!(second.words[63], i32::MIN);

        // Same side: a no-op, nothing to drain.
        window.set_grid_side(16);
        assert!(window.take_macro_dirty().is_none());
    }

    #[test]
    fn aliasing_is_counted_not_fatal() {
        let mut map = BrickMap::new();
        column(&mut map, 0, 0, 0, 1);
        // Block (8, 0) aliases block (0, 0) onto slot 0 at side 8.
        column(&mut map, 64, 0, 0, 4);
        let mut window = MacroWindow::new();
        window.set_grid_side(8);
        window.seed(&map);
        let update = window.take_macro_dirty().unwrap();
        assert!(update.whole);
        assert!(window.stats().aliases >= 1, "the collision is counted");
        assert_eq!(window.block_count(), 2);
        // Drains keep working; after both evictions the slot is empty
        // whatever order the (random) ownership resolved in.
        window.evict_span(0, 0, 1);
        window.evict_span(64, 0, 1);
        let update = window.take_macro_dirty().unwrap();
        assert_eq!(update.slots, vec![0]);
        assert_eq!(update.words, vec![i32::MIN]);
        assert!(window.take_macro_dirty().is_none());
    }

    #[test]
    fn unconfigured_grid_drains_nothing() {
        let mut map = BrickMap::new();
        column(&mut map, 1, 1, 0, 3);
        let mut window = MacroWindow::new();
        window.seed(&map);
        window.mount_span(0, 0, 8);
        assert_eq!(window.grid_side(), 0);
        assert!(window.take_macro_dirty().is_none());
        // Configuring later derives everything resident so far.
        window.set_grid_side(16);
        let update = window.take_macro_dirty().unwrap();
        assert!(update.whole);
        assert_eq!(update.words.len(), 256);
    }
}
