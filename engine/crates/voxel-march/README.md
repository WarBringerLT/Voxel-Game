# voxel-march (WP-E06 + WP-E07 + WP-E08 + WP-E10)

Primary **ray marcher** into the E04 swapchain, plus **skips + step heatmap**, **LOD rings**, and **cascade shadow default**. Brick upload / budgets live in [`voxel-upload`](../voxel-upload) (WP-E05); this crate re-exports that API and wraps residency with E07 column skips.

## Skips (WP-E07)

| Layer | Behaviour |
|---|---|
| Empty-brick | Page-table miss / empty local AABB → no cube DDA |
| Height | Column max solid Y: jump down onto terrain; **XZ macro jumps** above max / empty so sky rays do not crawl empty Y |
| Canopy | Ray ↔ per-brick solid AABB before cube DDA |

CPU A/B: `trace_brick_map_stats` with `TraceOptions::baseline()` vs `with_skips()`. Sky: `skyward_ray_above_grass_skips_empty_y_stacks`.

**F4** toggles the ray-step heatmap in `voxel_game` (cool = few steps, hot = many).

## LOD rings (WP-E08)

| Ring | Virtual cube | When |
|---|---|---|
| 0 | 1× | Near — ray distance below enter (with hysteresis) |
| 1 | 2× | Mid — OR of 2³ fine cells; DDA steps by 2 |
| 2 | 4× | Far — `2×` ring1 enter/exit (derived); DDA steps by 4 |

Hysteresis: promote past enter; demote inside exit (`exit < enter`). Defaults **96 / 72** cubes (ring2 at 192 / 144); `LodConfig::OFF` disables. GPU uniforms `lod_enter` / `lod_exit` (enter ≤ 0 ⇒ off).

CPU: `TraceOptions::with_lod(cfg)` · `select_lod` · tests `lod_near_is_fine_far_is_coarse_and_cuts_voxel_steps`.

## Shadows (WP-E10)

| Technique | Behaviour |
|---|---|
| **Cascades** (default) | Heightfield / brick-mip sun occlusion from column max-Y; near/mid/far strides |
| Ray taps | **Stub** — selectable, currently lit (no budgeted taps yet) |
| Off | Lambert only |

API: [`ShadowTechnique`] / [`ShadowQuality`] on [`MarchRenderer`].  
`voxel_game --shadow cascades|ray-taps|off` and **F5** cycle until WP-U02 settings UI.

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

See crate-root rustdoc for [`MarchView`], [`MarchHudCounters`], [`SkipFlags`], [`LodConfig`], [`ShadowTechnique`], and CPU [`trace_brick_map`].

## Far LOD (ring 3 + field proxy)

| Piece | Behaviour |
|---|---|
| Ring 3 (8×) | Past ~4 cubes/pixel a brick is its tight solid AABB, coloured from the header summary (no cube DDA). Bricks with < 16 solid cubes are see-through |
| Field proxy | Past ~5 cubes/pixel (±8 % per column) heightfield-safe brick columns (`ColumnSkip::overhang ≤ 16`) are one prism from column min to max; no page probes while marching |
| API | `MarchRenderer::set_far_lod(FarLod)`, `set_lod_debug(bool)` (`debug_mode` 2 tint) |

Details and numbers: [docs/research/FAR_LOD.md](../../../docs/research/FAR_LOD.md).

**Non-scope here:** LOD rings 2–3 (4× / heightfield), debris (E09). Upload caps: `voxel-upload`.
