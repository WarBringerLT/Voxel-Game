# voxel-march (WP-E05-min + WP-E06 + WP-E07)

Budgeted upload **stub** (walkable minimum), primary **ray marcher**, and **skips + step heatmap**.

## Skips (WP-E07)

| Layer | Behaviour |
|---|---|
| Empty-brick | Page-table miss / empty local AABB → no cube DDA |
| Height | Column max solid Y (interim grid until WP-E03) jumps rays down onto terrain |
| Canopy | Ray ↔ per-brick solid AABB before cube DDA |

CPU A/B: `trace_brick_map_stats` with `TraceOptions::baseline()` vs `with_skips()`.

**F4** toggles the ray-step heatmap in `voxel_game` (cool = few steps, hot = many).

## Quick wire (I01)

```rust
use std::sync::mpsc;
use voxel_blocks::BlockTable;
use voxel_bricks::BrickMap;
use voxel_engine::app::{self, SurfaceInfo};
use voxel_march::{
    batch_all_bricks, upload_channel, CameraSnapshot, FlyCamera, MarchRenderer, MarchView,
};

let (tx, rx) = upload_channel();
let initial = batch_all_bricks(&brick_map);
app::run(config, sim, move |surface: &SurfaceInfo<'_>| {
    let mut r = MarchRenderer::new(surface, rx, BlockTable::builtin());
    r.upload_initial(surface.device, surface.queue, initial);
    r
});
```

See crate-root rustdoc for [`MarchView`], [`MarchHudCounters`], [`SkipFlags`], and CPU [`trace_brick_map`].

**Non-scope here:** LOD rings (E08), cascades (E10), debris (E09), strict per-frame upload caps (full WP-E05).
