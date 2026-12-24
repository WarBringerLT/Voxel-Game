//! Headless march: upload a slab, render one frame, read back centre pixel.

use std::env;
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use voxel_blocks::BlockTable;
use voxel_bricks::{BrickMap, VoxelBox, VoxelPos};
use voxel_engine::app::{RenderTarget, SurfaceInfo};
use voxel_engine::gpu::{AdapterSelectError, GpuConfig, GpuContext, GpuError};
use voxel_march::{
    BrickGpuUpdate, BrickUploadBatch, CameraSnapshot, MacroWordBatch, MarchRenderer,
    batch_all_bricks, macro_channel, trace_camera_center, upload_channel,
};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;

fn gpu_required() -> bool {
    env::var("VOXEL_REQUIRE_GPU").is_ok_and(|v| v == "1")
}

fn vulkan_missing(error: &GpuError) -> bool {
    match error {
        GpuError::AdapterSelect(AdapterSelectError::NoAdapters) => true,
        other => {
            let msg = other.to_string();
            msg.contains("Vulkan could not be initialised") || msg.contains("no Vulkan adapter")
        }
    }
}

/// Both GPU tests share one device. libtest runs them together, and two
/// `poll(Wait)` calls on that device can leave one readback unfinished.
/// Hold this for the whole render and readback.
fn gpu_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Linux CI uses lavapipe. The first march readback can spend more than 30s
/// compiling and submitting, and `PollType::Wait` then returns `Timeout` even
/// though the next test on the same device finishes at once. Keep polling
/// until the map callback arrives or this budget is gone.
const GPU_READBACK_BUDGET: Duration = Duration::from_secs(120);

fn wait_for_readback(
    device: &wgpu::Device,
    done_rx: &mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
) {
    let deadline = Instant::now() + GPU_READBACK_BUDGET;
    loop {
        match done_rx.try_recv() {
            Ok(mapped) => {
                mapped.expect("map ok");
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => panic!("map callback dropped"),
            Err(mpsc::TryRecvError::Empty) => {}
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero(),
            "GPU readback timed out after {}s",
            GPU_READBACK_BUDGET.as_secs()
        );
        let slice = remaining.min(Duration::from_secs(1));
        match device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(slice),
        }) {
            Ok(_) => {}
            Err(wgpu::PollError::Timeout) => {}
            Err(error) => panic!("poll: {error}"),
        }
    }
}

fn shared_context() -> Option<&'static GpuContext> {
    static CTX: OnceLock<Result<GpuContext, String>> = OnceLock::new();
    let result = CTX.get_or_init(|| match GpuContext::new(&GpuConfig::default()) {
        Ok(ctx) => Ok(ctx),
        Err(error) if vulkan_missing(&error) => Err(error.to_string()),
        Err(error) => panic!("GPU context creation failed: {error}"),
    });
    match result {
        Ok(ctx) => Some(ctx),
        Err(error) => {
            if gpu_required() {
                panic!("GPU required but unavailable: {error}");
            }
            eprintln!("SKIPPED headless_march: {error} (set VOXEL_REQUIRE_GPU=1 to fail instead)");
            None
        }
    }
}

fn test_map() -> BrickMap {
    let mut map = BrickMap::new();
    map.fill(
        VoxelBox::from_min_size(VoxelPos::new(0, 0, 0), [64, 6, 64]),
        2,
    )
    .expect("fill");
    map.fill(
        VoxelBox::from_min_size(VoxelPos::new(8, 6, 8), [8, 8, 8]),
        5,
    )
    .expect("pillar");
    map
}

#[test]
fn cpu_trace_finds_ground_block() {
    let map = test_map();
    let cam = CameraSnapshot::TEST_OVER_SLAB;
    let hit = trace_camera_center(&map, cam, WIDTH as f32 / HEIGHT as f32).expect("hit");
    assert_eq!(hit.block_id, 2);
}

#[test]
fn gpu_render_centre_pixel_not_sky() {
    let _gpu = gpu_test_lock();
    let Some(ctx) = shared_context() else {
        return;
    };
    let device = ctx.device();
    let queue = ctx.queue();

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("march_test_target"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

    let (_tx, rx) = upload_channel();
    let surface = SurfaceInfo {
        gpu: ctx,
        device,
        queue,
        format: wgpu::TextureFormat::Rgba8Unorm,
        width: WIDTH,
        height: HEIGHT,
    };
    let mut renderer = MarchRenderer::new(&surface, rx, BlockTable::builtin());
    renderer.upload_initial(device, queue, batch_all_bricks(&test_map()));

    let camera = CameraSnapshot::TEST_OVER_SLAB;

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("march_test_encoder"),
    });
    renderer.poll_uploads(device, queue);
    renderer.draw(
        &mut RenderTarget {
            device,
            queue,
            encoder: &mut encoder,
            view: &view,
            format: wgpu::TextureFormat::Rgba8Unorm,
            width: WIDTH,
            height: HEIGHT,
        },
        camera,
        WIDTH as f32 / HEIGHT as f32,
    );

    // wgpu requires copy row pitch aligned to 256 bytes.
    const COPY_ROW_PITCH: u32 = 256;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("march_readback"),
        size: u64::from(COPY_ROW_PITCH),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: WIDTH / 2,
                y: HEIGHT / 2,
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(COPY_ROW_PITCH),
                rows_per_image: Some(1),
            },
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));

    let (done_tx, done_rx) = mpsc::channel();
    readback.map_async(wgpu::MapMode::Read, .., move |r| {
        done_tx.send(r).ok();
    });
    wait_for_readback(device, &done_rx);

    let data = readback.get_mapped_range(..).expect("mapped range");
    let rgba = [data[0], data[1], data[2], data[3]];
    drop(data);
    readback.unmap();

    // Must be terrain, not sky/fog beige. Fog beige is ~ (209,199,173) on
    // Rgba8Unorm; sky zenith is ~ (115,158,235). Shaded dirt can be very dark.
    assert!(
        rgba[2] < 120 && !(rgba[0] > 180 && rgba[1] > 170 && rgba[2] > 140),
        "expected terrain centre pixel (not sky/fog), got {rgba:?}"
    );

    if let Ok(path) = env::var("VOXEL_MARCH_PNG") {
        // Optional full-frame capture for debugging.
        save_full_frame(ctx, queue, &texture, PathBuf::from(path));
    }
}

/// Regression: negative pitch must put terrain in the lower FOV (not upside-down).
///
/// A mistaken `ndc.y = 1 - uv.y * 2` with UV derived from Y-up clip space flips
/// the image so ground fills the upper half when looking down.
#[test]
fn gpu_looking_down_puts_ground_in_lower_fov() {
    let _gpu = gpu_test_lock();
    let Some(ctx) = shared_context() else {
        return;
    };
    let device = ctx.device();
    let queue = ctx.queue();

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("march_orient_target"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

    let (_tx, rx) = upload_channel();
    let surface = SurfaceInfo {
        gpu: ctx,
        device,
        queue,
        format: wgpu::TextureFormat::Rgba8Unorm,
        width: WIDTH,
        height: HEIGHT,
    };
    let mut renderer = MarchRenderer::new(&surface, rx, BlockTable::builtin());
    renderer.upload_initial(device, queue, batch_all_bricks(&test_map()));

    // Over the slab, looking down — sky toward the top of the frame, ground
    // toward the bottom when NDC Y matches wgpu clip space. Pitch keeps the top
    // row ~6° above the horizon: below it the far-field farmland backdrop
    // (not sky) is drawn, which would make both rows ground-coloured.
    let camera = CameraSnapshot::new([32.0, 28.0, 32.0], 0.0, -0.5);

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("march_orient_encoder"),
    });
    renderer.poll_uploads(device, queue);
    renderer.draw(
        &mut RenderTarget {
            device,
            queue,
            encoder: &mut encoder,
            view: &view,
            format: wgpu::TextureFormat::Rgba8Unorm,
            width: WIDTH,
            height: HEIGHT,
        },
        camera,
        WIDTH as f32 / HEIGHT as f32,
    );

    const COPY_ROW_PITCH: u32 = 256;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("march_orient_readback"),
        size: u64::from(COPY_ROW_PITCH) * 2,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    // Texture row 0 is the top of the frame in wgpu.
    for (slot, y) in [(0u64, 4u32), (1u64, HEIGHT - 5)] {
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: WIDTH / 2,
                    y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: slot * u64::from(COPY_ROW_PITCH),
                    bytes_per_row: Some(COPY_ROW_PITCH),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }
    queue.submit(Some(encoder.finish()));

    let (done_tx, done_rx) = mpsc::channel();
    readback.map_async(wgpu::MapMode::Read, .., move |r| {
        done_tx.send(r).ok();
    });
    wait_for_readback(device, &done_rx);

    let data = readback.get_mapped_range(..).expect("mapped range");
    let top = [data[0], data[1], data[2]];
    let bottom = [
        data[COPY_ROW_PITCH as usize],
        data[COPY_ROW_PITCH as usize + 1],
        data[COPY_ROW_PITCH as usize + 2],
    ];
    drop(data);
    readback.unmap();

    let top_skyish = top[2] as i32 - top[1] as i32;
    let bottom_skyish = bottom[2] as i32 - bottom[1] as i32;
    assert!(
        top_skyish > bottom_skyish,
        "looking down: top pixel should be more sky-like (higher B−G) than bottom; \
         top={top:?} bottom={bottom:?} (NDC Y likely inverted)"
    );
    // Bottom should look like shaded terrain (not sky/fog beige).
    assert!(
        bottom[2] < 140 && !(bottom[0] > 180 && bottom[1] > 170 && bottom[2] > 140),
        "looking down: bottom FOV should hit ground, got {bottom:?}"
    );
}

fn save_full_frame(ctx: &GpuContext, queue: &wgpu::Queue, texture: &wgpu::Texture, path: PathBuf) {
    use std::sync::mpsc;
    let device = ctx.device();
    let bytes_per_row = WIDTH * 4;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(bytes_per_row * HEIGHT),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(HEIGHT),
            },
        },
        wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));
    let (tx, rx) = mpsc::channel();
    readback.map_async(wgpu::MapMode::Read, .., move |r| {
        tx.send(r).ok();
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(30)),
        })
        .ok();
    rx.recv_timeout(Duration::from_secs(30)).ok();
    let data = readback.get_mapped_range(..).expect("mapped");
    let file = File::create(&path).unwrap();
    let mut encoder = png::Encoder::new(BufWriter::new(file), WIDTH, HEIGHT);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&data).unwrap();
}

fn full_frame(ctx: &GpuContext, renderer: &mut MarchRenderer) -> Vec<u8> {
    let device = ctx.device();
    let queue = ctx.queue();
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("march_stream_target"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("march_stream_encoder"),
    });
    renderer.draw(
        &mut RenderTarget {
            device,
            queue,
            encoder: &mut encoder,
            view: &view,
            format: wgpu::TextureFormat::Rgba8Unorm,
            width: WIDTH,
            height: HEIGHT,
        },
        CameraSnapshot::TEST_OVER_SLAB,
        WIDTH as f32 / HEIGHT as f32,
    );
    // WIDTH × 4 is already a multiple of the 256-byte row alignment.
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("march_stream_readback"),
        size: u64::from(WIDTH * HEIGHT * 4),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 4),
                rows_per_image: Some(HEIGHT),
            },
        },
        texture.size(),
    );
    queue.submit(Some(encoder.finish()));
    let (done_tx, done_rx) = mpsc::channel();
    readback.map_async(wgpu::MapMode::Read, .., move |r| {
        done_tx.send(r).ok();
    });
    wait_for_readback(device, &done_rx);
    let data = readback.get_mapped_range(..).expect("mapped range");
    data.to_vec()
}

/// Streaming changes reach the GPU: bricks removed and added through the
/// upload channel draw the same picture as uploading the result from scratch.
#[test]
fn gpu_incremental_uploads_match_a_fresh_upload() {
    let _gpu = gpu_test_lock();
    let Some(ctx) = shared_context() else {
        return;
    };
    let device = ctx.device();
    let queue = ctx.queue();
    let surface = SurfaceInfo {
        gpu: ctx,
        device,
        queue,
        format: wgpu::TextureFormat::Rgba8Unorm,
        width: WIDTH,
        height: HEIGHT,
    };

    // Start without the pillar and with a wall that will be streamed out.
    let mut start = BrickMap::new();
    start
        .fill(
            VoxelBox::from_min_size(VoxelPos::new(0, 0, 0), [64, 6, 64]),
            2,
        )
        .expect("fill");
    let wall = VoxelBox::from_min_size(VoxelPos::new(0, 8, 24), [64, 16, 8]);
    start.fill(wall, 5).expect("wall");

    let (tx, rx) = upload_channel();
    let mut streamed = MarchRenderer::new(&surface, rx, BlockTable::builtin());
    streamed.set_retain_cpu_cells(false);
    streamed.upload_initial(device, queue, batch_all_bricks(&start));
    let before = full_frame(ctx, &mut streamed);

    let end = test_map();
    let gone = batch_all_bricks(&start)
        .updates
        .into_iter()
        .filter(|u| end.brick(u.pos).is_none())
        .map(|u| BrickGpuUpdate {
            pos: u.pos,
            removed: true,
            record: None,
        })
        .collect();
    tx.send(BrickUploadBatch {
        updates: gone,
        upload_bytes: 0,
        hint: Default::default(),
    })
    .expect("send removals");
    tx.send(batch_all_bricks(&end)).expect("send adds");
    // The frame budget may leave the second batch for the next poll.
    streamed.poll_uploads(device, queue);
    streamed.poll_uploads(device, queue);
    let after = full_frame(ctx, &mut streamed);

    let (_tx, rx) = upload_channel();
    let mut fresh = MarchRenderer::new(&surface, rx, BlockTable::builtin());
    fresh.set_retain_cpu_cells(false);
    fresh.upload_initial(device, queue, batch_all_bricks(&end));
    let want = full_frame(ctx, &mut fresh);

    assert_ne!(before, want, "the two maps must look different");
    let differing = after.iter().zip(&want).filter(|(a, b)| a != b).count();
    assert_eq!(differing, 0, "streamed frame differs from a fresh upload");
}

/// T2.3/T2.4 regression: a whole batch sent on the macro channel must
/// actually reach the GPU grid. The drain's supersede logic once dropped
/// the LAST whole batch (off-by-one in `macro_superseded_prefix`), which
/// silently disabled the entire coarse tier: the grid side stayed at the
/// provisional 8 and `macro_grid.w` never enabled. A dirty batch for a
/// side the renderer never configured must stay dropped (stale), and one
/// for the configured side must not disturb the grid.
#[test]
fn gpu_macro_whole_batch_reaches_the_grid() {
    let _gpu = gpu_test_lock();
    let Some(ctx) = shared_context() else {
        return;
    };
    let device = ctx.device();
    let queue = ctx.queue();
    let surface = SurfaceInfo {
        gpu: ctx,
        device,
        queue,
        format: wgpu::TextureFormat::Rgba8Unorm,
        width: WIDTH,
        height: HEIGHT,
    };
    let (_tx, rx) = upload_channel();
    let mut renderer = MarchRenderer::new(&surface, rx, BlockTable::builtin());
    renderer.upload_initial(device, queue, batch_all_bricks(&test_map()));
    assert_eq!(renderer.macro_grid_side(), 8, "provisional until a batch");

    let (macro_tx, macro_rx) = macro_channel();
    renderer.set_macro_channel(macro_rx);
    // Stale dirty batch for a side the renderer never saw: must drop.
    macro_tx
        .send(MacroWordBatch {
            side: 192,
            whole: false,
            slots: vec![0],
            words: vec![7],
        })
        .expect("send stale dirty");
    // The whole batch: reconfigures the grid at its side.
    macro_tx
        .send(MacroWordBatch {
            side: 64,
            whole: true,
            slots: Vec::new(),
            words: vec![42; 64 * 64],
        })
        .expect("send whole batch");
    // A dirty batch for the now-configured side: applies in place.
    macro_tx
        .send(MacroWordBatch {
            side: 64,
            whole: false,
            slots: vec![3],
            words: vec![99],
        })
        .expect("send dirty");
    renderer.poll_uploads(device, queue);
    assert_eq!(
        renderer.macro_grid_side(),
        64,
        "the whole batch must reconfigure the grid"
    );
    // One more poll with an empty channel must be a no-op (side stays).
    renderer.poll_uploads(device, queue);
    assert_eq!(renderer.macro_grid_side(), 64);
}
