//! Brick upload batch records (shared by budget queue and resident set).

use std::sync::mpsc::{self, Receiver, Sender};

use voxel_bricks::{BRICK_VOXELS, Brick, BrickMap, BrickMask, BrickPos, DirtyBrick};

use crate::limits::brick_payload_bytes;

/// One GPU-bound brick record. Cells are stored as bytes: the atlas and the
/// march shader already use 8-bit ids, and the expanded farm streams millions
/// of bricks on the CPU beside the world.
#[derive(Debug, Clone)]
pub struct GpuBrickRecord {
    pub pos: BrickPos,
    pub revision: u32,
    pub mask: BrickMask,
    /// 8-bit cells; `None` once the resident set released its CPU copy
    /// after the GPU write ([`crate::ResidentBricks::set_retain_cells`]).
    pub cells: Option<Box<[u8; BRICK_VOXELS]>>,
    /// Far-LOD colour summary ([`brick_summary`]); computed while the cells
    /// are still on the CPU so headers rebuilt later keep it.
    pub summary: [u32; 2],
}

impl GpuBrickRecord {
    pub fn from_brick(pos: BrickPos, brick: &Brick) -> Self {
        let mut cells = Box::new([0u8; BRICK_VOXELS]);
        cells_u8(brick, &mut cells);
        let mask = *brick.mask();
        Self {
            pos,
            revision: brick.revision(),
            summary: brick_summary(&mask, &cells),
            mask,
            cells: Some(cells),
        }
    }

    pub fn payload_bytes(&self) -> u64 {
        brick_payload_bytes()
    }
}

/// A brick's cell ids as bytes (the GPU atlas and the march shader use
/// 8-bit ids). Written with plain index loops: this runs for every streamed
/// brick and the crate builds unoptimised in dev, where iterator chains cost
/// several times more.
fn cells_u8(brick: &Brick, out: &mut [u8; BRICK_VOXELS]) {
    if let Some(id) = brick.constant_id() {
        debug_assert!(id < 256, "GPU atlas stores 8-bit block ids");
        out.fill(id as u8);
    } else if let Some(idx) = brick.cells_u8() {
        let mut lut = [0u8; 16];
        let palette = brick.palette();
        let mut i = 0;
        while i < palette.len() && i < 16 {
            debug_assert!(palette[i] < 256, "GPU atlas stores 8-bit block ids");
            lut[i] = palette[i] as u8;
            i += 1;
        }
        let mut i = 0;
        while i < BRICK_VOXELS {
            out[i] = lut[(idx[i] & 15) as usize];
            i += 1;
        }
    } else {
        let mut wide = [0u16; BRICK_VOXELS];
        brick.copy_cells(&mut wide);
        let mut i = 0;
        while i < BRICK_VOXELS {
            debug_assert!(wide[i] < 256, "GPU atlas stores 8-bit block ids");
            out[i] = wide[i] as u8;
            i += 1;
        }
    }
}

/// Two most common ids in `counts` and the first one's share (0–255) of
/// their combined count. `(0, 0, 0)` when nothing was counted.
fn top_two(counts: &[u16; 256]) -> (u32, u32, u32) {
    let (mut a, mut b) = (0usize, 0usize);
    let mut id = 1;
    while id < 256 {
        let c = counts[id];
        if c > counts[a] {
            b = a;
            a = id;
        } else if c > counts[b] && id != a {
            b = id;
        }
        id += 1;
    }
    let (ca, cb) = (u32::from(counts[a]), u32::from(counts[b]));
    if ca == 0 {
        return (0, 0, 0);
    }
    let b = if cb == 0 { a } else { b };
    let frac = (ca * 255 + (ca + cb) / 2) / (ca + cb).max(1);
    (a as u32, b as u32, frac.min(255))
}

/// Far-LOD colour summary of one brick, packed for the GPU header
/// (`aabb_min.w`, `aabb_max.w`). The far rings colour a whole brick (or a
/// whole column) from these instead of probing cubes:
///
/// * word 0 — what you see from **above**: the two most common topmost
///   block ids over the 64 cube columns (`a | b << 8`), `a`'s share
///   (`<< 16`) and the share of cube columns that hold anything
///   (coverage, `<< 24`; 255 = every column).
/// * word 1 — what you see from the **side**: the two most common ids of
///   the cubes among each column's top three that have air beside them
///   inside the brick (stalks, walls; not flat ground) (`a | b << 8`),
///   `a`'s share (`<< 16`) and relief (`<< 24`: 4 × that cube count,
///   capped at 255; 0 ⇒ flat, nothing to see from the side).
pub fn brick_summary(mask: &BrickMask, cells: &[u8; BRICK_VOXELS]) -> [u32; 2] {
    let words = mask.words();
    if words.iter().all(|&w| w == 0) {
        return [0, 0];
    }
    let mut top = [0u16; 256];
    let mut side = [0u16; 256];
    let mut covered = 0u32;
    let mut exposed = 0u32;
    // Cubes with air on an x/z neighbour inside the brick, per layer.
    let mut open = [0u64; 8];
    const NOT_X0: u64 = 0xFEFE_FEFE_FEFE_FEFE;
    const NOT_X7: u64 = 0x7F7F_7F7F_7F7F_7F7F;
    let mut y = 0;
    while y < 8 {
        let w = words[y];
        let solid_l = ((w << 1) & NOT_X0) | !NOT_X0; // neighbour at x-1 (edge ⇒ solid)
        let solid_r = ((w >> 1) & NOT_X7) | !NOT_X7; // neighbour at x+1
        let solid_n = (w >> 8) | (0xFFu64 << 56); // z+1
        let solid_s = (w << 8) | 0xFF; // z-1
        open[y] = w & !(solid_l & solid_r & solid_n & solid_s);
        y += 1;
    }
    // Columns holding anything (skip the rest without a per-cube walk).
    let any = words.iter().fold(0u64, |acc, &w| acc | w);
    let mut xz = 0;
    while xz < 64 {
        if (any >> xz) & 1 == 0 {
            xz += 1;
            continue;
        }
        let mut seen = 0;
        let mut y = 8;
        while y > 0 && seen < 3 {
            y -= 1;
            if (words[y] >> xz) & 1 == 0 {
                continue;
            }
            let id = cells[xz + 64 * y] as usize;
            if seen == 0 {
                top[id] += 1;
                covered += 1;
            }
            if (open[y] >> xz) & 1 == 1 {
                side[id] += 1;
                exposed += 1;
            }
            seen += 1;
        }
        xz += 1;
    }
    let (ta, tb, tf) = top_two(&top);
    let (sa, sb, sf) = top_two(&side);
    let cov = (covered * 255 + 32) / 64;
    [
        ta | tb << 8 | tf << 16 | cov << 24,
        sa | sb << 8 | sf << 16 | (exposed * 4).min(255) << 24,
    ]
}

/// Eviction steering stamped on batches by the streamer (game thread) and
/// consumed by the resident set (render thread). The render thread never
/// sees the streamer directly, so the hint rides the batch pipeline; a
/// default hint (zero focus, no window) evicts purely by distance.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EvictHint {
    /// Streamer window focus (cubes, XZ).
    pub focus: [f32; 2],
    /// Camera velocity (cubes/s, XZ): eviction prefers victims opposite it,
    /// so driving forward does not evict-then-immediately-refetch.
    pub velocity: [f32; 2],
    /// Squared window radius (cubes²): columns with distance² ≥ this are
    /// outside the streamed window and evictable (pinning in-window bricks
    /// avoids holes the streamer would not refill). `0.0`: no window info,
    /// everything is evictable.
    pub window_r2: f64,
}

/// Incremental upload batch drained from [`BrickMap`] dirty tracking.
#[derive(Debug, Default, Clone)]
pub struct BrickUploadBatch {
    pub updates: Vec<BrickGpuUpdate>,
    /// Bytes queued for HUD / perf (cell + mask payload, approximate).
    pub upload_bytes: u64,
    /// Eviction steering for the render thread (see [`EvictHint`]).
    pub hint: EvictHint,
}

impl BrickUploadBatch {
    pub fn is_empty(&self) -> bool {
        self.updates.is_empty()
    }

    pub fn brick_count(&self) -> u32 {
        self.updates.len() as u32
    }
}

/// A batch whose added bricks are still raw copies (records not built yet):
/// [`crate::BrickStreamer::take_batch_owned`] → [`crate::UploadBuilder`].
#[derive(Debug, Default, Clone)]
pub struct OwnedBatch {
    /// Removals (and any ready updates), sent before the added bricks.
    pub updates: Vec<BrickGpuUpdate>,
    pub bricks: Vec<(BrickPos, Brick)>,
    /// Eviction steering, carried through [`crate::UploadBuilder`] (see [`EvictHint`]).
    pub hint: EvictHint,
}

/// One create/update/remove.
#[derive(Debug, Clone)]
pub struct BrickGpuUpdate {
    pub pos: BrickPos,
    pub removed: bool,
    pub record: Option<GpuBrickRecord>,
}

/// Creates an unbounded sim → render channel for [`BrickUploadBatch`].
pub fn upload_channel() -> (Sender<BrickUploadBatch>, Receiver<BrickUploadBatch>) {
    mpsc::channel()
}

/// Drains the world's dirty set and builds one uncapped batch (call on the sim thread).
///
/// Prefer [`crate::UploadQueue`] for per-frame caps under edit storms.
pub fn drain_upload_batch(map: &mut BrickMap) -> BrickUploadBatch {
    let dirty = map.drain_dirty();
    build_batch_from_dirty(&dirty, map)
}

/// Bricks uploaded in one batch while streaming the expanded farm.
pub const UPLOAD_CHUNK_BRICKS: usize = 120_000;

/// Brick positions nearest `focus`, capped at `max_bricks`.
pub fn nearest_brick_positions(
    map: &BrickMap,
    focus: [f32; 3],
    max_bricks: usize,
) -> Vec<BrickPos> {
    let mut scored: Vec<(i64, BrickPos)> = map
        .iter_bricks()
        .map(|(pos, _)| {
            let c = pos.min_voxel();
            let dx = c.x as i64 + 4 - focus[0] as i64;
            let dy = c.y as i64 + 4 - focus[1] as i64;
            let dz = c.z as i64 + 4 - focus[2] as i64;
            (dx * dx + dy * dy + dz * dz, pos)
        })
        .collect();
    scored.sort_unstable_by_key(|(d, _)| *d);
    scored.truncate(max_bricks.min(scored.len()));
    scored.into_iter().map(|(_, pos)| pos).collect()
}

/// Upload records for an explicit brick list.
pub fn batch_brick_positions(map: &BrickMap, positions: &[BrickPos]) -> BrickUploadBatch {
    let mut updates = Vec::with_capacity(positions.len());
    let mut upload_bytes = 0u64;
    for &pos in positions {
        let Some(brick) = map.brick(pos) else {
            continue;
        };
        let record = GpuBrickRecord::from_brick(pos, brick);
        upload_bytes += record.payload_bytes();
        updates.push(BrickGpuUpdate {
            pos,
            removed: false,
            record: Some(record),
        });
    }
    BrickUploadBatch {
        updates,
        upload_bytes,
        hint: EvictHint::default(),
    }
}

/// Uploads the bricks nearest `focus` (cube units), capped at `max_bricks`.
///
/// The expanded farm holds more bricks than the GPU atlas; callers stream a
/// camera window and send removals when the window moves.
pub fn batch_bricks_near(
    map: &BrickMap,
    focus: [f32; 3],
    max_bricks: usize,
) -> (BrickUploadBatch, Vec<BrickPos>) {
    let kept = nearest_brick_positions(map, focus, max_bricks);
    let batch = batch_brick_positions(map, &kept);
    (batch, kept)
}

/// Diff two resident sets into one upload batch (adds + removals).
pub fn batch_residency_delta(
    map: &BrickMap,
    previous: &[BrickPos],
    next: &[BrickPos],
) -> BrickUploadBatch {
    use std::collections::HashSet;
    let prev: HashSet<BrickPos> = previous.iter().copied().collect();
    let want: HashSet<BrickPos> = next.iter().copied().collect();
    let mut updates = Vec::new();
    let mut upload_bytes = 0u64;
    for pos in prev.difference(&want) {
        updates.push(BrickGpuUpdate {
            pos: *pos,
            removed: true,
            record: None,
        });
    }
    for pos in want.difference(&prev) {
        let Some(brick) = map.brick(*pos) else {
            continue;
        };
        let record = GpuBrickRecord::from_brick(*pos, brick);
        upload_bytes += record.payload_bytes();
        updates.push(BrickGpuUpdate {
            pos: *pos,
            removed: false,
            record: Some(record),
        });
    }
    BrickUploadBatch {
        updates,
        upload_bytes,
        hint: EvictHint::default(),
    }
}

/// Uploads every non-empty brick once (initial load of C06 / test maps).
pub fn batch_all_bricks(map: &BrickMap) -> BrickUploadBatch {
    let mut updates = Vec::new();
    let mut upload_bytes = 0u64;
    for (pos, brick) in map.iter_bricks() {
        let record = GpuBrickRecord::from_brick(pos, brick);
        upload_bytes += record.payload_bytes();
        updates.push(BrickGpuUpdate {
            pos,
            removed: false,
            record: Some(record),
        });
    }
    BrickUploadBatch {
        updates,
        upload_bytes,
        hint: EvictHint::default(),
    }
}

pub(crate) fn build_batch_from_dirty(dirty: &[DirtyBrick], map: &BrickMap) -> BrickUploadBatch {
    let mut updates = Vec::with_capacity(dirty.len());
    let mut upload_bytes = 0u64;
    for entry in dirty {
        if entry.revision == 0 {
            updates.push(BrickGpuUpdate {
                pos: entry.pos,
                removed: true,
                record: None,
            });
        } else if let Some(brick) = map.brick(entry.pos) {
            let record = GpuBrickRecord::from_brick(entry.pos, brick);
            upload_bytes += record.payload_bytes();
            updates.push(BrickGpuUpdate {
                pos: entry.pos,
                removed: false,
                record: Some(record),
            });
        }
    }
    BrickUploadBatch {
        updates,
        upload_bytes,
        hint: EvictHint::default(),
    }
}

/// GPU layout mirrors `march.wgsl` `BrickHeader` (includes local solid AABB for E07).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuBrickHeader {
    pub pos: [i32; 4],
    pub mask: [u32; 16],
    /// Inclusive local min (x,y,z) + pad.
    pub aabb_min: [u32; 4],
    /// Inclusive local max (x,y,z) + pad; empty ⇒ max < min.
    pub aabb_max: [u32; 4],
}

/// Inclusive local solid AABB inside an 8³ brick (`max < min` ⇒ empty).
/// Duplicated here so `voxel-upload` stays free of `voxel-march` / E07 deps.
fn local_aabb_from_mask(mask: &voxel_bricks::BrickMask) -> ([u8; 3], [u8; 3]) {
    mask_aabb(mask.words())
}

/// Inclusive local solid AABB from the eight 64-bit layer words (bit
/// `x + 8z` of word `y`). Bit tricks instead of a 512-cube walk: header
/// building runs for every streamed brick.
pub fn mask_aabb(words: &[u64; 8]) -> ([u8; 3], [u8; 3]) {
    let mut plane = 0u64;
    let (mut y0, mut y1) = (8u8, 0u8);
    for (y, &w) in words.iter().enumerate() {
        if w != 0 {
            plane |= w;
            y0 = y0.min(y as u8);
            y1 = y as u8;
        }
    }
    if plane == 0 {
        return ([255, 255, 255], [0, 0, 0]);
    }
    let (mut z0, mut z1) = (8u8, 0u8);
    let mut rows = 0u8;
    for z in 0..8u8 {
        let row = (plane >> (z * 8)) as u8;
        if row != 0 {
            rows |= row;
            z0 = z0.min(z);
            z1 = z;
        }
    }
    let x0 = rows.trailing_zeros() as u8;
    let x1 = 7 - rows.leading_zeros() as u8;
    ([x0, y0, z0], [x1, y1, z1])
}

impl GpuBrickHeader {
    pub fn from_record(record: &GpuBrickRecord) -> Self {
        let mut mask = [0u32; 16];
        let words = record.mask.words();
        for (i, word) in words.iter().enumerate() {
            mask[i * 2] = (*word & 0xFFFF_FFFF) as u32;
            mask[i * 2 + 1] = (*word >> 32) as u32;
        }
        let (aabb_min, aabb_max) = local_aabb_from_mask(&record.mask);
        Self {
            pos: [
                record.pos.x,
                record.pos.y,
                record.pos.z,
                record.revision as i32,
            ],
            mask,
            aabb_min: [
                u32::from(aabb_min[0]),
                u32::from(aabb_min[1]),
                u32::from(aabb_min[2]),
                record.summary[0],
            ],
            aabb_max: [
                u32::from(aabb_max[0]),
                u32::from(aabb_max[1]),
                u32::from(aabb_max[2]),
                record.summary[1],
            ],
        }
    }
}

#[cfg(test)]
mod header_size {
    use super::*;
    #[test]
    fn gpu_brick_header_matches_wgsl() {
        assert_eq!(std::mem::size_of::<GpuBrickHeader>(), 112);
    }

    #[test]
    fn summary_reads_top_and_side_ids() {
        let mut mask = BrickMask::EMPTY;
        let mut cells = [0u8; BRICK_VOXELS];
        // Soil (id 3) floor at y = 0 everywhere; wheat (id 20) stalks of
        // height 4 on a quarter of the columns.
        for xz in 0..64usize {
            mask.set(xz, true);
            cells[xz] = 3;
            if xz % 4 == 0 {
                for y in 1..5usize {
                    mask.set(xz + 64 * y, true);
                    cells[xz + 64 * y] = 20;
                }
            }
        }
        let [top, side] = brick_summary(&mask, &cells);
        assert_eq!(top & 0xFF, 3, "most columns show soil on top");
        assert_eq!((top >> 8) & 0xFF, 20);
        assert_eq!(top >> 24, 255, "every column is covered");
        assert!(((top >> 16) & 0xFF) > 180);
        // Side: only the stalks stand free; the soil floor is flat.
        assert_eq!(side & 0xFF, 20);
        assert_eq!((side >> 16) & 0xFF, 255);
        assert_eq!(side >> 24, 192, "16 stalks × 3 exposed cubes × 4");
        // Flat full brick: nothing to see from the side.
        let full = BrickMask::FULL;
        let [_, flat] = brick_summary(&full, &[7u8; BRICK_VOXELS]);
        assert_eq!(flat, 0);
        assert_eq!(brick_summary(&BrickMask::EMPTY, &cells), [0, 0]);
    }

    #[test]
    fn summary_coverage_counts_columns() {
        let mut mask = BrickMask::EMPTY;
        let mut cells = [0u8; BRICK_VOXELS];
        for xz in 0..16usize {
            mask.set(xz + 64 * 7, true);
            cells[xz + 64 * 7] = 9;
        }
        let [top, side] = brick_summary(&mask, &cells);
        assert_eq!(top & 0xFF, 9);
        assert_eq!((top >> 8) & 0xFF, 9, "single id repeats in slot b");
        assert_eq!((top >> 16) & 0xFF, 255);
        assert_eq!(top >> 24, 64, "16 of 64 columns");
        // A 16-cube strip on row z = 0..1 stands free on its open side.
        assert_eq!(side & 0xFF, 9);
        assert!(side >> 24 > 0);
    }

    /// The bit-trick AABB matches a plain walk over every cube.
    #[test]
    fn mask_aabb_matches_cube_walk() {
        let mut state = 0x1234_5678_9abc_def0u64;
        for case in 0..300 {
            let mut mask = BrickMask::EMPTY;
            let n = case % 9;
            for _ in 0..n {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                mask.set((state % 512) as usize, true);
            }
            let (mut lo, mut hi) = ([255u8; 3], [0u8; 3]);
            for i in 0..512usize {
                if mask.get(i) {
                    let p = [(i % 8) as u8, (i / 64) as u8, ((i / 8) % 8) as u8];
                    for k in 0..3 {
                        lo[k] = lo[k].min(p[k]);
                        hi[k] = hi[k].max(p[k]);
                    }
                }
            }
            if n == 0 {
                hi = [0; 3];
            }
            assert_eq!(mask_aabb(mask.words()), (lo, hi), "case {case}");
        }
    }
}

#[cfg(test)]
mod record_cost {
    use super::*;
    use voxel_bricks::{VoxelBox, VoxelPos};

    /// Bricks with a mix of ids (palette storage) and a ground brick.
    fn sample() -> Vec<(BrickPos, Brick)> {
        let mut map = BrickMap::new();
        map.fill(
            VoxelBox::new(VoxelPos::new(0, 0, 0), VoxelPos::new(64, 5, 64)),
            3,
        )
        .unwrap();
        for i in 0..64 {
            map.set(
                VoxelPos::new(i, 5 + i % 3, (i * 7) % 64),
                (i % 9 + 1) as u16,
            );
            map.set(VoxelPos::new((i * 5) % 64, 2, i), 4);
        }
        map.iter_bricks().map(|(p, b)| (p, b.clone())).collect()
    }

    /// The records before the index-loop rewrite.
    fn reference(pos: BrickPos, brick: &Brick) -> ([u8; BRICK_VOXELS], [u32; 2]) {
        let mut wide = [0u16; BRICK_VOXELS];
        brick.copy_cells(&mut wide);
        let mut cells = [0u8; BRICK_VOXELS];
        for (dst, src) in cells.iter_mut().zip(wide) {
            *dst = src as u8;
        }
        let words = brick.mask().words();
        let mut top = [0u16; 256];
        let mut side = [0u16; 256];
        let (mut covered, mut exposed) = (0u32, 0u32);
        let mut open = [0u64; 8];
        for (y, &w) in words.iter().enumerate() {
            let l = ((w << 1) & 0xFEFE_FEFE_FEFE_FEFE) | !0xFEFE_FEFE_FEFE_FEFEu64;
            let r = ((w >> 1) & 0x7F7F_7F7F_7F7F_7F7F) | !0x7F7F_7F7F_7F7F_7F7Fu64;
            open[y] = w & !(l & r & ((w >> 8) | (0xFFu64 << 56)) & ((w << 8) | 0xFF));
        }
        for xz in 0..64usize {
            let mut seen = 0;
            for y in (0..8usize).rev() {
                if (words[y] >> xz) & 1 == 0 {
                    continue;
                }
                let id = cells[xz + 64 * y] as usize;
                if seen == 0 {
                    top[id] += 1;
                    covered += 1;
                }
                if (open[y] >> xz) & 1 == 1 {
                    side[id] += 1;
                    exposed += 1;
                }
                seen += 1;
                if seen == 3 {
                    break;
                }
            }
        }
        let _ = pos;
        if words.iter().all(|&w| w == 0) {
            return (cells, [0, 0]);
        }
        let (ta, tb, tf) = top_two(&top);
        let (sa, sb, sf) = top_two(&side);
        let cov = (covered * 255 + 32) / 64;
        (
            cells,
            [
                ta | tb << 8 | tf << 16 | cov << 24,
                sa | sb << 8 | sf << 16 | (exposed * 4).min(255) << 24,
            ],
        )
    }

    #[test]
    fn records_match_the_reference() {
        let mut bricks = sample();
        // A raw (palette overflow) brick too.
        let mut map = BrickMap::new();
        for i in 0..40 {
            map.set(VoxelPos::new(i % 8, i / 8, (i * 3) % 8), (i + 1) as u16);
        }
        bricks.extend(map.iter_bricks().map(|(p, b)| (p, b.clone())));
        bricks.push((BrickPos::new(9, 9, 9), Brick::constant(5)));
        assert!(bricks.iter().any(|(_, b)| b.cells_u16().is_some()));
        assert!(bricks.iter().any(|(_, b)| b.cells_u8().is_some()));
        assert!(bricks.iter().any(|(_, b)| b.constant_id().is_some()));
        for (p, b) in &bricks {
            let r = GpuBrickRecord::from_brick(*p, b);
            let (cells, summary) = reference(*p, b);
            assert_eq!(r.cells.as_deref(), Some(&cells));
            assert_eq!(r.summary, summary);
        }
    }

    /// `cargo test -p voxel-upload record_build_cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn record_build_cost() {
        let bricks = sample();
        let t = std::time::Instant::now();
        let mut n = 0;
        for _ in 0..200 {
            for (p, b) in &bricks {
                n += GpuBrickRecord::from_brick(*p, b).summary[0] as usize & 1;
            }
        }
        let per = t.elapsed().as_secs_f64() * 1e6 / (200 * bricks.len()) as f64;
        println!("from_brick: {per:.2} µs per brick ({n})");
    }
}
