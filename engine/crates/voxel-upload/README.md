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
- Streaming warm/cold eviction policy beyond slot reuse (S01)

The resident atlas grows on demand: `PAGE_TABLE_SIZE` (`65536`) is the minimum page table (it doubles to keep load ≤ 0.5 and every probe run ≤ `MAX_PAGE_PROBES` = 64, which the shader matches); `MAX_RESIDENT_BRICKS` (`1 << 20`) is the ceiling. GPU cells are one byte per cube (block ids < 256), split into four `ATLAS_PART_BRICKS` (2^18 bricks = 128 MiB) storage bindings — the portable per-binding limit. Edits upload only dirty slots.
