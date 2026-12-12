//! One 8³ brick: occupancy mask, local palette and cell storage.
//!
//! # Memory layout (payload only; excludes `Box`/`Arc` allocator headers)
//!
//! | Encoding | On-heap payload | Notes |
//! |---|---|---|
//! | [`BrickEncoding::Constant`] | **0 B** | Id + mask live in the brick header |
//! | [`BrickEncoding::Palette`] | **544 B** | 512 × u8 indices + 16 × u16 palette |
//! | [`BrickEncoding::Raw`] | **1024 B** | 512 × u16 block ids |
//!
//! The brick header itself (encoding, revision, mask, enum discriminant) is
//! about **24 B** on a 64-bit target before the world map's pointer. Empty
//! bricks are never stored: the world map simply has no entry. A uniform
//! solid brick is Constant. The Stage 1 default for mixed bricks is Palette
//! (up to 16 distinct ids including air).
//!
//! # Mask bit order
//!
//! Bit `index` of the mask is word `index >> 6`, bit `index & 63`. The
//! `index` is [`voxel_index_in_brick`](crate::voxel_index_in_brick): one
//! word is one horizontal (XZ) layer, bits east-fast then north.

use std::hash::{Hash, Hasher};

use voxel_blocks::{AIR, BlockId};

use crate::coords::{BRICK_SIZE, BRICK_VOXELS, box_mask, for_each_local, voxel_index_in_brick};

/// How a brick stores its 512 cell ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum BrickEncoding {
    /// Every cell is the same non-air id.
    Constant = 0,
    /// Local palette of ≤ 16 ids; each cell is a `u8` index into it.
    Palette = 1,
    /// Each cell is a raw `u16` block id.
    Raw = 2,
}

/// 512-bit occupancy: bit set ⇒ cell is not air.
///
/// Layout matches the brick linear order: word `y` holds the XZ layer at
/// local height `y`. See the [module docs](self).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct BrickMask([u64; 8]);

impl BrickMask {
    pub const EMPTY: Self = Self([0; 8]);
    pub const FULL: Self = Self([u64::MAX; 8]);

    pub const fn words(&self) -> &[u64; 8] {
        &self.0
    }

    pub const fn from_words(words: [u64; 8]) -> Self {
        Self(words)
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        let w = self.0;
        w[0] | w[1] | w[2] | w[3] | w[4] | w[5] | w[6] | w[7] == 0
    }

    #[inline]
    pub const fn is_full(&self) -> bool {
        let w = self.0;
        w[0] & w[1] & w[2] & w[3] & w[4] & w[5] & w[6] & w[7] == u64::MAX
    }

    #[inline]
    pub const fn get(&self, index: usize) -> bool {
        self.0[index >> 6] >> (index & 63) & 1 == 1
    }

    #[inline]
    pub fn set(&mut self, index: usize, occupied: bool) {
        let bit = 1u64 << (index & 63);
        if occupied {
            self.0[index >> 6] |= bit;
        } else {
            self.0[index >> 6] &= !bit;
        }
    }

    /// Number of non-air cells.
    pub const fn count_ones(&self) -> u32 {
        let w = self.0;
        w[0].count_ones()
            + w[1].count_ones()
            + w[2].count_ones()
            + w[3].count_ones()
            + w[4].count_ones()
            + w[5].count_ones()
            + w[6].count_ones()
            + w[7].count_ones()
    }

    pub const fn and(self, other: Self) -> Self {
        Self([
            self.0[0] & other.0[0],
            self.0[1] & other.0[1],
            self.0[2] & other.0[2],
            self.0[3] & other.0[3],
            self.0[4] & other.0[4],
            self.0[5] & other.0[5],
            self.0[6] & other.0[6],
            self.0[7] & other.0[7],
        ])
    }

    pub const fn or(self, other: Self) -> Self {
        Self([
            self.0[0] | other.0[0],
            self.0[1] | other.0[1],
            self.0[2] | other.0[2],
            self.0[3] | other.0[3],
            self.0[4] | other.0[4],
            self.0[5] | other.0[5],
            self.0[6] | other.0[6],
            self.0[7] | other.0[7],
        ])
    }

    pub const fn intersects(&self, other: &Self) -> bool {
        !self.and(*other).is_empty()
    }
}

impl std::fmt::Debug for BrickMask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("BrickMask")
            .field(&format_args!("{} ones", self.count_ones()))
            .finish()
    }
}

#[derive(Clone)]
enum Storage {
    Constant(BlockId),
    Palette {
        palette: [BlockId; 16],
        len: u8,
        cells: Box<[u8; BRICK_VOXELS]>,
    },
    Raw(Box<[BlockId; BRICK_VOXELS]>),
}

/// One 8³ brick of block ids with an occupancy mask and a revision counter.
///
/// Revisions start at 1 for a freshly allocated brick and tick on every edit
/// that changes a cell. GPU upload (WP-E05) compares revisions to decide
/// what to re-upload; empty bricks are dropped from the map instead.
#[derive(Clone)]
pub struct Brick {
    revision: u32,
    mask: BrickMask,
    storage: Storage,
}

impl PartialEq for Brick {
    fn eq(&self, other: &Self) -> bool {
        self.revision == other.revision
            && self.mask == other.mask
            && match (&self.storage, &other.storage) {
                (Storage::Constant(a), Storage::Constant(b)) => a == b,
                (
                    Storage::Palette {
                        palette: pa,
                        len: la,
                        cells: ca,
                    },
                    Storage::Palette {
                        palette: pb,
                        len: lb,
                        cells: cb,
                    },
                ) => la == lb && pa[..*la as usize] == pb[..*lb as usize] && ca == cb,
                (Storage::Raw(a), Storage::Raw(b)) => a == b,
                _ => false,
            }
    }
}

impl Eq for Brick {}

impl Hash for Brick {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.revision.hash(state);
        self.mask.hash(state);
        self.encoding().hash(state);
        match &self.storage {
            Storage::Constant(id) => id.hash(state),
            Storage::Palette {
                palette,
                len,
                cells,
            } => {
                len.hash(state);
                palette[..*len as usize].hash(state);
                cells.hash(state);
            }
            Storage::Raw(cells) => cells.hash(state),
        }
    }
}

impl std::fmt::Debug for Brick {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Brick")
            .field("encoding", &self.encoding())
            .field("revision", &self.revision)
            .field("occupied", &self.mask.count_ones())
            .finish_non_exhaustive()
    }
}

impl Brick {
    /// A brick whose every cell is `id`. `id` must not be air — empty space
    /// is represented by the absence of a brick.
    pub fn constant(id: BlockId) -> Self {
        debug_assert!(id != AIR);
        Self {
            revision: 1,
            mask: BrickMask::FULL,
            storage: Storage::Constant(id),
        }
    }

    /// Builds a brick from 512 cell ids in brick linear order. Returns
    /// `None` when every cell is air.
    pub fn from_cells(cells: &[BlockId; BRICK_VOXELS]) -> Option<Self> {
        let (mask, storage) = encode(cells)?;
        Some(Self {
            revision: 1,
            mask,
            storage,
        })
    }

    pub const fn encoding(&self) -> BrickEncoding {
        match self.storage {
            Storage::Constant(_) => BrickEncoding::Constant,
            Storage::Palette { .. } => BrickEncoding::Palette,
            Storage::Raw(_) => BrickEncoding::Raw,
        }
    }

    pub const fn revision(&self) -> u32 {
        self.revision
    }

    pub const fn mask(&self) -> &BrickMask {
        &self.mask
    }

    /// True when every cell is non-air and the same id (Constant encoding).
    pub const fn is_uniform(&self) -> bool {
        matches!(self.storage, Storage::Constant(_))
    }

    /// The fill id when Constant, otherwise `None`.
    pub const fn constant_id(&self) -> Option<BlockId> {
        match self.storage {
            Storage::Constant(id) => Some(id),
            _ => None,
        }
    }

    /// Local palette (empty when not Palette).
    pub fn palette(&self) -> &[BlockId] {
        match &self.storage {
            Storage::Palette { palette, len, .. } => &palette[..*len as usize],
            _ => &[],
        }
    }

    /// Palette indices, one per cell (empty when not Palette).
    pub fn cells_u8(&self) -> Option<&[u8; BRICK_VOXELS]> {
        match &self.storage {
            Storage::Palette { cells, .. } => Some(cells),
            _ => None,
        }
    }

    /// Raw cell ids (only when Raw). Prefer [`get`] / [`copy_cells`].
    pub fn cells_u16(&self) -> Option<&[BlockId; BRICK_VOXELS]> {
        match &self.storage {
            Storage::Raw(cells) => Some(cells),
            _ => None,
        }
    }

    /// Reads one cell by its brick-local index (`0..512`).
    #[inline]
    pub fn get(&self, index: usize) -> BlockId {
        debug_assert!(index < BRICK_VOXELS);
        match &self.storage {
            Storage::Constant(id) => *id,
            Storage::Palette { palette, cells, .. } => palette[cells[index] as usize],
            Storage::Raw(cells) => cells[index],
        }
    }

    /// Writes all 512 cell ids in brick linear order into `out`.
    pub fn copy_cells(&self, out: &mut [BlockId; BRICK_VOXELS]) {
        match &self.storage {
            Storage::Constant(id) => out.fill(*id),
            Storage::Palette { palette, cells, .. } => {
                for (dst, &slot) in out.iter_mut().zip(cells.iter()) {
                    *dst = palette[slot as usize];
                }
            }
            Storage::Raw(cells) => out.copy_from_slice(&**cells),
        }
    }

    /// On-heap payload bytes (see the [module docs](self)). Used for the
    /// working-set estimate in ENGINE.md.
    pub fn payload_bytes(&self) -> usize {
        match self.storage {
            Storage::Constant(_) => 0,
            Storage::Palette { .. } => BRICK_VOXELS + 32,
            Storage::Raw(_) => BRICK_VOXELS * 2,
        }
    }

    /// Appends a compact, versionless byte form (world cache files). The
    /// revision is not stored: a loaded brick starts at revision 1.
    pub fn write_bytes(&self, out: &mut Vec<u8>) {
        match &self.storage {
            Storage::Constant(id) => {
                out.push(BrickEncoding::Constant as u8);
                out.extend_from_slice(&id.to_le_bytes());
            }
            Storage::Palette {
                palette,
                len,
                cells,
            } => {
                out.push(BrickEncoding::Palette as u8);
                out.push(*len);
                for id in &palette[..*len as usize] {
                    out.extend_from_slice(&id.to_le_bytes());
                }
                for w in self.mask.words() {
                    out.extend_from_slice(&w.to_le_bytes());
                }
                out.extend_from_slice(&cells[..]);
            }
            Storage::Raw(cells) => {
                out.push(BrickEncoding::Raw as u8);
                for w in self.mask.words() {
                    out.extend_from_slice(&w.to_le_bytes());
                }
                for id in cells.iter() {
                    out.extend_from_slice(&id.to_le_bytes());
                }
            }
        }
    }

    /// Reads one brick written by [`Self::write_bytes`]; returns it and the
    /// bytes consumed. `None` on truncated or malformed input.
    pub fn read_bytes(data: &[u8]) -> Option<(Self, usize)> {
        let tag = *data.first()?;
        let u16_at = |i: usize| -> Option<u16> {
            Some(u16::from_le_bytes([*data.get(i)?, *data.get(i + 1)?]))
        };
        let mask_at = |i: usize| -> Option<BrickMask> {
            let bytes = data.get(i..i + 64)?;
            let mut words = [0u64; 8];
            for (k, w) in words.iter_mut().enumerate() {
                *w = u64::from_le_bytes(bytes[k * 8..k * 8 + 8].try_into().ok()?);
            }
            Some(BrickMask::from_words(words))
        };
        match tag {
            0 => {
                let id = u16_at(1)?;
                if id == AIR {
                    return None;
                }
                Some((Self::constant(id), 3))
            }
            1 => {
                let len = *data.get(1)?;
                if len == 0 || len > 16 {
                    return None;
                }
                let mut palette = [AIR; 16];
                let mut at = 2;
                for slot in palette.iter_mut().take(len as usize) {
                    *slot = u16_at(at)?;
                    at += 2;
                }
                let mask = mask_at(at)?;
                at += 64;
                let src = data.get(at..at + BRICK_VOXELS)?;
                if src.iter().any(|&c| c >= len) || mask.is_empty() {
                    return None;
                }
                let mut cells = Box::new([0u8; BRICK_VOXELS]);
                cells.copy_from_slice(src);
                at += BRICK_VOXELS;
                Some((
                    Self {
                        revision: 1,
                        mask,
                        storage: Storage::Palette {
                            palette,
                            len,
                            cells,
                        },
                    },
                    at,
                ))
            }
            2 => {
                let mask = mask_at(1)?;
                let mut at = 65;
                let src = data.get(at..at + BRICK_VOXELS * 2)?;
                if mask.is_empty() {
                    return None;
                }
                let mut cells = Box::new([AIR; BRICK_VOXELS]);
                for (i, c) in cells.iter_mut().enumerate() {
                    *c = u16::from_le_bytes([src[i * 2], src[i * 2 + 1]]);
                }
                at += BRICK_VOXELS * 2;
                Some((
                    Self {
                        revision: 1,
                        mask,
                        storage: Storage::Raw(cells),
                    },
                    at,
                ))
            }
            _ => None,
        }
    }

    /// True when the brick holds no non-air cells and should be dropped.
    pub const fn is_empty(&self) -> bool {
        self.mask.is_empty()
    }

    /// Sets one cell. Returns the previous id. Does **not** tick the
    /// revision when the value is unchanged. After a write that clears the
    /// last non-air cell the brick is empty — callers must drop it.
    pub fn set(&mut self, index: usize, id: BlockId) -> BlockId {
        debug_assert!(index < BRICK_VOXELS);
        let previous = self.get(index);
        if previous == id {
            return previous;
        }
        self.write(index, id);
        self.revision = self.revision.wrapping_add(1);
        previous
    }

    /// Fills every cell of the brick-local box `lo..hi` (each `0..=8`) with
    /// `id`. Returns the number of cells whose value changed. Ticks the
    /// revision at most once.
    pub fn fill_box(&mut self, lo: [u32; 3], hi: [u32; 3], id: BlockId) -> u32 {
        if lo == [0; 3] && hi == [BRICK_SIZE as u32; 3] {
            return self.fill_all(id);
        }
        let region = BrickMask::from_words(box_mask(lo, hi));
        if id == AIR {
            if !self.mask.intersects(&region) {
                return 0;
            }
        } else if let Some(fill) = self.constant_id() {
            if fill == id && self.mask.and(region) == region {
                return 0;
            }
        }

        let mut changed = 0u32;
        for_each_local(lo, hi, |p| {
            let index = voxel_index_in_brick(p);
            if self.get(index) != id {
                self.write(index, id);
                changed += 1;
            }
        });
        if changed > 0 {
            self.revision = self.revision.wrapping_add(1);
        }
        changed
    }

    /// Fills the whole brick. Returns the number of cells that changed.
    pub fn fill_all(&mut self, id: BlockId) -> u32 {
        if id == AIR {
            let n = self.mask.count_ones();
            if n == 0 {
                return 0;
            }
            self.storage = Storage::Constant(AIR);
            self.mask = BrickMask::EMPTY;
            self.revision = self.revision.wrapping_add(1);
            return n;
        }
        if let Storage::Constant(fill) = self.storage {
            if fill == id {
                return 0;
            }
            self.storage = Storage::Constant(id);
            self.mask = BrickMask::FULL;
            self.revision = self.revision.wrapping_add(1);
            return BRICK_VOXELS as u32;
        }
        let mut changed = 0u32;
        for index in 0..BRICK_VOXELS {
            if self.get(index) != id {
                changed += 1;
            }
        }
        self.storage = Storage::Constant(id);
        self.mask = BrickMask::FULL;
        if changed > 0 {
            self.revision = self.revision.wrapping_add(1);
        }
        changed
    }

    /// Rebuilds from raw cells, ticking the revision once.
    pub(crate) fn replace_cells(&mut self, cells: &[BlockId; BRICK_VOXELS]) {
        let revision = self.revision.wrapping_add(1);
        match encode(cells) {
            Some((mask, storage)) => {
                self.mask = mask;
                self.storage = storage;
                self.revision = revision;
            }
            None => {
                self.mask = BrickMask::EMPTY;
                self.storage = Storage::Constant(AIR);
                self.revision = revision;
            }
        }
    }

    fn write(&mut self, index: usize, id: BlockId) {
        match &mut self.storage {
            Storage::Constant(fill) => {
                let fill = *fill;
                let mut palette = [AIR; 16];
                palette[0] = fill;
                let mut cells = Box::new([0u8; BRICK_VOXELS]);
                // All cells currently hold `fill` at slot 0.
                if id == fill {
                    return;
                }
                if id == AIR {
                    // Slot 1 = air.
                    palette[1] = AIR;
                    cells[index] = 1;
                    self.storage = Storage::Palette {
                        palette,
                        len: 2,
                        cells,
                    };
                    self.mask.set(index, false);
                } else {
                    palette[1] = id;
                    cells[index] = 1;
                    self.storage = Storage::Palette {
                        palette,
                        len: 2,
                        cells,
                    };
                    // mask stays full
                }
            }
            Storage::Palette {
                palette,
                len,
                cells,
            } => {
                if let Some(slot) = palette[..*len as usize].iter().position(|&p| p == id) {
                    cells[index] = slot as u8;
                    self.mask.set(index, id != AIR);
                    return;
                }
                if (*len as usize) < 16 {
                    let slot = *len;
                    palette[slot as usize] = id;
                    *len += 1;
                    cells[index] = slot;
                    self.mask.set(index, id != AIR);
                    return;
                }
                // Overflow → raw.
                let mut raw = Box::new([AIR; BRICK_VOXELS]);
                for (dst, &slot) in raw.iter_mut().zip(cells.iter()) {
                    *dst = palette[slot as usize];
                }
                raw[index] = id;
                self.mask.set(index, id != AIR);
                self.storage = Storage::Raw(raw);
            }
            Storage::Raw(cells) => {
                cells[index] = id;
                self.mask.set(index, id != AIR);
            }
        }
    }
}

fn encode(cells: &[BlockId; BRICK_VOXELS]) -> Option<(BrickMask, Storage)> {
    let mut mask = BrickMask::EMPTY;
    let mut first_non_air = None;
    let mut uniform_non_air = true;
    for (index, &id) in cells.iter().enumerate() {
        if id != AIR {
            mask.set(index, true);
            match first_non_air {
                None => first_non_air = Some(id),
                Some(prev) if prev != id => uniform_non_air = false,
                _ => {}
            }
        }
    }
    let fill = first_non_air?;
    // Constant only when every cell is the same non-air id (mask full).
    if uniform_non_air && mask.is_full() {
        return Some((BrickMask::FULL, Storage::Constant(fill)));
    }

    let mut palette = [AIR; 16];
    let mut len = 0u8;
    let mut indices = [0u8; BRICK_VOXELS];
    for (index, &id) in cells.iter().enumerate() {
        let slot = match palette[..len as usize].iter().position(|&p| p == id) {
            Some(slot) => slot as u8,
            None if (len as usize) < 16 => {
                let slot = len;
                palette[slot as usize] = id;
                len += 1;
                slot
            }
            None => {
                return Some((mask, Storage::Raw(Box::new(*cells))));
            }
        };
        indices[index] = slot;
    }
    Some((
        mask,
        Storage::Palette {
            palette,
            len,
            cells: Box::new(indices),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_round_trip_every_encoding() {
        let mut mixed = [AIR; BRICK_VOXELS];
        for (i, c) in mixed.iter_mut().enumerate() {
            *c = (i % 5) as BlockId;
        }
        let mut raw = [AIR; BRICK_VOXELS];
        for (i, c) in raw.iter_mut().enumerate() {
            *c = (i % 40) as BlockId;
        }
        for brick in [
            Brick::constant(9),
            Brick::from_cells(&mixed).unwrap(),
            Brick::from_cells(&raw).unwrap(),
        ] {
            let mut bytes = Vec::new();
            brick.write_bytes(&mut bytes);
            bytes.push(0xAB); // trailing data is left alone
            let (back, used) = Brick::read_bytes(&bytes).unwrap();
            assert_eq!(used, bytes.len() - 1);
            assert_eq!(back.encoding(), brick.encoding());
            assert_eq!(back.mask(), brick.mask());
            for i in 0..BRICK_VOXELS {
                assert_eq!(back.get(i), brick.get(i));
            }
            assert!(Brick::read_bytes(&bytes[..used - 1]).is_none());
        }
    }

    #[test]
    fn constant_brick_reads_and_expands() {
        let mut brick = Brick::constant(7);
        assert_eq!(brick.encoding(), BrickEncoding::Constant);
        assert_eq!(brick.get(0), 7);
        assert_eq!(brick.get(511), 7);
        assert!(brick.mask().is_full());
        assert_eq!(brick.revision(), 1);
        assert_eq!(brick.set(0, 7), 7);
        assert_eq!(brick.revision(), 1);
        assert_eq!(brick.set(5, AIR), 7);
        assert_eq!(brick.encoding(), BrickEncoding::Palette);
        assert_eq!(brick.get(5), AIR);
        assert_eq!(brick.get(6), 7);
        assert!(!brick.mask().get(5));
        assert!(brick.mask().get(6));
        assert_eq!(brick.revision(), 2);
        assert_eq!(brick.mask().count_ones(), 511);
    }

    #[test]
    fn from_cells_picks_encoding() {
        assert!(Brick::from_cells(&[AIR; BRICK_VOXELS]).is_none());

        let mut cells = [3u16; BRICK_VOXELS];
        let brick = Brick::from_cells(&cells).unwrap();
        assert_eq!(brick.encoding(), BrickEncoding::Constant);
        assert_eq!(brick.constant_id(), Some(3));

        cells[10] = 4;
        let brick = Brick::from_cells(&cells).unwrap();
        assert_eq!(brick.encoding(), BrickEncoding::Palette);
        assert_eq!(brick.get(0), 3);
        assert_eq!(brick.get(10), 4);

        for (i, cell) in cells.iter_mut().enumerate().take(16) {
            *cell = (i + 1) as BlockId;
        }
        cells[16] = 20;
        let brick = Brick::from_cells(&cells).unwrap();
        assert_eq!(brick.encoding(), BrickEncoding::Raw);
        assert_eq!(brick.get(16), 20);
        assert_eq!(brick.get(100), 3);
    }

    #[test]
    fn palette_overflow_promotes_on_write() {
        // 15 non-air ids + air = 16 palette slots (full).
        let mut cells = [AIR; BRICK_VOXELS];
        for (i, cell) in cells.iter_mut().enumerate().take(15) {
            *cell = (i + 1) as BlockId;
        }
        let mut brick = Brick::from_cells(&cells).unwrap();
        assert_eq!(brick.encoding(), BrickEncoding::Palette);
        assert_eq!(brick.palette().len(), 16);
        brick.set(100, 99); // 17th distinct id
        assert_eq!(brick.encoding(), BrickEncoding::Raw);
        assert_eq!(brick.get(100), 99);
        assert_eq!(brick.get(0), 1);
        assert_eq!(brick.get(200), AIR);
    }

    #[test]
    fn fill_box_and_clear() {
        let mut brick = Brick::constant(1);
        assert_eq!(brick.fill_box([2, 3, 1], [5, 4, 3], AIR), 6);
        assert_eq!(brick.mask().count_ones(), 506);
        for x in 2..5 {
            for z in 1..3 {
                let index = voxel_index_in_brick([x, 3, z]);
                assert_eq!(brick.get(index), AIR);
            }
        }
        assert_eq!(brick.fill_all(AIR), 506);
        assert!(brick.is_empty());
        assert_eq!(brick.fill_all(AIR), 0);
    }

    #[test]
    fn fill_all_uniform_swap() {
        let mut brick = Brick::constant(1);
        assert_eq!(brick.fill_all(2), BRICK_VOXELS as u32);
        assert_eq!(brick.constant_id(), Some(2));
        assert_eq!(brick.fill_all(2), 0);
        assert_eq!(brick.revision(), 2);
    }

    #[test]
    fn copy_cells_matches_get() {
        let mut cells = [AIR; BRICK_VOXELS];
        cells[0] = 1;
        cells[64] = 2;
        cells[511] = 3;
        let brick = Brick::from_cells(&cells).unwrap();
        let mut out = [AIR; BRICK_VOXELS];
        brick.copy_cells(&mut out);
        assert_eq!(out, cells);
    }

    #[test]
    fn payload_bytes_match_doc_table() {
        assert_eq!(Brick::constant(1).payload_bytes(), 0);
        let mut cells = [1u16; BRICK_VOXELS];
        cells[0] = 2;
        let p = Brick::from_cells(&cells).unwrap();
        assert_eq!(p.encoding(), BrickEncoding::Palette);
        assert_eq!(p.payload_bytes(), 544);
        for (i, cell) in cells.iter_mut().enumerate().take(16) {
            *cell = (i + 1) as BlockId;
        }
        cells[16] = 20;
        let r = Brick::from_cells(&cells).unwrap();
        assert_eq!(r.encoding(), BrickEncoding::Raw);
        assert_eq!(r.payload_bytes(), 1024);
    }
}
