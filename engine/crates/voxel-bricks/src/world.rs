//! Sparse brick map: the authoritative world volume for Stage 1.
//!
//! # Callers
//!
//! | Caller | Needs |
//! |---|---|
//! | Ray-marched renderer (WP-E05/E06) | [`BrickMap::brick`], [`BrickMap::is_brick_empty`], [`BrickMap::drain_dirty`], revision, [`BrickMap::max_solid_y`] |
//! | Player / gravity (WP-P*) | [`BrickMap::is_solid_at`], [`BrickMap::box_hits_solid`] |
//! | Test map generator (WP-C02) | [`BrickMap::fill`], [`BrickMap::write_box`], [`BrickMap::set`] |
//!
//! # Layout
//!
//! Bricks live in a hash map keyed by [`BrickPos`]. Missing ⇒ air. Chunks
//! are not stored yet (WP-S01), but every brick exposes
//! [`BrickPos::chunk`](crate::BrickPos::chunk) so a residency layer can
//! group them without a layout change.
//!
//! Solid queries consult a [`SolidTable`](crate::SolidTable). The default
//! treats every non-air id as solid; pass
//! [`SolidTable::from_block_table`](crate::SolidTable::from_block_table)
//! when non-solid non-air blocks appear.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::BuildHasherDefault;
use std::ops::ControlFlow;

use voxel_blocks::{AIR, BlockId};

use crate::brick::{Brick, BrickMask};
use crate::coords::{
    Aabb, BRICK_SIZE, BRICK_VOXELS, BrickPos, ChunkPos, PosHasher, VoxelBox, VoxelPos,
    chunk_range_len, for_each_brick_span, gather_brick,
};
use crate::height::{ColumnPos, HeightMap, HeightNote};
use crate::solid::SolidTable;

type BrickHasher = BuildHasherDefault<PosHasher>;

/// Maximum number of chunks a single [`BrickMap::fill`] / [`write_box`] /
/// solid query will walk. Larger boxes return [`EditError::BoxTooLarge`].
/// 1 000 000 chunks ≈ 128³ km of voxels — well above any Stage 1 map.
pub const MAX_CHUNKS_PER_EDIT: u128 = 1_000_000;

/// Why a bulk edit or query was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditError {
    /// The box spans more than [`MAX_CHUNKS_PER_EDIT`] chunks.
    BoxTooLarge { chunks: u128 },
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BoxTooLarge { chunks } => write!(
                f,
                "edit box spans {chunks} chunks (max {MAX_CHUNKS_PER_EDIT})"
            ),
        }
    }
}

impl std::error::Error for EditError {}

/// One brick that changed since the last [`BrickMap::drain_dirty`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DirtyBrick {
    pub pos: BrickPos,
    /// Brick revision after the edit. `0` means the brick was removed
    /// (became empty); the upload path should free the GPU page.
    pub revision: u32,
}

/// Sparse map of 8³ bricks.
#[derive(Clone)]
pub struct BrickMap {
    bricks: HashMap<BrickPos, Brick, BrickHasher>,
    /// Positions awaiting a GPU upload drain. A brick edited twice stays
    /// once; its entry's revision is whatever the brick holds now (or 0 if
    /// removed).
    dirty: HashMap<BrickPos, u32, BrickHasher>,
    solid: SolidTable,
    /// Max solid Y per 1×1 column (WP-E03). Kept in sync with edits.
    height: HeightMap,
    /// Lowest / highest brick Y ever allocated (never shrinks). Bounds the
    /// per-column rescan so it probes `O(height)` bricks, not every brick.
    brick_y_min: i32,
    brick_y_max: i32,
}

impl Default for BrickMap {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for BrickMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrickMap")
            .field("bricks", &self.bricks.len())
            .field("dirty", &self.dirty.len())
            .field("height_columns", &self.height.column_count())
            .finish_non_exhaustive()
    }
}

impl BrickMap {
    /// An empty world. Every non-air block id is treated as solid.
    pub fn new() -> Self {
        Self {
            bricks: HashMap::with_hasher(BrickHasher::default()),
            dirty: HashMap::with_hasher(BrickHasher::default()),
            solid: SolidTable::all_non_air(),
            height: HeightMap::new(),
            brick_y_min: i32::MAX,
            brick_y_max: i32::MIN,
        }
    }

    /// An empty world that uses `solid` for movement queries.
    pub fn with_solid(solid: SolidTable) -> Self {
        Self {
            solid,
            ..Self::new()
        }
    }

    /// Replaces the solid table and rebuilds the height map. Does not dirty
    /// any bricks (GPU payloads are unchanged; only solidity interpretation
    /// and column max-Y samples change).
    pub fn set_solid_table(&mut self, solid: SolidTable) {
        self.solid = solid;
        self.rebuild_height_map();
    }

    pub fn solid_table(&self) -> &SolidTable {
        &self.solid
    }

    /// Per-column max solid Y samples (WP-E03).
    pub fn height_map(&self) -> &HeightMap {
        &self.height
    }

    /// Highest solid voxel Y in column `(x, z)`, or `None` when empty.
    #[inline]
    pub fn max_solid_y(&self, x: i32, z: i32) -> Option<i32> {
        self.height.max_solid_y(x, z)
    }

    /// Highest solid voxel Y in `column`, or `None` when empty.
    #[inline]
    pub fn max_solid_y_at(&self, column: ColumnPos) -> Option<i32> {
        self.height.max_solid_y_at(column)
    }

    /// Number of allocated (non-empty) bricks.
    pub fn brick_count(&self) -> usize {
        self.bricks.len()
    }

    /// Number of bricks waiting for [`drain_dirty`](Self::drain_dirty).
    pub fn dirty_count(&self) -> usize {
        self.dirty.len()
    }

    /// Sum of on-heap brick payloads (see [`Brick::payload_bytes`]). Does
    /// not include hash-map overhead.
    pub fn payload_bytes(&self) -> usize {
        self.bricks.values().map(Brick::payload_bytes).sum()
    }

    /// True when no brick occupies `pos` (i.e. the brick is all air).
    pub fn is_brick_empty(&self, pos: BrickPos) -> bool {
        !self.bricks.contains_key(&pos)
    }

    /// The brick at `pos`, if allocated.
    pub fn brick(&self, pos: BrickPos) -> Option<&Brick> {
        self.bricks.get(&pos)
    }

    /// Every allocated brick. Order is unspecified.
    pub fn iter_bricks(&self) -> impl Iterator<Item = (BrickPos, &Brick)> {
        self.bricks.iter().map(|(&p, b)| (p, b))
    }

    /// Reads one voxel. Missing bricks read as air.
    pub fn get(&self, pos: VoxelPos) -> BlockId {
        match self.bricks.get(&pos.brick()) {
            Some(brick) => brick.get(pos.index_in_brick()),
            None => AIR,
        }
    }

    /// Writes one voxel. No-ops when the value is unchanged. Allocates a
    /// brick on the first solid write; drops it when the last solid cell
    /// clears. Marks the brick dirty when anything changes. Updates the
    /// column height sample when solidity at `pos` changes.
    pub fn set(&mut self, pos: VoxelPos, id: BlockId) -> BlockId {
        let was_solid = self.is_solid_at(pos);
        let brick_pos = pos.brick();
        let index = pos.index_in_brick();
        let previous = match self.bricks.entry(brick_pos) {
            Entry::Vacant(slot) => {
                if id == AIR {
                    return AIR;
                }
                let mut cells = [AIR; BRICK_VOXELS];
                cells[index] = id;
                let brick = Brick::from_cells(&cells).expect("just wrote a non-air cell");
                let revision = brick.revision();
                slot.insert(brick);
                self.brick_y_min = self.brick_y_min.min(brick_pos.y);
                self.brick_y_max = self.brick_y_max.max(brick_pos.y);
                self.dirty.insert(brick_pos, revision);
                AIR
            }
            Entry::Occupied(mut slot) => {
                let brick = slot.get_mut();
                let previous = brick.get(index);
                if previous == id {
                    return previous;
                }
                brick.set(index, id);
                if brick.is_empty() {
                    slot.remove();
                    self.dirty.insert(brick_pos, 0);
                } else {
                    let revision = brick.revision();
                    self.dirty.insert(brick_pos, revision);
                }
                previous
            }
        };
        let now_solid = self.solid.is_solid(id);
        self.apply_column_solid_change(pos.x, pos.y, pos.z, was_solid, now_solid);
        previous
    }

    /// Fills every voxel of `region` with `id`. Empty regions are a no-op.
    /// Marks each touched brick dirty at most once. Refreshes height samples
    /// for every column in the region's XZ footprint when anything changes.
    pub fn fill(&mut self, region: VoxelBox, id: BlockId) -> Result<u64, EditError> {
        if region.is_empty() {
            return Ok(0);
        }
        let changed = self.edit_box(region, |map, brick_pos, lo, hi, full| {
            map.fill_brick(brick_pos, lo, hi, full, id)
        })?;
        if changed > 0 {
            self.update_height_after_fill(region, id);
        }
        Ok(changed)
    }

    /// Copies `ids` into `region`. `ids.len()` must equal
    /// `region.volume()`; cells are laid out in the crate's linear order
    /// (see [`crate::coords`]). Panics on a length mismatch. Refreshes
    /// height samples for columns in the region's XZ footprint when anything
    /// changes.
    pub fn write_box(&mut self, region: VoxelBox, ids: &[BlockId]) -> Result<u64, EditError> {
        assert_eq!(
            ids.len() as u64,
            region.volume(),
            "write_box: ids length {} != region volume {}",
            ids.len(),
            region.volume()
        );
        if region.is_empty() {
            return Ok(0);
        }
        let size = region.size();
        let changed = self.edit_box(region, |map, brick_pos, lo, hi, full| {
            if full {
                let origin = [
                    brick_pos.min_voxel().x.abs_diff(region.min.x),
                    brick_pos.min_voxel().y.abs_diff(region.min.y),
                    brick_pos.min_voxel().z.abs_diff(region.min.z),
                ];
                let mut cells = [AIR; BRICK_VOXELS];
                gather_brick(ids, size, origin, &mut cells);
                map.replace_brick(brick_pos, &cells)
            } else {
                let mut changed = 0u64;
                for_each_local_in(lo, hi, |local| {
                    let voxel = brick_pos.voxel_at(crate::voxel_index_in_brick(local));
                    let id = ids[region.linear_index(voxel)];
                    if map.set_in_edit(brick_pos, crate::voxel_index_in_brick(local), id) {
                        changed += 1;
                    }
                });
                changed
            }
        })?;
        if changed > 0 {
            self.refresh_height_columns_in(region);
        }
        Ok(changed)
    }

    /// Reads every voxel of `region` into a newly allocated buffer in
    /// linear order. Empty regions return an empty vec.
    pub fn read_box(&self, region: VoxelBox) -> Vec<BlockId> {
        if region.is_empty() {
            return Vec::new();
        }
        let mut out = vec![AIR; region.volume() as usize];
        self.read_box_into(region, &mut out);
        out
    }

    /// Like [`read_box`](Self::read_box) but writes into `out`. Panics if
    /// `out.len() != region.volume()`.
    pub fn read_box_into(&self, region: VoxelBox, out: &mut [BlockId]) {
        assert_eq!(out.len() as u64, region.volume());
        if region.is_empty() {
            return;
        }
        out.fill(AIR);
        let (min_chunk, max_chunk) = region.chunk_range();
        let mut chunk = min_chunk;
        loop {
            if let Some((lo, hi)) = region.clip_to_chunk(chunk) {
                let _ = for_each_brick_span(lo, hi, |span| {
                    let brick_pos = brick_in_chunk(chunk, span.brick);
                    if let Some(brick) = self.bricks.get(&brick_pos) {
                        crate::coords::for_each_local(span.lo, span.hi, |local| {
                            let index = crate::voxel_index_in_brick(local);
                            let voxel = brick_pos.voxel_at(index);
                            out[region.linear_index(voxel)] = brick.get(index);
                        });
                    }
                    ControlFlow::Continue(())
                });
            }
            if !advance_chunk(&mut chunk, min_chunk, max_chunk) {
                break;
            }
        }
    }

    /// Takes every dirty brick since the previous drain. Clears the dirty
    /// set. Order is unspecified. A `revision` of 0 means the brick was
    /// removed and the GPU page (if any) should be freed.
    pub fn drain_dirty(&mut self) -> Vec<DirtyBrick> {
        self.dirty
            .drain()
            .map(|(pos, revision)| DirtyBrick { pos, revision })
            .collect()
    }

    /// True when the voxel at `pos` is solid according to the solid table.
    #[inline]
    pub fn is_solid_at(&self, pos: VoxelPos) -> bool {
        match self.bricks.get(&pos.brick()) {
            None => false,
            Some(brick) => {
                if !brick.mask().get(pos.index_in_brick()) {
                    return false;
                }
                if self.solid.all_non_air_solid() {
                    return true;
                }
                self.solid.is_solid(brick.get(pos.index_in_brick()))
            }
        }
    }

    /// True when `aabb` overlaps the interior of any solid voxel. An empty
    /// AABB (including NaN) never hits.
    pub fn box_hits_solid(&self, aabb: Aabb) -> bool {
        let Some(region) = aabb.voxel_box() else {
            return false;
        };
        self.box_hits_solid_voxels(region)
    }

    /// True when any solid voxel of `region` is set.
    pub fn box_hits_solid_voxels(&self, region: VoxelBox) -> bool {
        if region.is_empty() {
            return false;
        }
        if chunk_range_len(region.chunk_range().0, region.chunk_range().1) > MAX_CHUNKS_PER_EDIT {
            // Degenerate: treat as a hit so physics fails closed rather than
            // scanning the whole i32 range. Callers should keep queries small.
            return true;
        }
        let (min_chunk, max_chunk) = region.chunk_range();
        let mut chunk = min_chunk;
        loop {
            if let Some((lo, hi)) = region.clip_to_chunk(chunk) {
                let hit = for_each_brick_span(lo, hi, |span| {
                    let Some(brick) = self.bricks.get(&brick_in_chunk(chunk, span.brick)) else {
                        return ControlFlow::Continue(());
                    };
                    if self.brick_region_hits_solid(brick, span.lo, span.hi, span.full) {
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                });
                if hit.is_break() {
                    return true;
                }
            }
            if !advance_chunk(&mut chunk, min_chunk, max_chunk) {
                break;
            }
        }
        false
    }

    fn brick_region_hits_solid(
        &self,
        brick: &Brick,
        lo: [u32; 3],
        hi: [u32; 3],
        full: bool,
    ) -> bool {
        let region_mask = if full {
            BrickMask::FULL
        } else {
            BrickMask::from_words(crate::coords::box_mask(lo, hi))
        };
        if !brick.mask().intersects(&region_mask) {
            return false;
        }
        if self.solid.all_non_air_solid() {
            return true;
        }
        // Must inspect ids: some occupied cells may be non-solid.
        if full {
            for index in 0..BRICK_VOXELS {
                if brick.mask().get(index) && self.solid.is_solid(brick.get(index)) {
                    return true;
                }
            }
            return false;
        }
        let mut hit = false;
        crate::coords::for_each_local(lo, hi, |local| {
            if hit {
                return;
            }
            let index = crate::voxel_index_in_brick(local);
            if brick.mask().get(index) && self.solid.is_solid(brick.get(index)) {
                hit = true;
            }
        });
        hit
    }

    fn edit_box(
        &mut self,
        region: VoxelBox,
        mut touch: impl FnMut(&mut Self, BrickPos, [u32; 3], [u32; 3], bool) -> u64,
    ) -> Result<u64, EditError> {
        let (min_chunk, max_chunk) = region.chunk_range();
        let chunks = chunk_range_len(min_chunk, max_chunk);
        if chunks > MAX_CHUNKS_PER_EDIT {
            return Err(EditError::BoxTooLarge { chunks });
        }
        let mut changed = 0u64;
        let mut chunk = min_chunk;
        loop {
            if let Some((lo, hi)) = region.clip_to_chunk(chunk) {
                let _ = for_each_brick_span(lo, hi, |span| {
                    changed += touch(
                        self,
                        brick_in_chunk(chunk, span.brick),
                        span.lo,
                        span.hi,
                        span.full,
                    );
                    ControlFlow::Continue(())
                });
            }
            if !advance_chunk(&mut chunk, min_chunk, max_chunk) {
                break;
            }
        }
        Ok(changed)
    }

    fn fill_brick(
        &mut self,
        brick_pos: BrickPos,
        lo: [u32; 3],
        hi: [u32; 3],
        full: bool,
        id: BlockId,
    ) -> u64 {
        match self.bricks.entry(brick_pos) {
            Entry::Vacant(slot) => {
                if id == AIR {
                    return 0;
                }
                let brick = if full {
                    Brick::constant(id)
                } else {
                    let mut cells = [AIR; BRICK_VOXELS];
                    crate::coords::for_each_local(lo, hi, |local| {
                        cells[crate::voxel_index_in_brick(local)] = id;
                    });
                    Brick::from_cells(&cells).expect("filled non-air")
                };
                let volume = if full {
                    BRICK_VOXELS as u64
                } else {
                    volume_of(lo, hi)
                };
                let revision = brick.revision();
                slot.insert(brick);
                self.brick_y_min = self.brick_y_min.min(brick_pos.y);
                self.brick_y_max = self.brick_y_max.max(brick_pos.y);
                self.dirty.insert(brick_pos, revision);
                volume
            }
            Entry::Occupied(mut slot) => {
                let brick = slot.get_mut();
                let changed = if full {
                    brick.fill_all(id) as u64
                } else {
                    brick.fill_box(lo, hi, id) as u64
                };
                if changed == 0 {
                    return 0;
                }
                if brick.is_empty() {
                    slot.remove();
                    self.dirty.insert(brick_pos, 0);
                } else {
                    let revision = brick.revision();
                    self.dirty.insert(brick_pos, revision);
                }
                changed
            }
        }
    }

    fn replace_brick(&mut self, brick_pos: BrickPos, cells: &[BlockId; BRICK_VOXELS]) -> u64 {
        match self.bricks.entry(brick_pos) {
            Entry::Vacant(slot) => match Brick::from_cells(cells) {
                None => 0,
                Some(brick) => {
                    let mut changed = 0u64;
                    for &id in cells {
                        if id != AIR {
                            changed += 1;
                        }
                    }
                    let revision = brick.revision();
                    slot.insert(brick);
                    self.brick_y_min = self.brick_y_min.min(brick_pos.y);
                    self.brick_y_max = self.brick_y_max.max(brick_pos.y);
                    self.dirty.insert(brick_pos, revision);
                    changed
                }
            },
            Entry::Occupied(mut slot) => {
                let brick = slot.get_mut();
                let mut changed = 0u64;
                for (index, &id) in cells.iter().enumerate() {
                    if brick.get(index) != id {
                        changed += 1;
                    }
                }
                if changed == 0 {
                    return 0;
                }
                brick.replace_cells(cells);
                if brick.is_empty() {
                    slot.remove();
                    self.dirty.insert(brick_pos, 0);
                } else {
                    let revision = brick.revision();
                    self.dirty.insert(brick_pos, revision);
                }
                changed
            }
        }
    }

    /// Sets one cell of an existing or new brick during a bulk edit. Returns
    /// whether the value changed. Height samples are refreshed by the caller
    /// after the whole box edit.
    fn set_in_edit(&mut self, brick_pos: BrickPos, index: usize, id: BlockId) -> bool {
        match self.bricks.entry(brick_pos) {
            Entry::Vacant(slot) => {
                if id == AIR {
                    return false;
                }
                let mut cells = [AIR; BRICK_VOXELS];
                cells[index] = id;
                let brick = Brick::from_cells(&cells).expect("non-air");
                let revision = brick.revision();
                slot.insert(brick);
                self.brick_y_min = self.brick_y_min.min(brick_pos.y);
                self.brick_y_max = self.brick_y_max.max(brick_pos.y);
                self.dirty.insert(brick_pos, revision);
                true
            }
            Entry::Occupied(mut slot) => {
                let brick = slot.get_mut();
                if brick.get(index) == id {
                    return false;
                }
                brick.set(index, id);
                if brick.is_empty() {
                    slot.remove();
                    self.dirty.insert(brick_pos, 0);
                } else {
                    let revision = brick.revision();
                    self.dirty.insert(brick_pos, revision);
                }
                true
            }
        }
    }

    fn apply_column_solid_change(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        was_solid: bool,
        now_solid: bool,
    ) {
        let column = ColumnPos::new(x, z);
        match self
            .height
            .note_solid_change(column, y, was_solid, now_solid)
        {
            HeightNote::Unchanged | HeightNote::Raised => {}
            HeightNote::NeedsRescan => {
                let max_y = self.scan_column_max_solid_y(column);
                self.height.set_max(column, max_y);
            }
        }
    }

    /// Recomputes every column's max solid Y from the brick map.
    pub fn rebuild_height_map(&mut self) {
        self.height.clear();
        // Gather columns that have any occupied cell, then scan each once.
        let mut columns: Vec<ColumnPos> = Vec::new();
        let mut seen: HashMap<ColumnPos, (), BrickHasher> =
            HashMap::with_hasher(BrickHasher::default());
        for (&brick_pos, brick) in &self.bricks {
            let min = brick_pos.min_voxel();
            for index in 0..BRICK_VOXELS {
                if !brick.mask().get(index) {
                    continue;
                }
                let id = brick.get(index);
                if !self.solid.is_solid(id) {
                    continue;
                }
                let local = crate::voxel_local_in_brick(index);
                let column = ColumnPos::new(min.x + local[0] as i32, min.z + local[2] as i32);
                if seen.insert(column, ()).is_none() {
                    columns.push(column);
                }
            }
        }
        self.refresh_height_columns(&columns);
    }

    /// After a uniform `fill`: solid ids only raise; non-solid may clear the
    /// stored max and need a selective rescan.
    fn update_height_after_fill(&mut self, region: VoxelBox, id: BlockId) {
        if self.solid.is_solid(id) {
            self.height.raise_rect(
                region.min.x,
                region.max.x,
                region.min.z,
                region.max.z,
                region.max.y - 1,
            );
            return;
        }
        self.refresh_height_columns_cleared_in(region);
    }

    fn refresh_height_columns_in(&mut self, region: VoxelBox) {
        if region.is_empty() {
            return;
        }
        let mut columns = Vec::with_capacity(
            (region.max.x - region.min.x).unsigned_abs() as usize
                * (region.max.z - region.min.z).unsigned_abs() as usize,
        );
        let mut z = region.min.z;
        while z < region.max.z {
            let mut x = region.min.x;
            while x < region.max.x {
                columns.push(ColumnPos::new(x, z));
                x += 1;
            }
            z += 1;
        }
        self.refresh_height_columns(&columns);
    }

    /// Rescan columns whose stored max lies inside the edited Y band (clear /
    /// non-solid fill). Columns with a max above the band are untouched.
    fn refresh_height_columns_cleared_in(&mut self, region: VoxelBox) {
        let y0 = region.min.y;
        let y1 = region.max.y;
        let mut columns = Vec::new();
        let mut z = region.min.z;
        while z < region.max.z {
            let mut x = region.min.x;
            while x < region.max.x {
                let column = ColumnPos::new(x, z);
                if let Some(max) = self.height.max_solid_y_at(column) {
                    if max >= y0 && max < y1 {
                        columns.push(column);
                    }
                }
                x += 1;
            }
            z += 1;
        }
        self.refresh_height_columns(&columns);
    }

    fn refresh_height_columns(&mut self, columns: &[ColumnPos]) {
        if columns.is_empty() {
            return;
        }
        let mut groups: HashMap<(i32, i32), Vec<ColumnPos>, BrickHasher> =
            HashMap::with_hasher(BrickHasher::default());
        for &column in columns {
            let bx = column.x >> crate::BRICK_SHIFT;
            let bz = column.z >> crate::BRICK_SHIFT;
            groups.entry((bx, bz)).or_default().push(column);
        }

        // Probe each touched brick column top-down by key over the known Y
        // range (was: one pass over every brick in the world per edit).
        let mut stacks: HashMap<(i32, i32), Vec<(i32, &Brick)>, BrickHasher> =
            HashMap::with_hasher(BrickHasher::default());
        for &(bx, bz) in groups.keys() {
            let mut stack = Vec::new();
            let mut by = self.brick_y_max;
            while by >= self.brick_y_min {
                if let Some(brick) = self.bricks.get(&BrickPos::new(bx, by, bz)) {
                    stack.push((by, brick));
                }
                by -= 1;
            }
            stacks.insert((bx, bz), stack);
        }

        let mut updates: Vec<(ColumnPos, Option<i32>)> = Vec::with_capacity(columns.len());
        for (key, group) in groups {
            let stack = stacks.get(&key).map(Vec::as_slice).unwrap_or(&[]);
            for column in group {
                let max_y = scan_column_in_stack(column, stack, &self.solid);
                updates.push((column, max_y));
            }
        }
        for (column, max_y) in updates {
            self.height.set_max(column, max_y);
        }
    }

    fn scan_column_max_solid_y(&self, column: ColumnPos) -> Option<i32> {
        if self.brick_y_min > self.brick_y_max {
            return None;
        }
        let bx = column.x >> crate::BRICK_SHIFT;
        let bz = column.z >> crate::BRICK_SHIFT;
        // Probe this column's bricks top-down by key (was: filter every brick
        // in the world, which made each top-voxel removal O(world)).
        let mut stack: Vec<(i32, &Brick)> = Vec::new();
        let mut by = self.brick_y_max;
        while by >= self.brick_y_min {
            if let Some(brick) = self.bricks.get(&BrickPos::new(bx, by, bz)) {
                stack.push((by, brick));
                if let found @ Some(_) = scan_column_in_stack(column, &stack, &self.solid) {
                    return found;
                }
                stack.clear();
            }
            by -= 1;
        }
        None
    }

    /// Bulk authoring path for generators: stores `cells` as the brick at
    /// `pos` (removing it when all air), marks it dirty and updates the
    /// column heights. Much cheaper than [`write_box`](Self::write_box) for
    /// whole bricks because it skips per-voxel edits.
    pub fn insert_brick_cells(&mut self, pos: BrickPos, cells: &[BlockId; BRICK_VOXELS]) {
        let existed = self.bricks.contains_key(&pos);
        if existed {
            self.bricks.remove(&pos);
        }
        let Some(brick) = Brick::from_cells(cells) else {
            if existed {
                self.dirty.insert(pos, 0);
                self.refresh_brick_columns(pos);
            }
            return;
        };
        let revision = brick.revision();
        self.bricks.insert(pos, brick);
        self.brick_y_min = self.brick_y_min.min(pos.y);
        self.brick_y_max = self.brick_y_max.max(pos.y);
        self.dirty.insert(pos, revision);
        if existed {
            self.refresh_brick_columns(pos);
            return;
        }
        let min = pos.min_voxel();
        for lz in 0..crate::BRICK_SIZE {
            for lx in 0..crate::BRICK_SIZE {
                for ly in (0..crate::BRICK_SIZE).rev() {
                    let index = crate::voxel_index_in_brick([lx as u32, ly as u32, lz as u32]);
                    if self.solid.is_solid(cells[index]) {
                        self.height
                            .raise(ColumnPos::new(min.x + lx, min.z + lz), min.y + ly);
                        break;
                    }
                }
            }
        }
    }

    /// Bulk path for prebuilt bricks (parallel generators, cache loads):
    /// like [`insert_brick_cells`](Self::insert_brick_cells) without the
    /// per-cell encode, which callers do on worker threads.
    pub fn insert_brick(&mut self, pos: BrickPos, brick: Brick) {
        if brick.is_empty() {
            return;
        }
        let existed = self.bricks.insert(pos, brick).is_some();
        let revision = self.bricks[&pos].revision();
        self.brick_y_min = self.brick_y_min.min(pos.y);
        self.brick_y_max = self.brick_y_max.max(pos.y);
        self.dirty.insert(pos, revision);
        if existed {
            self.refresh_brick_columns(pos);
            return;
        }
        let brick = &self.bricks[&pos];
        let words = *brick.mask().words();
        let min = pos.min_voxel();
        for lz in 0..crate::BRICK_SIZE {
            for lx in 0..crate::BRICK_SIZE {
                let bit = 1u64 << (lx + 8 * lz);
                for ly in (0..crate::BRICK_SIZE).rev() {
                    if words[ly as usize] & bit == 0 {
                        continue;
                    }
                    let index = crate::voxel_index_in_brick([lx as u32, ly as u32, lz as u32]);
                    if self.solid.is_solid(brick.get(index)) {
                        self.height
                            .raise(ColumnPos::new(min.x + lx, min.z + lz), min.y + ly);
                        break;
                    }
                }
            }
        }
    }

    /// Reserves room for `additional` more bricks (bulk loads).
    pub fn reserve(&mut self, additional: usize) {
        self.bricks.reserve(additional);
    }

    /// Bulk path for streamed land (open-world chunks built on worker
    /// threads): inserts the prebuilt bricks of one brick column. A brick
    /// already at a position is merged (the new cell wins unless air).
    /// Column heights are raised once per cube column, not once per brick.
    ///
    /// Unlike [`insert_brick`](Self::insert_brick) nothing is marked dirty:
    /// the caller hands the bricks to its own upload path. Returns how many
    /// positions held no brick before.
    ///
    /// Takes a `Vec` (not an iterator) so the body is not instantiated, and
    /// left unoptimised, in a dev-profile caller.
    pub fn insert_column_bricks(&mut self, bricks: Vec<(BrickPos, Brick)>) -> u32 {
        let mut added = 0u32;
        // Highest solid cube per XZ column of the new bricks, by brick column.
        let mut tops: Option<((i32, i32), [i32; 64])> = None;
        // Top-down (callers pass Y order), so cube columns already topped by
        // a higher brick are skipped.
        for (pos, brick) in bricks.into_iter().rev() {
            if brick.is_empty() {
                continue;
            }
            self.brick_y_min = self.brick_y_min.min(pos.y);
            self.brick_y_max = self.brick_y_max.max(pos.y);
            let key = (pos.x, pos.z);
            if tops.as_ref().is_some_and(|(k, _)| *k != key) {
                let (k, t) = tops.take().expect("checked");
                self.raise_brick_column(k, &t);
            }
            match self.bricks.entry(pos) {
                Entry::Occupied(mut slot) => {
                    let old = slot.get();
                    let mut cells = [AIR; BRICK_VOXELS];
                    for (i, c) in cells.iter_mut().enumerate() {
                        let new = brick.get(i);
                        *c = if new != AIR { new } else { old.get(i) };
                    }
                    match Brick::from_cells(&cells) {
                        Some(merged) => {
                            slot.insert(merged);
                        }
                        None => {
                            slot.remove();
                        }
                    }
                    self.refresh_brick_columns(pos);
                }
                Entry::Vacant(slot) => {
                    added += 1;
                    let brick = slot.insert(brick);
                    let t = &mut tops.get_or_insert((key, [i32::MIN; 64])).1;
                    let words = *brick.mask().words();
                    let base = pos.y * BRICK_SIZE;
                    // Cube columns this brick could still raise.
                    let mut todo = 0u64;
                    for (bit, &top) in t.iter().enumerate() {
                        if top < base + BRICK_SIZE {
                            todo |= 1u64 << bit;
                        }
                    }
                    for ly in (0..8usize).rev() {
                        let mut m = words[ly] & todo;
                        while m != 0 {
                            let bit = m.trailing_zeros() as usize;
                            m &= m - 1;
                            if self.solid.is_solid(brick.get(bit + 64 * ly)) {
                                t[bit] = t[bit].max(base + ly as i32);
                                todo &= !(1u64 << bit);
                            }
                        }
                        if todo == 0 {
                            break;
                        }
                    }
                }
            }
        }
        if let Some((k, t)) = tops {
            self.raise_brick_column(k, &t);
        }
        added
    }

    /// Grows the column-height table so `additional` more brick columns fit
    /// without it rehashing (a streamed world grows it while the player
    /// drives, and doubling a table of ~10⁶ columns stalls for ~100 ms).
    /// Done by noting and clearing placeholder columns far outside any map.
    pub fn reserve_columns(&mut self, additional: usize) {
        const FAR_Z: i32 = -(1 << 28);
        let column = |k: usize| ColumnPos::new((k as i32).wrapping_mul(BRICK_SIZE), FAR_Z);
        for k in 0..additional {
            self.height.raise(column(k), 0);
        }
        for k in 0..additional {
            self.height.set_max(column(k), None);
        }
    }

    /// Stored tops of brick column `(bx, bz)` (`None` per cube column where
    /// no solid stands; `None` overall when the column holds no solid).
    /// One hash lookup for the whole brick column: feeds the macro
    /// summaries (`voxel-stream::macros`) without a second world scan.
    pub fn brick_column_tops(&self, bx: i32, bz: i32) -> Option<[Option<i32>; 64]> {
        self.height.brick_column_tops(bx, bz)
    }

    /// True when any cube column of brick column `(bx, bz)` holds a solid.
    pub fn column_has_solids(&self, bx: i32, bz: i32) -> bool {
        (0..64).any(|bit| {
            let column = ColumnPos::new(bx * BRICK_SIZE + (bit & 7), bz * BRICK_SIZE + (bit >> 3));
            self.height.max_solid_y_at(column).is_some()
        })
    }

    fn raise_brick_column(&mut self, (bx, bz): (i32, i32), tops: &[i32; 64]) {
        self.height.raise_brick_column(bx, bz, tops);
    }

    /// Removes every brick of brick column `(bx, bz)` with Y in
    /// `by_lo..=by_hi`. Positions are appended to `removed` and the bricks
    /// themselves to `freed`, so the caller can free their memory off its
    /// thread. Nothing is marked dirty: the caller tells the GPU directly
    /// (open-world drops go to the streamer). The column's heights are
    /// settled once: only cube columns whose top lay in the range are
    /// rescanned, and only against the bricks below it. Returns the bricks
    /// removed.
    pub fn remove_column_bricks(
        &mut self,
        bx: i32,
        bz: i32,
        by_lo: i32,
        by_hi: i32,
        removed: &mut Vec<BrickPos>,
        freed: &mut Vec<Brick>,
    ) -> usize {
        let mut n = 0;
        for by in by_lo..=by_hi {
            let pos = BrickPos::new(bx, by, bz);
            if let Some(brick) = self.bricks.remove(&pos) {
                freed.push(brick);
                removed.push(pos);
                n += 1;
            }
        }
        if n == 0 {
            return 0;
        }
        let (y_lo, y_hi) = (by_lo * BRICK_SIZE, by_hi * BRICK_SIZE + BRICK_SIZE - 1);
        // One height-map lookup for the whole brick column (64 cube columns).
        let Some(tops) = self.height.brick_column_tops(bx, bz) else {
            return n;
        };
        let mut stack: Option<Vec<(i32, &Brick)>> = None;
        let mut updates: Vec<(usize, Option<i32>)> = Vec::new();
        for bit in 0..64 {
            let column = ColumnPos::new(bx * BRICK_SIZE + (bit & 7), bz * BRICK_SIZE + (bit >> 3));
            let Some(max) = tops[bit as usize] else {
                continue;
            };
            if max < y_lo || max > y_hi {
                continue;
            }
            // The top was removed and nothing solid sits above the range
            // (it would be the top): the new top is below it.
            let stack = stack.get_or_insert_with(|| {
                let mut s = Vec::new();
                let mut by = by_lo - 1;
                while by >= self.brick_y_min {
                    if let Some(brick) = self.bricks.get(&BrickPos::new(bx, by, bz)) {
                        s.push((by, brick));
                    }
                    by -= 1;
                }
                s
            });
            let max_y = if stack.is_empty() {
                None
            } else {
                scan_column_in_stack(column, stack, &self.solid)
            };
            updates.push((bit as usize, max_y));
        }
        self.height.set_brick_column(bx, bz, &updates);
        n
    }

    fn refresh_brick_columns(&mut self, pos: BrickPos) {
        let min = pos.min_voxel();
        let mut columns = Vec::with_capacity(64);
        for lz in 0..crate::BRICK_SIZE {
            for lx in 0..crate::BRICK_SIZE {
                columns.push(ColumnPos::new(min.x + lx, min.z + lz));
            }
        }
        self.refresh_height_columns(&columns);
    }
}

/// Scans a pre-sorted (high→low brick Y) stack for the highest solid in `column`.
fn scan_column_in_stack(
    column: ColumnPos,
    stack: &[(i32, &Brick)],
    solid: &SolidTable,
) -> Option<i32> {
    let lx = (column.x & (BRICK_SIZE - 1)) as usize;
    let lz = (column.z & (BRICK_SIZE - 1)) as usize;
    let bit = lx + 8 * lz;
    let bit_mask = 1u64 << bit;

    for &(brick_y, brick) in stack {
        let words = brick.mask().words();
        for local_y in (0..8usize).rev() {
            if words[local_y] & bit_mask == 0 {
                continue;
            }
            let index = bit + 64 * local_y;
            let id = brick.get(index);
            if solid.is_solid(id) {
                return Some(brick_y * BRICK_SIZE + local_y as i32);
            }
        }
    }
    None
}

fn brick_in_chunk(chunk: ChunkPos, local: [u32; 3]) -> BrickPos {
    let min = chunk.min_brick();
    BrickPos::new(
        min.x + local[0] as i32,
        min.y + local[1] as i32,
        min.z + local[2] as i32,
    )
}

fn volume_of(lo: [u32; 3], hi: [u32; 3]) -> u64 {
    (hi[0] - lo[0]) as u64 * (hi[1] - lo[1]) as u64 * (hi[2] - lo[2]) as u64
}

fn for_each_local_in(lo: [u32; 3], hi: [u32; 3], f: impl FnMut([u32; 3])) {
    crate::coords::for_each_local(lo, hi, f);
}

/// Advances `chunk` through the inclusive range `min..=max` in X-fast, then
/// Z, then Y order. Returns false when the walk is finished.
fn advance_chunk(chunk: &mut ChunkPos, min: ChunkPos, max: ChunkPos) -> bool {
    if chunk.x < max.x {
        chunk.x += 1;
        return true;
    }
    chunk.x = min.x;
    if chunk.z < max.z {
        chunk.z += 1;
        return true;
    }
    chunk.z = min.z;
    if chunk.y < max.y {
        chunk.y += 1;
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brick::BrickEncoding;
    use crate::coords::{CHUNK_SIZE, meters_to_voxels};

    #[test]
    fn insert_brick_cells_matches_per_voxel_writes() {
        let mut cells = [AIR; BRICK_VOXELS];
        for (i, c) in cells.iter_mut().enumerate() {
            let [x, y, z] = crate::voxel_local_in_brick(i);
            if y <= (x + z) % 5 {
                *c = 1 + (i % 3) as BlockId;
            }
        }
        let pos = BrickPos::new(2, -1, 3);
        let mut bulk = BrickMap::new();
        bulk.insert_brick_cells(pos, &cells);
        let mut slow = BrickMap::new();
        for (i, &c) in cells.iter().enumerate() {
            slow.set(pos.voxel_at(i), c);
        }
        for i in 0..BRICK_VOXELS {
            assert_eq!(bulk.get(pos.voxel_at(i)), slow.get(pos.voxel_at(i)));
        }
        let min = pos.min_voxel();
        for z in 0..8 {
            for x in 0..8 {
                assert_eq!(
                    bulk.max_solid_y(min.x + x, min.z + z),
                    slow.max_solid_y(min.x + x, min.z + z)
                );
            }
        }
        assert_eq!(bulk.dirty_count(), 1);
        // Replacing with all-air removes the brick and clears the heights.
        bulk.insert_brick_cells(pos, &[AIR; BRICK_VOXELS]);
        assert!(bulk.is_brick_empty(pos));
        assert_eq!(bulk.max_solid_y(min.x, min.z), None);
    }

    #[test]
    fn removing_a_column_top_rescans_down_to_lower_bricks() {
        let mut map = BrickMap::new();
        map.set(VoxelPos::new(1, -20, 1), 1);
        map.set(VoxelPos::new(1, 30, 1), 1);
        map.set(VoxelPos::new(1, 30, 1), AIR);
        assert_eq!(map.max_solid_y(1, 1), Some(-20));
        map.set(VoxelPos::new(1, -20, 1), AIR);
        assert_eq!(map.max_solid_y(1, 1), None);
    }

    #[test]
    fn read_write_single_voxel() {
        let mut map = BrickMap::new();
        assert_eq!(map.get(VoxelPos::new(0, 0, 0)), AIR);
        assert_eq!(map.set(VoxelPos::new(0, 0, 0), 1), AIR);
        assert_eq!(map.get(VoxelPos::new(0, 0, 0)), 1);
        assert_eq!(map.brick_count(), 1);
        assert_eq!(map.set(VoxelPos::new(0, 0, 0), 1), 1); // no-op
        assert_eq!(map.dirty_count(), 1);
        assert_eq!(map.set(VoxelPos::new(0, 0, 0), AIR), 1);
        assert_eq!(map.brick_count(), 0);
        let dirty = map.drain_dirty();
        assert_eq!(dirty.len(), 1);
        assert_eq!(dirty[0].revision, 0);
        assert!(map.drain_dirty().is_empty());
    }

    #[test]
    fn edits_across_brick_boundaries() {
        let mut map = BrickMap::new();
        let region = VoxelBox::new(VoxelPos::new(-2, -2, -2), VoxelPos::new(10, 1, 1));
        assert_eq!(map.fill(region, 5).unwrap(), 12 * 3 * 3);
        // Spans bricks (-1,-1,-1) through (1,0,0) on x; y/z one brick each side of 0.
        assert!(map.brick_count() >= 2);
        assert_eq!(map.get(VoxelPos::new(-2, -2, -2)), 5);
        assert_eq!(map.get(VoxelPos::new(9, 0, 0)), 5);
        assert_eq!(map.get(VoxelPos::new(10, 0, 0)), AIR);
        assert_eq!(map.get(VoxelPos::new(7, -2, -2)), 5);
        assert_eq!(map.get(VoxelPos::new(8, -2, -2)), 5);

        let dirty = map.drain_dirty();
        assert!(!dirty.is_empty());
        assert!(dirty.iter().all(|d| d.revision != 0));
    }

    #[test]
    fn negative_coordinates_round_trip() {
        let mut map = BrickMap::new();
        let positions = [
            VoxelPos::new(-1, -1, -1),
            VoxelPos::new(-8, 0, 8),
            VoxelPos::new(-129, 64, -128),
            VoxelPos::new(-1_000_000, -40, 1_000_000),
        ];
        for (n, pos) in positions.iter().enumerate() {
            map.set(*pos, (n as BlockId) + 1);
        }
        for (n, pos) in positions.iter().enumerate() {
            assert_eq!(map.get(*pos), (n as BlockId) + 1);
            assert!(map.is_solid_at(*pos));
        }
        // Neighbour of the first voxel, same brick, still air.
        assert_eq!(map.get(VoxelPos::new(-2, -1, -1)), AIR);
        assert!(!map.is_solid_at(VoxelPos::new(-2, -1, -1)));
        assert_eq!(
            map.brick(VoxelPos::new(-1, -1, -1).brick())
                .unwrap()
                .encoding(),
            BrickEncoding::Palette
        );
    }

    #[test]
    fn write_box_and_read_box_match() {
        let mut map = BrickMap::new();
        let region = VoxelBox::new(VoxelPos::new(-4, 2, 5), VoxelPos::new(12, 6, 9));
        let ids: Vec<BlockId> = (0..region.volume() as u16).map(|i| (i % 7) + 1).collect();
        assert_eq!(map.write_box(region, &ids).unwrap(), region.volume());
        assert_eq!(map.read_box(region), ids);
        // Second write of the same data changes nothing.
        assert_eq!(map.write_box(region, &ids).unwrap(), 0);
    }

    #[test]
    fn fill_clears_and_marks_removed() {
        let mut map = BrickMap::new();
        let region = VoxelBox::from_min_size(VoxelPos::new(0, 0, 0), [16, 8, 8]);
        map.fill(region, 3).unwrap();
        assert_eq!(map.brick_count(), 2);
        map.drain_dirty();
        map.fill(region, AIR).unwrap();
        assert_eq!(map.brick_count(), 0);
        let dirty = map.drain_dirty();
        assert_eq!(dirty.len(), 2);
        assert!(dirty.iter().all(|d| d.revision == 0));
    }

    #[test]
    fn solid_queries_point_and_box() {
        let mut map = BrickMap::new();
        map.set(VoxelPos::new(0, 0, 0), 1);
        map.set(VoxelPos::new(2, 0, 0), 1);
        assert!(map.is_solid_at(VoxelPos::new(0, 0, 0)));
        assert!(!map.is_solid_at(VoxelPos::new(1, 0, 0)));

        // Box resting exactly on top of y=1 does not overlap voxel y=0.
        let above = Aabb::new([0.0, 1.0, 0.0], [1.0, 2.0, 1.0]);
        assert!(!map.box_hits_solid(above));
        // Box that dips into the voxel does.
        let into = Aabb::new([0.0, 0.5, 0.0], [1.0, 1.5, 1.0]);
        assert!(map.box_hits_solid(into));
        // Empty / inverted.
        assert!(!map.box_hits_solid(Aabb::new([0.0; 3], [0.0; 3])));
        // Player-scale capsule footprint around a block.
        let player = Aabb::from_center_half_extents(
            [0.5, meters_to_voxels(0.85), 0.5],
            [
                meters_to_voxels(0.35),
                meters_to_voxels(0.85),
                meters_to_voxels(0.35),
            ],
        );
        assert!(map.box_hits_solid(player));
    }

    #[test]
    fn solid_table_can_ignore_non_solid_ids() {
        let mut solid = SolidTable::all_non_air();
        solid.set_solid(20, false); // crop_gold-like
        let mut map = BrickMap::with_solid(solid);
        map.set(VoxelPos::new(0, 0, 0), 20);
        map.set(VoxelPos::new(1, 0, 0), 1);
        assert!(!map.is_solid_at(VoxelPos::new(0, 0, 0)));
        assert!(map.is_solid_at(VoxelPos::new(1, 0, 0)));
        assert!(map.box_hits_solid(Aabb::new([0.0, 0.0, 0.0], [2.0, 1.0, 1.0])));
        assert!(!map.box_hits_solid(Aabb::new([0.0, 0.0, 0.0], [1.0, 1.0, 1.0])));
    }

    #[test]
    fn uniform_brick_is_cheap() {
        let mut map = BrickMap::new();
        let region = VoxelBox::from_min_size(VoxelPos::new(0, 0, 0), [8, 8, 8]);
        map.fill(region, 9).unwrap();
        let brick = map.brick(BrickPos::new(0, 0, 0)).unwrap();
        assert_eq!(brick.encoding(), BrickEncoding::Constant);
        assert_eq!(brick.payload_bytes(), 0);
        assert_eq!(map.payload_bytes(), 0);
    }

    #[test]
    fn fill_rejects_absurd_boxes() {
        let mut map = BrickMap::new();
        // 2e6 chunks along X alone.
        let region = VoxelBox::new(
            VoxelPos::new(0, 0, 0),
            VoxelPos::new(CHUNK_SIZE.saturating_mul(2_000_000), 1, 1),
        );
        match map.fill(region, 1) {
            Err(EditError::BoxTooLarge { chunks }) => assert!(chunks > MAX_CHUNKS_PER_EDIT),
            other => panic!("expected BoxTooLarge, got {other:?}"),
        }
    }

    #[test]
    fn height_map_tracks_single_column_writes() {
        let mut map = BrickMap::new();
        assert_eq!(map.max_solid_y(0, 0), None);

        map.set(VoxelPos::new(0, 2, 0), 1);
        assert_eq!(map.max_solid_y(0, 0), Some(2));

        map.set(VoxelPos::new(0, 5, 0), 1);
        assert_eq!(map.max_solid_y(0, 0), Some(5));

        map.set(VoxelPos::new(0, 1, 0), 1);
        assert_eq!(map.max_solid_y(0, 0), Some(5));

        // Clear below the max — sample stays.
        map.set(VoxelPos::new(0, 2, 0), AIR);
        assert_eq!(map.max_solid_y(0, 0), Some(5));

        // Clear the max — falls back to the next solid.
        map.set(VoxelPos::new(0, 5, 0), AIR);
        assert_eq!(map.max_solid_y(0, 0), Some(1));

        map.set(VoxelPos::new(0, 1, 0), AIR);
        assert_eq!(map.max_solid_y(0, 0), None);
        assert_eq!(map.height_map().column_count(), 0);
    }

    #[test]
    fn height_map_bulk_fill_updates_many_columns() {
        let mut map = BrickMap::new();
        let region = VoxelBox::from_min_size(VoxelPos::new(-4, 0, -4), [8, 3, 8]);
        map.fill(region, 4).unwrap();
        assert_eq!(map.height_map().column_count(), 64);
        for z in -4..4 {
            for x in -4..4 {
                assert_eq!(map.max_solid_y(x, z), Some(2), "column ({x},{z})");
            }
        }

        // Raise a subset of columns.
        let raised = VoxelBox::from_min_size(VoxelPos::new(-2, 3, -2), [4, 5, 4]);
        map.fill(raised, 4).unwrap();
        for z in -2..2 {
            for x in -2..2 {
                assert_eq!(map.max_solid_y(x, z), Some(7), "raised ({x},{z})");
            }
        }
        assert_eq!(map.max_solid_y(-4, -4), Some(2));
        assert_eq!(map.max_solid_y(3, 3), Some(2));

        // Clear the tall block — those columns fall back to the slab.
        map.fill(raised, AIR).unwrap();
        for z in -2..2 {
            for x in -2..2 {
                assert_eq!(map.max_solid_y(x, z), Some(2), "after clear ({x},{z})");
            }
        }

        // Clear everything.
        map.fill(region, AIR).unwrap();
        assert_eq!(map.height_map().column_count(), 0);
        assert_eq!(map.max_solid_y(0, 0), None);
    }

    #[test]
    fn height_map_respects_non_solid_ids() {
        let mut solid = SolidTable::all_non_air();
        solid.set_solid(20, false);
        let mut map = BrickMap::with_solid(solid);
        map.set(VoxelPos::new(0, 4, 0), 20);
        assert_eq!(map.max_solid_y(0, 0), None);
        map.set(VoxelPos::new(0, 2, 0), 1);
        assert_eq!(map.max_solid_y(0, 0), Some(2));
        map.set(VoxelPos::new(0, 6, 0), 20);
        assert_eq!(map.max_solid_y(0, 0), Some(2));

        // Reclassifying 20 as solid rebuilds columns.
        let mut solid = SolidTable::all_non_air();
        map.set_solid_table(solid.clone());
        assert_eq!(map.max_solid_y(0, 0), Some(6));
        solid.set_solid(20, false);
        map.set_solid_table(solid);
        assert_eq!(map.max_solid_y(0, 0), Some(2));
    }

    /// Bricks of a small column scene: ground, a post, a non-solid cap.
    fn column_scene() -> Vec<(BrickPos, Brick)> {
        let mut src = BrickMap::new();
        let mut solid = SolidTable::all_non_air();
        solid.set_solid(20, false);
        src.set_solid_table(solid);
        src.fill(
            VoxelBox::new(VoxelPos::new(0, -8, 0), VoxelPos::new(16, 5, 16)),
            3,
        )
        .unwrap();
        src.fill(
            VoxelBox::new(VoxelPos::new(2, 5, 2), VoxelPos::new(4, 30, 4)),
            4,
        )
        .unwrap();
        src.set(VoxelPos::new(3, 30, 3), 20);
        let mut v: Vec<_> = src.iter_bricks().map(|(p, b)| (p, b.clone())).collect();
        v.sort_by_key(|(p, _)| (p.z, p.x, p.y));
        v
    }

    fn heights(map: &BrickMap) -> Vec<(ColumnPos, i32)> {
        let mut h: Vec<_> = map.height_map().iter().collect();
        h.sort_by_key(|(c, y)| (c.x, c.z, *y));
        h
    }

    #[test]
    fn bulk_column_insert_matches_insert_brick() {
        let mut solid = SolidTable::all_non_air();
        solid.set_solid(20, false);
        let mut a = BrickMap::with_solid(solid.clone());
        let mut b = BrickMap::with_solid(solid);
        // A brick already there is merged (new cells win unless air).
        a.set(VoxelPos::new(1, 1, 1), 9);
        a.set(VoxelPos::new(1, 7, 1), 9);
        b.set(VoxelPos::new(1, 1, 1), 9);
        b.set(VoxelPos::new(1, 7, 1), 9);
        let _ = a.drain_dirty();
        let _ = b.drain_dirty();
        let bricks = column_scene();
        for (pos, brick) in bricks.clone() {
            match a.brick(pos) {
                Some(old) => {
                    let mut cells = [AIR; BRICK_VOXELS];
                    for (i, c) in cells.iter_mut().enumerate() {
                        let new = brick.get(i);
                        *c = if new != AIR { new } else { old.get(i) };
                    }
                    a.insert_brick_cells(pos, &cells);
                }
                None => a.insert_brick(pos, brick),
            }
        }
        let added = b.insert_column_bricks(bricks.clone());
        assert_eq!(added as usize, bricks.len() - 1);
        assert_eq!(b.dirty_count(), 0, "bulk insert marks nothing dirty");
        assert_eq!(a.brick_count(), b.brick_count());
        for (pos, brick) in a.iter_bricks() {
            let other = b.brick(pos).expect("same bricks");
            assert!((0..BRICK_VOXELS).all(|i| brick.get(i) == other.get(i)));
        }
        assert_eq!(heights(&a), heights(&b));
    }

    #[test]
    fn column_remove_frees_bricks_and_settles_heights() {
        let mut map = BrickMap::new();
        map.insert_column_bricks(column_scene());
        // A brick below the removed range stays.
        map.fill(
            VoxelBox::new(VoxelPos::new(0, -24, 0), VoxelPos::new(8, -20, 8)),
            5,
        )
        .unwrap();
        let _ = map.drain_dirty();
        let mut reference = map.clone();
        let mut removed = Vec::new();
        let mut freed = Vec::new();
        let mut n = 0;
        for (bx, bz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            n += map.remove_column_bricks(bx, bz, -1, 4, &mut removed, &mut freed);
        }
        assert_eq!(n, removed.len());
        assert_eq!(n, freed.len());
        // Reference: the old all-air path.
        for &pos in &removed {
            reference.insert_brick_cells(pos, &[AIR; BRICK_VOXELS]);
        }
        assert_eq!(map.brick_count(), reference.brick_count());
        assert!(removed.iter().all(|&p| map.brick(p).is_none()));
        assert_eq!(heights(&map), heights(&reference));
        assert_eq!(map.max_solid_y(0, 0), Some(-21));
        assert_eq!(map.max_solid_y(12, 12), None);
        // The caller reports removals itself: no dirty marks.
        assert!(map.drain_dirty().is_empty());
    }
}
