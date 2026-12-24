# voxel-upload (WP-E05)

Budgeted CPU→GPU brick page/atlas upload: per-frame brick and MB caps, dirty-brick drain, resident set, and queryable counters.

## API (sim / render)

| Role | Type |
|---|---|
| Caps | [`UploadBudget`] — `max_bricks` + `max_bytes` per frame |
| Queue | [`UploadQueue`] — absorb `BrickMap` dirty, emit capped [`BrickUploadBatch`] |
| Counters | [`UploadCounters`] — pending dirty, last-frame bricks/bytes, totals |
| Resident | [`ResidentBricks`] — CPU mirror of GPU atlas slots + page table |
| Device | [`DeviceLimitRequest`] — sizes `voxel_engine::gpu` merges into wgpu limits |

Walkable path: `batch_all_bricks` + `upload_initial` still works uncapped once; ongoing edits go through [`UploadQueue`].

## Non-scope

- WGSL / marcher (`voxel-march`, WP-E06)
- Leave-world debris draw (E09)

The resident atlas grows on demand: `PAGE_TABLE_SIZE` (`65536`) is the minimum page table (it doubles to keep load ≤ 0.5 and every probe run ≤ `MAX_PAGE_PROBES` = 64, which the shader matches); `MAX_RESIDENT_BRICKS` (`1 << 22`) is the ceiling. GPU cells are one byte per cube (block ids < 256), split into four `ATLAS_PART_BRICKS` (2^18 bricks = 128 MiB) storage bindings — the portable per-binding limit. Edits upload only dirty slots.

Full-atlas overflow is eviction, never a drop: when the resident set passes a high water mark (85 % of capacity) a lazy max-heap evicts the farthest brick columns down to the low water (60 %) — hysteresis so the boundary does not thrash. The rank key is column distance to the camera, stamped at insert, with in-window pinning and a velocity key so bricks behind the movement go first. Evicted positions leave the page table (the shader probes them as empty) and are handed back through `take_evicted()` so the streamer can refetch. Streaming budgets are capped below capacity (`FINE_BUDGET_CAP` in the game's `settings.rs`), so eviction only trims the out-of-window trailing shell. Design: `docs/research/RENDER_DISTANCE_PLAN.md` P1.1/P1.3.
