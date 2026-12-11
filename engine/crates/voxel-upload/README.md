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

Constants `PAGE_TABLE_SIZE` (`65536`) / `MAX_RESIDENT_BRICKS` (`32768`) must stay in sync with `voxel-march` shaders.
