//! Streaming upload cost on the render thread (ignored; needs Vulkan, e.g.
//! lavapipe). Drives a 3-bricks-tall window one brick column per frame
//! across a resident set of ~0.8 M bricks, like a tractor at speed, and times
//! `poll_uploads` (apply + GPU writes + skip-grid re-centre).
//!
//! `cargo test -p voxel-march --release --test upload_bench -- --ignored --nocapture`

use std::time::{Duration, Instant};

use voxel_blocks::BlockTable;
use voxel_bricks::{BrickMask, BrickPos};
use voxel_engine::app::SurfaceInfo;
use voxel_engine::gpu::{GpuConfig, GpuContext};
use voxel_march::{
    BrickGpuUpdate, BrickUploadBatch, GpuBrickRecord, MarchRenderer, upload_channel,
};

const R: i32 = 256;
const TALL: i32 = 3;
const FRAMES: i32 = 240;

fn record(pos: BrickPos) -> GpuBrickRecord {
    let mut cells = Box::new([0u8; 512]);
    for (i, c) in cells.iter_mut().enumerate() {
        *c = 1 + ((i as i32 + pos.x * 7 + pos.z * 13) & 7) as u8;
    }
    GpuBrickRecord {
        pos,
        revision: 1,
        mask: BrickMask::FULL,
        cells: Some(cells),
        summary: [0, 0],
    }
}

fn strip(x: i32, removed: bool) -> Vec<BrickGpuUpdate> {
    let mut out = Vec::new();
    for z in -R..=R {
        for y in 0..TALL {
            let pos = BrickPos::new(x, y, z);
            out.push(BrickGpuUpdate {
                pos,
                removed,
                record: (!removed).then(|| record(pos)),
            });
        }
    }
    out
}

#[test]
#[ignore = "benchmark; needs a Vulkan device"]
fn streaming_upload_cost() {
    let Ok(ctx) = GpuContext::new(&GpuConfig::default()) else {
        eprintln!("SKIPPED: no Vulkan");
        return;
    };
    let device = ctx.device();
    let queue = ctx.queue();
    let (tx, rx) = upload_channel();
    let surface = SurfaceInfo {
        gpu: &ctx,
        device,
        queue,
        format: wgpu::TextureFormat::Rgba8Unorm,
        width: 64,
        height: 64,
    };
    let mut renderer = MarchRenderer::new(&surface, rx, BlockTable::builtin());
    let eye = |x: i32| [x as f32 * 8.0, 40.0, 0.0];
    renderer.follow_camera(eye(0));
    // Initial window, column strips (so slots interleave like real loading).
    for x in -R..=R {
        let updates = strip(x, false);
        renderer.upload_initial(
            device,
            queue,
            BrickUploadBatch {
                updates,
                upload_bytes: 0,
                hint: Default::default(),
            },
        );
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let mut times = Vec::new();
    for f in 1..=FRAMES {
        // Leave the back strip, enter the front one.
        let mut updates = strip(-R + f - 1, true);
        updates.extend(strip(R + f, false));
        tx.send(BrickUploadBatch {
            updates,
            upload_bytes: 0,
            hint: Default::default(),
        })
        .unwrap();
        renderer.follow_camera(eye(f));
        let t = Instant::now();
        renderer.poll_uploads(device, queue);
        times.push(t.elapsed());
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
    }
    times.sort();
    let mean: Duration = times.iter().sum::<Duration>() / times.len() as u32;
    let per = (2 * R + 1) * TALL;
    println!(
        "poll_uploads, {per} adds + {per} removes per frame: mean {:.2} ms, p50 {:.2}, p95 {:.2}, max {:.2} ms",
        mean.as_secs_f64() * 1e3,
        times[times.len() / 2].as_secs_f64() * 1e3,
        times[times.len() * 95 / 100].as_secs_f64() * 1e3,
        times[times.len() - 1].as_secs_f64() * 1e3,
    );
}
