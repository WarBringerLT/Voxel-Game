# voxel-march (WP-E05-min + WP-E06)

Budgeted upload **stub** (walkable minimum) and primary **ray marcher** into the E04 swapchain.

## Quick wire (I01)

```rust
use std::sync::mpsc;
use voxel_blocks::BlockTable;
use voxel_bricks::BrickMap;
use voxel_engine::app::{self, SurfaceInfo};
use voxel_march::{
    batch_all_bricks, upload_channel, CameraSnapshot, FlyCamera, MarchRenderer, MarchView,
};

struct Sim {
    cam: FlyCamera,
    tx: mpsc::Sender<voxel_march::BrickUploadBatch>,
}
// Snapshot returns CameraSnapshot; fixed_update calls cam.integrate + drain_upload_batch.

let (tx, rx) = upload_channel();
let initial = batch_all_bricks(&brick_map);
app::run(config, sim, move |surface: &SurfaceInfo<'_>| {
    let mut r = MarchRenderer::new(surface, rx, BlockTable::builtin());
    r.upload_initial(surface.queue, initial);
    r
});
```

See crate-root rustdoc for [`MarchView`], [`MarchHudCounters`], and CPU [`trace_brick_map`] for tests.

**Non-scope here:** LOD, skips, cascades, debris, strict per-frame upload caps (full WP-E05).