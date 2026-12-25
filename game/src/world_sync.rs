//! Multiplayer world sync, game side (`docs/multiplayer/PROTOCOL.md`,
//! "World sync (open world)").
//!
//! The host sends [`world_info`] (seed, limits, spawn, map image size and
//! hash). A joiner generates the farm and the land round the spawn from the
//! seed itself (same generator, same map), downloads the world map image
//! only when its cached copy's hash differs, sends `WorldReady`, then gets
//! [`world_status`]: every field's number, crop, stage, sowing and ripe
//! day, fertilised and sown shares, and owner. Fields under 95 % sown also
//! carry their exact sown pattern (the field-save tiles), so every client
//! shows the same rows whatever shape the player drilled. The joiner
//! applies it with [`apply_world_status`].
//!
//! Field numbers are the map's: farm plots first (map raster numbering),
//! then open-world fields in reading order (`FrontierLayout`), identical on
//! every machine with the same seed.

use std::collections::{BTreeMap, HashMap, HashSet};

use voxel_field::{
    Cover, CropKind, FIELD_TILE, FieldLoadStats, FieldMap, GrowthNow, Sowing, calendar,
};
use voxel_net::{
    CHUNK_TABLE_FORMAT_VERSION, ChunkTable, ChunkTableEntry, FieldStatus, WorldInfo, WorldStatus,
};
use voxel_time::GameClock;
use voxel_walkable_map::{
    FrontierLayout, GENERATOR_VERSION, PlotLayout, WORLD_BOUNDS_MAX, WORLD_BOUNDS_MIN, in_core,
};

/// A field at least this sown (per mille) is sent as a summary only:
/// clients fill it uniformly.
pub const FULL_SOWN_PERMILLE: u16 = 950;

/// FNV-1a of the world map image bytes (cache check for joiners).
pub fn map_image_hash(bytes: &[u8]) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

/// What the host tells a joiner right after `HelloAck`.
pub fn world_info(seed: u64, spawn: [f32; 3], map_image: &[u8], clock: &GameClock) -> WorldInfo {
    WorldInfo {
        seed,
        generator_version: GENERATOR_VERSION,
        world_bounds: [
            WORLD_BOUNDS_MIN[0],
            WORLD_BOUNDS_MIN[2],
            WORLD_BOUNDS_MAX[0],
            WORLD_BOUNDS_MAX[2],
        ],
        spawn,
        pregen_radius_cubes: crate::frontier::LOAD_RADIUS as u32,
        map_image_len: map_image.len() as u32,
        map_image_hash: map_image_hash(map_image),
        game_seconds: clock.seconds_since_epoch(),
    }
}

/// Map number of the field holding tile `key` (0 = none).
fn field_of_tile(key: (i32, i32), plots: &PlotLayout, frontier: &FrontierLayout) -> u16 {
    let x = key.0 * FIELD_TILE + FIELD_TILE / 2;
    let z = key.1 * FIELD_TILE + FIELD_TILE / 2;
    if in_core(x, z) {
        plots.plot_at(x as f32, z as f32).map_or(0, |p| p.number)
    } else {
        frontier.field_at(x, z).map_or(0, |f| f.number)
    }
}

#[derive(Default)]
struct Acc {
    columns: u32,
    covers: [u32; 8],
    fertilized: u32,
    crops: [u32; 8],
    /// Sowing with the most sown / growing columns.
    sowing: Option<(u32, Sowing)>,
    touched: bool,
}

/// The host's field state for joiners. `owned` lists the host farm's plot
/// numbers.
pub fn world_status(
    fields: &FieldMap,
    plots: &PlotLayout,
    frontier: &FrontierLayout,
    clock: &GameClock,
    owned: &[u16],
) -> WorldStatus {
    let now = GrowthNow::from_clock(clock);
    let mut by_field: HashMap<u16, Acc> = HashMap::new();
    let mut field_of: HashMap<(i32, i32), u16> = HashMap::new();
    for t in fields.tile_summaries() {
        let id = field_of_tile(t.key, plots, frontier);
        field_of.insert(t.key, id);
        if id == 0 {
            continue;
        }
        let a = by_field.entry(id).or_default();
        a.columns += t.columns;
        for (dst, src) in a.covers.iter_mut().zip(t.covers) {
            *dst += src;
        }
        a.fertilized += t.fertilized;
        if let Some(c) = t.crop {
            a.crops[c as usize & 7] += t.columns;
        }
        a.touched |= t.touched;
        if let Some(s) = t.sowing {
            let n = t.covers[Cover::Sown as usize] + t.covers[Cover::Growing as usize];
            if a.sowing.is_none_or(|(best, _)| n > best) {
                a.sowing = Some((n, s));
            }
        }
    }
    let mut ids: Vec<u16> = by_field.keys().copied().collect();
    ids.sort_unstable();
    let mut out = Vec::with_capacity(ids.len());
    let mut partial: HashSet<u16> = HashSet::new();
    for id in ids {
        let a = &by_field[&id];
        let cols = a.columns.max(1);
        let cover = (1..8).max_by_key(|&k| a.covers[k]).unwrap_or(0) as u8;
        let crop = (1..8)
            .max_by_key(|&k| a.crops[k])
            .filter(|&k| a.crops[k] > 0)
            .and_then(|k| CropKind::from_u8(k as u8));
        let sown = a.covers[Cover::Sown as usize] + a.covers[Cover::Growing as usize];
        let seeded_permille = (sown * 1000 / cols).min(1000) as u16;
        let (stage, stages_total, sown_day, ripe_day) = match (a.sowing, crop) {
            (Some((_, s)), _) => {
                let state = s.state(now);
                let stages = calendar(s.crop).stages;
                (
                    state.hud_stage(stages),
                    stages,
                    s.sown_elapsed,
                    now.elapsed_days + f64::from(state.days_to_ripe),
                )
            }
            (None, Some(c)) => (0, calendar(c).stages, f64::NAN, f64::NAN),
            (None, None) => (0, 0, f64::NAN, f64::NAN),
        };
        if a.touched && seeded_permille < FULL_SOWN_PERMILLE {
            partial.insert(id);
        }
        out.push(FieldStatus {
            id: u32::from(id),
            crop: crop.map_or(0, |c| c as u8),
            cover,
            stage,
            stages_total,
            sown_game_day: sown_day,
            ripe_game_day: ripe_day,
            seeded_permille,
            fertilised_permille: (a.fertilized * 1000 / cols).min(1000) as u16,
            owner: u8::from(owned.contains(&id)),
        });
    }
    // Worked tiles of open-world chunks that are not built right now.
    for key in fields.pending_keys() {
        let id = field_of_tile(key, plots, frontier);
        if id != 0 {
            field_of.insert(key, id);
            partial.insert(id);
        }
    }
    let layout = fields
        .save_growth_bytes_where(&|k| field_of.get(&k).is_some_and(|id| partial.contains(id)));
    let mut layout_fields: Vec<u32> = partial.into_iter().map(u32::from).collect();
    layout_fields.sort_unstable();
    WorldStatus {
        game_seconds: clock.seconds_since_epoch(),
        fields: out,
        layout_fields,
        layout,
    }
}

/// Joiner: applies the host's exact field layout on top of the freshly
/// generated world (tiles of chunks not built yet wait as pending and come
/// in with their chunk). Fully sown fields need nothing: the generated
/// world already matches their summary.
pub fn apply_world_status(
    fields: &mut FieldMap,
    status: &WorldStatus,
) -> Result<FieldLoadStats, String> {
    if status.layout.is_empty() {
        return Ok(FieldLoadStats::default());
    }
    fields.load_growth_bytes(&status.layout)
}

/// The host's chunk-sync snapshot (WP-6): everything a joiner needs to
/// complete a chunk download, captured from one
/// [`crate::mp_cache::MpCache`]. The table travels as the wire
/// [`ChunkTable`] (canonical key order) and the blobs are the cache's
/// stored bytes **as-is** (R2.10 — never hand-crafted, reordered or
/// re-canonicalised on the serving path).
#[derive(Debug, Clone)]
pub struct ChunkSnapshot {
    /// Wire table: header fields + entries in strictly ascending key order.
    pub table: ChunkTable,
    /// The root hash joiners compare against their local `table.v1`
    /// ([`crate::mp_cache::Table::root_hash`]).
    pub root_hash: [u8; 32],
    /// Stored blob bytes by chunk key (canonical key order).
    pub blobs: BTreeMap<(i32, i32), Vec<u8>>,
}

impl ChunkSnapshot {
    /// Captures `cache` for serving: the table index plus every stored
    /// blob. A referenced-but-missing blob fails the whole capture — the
    /// caller falls back to no-snapshot behaviour rather than serving a
    /// partial index (cache health / D10 is a later work package).
    // No caller yet in this batch: session.rs wires it up with the D10
    // autosave-if-stale work (deferred); serving is tested with fake
    // snapshots in `net::tests`.
    #[allow(dead_code)]
    pub fn from_mp_cache(
        cache: &mut crate::mp_cache::MpCache,
    ) -> Result<Self, crate::mp_cache::MpCacheError> {
        let (seed, map_level, generator_version, fields_overlay_hash, map_image_hash, entries) = {
            let table = cache.table();
            let entries: Vec<ChunkTableEntry> = table
                .entries
                .values()
                .map(|e| ChunkTableEntry {
                    x: e.key.0,
                    z: e.key.1,
                    hash: e.hash,
                    flags: e.flags,
                })
                .collect();
            (
                table.seed,
                table.map_level.clone(),
                table.generator_version,
                table.fields_overlay_hash,
                table.map_image_hash,
                entries,
            )
        };
        let mut blobs = BTreeMap::new();
        for entry in &entries {
            let key = (entry.x, entry.z);
            if let Some(blob) = cache.raw_blob(key)? {
                blobs.insert(key, blob);
            }
        }
        let root_hash = cache.root_hash();
        Ok(Self {
            table: ChunkTable {
                format_version: CHUNK_TABLE_FORMAT_VERSION,
                seed,
                map_level,
                generator_version,
                fields_overlay_hash,
                map_image_hash,
                entries,
            },
            root_hash,
            blobs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_hash_changes_with_bytes() {
        assert_ne!(map_image_hash(b"abc"), map_image_hash(b"abd"));
        let info = world_info(7, [0.0; 3], b"png", &GameClock::default());
        assert_eq!(info.seed, 7);
        assert_eq!(info.map_image_len, 3);
    }

    #[test]
    fn empty_world_status_round_trips() {
        let fields = FieldMap::from_builtin();
        let plots = PlotLayout {
            width: 1,
            height: 1,
            ids: vec![0],
            plots: Vec::new(),
        };
        let frontier = FrontierLayout::new(1, 1);
        let status = world_status(&fields, &plots, &frontier, &GameClock::default(), &[]);
        assert!(status.fields.is_empty());
        let bytes = voxel_net::encode_world_status(&status).expect("encode");
        let back = voxel_net::decode_world_status(&bytes).expect("decode");
        assert_eq!(back.fields.len(), 0);
    }
}
