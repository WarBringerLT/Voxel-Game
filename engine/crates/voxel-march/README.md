# voxel-march (WP-E06 + WP-E07 + WP-E08)

Primary **ray marcher** into the E04 swapchain, plus **skips + step heatmap** and **LOD ring 1**. Brick upload / budgets live in [`voxel-upload`](../voxel-upload) (WP-E05); this crate re-exports that API and wraps residency with E07 column skips.

## Skips (WP-E07)

| Layer | Behaviour |
|---|---|
| Empty-brick | Page-table miss / empty local AABB → no cube DDA |
| Height | Column max solid Y (interim grid until WP-E03) jumps rays down onto terrain |
| Canopy | Ray ↔ per-brick solid AABB before cube DDA |

CPU A/B: `trace_brick_map_stats` with `TraceOptions::baseline()` vs `with_skips()`.

**F4** toggles the ray-step heatmap in `voxel_game` (cool = few steps, hot = many).

## LOD ring 1 (WP-E08)

| Ring | Virtual cube | When |
|---|---|---|
| 0 | 1× | Near — ray distance below enter (with hysteresis) |
| 1 | 2× | Far — OR of 2³ fine cells; DDA steps by 2 |

Hysteresis: promote to 2× only past `ring1_enter`; demote to 1× only inside `ring1_exit` (`exit < enter`). Defaults ~256 / 192 cubes; `LodConfig::OFF` disables. GPU uniforms `lod_enter` / `lod_exit` (enter ≤ 0 ⇒ off).

CPU: `TraceOptions::with_lod(cfg)` · `select_lod` · tests `lod_near_is_fine_far_is_coarse_and_cuts_voxel_steps`.

## Quick wire (I01)

```rust
use std::sync::mpsc;
use voxel_blocks::BlockTable;
use voxel_bricks::BrickMap;
use voxel_engine::app::{self, SurfaceInfo};
use voxel_march::{
    batch_all_bricks, upload_channel, CameraSnapshot, FlyCamera, MarchRenderer, MarchView,
    UploadQueue,
};

// Snapshot returns CameraSnapshot; fixed_update integrates camera + UploadQueue.

let (tx, rx) = upload_channel();
let mut upload_q = UploadQueue::with_default_budget();
let initial = batch_all_bricks(&brick_map);
app::run(config, sim, move |surface: &SurfaceInfo<'_>| {
    let mut r = MarchRenderer::new(surface, rx, BlockTable::builtin());
    r.upload_initial(surface.device, surface.queue, initial);
    r
});
```

See crate-root rustdoc for [`MarchView`], [`MarchHudCounters`], [`SkipFlags`], [`LodConfig`], and CPU [`trace_brick_map`].

**Non-scope here:** LOD rings 2–3 (4× / heightfield), cascades (E10), debris (E09). Upload caps: `voxel-upload`.
