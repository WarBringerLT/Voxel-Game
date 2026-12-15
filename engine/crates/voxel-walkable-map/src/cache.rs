//! On-disk cache of a generated farm.
//!
//! Generating the farm takes seconds to minutes (distance fields, every
//! ground brick, trees); loading the cached bricks back takes a fraction of
//! that. New Game writes the cache after its first build and loads it on
//! every later start. The file is **local only** (under `saves/`, which git
//! ignores) and is rebuilt automatically when the generator, the map size
//! or the block table change ([`cache_fingerprint`]).
//!
//! # Format (little endian)
//!
//! `"VXWC"`, format version (u32), fingerprint (u64), metadata, overview
//! image (lz4), plot raster (lz4), then the bricks as lz4 chunks of up to
//! [`CHUNK_BRICKS`] bricks (`pos` as 3 × i32 + [`Brick::write_bytes`]).
//! Chunks compress and decompress on worker threads.

use std::io::{Read, Write};
use std::path::Path;

use voxel_blocks::BlockTable;
use voxel_bricks::{Brick, BrickMap, BrickPos, VoxelBox, VoxelPos};

use crate::crops::{CropKind, GrowthStage, PlotCrop};
use crate::garage::GarageDoorSpec;
use crate::generate::{Landmarks, SpawnPose, WalkableMap, WalkableMapMeta, worker_count};
use crate::overview::{PlotInfo, PlotLayout};
use crate::{MAP_SIZE_X, MAP_SIZE_Z, STOCK_MAP_ID, walkable_solid_table};

const MAGIC: &[u8; 4] = b"VXWC";
const FORMAT_VERSION: u32 = 1;
/// Bump whenever generation output changes for the same seed.
pub const GENERATOR_VERSION: u32 = 27;
/// Bricks per compressed chunk.
const CHUNK_BRICKS: usize = 32_768;

/// Top-down colour image of the farm (see [`crate::render_overview`]).
#[derive(Clone, PartialEq, Eq)]
pub struct OverviewImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for OverviewImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OverviewImage({}×{})", self.width, self.height)
    }
}

/// Identifies generator output: generator / format versions, map size and
/// the block table's ids and names (cached cubes are block ids).
pub fn cache_fingerprint() -> u64 {
    let mut h = Fnv::new();
    h.u32(FORMAT_VERSION);
    h.u32(GENERATOR_VERSION);
    h.u32(MAP_SIZE_X as u32);
    h.u32(MAP_SIZE_Z as u32);
    for b in BlockTable::builtin().blocks() {
        h.u32(u32::from(b.id));
        h.bytes(b.name.as_bytes());
        let c = b.base_color;
        h.bytes(&[c.r, c.g, c.b, c.a]);
    }
    h.0
}

/// Why a cache could not be used.
#[derive(Debug)]
pub enum CacheError {
    Io(std::io::Error),
    /// Wrong magic / version / fingerprint: written by another build.
    Stale,
    Corrupt(&'static str),
}

impl std::fmt::Display for CacheError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "world cache I/O: {e}"),
            Self::Stale => write!(f, "world cache is from another generator version"),
            Self::Corrupt(what) => write!(f, "world cache is corrupt ({what})"),
        }
    }
}

impl std::error::Error for CacheError {}

impl From<std::io::Error> for CacheError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// Writes `map` and its overview to `path` (via a temp file + rename, so a
/// crash never leaves a half-written cache behind).
pub fn save_world_cache(
    path: &Path,
    map: &WalkableMap,
    overview: &OverviewImage,
) -> Result<u64, CacheError> {
    let mut out = Vec::with_capacity(64 << 20);
    out.extend_from_slice(MAGIC);
    put_u32(&mut out, FORMAT_VERSION);
    put_u64(&mut out, cache_fingerprint());
    write_meta(&mut out, &map.meta);
    put_u32(&mut out, overview.width);
    put_u32(&mut out, overview.height);
    put_block(&mut out, &lz4_flex::compress_prepend_size(&overview.rgba));
    let ids: Vec<u8> = map
        .meta
        .plots
        .ids
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    put_block(&mut out, &lz4_flex::compress_prepend_size(&ids));

    // Bricks: encode + compress chunks on worker threads.
    let bricks: Vec<(BrickPos, &Brick)> = map.world.iter_bricks().collect();
    put_u64(&mut out, bricks.len() as u64);
    let chunks: Vec<&[(BrickPos, &Brick)]> = bricks.chunks(CHUNK_BRICKS).collect();
    let compressed = parallel_map(&chunks, |chunk| {
        let mut raw = Vec::with_capacity(chunk.len() * 600);
        for (pos, brick) in chunk.iter() {
            raw.extend_from_slice(&pos.x.to_le_bytes());
            raw.extend_from_slice(&pos.y.to_le_bytes());
            raw.extend_from_slice(&pos.z.to_le_bytes());
            brick.write_bytes(&mut raw);
        }
        (chunk.len() as u32, lz4_flex::compress_prepend_size(&raw))
    });
    put_u32(&mut out, compressed.len() as u32);

    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // The compressed chunks go straight to the file instead of being
    // appended to `out` first: on the full farm that copy (plus the
    // buffer's doubling growth) costs GBs at the generation peak.
    let tmp = path.with_extension("tmp");
    let mut written = out.len() as u64;
    {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        f.write_all(&out)?;
        for (count, block) in &compressed {
            f.write_all(&count.to_le_bytes())?;
            f.write_all(&(block.len() as u64).to_le_bytes())?;
            f.write_all(block)?;
            written += 4 + 8 + block.len() as u64;
        }
        f.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(written)
}

/// Loads a cache written by [`save_world_cache`]. `progress(0..=1)` is
/// called while bricks are inserted.
pub fn load_world_cache(
    path: &Path,
    mut progress: impl FnMut(f32),
) -> Result<(WalkableMap, OverviewImage), CacheError> {
    let mut data = Vec::new();
    std::fs::File::open(path)?.read_to_end(&mut data)?;
    let mut r = Reader { data: &data, at: 0 };
    if r.take(4)? != MAGIC {
        return Err(CacheError::Stale);
    }
    if r.u32()? != FORMAT_VERSION || r.u64()? != cache_fingerprint() {
        return Err(CacheError::Stale);
    }
    let mut meta = read_meta(&mut r)?;
    let (width, height) = (r.u32()?, r.u32()?);
    let rgba = lz4_flex::decompress_size_prepended(r.block()?)
        .map_err(|_| CacheError::Corrupt("overview"))?;
    if rgba.len() != (width * height * 4) as usize {
        return Err(CacheError::Corrupt("overview size"));
    }
    let ids_raw = lz4_flex::decompress_size_prepended(r.block()?)
        .map_err(|_| CacheError::Corrupt("plot raster"))?;
    meta.plots.ids = ids_raw
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    if meta.plots.ids.len() != (meta.plots.width * meta.plots.height) as usize {
        return Err(CacheError::Corrupt("plot raster size"));
    }

    let total = r.u64()? as usize;
    let n_chunks = r.u32()? as usize;
    let mut blocks = Vec::with_capacity(n_chunks);
    for _ in 0..n_chunks {
        let count = r.u32()? as usize;
        blocks.push((count, r.block()?));
    }
    // Decode on workers; insert here (the map is single-writer), streaming
    // chunks through a bounded channel so memory stays flat.
    let mut world = BrickMap::with_solid(walkable_solid_table());
    world.reserve(total);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failed = std::sync::atomic::AtomicBool::new(false);
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<(BrickPos, Brick)>>(worker_count() * 2);
    let mut inserted = 0usize;
    std::thread::scope(|scope| {
        for _ in 0..worker_count() {
            let tx = tx.clone();
            let (next, blocks, failed) = (&next, &blocks, &failed);
            scope.spawn(move || {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&(count, block)) = blocks.get(i) else {
                        break;
                    };
                    match decode_chunk(count, block) {
                        Some(bricks) => {
                            if tx.send(bricks).is_err() {
                                break;
                            }
                        }
                        None => {
                            failed.store(true, std::sync::atomic::Ordering::Relaxed);
                            break;
                        }
                    }
                }
            });
        }
        drop(tx);
        for chunk in rx {
            inserted += chunk.len();
            for (pos, brick) in chunk {
                world.insert_brick(pos, brick);
            }
            progress(inserted as f32 / total.max(1) as f32);
        }
    });
    if failed.load(std::sync::atomic::Ordering::Relaxed) || inserted != total {
        return Err(CacheError::Corrupt("bricks"));
    }
    // Cached bricks reach the GPU through the streamer, not the edit queue.
    let _ = world.drain_dirty();
    Ok((
        WalkableMap { world, meta },
        OverviewImage {
            width,
            height,
            rgba,
        },
    ))
}

fn decode_chunk(count: usize, block: &[u8]) -> Option<Vec<(BrickPos, Brick)>> {
    let raw = lz4_flex::decompress_size_prepended(block).ok()?;
    let mut out = Vec::with_capacity(count);
    let mut at = 0usize;
    for _ in 0..count {
        let i = |k: usize| -> Option<i32> {
            Some(i32::from_le_bytes(
                raw.get(at + k..at + k + 4)?.try_into().ok()?,
            ))
        };
        let pos = BrickPos::new(i(0)?, i(4)?, i(8)?);
        at += 12;
        let (brick, used) = Brick::read_bytes(raw.get(at..)?)?;
        at += used;
        out.push((pos, brick));
    }
    (at == raw.len()).then_some(out)
}

fn parallel_map<T: Sync, U: Send>(items: &[T], f: impl Fn(&T) -> U + Sync) -> Vec<U> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut results: Vec<Option<U>> = (0..items.len()).map(|_| None).collect();
    let slots: Vec<std::sync::Mutex<&mut Option<U>>> =
        results.iter_mut().map(std::sync::Mutex::new).collect();
    std::thread::scope(|scope| {
        for _ in 0..worker_count().min(items.len().max(1)) {
            let (next, slots, f) = (&next, &slots, &f);
            scope.spawn(move || {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    let value = f(item);
                    if let Ok(mut slot) = slots[i].lock() {
                        **slot = Some(value);
                    }
                }
            });
        }
    });
    drop(slots);
    results
        .into_iter()
        .map(|v| v.expect("worker result"))
        .collect()
}

// --- metadata ---------------------------------------------------------------

fn write_meta(out: &mut Vec<u8>, m: &WalkableMapMeta) {
    put_box(out, m.bounds);
    for v in m.spawn.position_voxels {
        put_f32(out, v);
    }
    put_f32(out, m.spawn.yaw_radians);
    let l = &m.landmarks;
    for p in [
        l.spawn_air,
        l.spawn_solid_under,
        l.house_wall,
        l.barn_wall,
        l.tractor_body,
        l.road_surface,
        l.track_rut,
        l.tree_trunk,
        l.silo_grate,
        l.garage_shutter,
        l.crop_sample,
        l.seed_shop_wall,
        l.tractor_shop_wall,
        l.attachment_shop_wall,
    ] {
        put_pos(out, p);
    }
    put_u64(out, m.world_seed);
    put_u32(out, m.plot_crops.len() as u32);
    for c in &m.plot_crops {
        put_u32(out, c.plot_id);
        out.push(crop_index(c.crop));
        out.push(c.stage.index() as u8);
    }
    let g = m.garage_door;
    for v in [g.x0, g.x1, g.z, g.y0, g.height] {
        put_i32(out, v);
    }
    put_u32(out, u32::from(g.panel));
    put_u32(out, u32::from(g.spring));
    for v in m.tractor_spawn.position_voxels {
        put_f32(out, v);
    }
    put_f32(out, m.tractor_spawn.yaw_radians);
    for pose in &m.implement_spawns {
        for v in pose.position_voxels {
            put_f32(out, v);
        }
        put_f32(out, pose.yaw_radians);
    }
    for pose in &m.tutorial_attachment_spawns {
        for v in pose.position_voxels {
            put_f32(out, v);
        }
        put_f32(out, pose.yaw_radians);
    }
    put_u32(out, m.plots.width);
    put_u32(out, m.plots.height);
    put_u32(out, m.plots.plots.len() as u32);
    for p in &m.plots.plots {
        put_u32(out, u32::from(p.number));
        put_u32(out, p.key);
        out.push(crop_index(p.crop));
        out.push(p.stage.index() as u8);
        put_f32(out, p.area_m2);
        put_f32(out, p.center[0]);
        put_f32(out, p.center[1]);
        put_u32(out, p.label_px[0]);
        put_u32(out, p.label_px[1]);
        for v in p.bounds_px {
            put_u32(out, v);
        }
    }
}

fn read_meta(r: &mut Reader<'_>) -> Result<WalkableMapMeta, CacheError> {
    let bounds = r.voxel_box()?;
    let position_voxels = [r.f32()?, r.f32()?, r.f32()?];
    let yaw_radians = r.f32()?;
    let mut p = || r.pos();
    let landmarks = Landmarks {
        spawn_air: p()?,
        spawn_solid_under: p()?,
        house_wall: p()?,
        barn_wall: p()?,
        tractor_body: p()?,
        road_surface: p()?,
        track_rut: p()?,
        tree_trunk: p()?,
        silo_grate: p()?,
        garage_shutter: p()?,
        crop_sample: p()?,
        seed_shop_wall: p()?,
        tractor_shop_wall: p()?,
        attachment_shop_wall: p()?,
    };
    let world_seed = r.u64()?;
    let n = r.u32()? as usize;
    let mut plot_crops = Vec::with_capacity(n.min(1 << 16));
    for _ in 0..n {
        let plot_id = r.u32()?;
        let (crop, stage) = (r.u8()?, r.u8()?);
        plot_crops.push(PlotCrop {
            plot_id,
            crop: CropKind::from_index(u32::from(crop)),
            stage: GrowthStage::from_index(u32::from(stage)),
        });
    }
    let garage_door = GarageDoorSpec {
        x0: r.i32()?,
        x1: r.i32()?,
        z: r.i32()?,
        y0: r.i32()?,
        height: r.i32()?,
        panel: r.u32()? as u16,
        spring: r.u32()? as u16,
    };
    let tractor_spawn = SpawnPose {
        position_voxels: [r.f32()?, r.f32()?, r.f32()?],
        yaw_radians: r.f32()?,
    };
    let mut implement_spawns = [tractor_spawn; 3];
    for pose in &mut implement_spawns {
        *pose = SpawnPose {
            position_voxels: [r.f32()?, r.f32()?, r.f32()?],
            yaw_radians: r.f32()?,
        };
    }
    let mut tutorial_attachment_spawns = [tractor_spawn; 3];
    for pose in &mut tutorial_attachment_spawns {
        *pose = SpawnPose {
            position_voxels: [r.f32()?, r.f32()?, r.f32()?],
            yaw_radians: r.f32()?,
        };
    }
    let (width, height) = (r.u32()?, r.u32()?);
    let n = r.u32()? as usize;
    let mut plots = Vec::with_capacity(n.min(1 << 16));
    for _ in 0..n {
        plots.push(PlotInfo {
            number: r.u32()? as u16,
            key: r.u32()?,
            crop: CropKind::from_index(u32::from(r.u8()?)),
            stage: GrowthStage::from_index(u32::from(r.u8()?)),
            area_m2: r.f32()?,
            center: [r.f32()?, r.f32()?],
            label_px: [r.u32()?, r.u32()?],
            bounds_px: [r.u32()?, r.u32()?, r.u32()?, r.u32()?],
        });
    }
    Ok(WalkableMapMeta {
        stock_map_id: STOCK_MAP_ID,
        bounds,
        spawn: SpawnPose {
            position_voxels,
            yaw_radians,
        },
        landmarks,
        world_seed,
        plot_crops,
        garage_door,
        plots: PlotLayout {
            width,
            height,
            ids: Vec::new(),
            plots,
        },
        tractor_spawn,
        implement_spawns,
        tutorial_attachment_spawns,
    })
}

fn crop_index(crop: CropKind) -> u8 {
    CropKind::ALL.iter().position(|&c| c == crop).unwrap_or(0) as u8
}

// --- byte helpers ------------------------------------------------------------

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_f32(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_pos(out: &mut Vec<u8>, p: VoxelPos) {
    put_i32(out, p.x);
    put_i32(out, p.y);
    put_i32(out, p.z);
}
fn put_box(out: &mut Vec<u8>, b: VoxelBox) {
    put_pos(out, b.min);
    put_pos(out, b.max);
}
fn put_block(out: &mut Vec<u8>, block: &[u8]) {
    put_u64(out, block.len() as u64);
    out.extend_from_slice(block);
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], CacheError> {
        let end = self
            .at
            .checked_add(n)
            .filter(|&e| e <= self.data.len())
            .ok_or(CacheError::Corrupt("truncated"))?;
        let s = &self.data[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, CacheError> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, CacheError> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("4 bytes"),
        ))
    }
    fn u64(&mut self) -> Result<u64, CacheError> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("8 bytes"),
        ))
    }
    fn i32(&mut self) -> Result<i32, CacheError> {
        Ok(self.u32()? as i32)
    }
    fn f32(&mut self) -> Result<f32, CacheError> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn pos(&mut self) -> Result<VoxelPos, CacheError> {
        Ok(VoxelPos::new(self.i32()?, self.i32()?, self.i32()?))
    }
    fn voxel_box(&mut self) -> Result<VoxelBox, CacheError> {
        Ok(VoxelBox::new(self.pos()?, self.pos()?))
    }
    fn block(&mut self) -> Result<&'a [u8], CacheError> {
        let n = self.u64()? as usize;
        self.take(n)
    }
}

struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 ^= u64::from(x);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
    fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MapRegion, build_walkable_map_region, render_overview};

    #[test]
    fn cache_round_trips_a_region_exactly() {
        let map = build_walkable_map_region(3, MapRegion::around(2990, -2090, 96));
        let (width, height, rgba) = render_overview(&map.world);
        let overview = OverviewImage {
            width,
            height,
            rgba,
        };
        let dir = std::env::temp_dir().join(format!("vxwc-test-{}", std::process::id()));
        let path = dir.join("walkable.vxw");
        save_world_cache(&path, &map, &overview).unwrap();
        let mut last = 0.0;
        let (back, img) = load_world_cache(&path, |t| last = t).unwrap();
        assert_eq!(last, 1.0);
        assert_eq!(img, overview);
        assert_eq!(back.meta, map.meta);
        assert_eq!(back.world.brick_count(), map.world.brick_count());
        for (pos, brick) in map.world.iter_bricks() {
            let other = back.world.brick(pos).expect("brick");
            assert_eq!(other.mask(), brick.mask());
            for i in (0..512).step_by(7) {
                assert_eq!(other.get(i), brick.get(i));
            }
        }
        // Heights (movement) match too.
        for z in (-2186..-1994).step_by(5) {
            for x in (2894..3086).step_by(5) {
                assert_eq!(back.world.max_solid_y(x, z), map.world.max_solid_y(x, z));
            }
        }
        // A corrupted file is rejected, not half-loaded.
        let mut bytes = std::fs::read(&path).unwrap();
        let n = bytes.len();
        bytes.truncate(n - 100);
        std::fs::write(&path, &bytes).unwrap();
        assert!(load_world_cache(&path, |_| {}).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
