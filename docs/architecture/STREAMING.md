# Streaming, chunks, and lazy load

Keep a farm-scale map playable without holding every brick in GPU memory. Works with [ENGINE.md](ENGINE.md) bricks (**8³**) and [PERFORMANCE.md](PERFORMANCE.md) budgets.

## Concepts

| Term | Meaning |
|---|---|
| **Cube** | 1 inch authoritative cell |
| **Brick** | 8³ cubes; sparse unit of storage + GPU upload |
| **Chunk** | Streaming unit = **16×16×16 bricks** (128³ cubes ≈ 3.25 m edge) — CPU I/O / residency grain |
| **Stock map** | Immutable packaged level; see [WORLD_AND_SAVES.md](WORLD_AND_SAVES.md) |
| **Delta layer** | Save-time edits/piles applied atop stock |

Chunks exist so we do not open one file per brick and so async workers have coarse work items.

## Residency rings (around focus)

Focus = player camera, with secondary foci on **active vehicles** (union of rings).

| Ring | Purpose | Policy |
|---|---|---|
| **Hot** | Sim + full collision + ring-0 render | Always CPU+GPU resident |
| **Warm** | Prefetch / LOD 1–2 | CPU resident; GPU as budget allows |
| **Cold** | Outside render distance | Unloaded (or packed on disk cache only) |

Radii derive from **render distance** setting (cubes) with conversion to chunk coords.

### Hysteresis (anti-thrash)

- Load when focus enters `R_load`.
- Unload only after focus leaves `R_unload` where `R_unload > R_load` (≈ +1–2 chunks).
- Time hysteresis: chunk must stay outside unload radius for ≥ **N ms** (e.g. 500–1000) before drop.
- Vehicle + player: use **union**; do not unload under a moving tractor’s warm ring.

### WP-S01 implementation (`voxel-stream`)

Crate: `engine/crates/voxel-stream`. Distance = **Chebyshev** in chunk space (`max(|dx|,|dy|,|dz|)`).

| Knob | Default | Role |
|---|---|---|
| `hot_radius_chunks` | 2 | → **Hot** |
| `load_radius_chunks` (`R_load`) | 4 | Enter → **Mount** (warm outer) |
| `unload_radius_chunks` (`R_unload`) | 6 | Leave + hold → **Unmount** |
| `unload_hold_ms` | 750 | Time gate |

API: `ResidencyTracker::tick(now_ms, &[Focus])` → `ResidencyEvent::{Mount, Unmount, RingChanged}`. Callers apply mounts on the sim thread; this crate does not touch `BrickMap` or disk (S02/S03).

### Open-world GPU window (2026-12-16)

- **Sim:** `BrickStreamer` column table is paged (64×64 brick columns per page); following the player only moves the query rect. Frontier chunks are inserted/dropped column by column under per-tick time slices (`game/src/frontier.rs`), with field scans prepared on the worker threads.
- **Render:** the column skip grid (2048² brick columns) and residue plane (1024²) are toroidal: slot = `column mod size`, valid inside a tile-aligned logical rect re-centred on the camera. Only entering/leaving strips are written; no whole-buffer upload after the first.
- Check with `cargo test -p voxel_game drive_harness -- --ignored --nocapture` (sim) and F3 in game (upload + frame time).
- **Order:** the streamer's add queue is newest-first, so the strip that just entered the window loads before older queued strips. Records are built on the `vx-upload-build` thread (`UploadBuilder`), which forwards window and edit batches in submission order. The sim holds back while more than four ticks of bricks wait on the render thread.
- **GPU writes:** scattered small writes (page table, skip grid) use one compute scatter dispatch per buffer (`staging.rs`). Render-thread cost bench: `cargo test -p voxel-march --release --test upload_bench -- --ignored --nocapture` (needs Vulkan; lavapipe works).

## Thread model (streaming side)

See also [../ux/SETTINGS.md](../ux/SETTINGS.md).

| Thread / queue | Work |
|---|---|
| **Main / game** | Issues residency desires; applies committed chunk mounts to sim |
| **Stream workers** (pool) | Read stock chunk + overlay deltas from save; decompress |
| **Upload queue** | Marshal dirty/resident bricks to GPU page table (render thread or graphics queue) |

Rules:

- Workers never mutate the live sim map in place — they produce **immutable chunk payloads** then publish via a single-writer apply on the sim thread.
- GPU upload is **budgeted** (bricks/MB/frame) per PERFORMANCE.md.
- Priorities: (1) hot missing under camera frustum (2) hot under vehicles (3) warm prefetch along velocity (4) background mips.

## Lazy load

- On New Game / Load: mount stock map header + spawn chunk only; stream hot ring before releasing fade-in.
- First frame may show skybox + loading bar if hot ring incomplete — prefer wait over popping holes (configurable).
- Far LOD can sample **stock heightfield** (always tiny) before fine bricks arrive.

## Unload

1. Ensure no pending edits unsaved for that chunk (or flush delta).
2. Drop GPU pages → CPU → optionally disk cache.
3. Keep **delta journal** for that chunk in the save slot even when unloaded.

## Edit + stream interaction

- Player edits mark chunk dirty in the **delta layer**, not the stock files.
- Flying debris does not pin chunks except where landing stamps occur — then those chunks enter hot priority.

## Failure modes

| Symptom | Cause | Mitigation |
|---|---|---|
| Hitch when turning | Sync load on main thread | Async only; show stale LOD |
| Thrashing near ring edge | No hysteresis | Enforce R_unload + time gate |
| Holes in world | Unload while visible | Frustum + ring tests before drop |
| Upload spike after cut | Whole field dirty | Cap stamps/frame; mass pile coalesce |

## Stage gating

- Stage 1: fixed small region may stay fully resident (streaming APIs stubbed).
- Stage 2+: real chunk residency for starter stock map.
- Large multi-field maps: same system, larger cold set.

## Related packages

`WP-S01` … `WP-S04` in [../WORK_PACKAGES.md](../WORK_PACKAGES.md).
