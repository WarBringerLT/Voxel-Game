//! World pass speed-ups over a generated farm (hills, crop fields, fences,
//! trees, a barn, a silo, residue, the backdrop forest and the horizon):
//!
//! * the beam pre-pass draws the same picture as tracing every ray from the
//!   eye, with fewer primary steps;
//! * temporal upscaling converges on a still camera, drops its history on a
//!   camera jump and stays close to the plain picture.
//!
//! Skips (prints `SKIPPED`) without a Vulkan adapter unless
//! `VOXEL_REQUIRE_GPU=1`. Step counts and lavapipe timings are printed
//! (`--nocapture`); lavapipe is CPU-bound, so only ratios mean anything.

use std::sync::{Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use voxel_blocks::BlockTable;
use voxel_bricks::{BrickMap, VoxelBox, VoxelPos};
use voxel_engine::app::{RenderTarget, SurfaceInfo};
use voxel_engine::gpu::{AdapterSelectError, GpuConfig, GpuContext, GpuError};
use voxel_march::{
    CameraSnapshot, FarLod, LodConfig, MarchRenderer, batch_all_bricks, upload_channel,
};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Map half-size in cubes (the map is `[-HALF, HALF)²`).
const HALF: i32 = 512;

fn gpu_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

fn context() -> Option<&'static GpuContext> {
    static CTX: OnceLock<Result<GpuContext, String>> = OnceLock::new();
    let result = CTX.get_or_init(|| match GpuContext::new(&GpuConfig::default()) {
        Ok(ctx) => Ok(ctx),
        Err(error) => {
            let missing = matches!(
                error,
                GpuError::AdapterSelect(AdapterSelectError::NoAdapters)
            ) || error
                .to_string()
                .contains("Vulkan could not be initialised")
                || error.to_string().contains("no Vulkan adapter");
            if !missing {
                panic!("GPU context creation failed: {error}");
            }
            Err(error.to_string())
        }
    });
    match result {
        Ok(ctx) => Some(ctx),
        Err(error) => {
            if std::env::var("VOXEL_REQUIRE_GPU").is_ok_and(|v| v == "1") {
                panic!("GPU required but unavailable: {error}");
            }
            eprintln!("SKIPPED world_pass: {error}");
            None
        }
    }
}

fn ground(x: i32, z: i32) -> i32 {
    let (fx, fz) = (x as f32, z as f32);
    let h = 12.0
        + 6.0 * (fx * 0.011).sin()
        + 5.0 * (fz * 0.017).cos()
        + 3.0 * ((fx + fz) * 0.031).sin();
    h as i32
}

fn hash(x: i32, z: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B9) ^ (z as u32).wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 12)
}

fn column(map: &mut BrickMap, x: i32, y0: i32, z: i32, height: i32, id: u16) {
    if height > 0 {
        map.fill(
            VoxelBox::from_min_size(VoxelPos::new(x, y0, z), [1, height, 1]),
            id,
        )
        .expect("fill");
    }
}

/// The generated farm (built once; ~1024² cubes).
fn farm() -> &'static BrickMap {
    static MAP: OnceLock<BrickMap> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut map = BrickMap::new();
        for z in -HALF..HALF {
            for x in -HALF..HALF {
                let g = ground(x, z);
                column(&mut map, x, 0, z, g, 1);
                map.set(VoxelPos::new(x, g, z), 2);
            }
        }
        // Wheat: thin stems on a 3-cube pitch.
        for z in (-300..-60).step_by(3) {
            for x in (-300..-60).step_by(3) {
                let g = ground(x, z) + 1;
                let id = if hash(x, z).is_multiple_of(5) { 12 } else { 13 };
                column(&mut map, x, g, z, 7 + (hash(x, z) % 3) as i32, id);
            }
        }
        // Sunflowers: tall stems with heads.
        for z in (-40..120).step_by(6) {
            for x in (-300..-120).step_by(6) {
                let g = ground(x, z) + 1;
                column(&mut map, x, g, z, 16, 41);
                map.fill(
                    VoxelBox::from_min_size(VoxelPos::new(x - 1, g + 16, z - 1), [3, 1, 3]),
                    42,
                )
                .expect("head");
            }
        }
        // Fence along z = 140: posts and two thin rails.
        for x in -420..420 {
            let g = ground(x, 140) + 1;
            if x % 12 == 0 {
                column(&mut map, x, g, 140, 11, 26);
            } else {
                map.set(VoxelPos::new(x, g + 4, 140), 26);
                map.set(VoxelPos::new(x, g + 8, 140), 26);
            }
        }
        // Trees: trunks and leafy crowns with holes.
        for tz in 0..6 {
            for tx in 0..6 {
                let cx = 100 + tx * 60 + (hash(tx, tz) % 17) as i32;
                let cz = -450 + tz * 60 + (hash(tz, tx) % 17) as i32;
                let g = ground(cx, cz) + 1;
                map.fill(
                    VoxelBox::from_min_size(VoxelPos::new(cx - 1, g, cz - 1), [3, 30, 3]),
                    4,
                )
                .expect("trunk");
                let top = g + 30;
                for dy in -8..10 {
                    for dz in -11..=11 {
                        for dx in -11..=11 {
                            let r2 = dx * dx + dz * dz + dy * dy * 2;
                            if r2 < 120 && hash(cx + dx * 7 + dy, cz + dz * 13 - dy) % 10 < 7 {
                                map.set(VoxelPos::new(cx + dx, top + dy, cz + dz), 5);
                            }
                        }
                    }
                }
            }
        }
        // Barn: plank walls and a flat roof.
        let (bx0, bz0, bx1, bz1) = (150, 150, 232, 214);
        let by = ground(190, 180);
        for z in bz0..bz1 {
            for x in bx0..bx1 {
                let wall = x == bx0 || x == bx1 - 1 || z == bz0 || z == bz1 - 1;
                let door = z == bz0 && (176..200).contains(&x);
                if wall && !door {
                    column(&mut map, x, by, z, 40, 10);
                }
                map.set(VoxelPos::new(x, by + 40, z), 18);
            }
        }
        // Silo: a tall tower far from the eye views.
        map.fill(
            VoxelBox::from_min_size(VoxelPos::new(-260, 0, 330), [20, 130, 20]),
            28,
        )
        .expect("silo");
        map
    })
}

/// Residue bytes over a mown strip (16 × 16 cube columns per tile).
fn residue_tiles() -> Vec<((i32, i32), [u8; 256])> {
    let mut out = Vec::new();
    for tz in -6..6 {
        for tx in -28..-20 {
            let mut bytes = [0u8; 256];
            for (i, b) in bytes.iter_mut().enumerate() {
                *b = 0x10 + ((i as u8 % 3) << 4) + 1;
            }
            out.push(((tx, tz), bytes));
        }
    }
    out
}

fn eye(x: f32, above: f32, z: f32) -> [f32; 3] {
    [x, ground(x as i32, z as i32) as f32 + above, z]
}

/// Views over the farm: eye height, aerial, low under crowns, along the
/// fence, out over the forest backdrop, straight down, skyward.
fn views() -> Vec<(&'static str, CameraSnapshot)> {
    vec![
        (
            "field",
            CameraSnapshot::new(eye(-180.0, 60.0, -320.0), 0.3, -0.05),
        ),
        (
            "aerial",
            CameraSnapshot::new([-500.0, 400.0, -500.0], 0.785, -0.45),
        ),
        (
            "crowns",
            CameraSnapshot::new(eye(90.0, 60.0, -470.0), 0.6, 0.15),
        ),
        (
            "fence",
            CameraSnapshot::new(eye(-350.0, 30.0, 120.0), 1.57, -0.02),
        ),
        ("edge", CameraSnapshot::new(eye(450.0, 80.0, 0.0), 1.2, 0.0)),
        ("down", CameraSnapshot::new([0.0, 300.0, 0.0], 0.4, -1.2)),
        (
            "barn",
            CameraSnapshot::new(eye(120.0, 60.0, 100.0), 0.9, 0.02),
        ),
    ]
}

struct Target {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
    format: wgpu::TextureFormat,
}

fn target(device: &wgpu::Device) -> Target {
    target_sized(device, WIDTH, HEIGHT)
}

/// `width * 4` must be a multiple of 256 (row pitch of the readback).
fn target_sized(device: &wgpu::Device, width: u32, height: u32) -> Target {
    target_fmt(device, width, height, FORMAT)
}

fn target_fmt(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> Target {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("world_pass_target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Target {
        texture,
        view,
        size: (width, height),
        format,
    }
}

fn wait(device: &wgpu::Device, rx: &mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>) {
    let deadline = Instant::now() + Duration::from_secs(300);
    loop {
        if let Ok(r) = rx.try_recv() {
            r.expect("map ok");
            return;
        }
        assert!(Instant::now() < deadline, "GPU readback timed out");
        match device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(1)),
        }) {
            Ok(_) | Err(wgpu::PollError::Timeout) => {}
            Err(e) => panic!("poll: {e}"),
        }
    }
}

/// Draws one frame (march + present) and reads the target back.
fn frame(
    ctx: &GpuContext,
    renderer: &mut MarchRenderer,
    target: &Target,
    camera: CameraSnapshot,
) -> Vec<u8> {
    frame_with(ctx, renderer, target, camera, |_, _| {})
}

/// [`frame`] with `between(renderer, target)` recorded after the march and
/// before present (where the game draws vehicles and particles).
fn frame_with(
    ctx: &GpuContext,
    renderer: &mut MarchRenderer,
    target: &Target,
    camera: CameraSnapshot,
    between: impl FnOnce(&MarchRenderer, &mut RenderTarget<'_>),
) -> Vec<u8> {
    let device = ctx.device();
    let queue = ctx.queue();
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("world_pass_encoder"),
    });
    renderer.poll_uploads(device, queue);
    let (width, height) = target.size;
    let mut rt = RenderTarget {
        device,
        queue,
        encoder: &mut encoder,
        view: &target.view,
        format: target.format,
        width,
        height,
    };
    renderer.draw(&mut rt, camera, width as f32 / height as f32);
    between(renderer, &mut rt);
    renderer.present(&mut rt);
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("world_pass_readback"),
        size: u64::from(width * height * 4),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        target.texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
        },
        target.texture.size(),
    );
    queue.submit(Some(encoder.finish()));
    let (tx, rx) = mpsc::channel();
    readback.map_async(wgpu::MapMode::Read, .., move |r| {
        tx.send(r).ok();
    });
    wait(device, &rx);
    let data = readback.get_mapped_range(..).expect("mapped").to_vec();
    readback.unmap();
    data
}

fn farm_renderer(ctx: &GpuContext) -> MarchRenderer {
    farm_renderer_fmt(ctx, FORMAT)
}

fn farm_renderer_fmt(ctx: &GpuContext, format: wgpu::TextureFormat) -> MarchRenderer {
    let device = ctx.device();
    let queue = ctx.queue();
    let (_tx, rx) = upload_channel();
    let surface = SurfaceInfo {
        gpu: ctx,
        device,
        queue,
        format,
        width: WIDTH,
        height: HEIGHT,
    };
    let mut r = MarchRenderer::new(&surface, rx, BlockTable::builtin());
    r.set_backdrop_forest(Some([-HALF as f32, -HALF as f32, HALF as f32, HALF as f32]));
    r.upload_initial(device, queue, batch_all_bricks(farm()));
    r.sync_residue_tiles(&residue_tiles(), 1, true);
    r
}

/// LOD setups: the default rings, and rings pulled in so ring 2 / ring 3 /
/// the field proxy all fall inside the 1 km map.
fn lod_setups() -> Vec<(&'static str, LodConfig, FarLod)> {
    vec![
        ("default", LodConfig::default(), FarLod::default()),
        (
            "near-rings",
            LodConfig {
                enabled: true,
                ring1_enter: 96.0,
                ring1_exit: 72.0,
            },
            FarLod {
                distance_scale: 0.5,
                ..FarLod::default()
            },
        ),
    ]
}

/// Optional debug capture (`WORLD_PASS_PNG=dir`).
fn save_png(path: &str, rgba: &[u8]) {
    let file = std::fs::File::create(path).expect("png file");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), WIDTH, HEIGHT);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .expect("png header")
        .write_image_data(rgba)
        .expect("png data");
}

/// World steps per pixel from a step-readout frame.
fn steps(data: &[u8]) -> Vec<u32> {
    data.chunks_exact(4)
        .map(|p| u32::from(p[0]) | u32::from(p[1]) << 8)
        .collect()
}

fn mean(v: &[u32]) -> f64 {
    v.iter().map(|&s| f64::from(s)).sum::<f64>() / v.len().max(1) as f64
}

/// Pre-pass on draws the picture of pre-pass off (all views, both LOD
/// setups), and never needs more primary steps.
#[test]
fn beam_prepass_matches_full_march() {
    let _gpu = gpu_lock();
    let Some(ctx) = context() else {
        return;
    };
    let mut r = farm_renderer(ctx);
    let tgt = target(ctx.device());
    let mut total = [0.0f64; 2];
    let mut pixels = 0usize;
    let mut worst = 0.0f64;
    for (lod_name, lod, far) in lod_setups() {
        r.set_lod_config(lod);
        r.set_far_lod(far);
        for (name, cam) in views() {
            let mut images = Vec::new();
            let mut step_maps = Vec::new();
            for beam in [false, true] {
                r.set_beam_prepass(beam);
                r.set_step_readout(false);
                images.push(frame(ctx, &mut r, &tgt, cam));
                r.set_step_readout(true);
                step_maps.push(steps(&frame(ctx, &mut r, &tgt, cam)));
            }
            r.set_step_readout(false);
            if let Ok(dir) = std::env::var("WORLD_PASS_PNG") {
                save_png(&format!("{dir}/beam_{lod_name}_{name}.png"), &images[1]);
            }
            // Rays that ran out of steps from the eye may finish with the
            // pre-pass head start; they are not a mismatch.
            let exhausted = |i: usize| step_maps[0][i] >= 500;
            let mut differing = 0usize;
            let mut max_delta = 0u8;
            for (i, (a, b)) in images[0]
                .chunks_exact(4)
                .zip(images[1].chunks_exact(4))
                .enumerate()
            {
                let d = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
                if d > 2 && !exhausted(i) {
                    differing += 1;
                    max_delta = max_delta.max(d);
                }
            }
            let (off, on) = (mean(&step_maps[0]), mean(&step_maps[1]));
            total[0] += off * step_maps[0].len() as f64;
            total[1] += on * step_maps[1].len() as f64;
            pixels += step_maps[0].len();
            let frac = differing as f64 / (WIDTH * HEIGHT) as f64;
            worst = worst.max(frac);
            println!(
                "beam {lod_name:>10} {name:>7}: steps/px {off:6.1} -> {on:6.1} ({:+.0}%), \
                 {differing} px differ (max {max_delta})",
                (on / off.max(1e-9) - 1.0) * 100.0
            );
            assert!(
                frac <= 0.001,
                "{lod_name}/{name}: {differing} pixels differ with the pre-pass (max delta {max_delta})"
            );
        }
    }
    let (off, on) = (total[0] / pixels as f64, total[1] / pixels as f64);
    println!(
        "beam overall: primary steps/px {off:.1} -> {on:.1}; worst mismatch {:.4}%",
        worst * 100.0
    );
    assert!(on < off, "the pre-pass must save primary steps");
}

/// Lavapipe timing of the world pass with and without the pre-pass, plus
/// primary steps per pixel at 1280×720 (ignored: slow; `--ignored
/// --nocapture`). Times are the best of a few rounds (other work on the
/// machine only ever adds time).
#[test]
#[ignore = "benchmark; needs a Vulkan device"]
fn beam_prepass_timing() {
    let _gpu = gpu_lock();
    let Some(ctx) = context() else {
        return;
    };
    let mut r = farm_renderer(ctx);
    let tgt = target(ctx.device());
    // Warm up (pipeline compile).
    frame(ctx, &mut r, &tgt, views()[0].1);
    for (mode, readout, shadows) in [
        ("shaded", false, true),
        ("no shadows", false, false),
        ("primary only", true, true),
    ] {
        r.set_step_readout(readout);
        r.set_shadow_technique(if shadows {
            voxel_march::ShadowTechnique::Cascades
        } else {
            voxel_march::ShadowTechnique::Off
        });
        let mut ms = [f64::MAX; 2];
        for _round in 0..4 {
            for (k, beam) in [false, true].into_iter().enumerate() {
                r.set_beam_prepass(beam);
                let t = Instant::now();
                for (_, cam) in views() {
                    for _ in 0..2 {
                        frame(ctx, &mut r, &tgt, cam);
                    }
                }
                let per = t.elapsed().as_secs_f64() * 1e3 / (views().len() * 2) as f64;
                ms[k] = ms[k].min(per);
            }
        }
        println!(
            "lavapipe {WIDTH}x{HEIGHT} {mode:>12}: pre-pass off {:.1} ms/frame, on {:.1} ms/frame ({:+.0}%)",
            ms[0],
            ms[1],
            (ms[1] / ms[0] - 1.0) * 100.0
        );
    }
    r.set_shadow_technique(voxel_march::ShadowTechnique::Cascades);
    r.set_step_readout(false);
    r.set_beam_prepass(true);
    let mut ms = [f64::MAX; 3];
    for _round in 0..3 {
        for (k, (scale, taau)) in [(1.0, false), (TAAU_SCALE, false), (TAAU_SCALE, true)]
            .into_iter()
            .enumerate()
        {
            r.set_render_scale(scale);
            r.set_temporal_upscale(taau);
            let t = Instant::now();
            for (_, cam) in views() {
                for _ in 0..2 {
                    frame(ctx, &mut r, &tgt, cam);
                }
            }
            ms[k] = ms[k].min(t.elapsed().as_secs_f64() * 1e3 / (views().len() * 2) as f64);
        }
    }
    println!(
        "lavapipe {WIDTH}x{HEIGHT} shaded: native {:.1} ms, {TAAU_SCALE} spatial {:.1} ms, \
         {TAAU_SCALE} TAAU {:.1} ms",
        ms[0], ms[1], ms[2]
    );
    r.set_render_scale(1.0);
    r.set_temporal_upscale(false);
    r.set_step_readout(true);
    let big = target_sized(ctx.device(), 1280, 720);
    let mut sum = [0.0f64; 2];
    for (name, cam) in views() {
        let mut m = [0.0f64; 2];
        for (k, beam) in [false, true].into_iter().enumerate() {
            r.set_beam_prepass(beam);
            m[k] = mean(&steps(&frame(ctx, &mut r, &big, cam)));
            sum[k] += m[k];
        }
        println!(
            "1280x720 {name:>7}: primary steps/px {:.1} -> {:.1}",
            m[0], m[1]
        );
    }
    let n = views().len() as f64;
    println!(
        "1280x720 overall: primary steps/px {:.1} -> {:.1} ({:+.0}%)",
        sum[0] / n,
        sum[1] / n,
        (sum[1] / sum[0] - 1.0) * 100.0
    );
}

/// Growing the skip grid for a longer view and shrinking it back redraws
/// the same picture (the grid is rebuilt from the resident set, the column
/// buffer and residue window re-laid).
#[test]
fn resized_skip_grid_draws_the_same() {
    let _gpu = gpu_lock();
    let Some(ctx) = context() else {
        return;
    };
    let mut r = farm_renderer(ctx);
    let tgt = target(ctx.device());
    let cams: Vec<CameraSnapshot> = views().iter().map(|v| v.1).take(4).collect();
    let want: Vec<Vec<u8>> = cams.iter().map(|&c| frame(ctx, &mut r, &tgt, c)).collect();
    assert_eq!(r.column_grid_dims().2, 2048);
    // A 4096² grid needs ~200 MiB in one storage binding; lavapipe allows
    // 128 MiB, so there the request is clamped and nothing may change.
    let limits = ctx.device().limits();
    let room = limits
        .max_storage_buffer_binding_size
        .min(limits.max_buffer_size);
    let big = if room >= (4096 * 4096 * 2 + 512 * 512) * 4 + (64 << 20) {
        4096
    } else {
        println!("device binding limit {room} B: 4096² grid clamped to 2048");
        2048
    };
    // Also through a smaller grid (still holds the 128² column farm), so
    // the buffer re-lay runs on every device.
    r.set_view_columns_unclamped(1024);
    for (cam, want) in cams.iter().zip(&want) {
        let got = frame(ctx, &mut r, &tgt, *cam);
        assert_eq!(r.column_grid_dims().2, 1024);
        let differing = got.iter().zip(want).filter(|(a, b)| a != b).count();
        assert_eq!(differing, 0, "grid 1024: picture changed");
    }
    for (request, size) in [(3000, big), (2048, 2048)] {
        r.set_view_columns(request);
        r.set_view_columns(request);
        assert_eq!(r.view_columns(), size);
        for (cam, want) in cams.iter().zip(&want) {
            let got = frame(ctx, &mut r, &tgt, *cam);
            assert_eq!(r.column_grid_dims().2, size);
            let differing = got.iter().zip(want).filter(|(a, b)| a != b).count();
            assert_eq!(differing, 0, "grid {size}: picture changed");
        }
    }
}

/// Mean absolute difference per channel (0..255) and the share of pixels
/// off by more than `far` in any channel.
fn image_diff(a: &[u8], b: &[u8], far: u8) -> (f64, f64) {
    let mut sum = 0u64;
    let mut off = 0usize;
    for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        let d: Vec<u8> = pa[..3]
            .iter()
            .zip(&pb[..3])
            .map(|(x, y)| x.abs_diff(*y))
            .collect();
        sum += d.iter().map(|&v| u64::from(v)).sum::<u64>();
        if d.iter().any(|&v| v > far) {
            off += 1;
        }
    }
    let px = a.len() / 4;
    (sum as f64 / (px * 3) as f64, off as f64 / px as f64)
}

const TAAU_SCALE: f32 = 0.67;

/// TAAU at render scale 0.67 settles on a still camera, lands closer to
/// the native-resolution picture than the plain upscale does, and turning
/// it off again gives the old path back exactly (both target encodings).
#[test]
fn taau_converges_near_native() {
    let _gpu = gpu_lock();
    let Some(ctx) = context() else {
        return;
    };
    let mut failures = Vec::new();
    for format in [FORMAT, wgpu::TextureFormat::Rgba8UnormSrgb] {
        let mut r = farm_renderer_fmt(ctx, format);
        let tgt = target_fmt(ctx.device(), WIDTH, HEIGHT, format);
        let big = target_fmt(ctx.device(), WIDTH * 2, HEIGHT * 2, format);
        for (name, cam) in views()
            .into_iter()
            .filter(|v| ["field", "barn", "fence"].contains(&v.0))
        {
            r.set_temporal_upscale(false);
            r.set_render_scale(1.0);
            // Ground truth: 2×2 supersampled (box filter in display space).
            let ss = downsample2(&frame(ctx, &mut r, &big, cam));
            let native = frame(ctx, &mut r, &tgt, cam);
            r.set_render_scale(TAAU_SCALE);
            let spatial = frame(ctx, &mut r, &tgt, cam);
            r.set_temporal_upscale(true);
            let mut frames = Vec::new();
            for _ in 0..24 {
                frames.push(frame(ctx, &mut r, &tgt, cam));
            }
            let taau = &frames[23];
            let (settle, _) = image_diff(&frames[22], taau, 255);
            let (d_taau, far_taau) = image_diff(taau, &ss, 48);
            let (d_spatial, far_spatial) = image_diff(&spatial, &ss, 48);
            let (d_native, far_native) = image_diff(&native, &ss, 48);
            println!(
                "taau {format:?} {name:>6} vs 2x2 SS: TAAU@{TAAU_SCALE} {d_taau:.2} ({:.2}% > 48), \
                 spatial@{TAAU_SCALE} {d_spatial:.2} ({:.2}%), native {d_native:.2} ({:.2}%); \
                 frame-to-frame {settle:.2}",
                far_taau * 100.0,
                far_spatial * 100.0,
                far_native * 100.0
            );
            if let Ok(dir) = std::env::var("WORLD_PASS_PNG") {
                let f = if format == FORMAT { "unorm" } else { "srgb" };
                save_png(&format!("{dir}/taau_{f}_{name}.png"), taau);
                save_png(&format!("{dir}/spatial_{f}_{name}.png"), &spatial);
                save_png(&format!("{dir}/native_{f}_{name}.png"), &native);
            }
            if settle >= 2.5 {
                failures.push(format!(
                    "{name}: still moving after 24 frames ({settle:.2})"
                ));
            }
            // Same pixel budget: TAAU must beat the plain upscale (native
            // resolves forest leaves no 0.67 picture can; printed only).
            if !(d_taau < d_spatial && far_taau <= far_spatial) {
                failures.push(format!(
                    "{name}: TAAU {d_taau:.2} / {far_taau:.3} vs spatial {d_spatial:.2} / {far_spatial:.3}"
                ));
            }
            r.set_temporal_upscale(false);
            r.set_render_scale(1.0);
            assert_eq!(
                frame(ctx, &mut r, &tgt, cam),
                native,
                "{name}: TAAU off must be the old path"
            );
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A teleport drops the history (no ghost of the old view), and an
/// ordinary step reprojects it (close to native at once).
#[test]
fn taau_rejects_history_on_jump() {
    let _gpu = gpu_lock();
    let Some(ctx) = context() else {
        return;
    };
    let mut r = farm_renderer(ctx);
    let tgt = target(ctx.device());
    let all = views();
    let a = all.iter().find(|v| v.0 == "field").unwrap().1;
    let b = all.iter().find(|v| v.0 == "barn").unwrap().1;
    let mut stepped = a;
    stepped.eye[0] += 3.0;
    stepped.eye[2] += 2.0;
    stepped.yaw += 0.01;
    r.set_render_scale(1.0);
    let native_b = frame(ctx, &mut r, &tgt, b);
    let native_step = frame(ctx, &mut r, &tgt, stepped);
    r.set_render_scale(TAAU_SCALE);
    r.set_temporal_upscale(true);
    let mut last = Vec::new();
    for _ in 0..16 {
        last = frame(ctx, &mut r, &tgt, a);
    }
    let jumped = frame(ctx, &mut r, &tgt, b);
    // The same frame with no history at all.
    r.set_temporal_upscale(false);
    r.set_temporal_upscale(true);
    let fresh = frame(ctx, &mut r, &tgt, b);
    let (d_jump, _) = image_diff(&jumped, &fresh, 48);
    // A ghost would pull the frame toward the old view.
    let (to_old, _) = image_diff(&jumped, &last, 48);
    let (fresh_to_old, _) = image_diff(&fresh, &last, 48);
    let (d_native, _) = image_diff(&jumped, &native_b, 48);
    println!(
        "taau jump: first frame vs old view {to_old:.2} (history-free frame: {fresh_to_old:.2}); \
         vs history-free {d_jump:.2}, vs native {d_native:.2}"
    );
    assert!(
        to_old > fresh_to_old - 0.5,
        "ghost of the old view after a cut"
    );
    assert!(
        d_jump < 10.0,
        "first frame after a cut is not a history-free frame"
    );
    let mut settled = Vec::new();
    for _ in 0..24 {
        settled = frame(ctx, &mut r, &tgt, stepped);
    }
    for _ in 0..24 {
        frame(ctx, &mut r, &tgt, a);
    }
    let step = frame(ctx, &mut r, &tgt, stepped);
    r.set_temporal_upscale(false);
    r.set_temporal_upscale(true);
    let fresh_step = frame(ctx, &mut r, &tgt, stepped);
    let (d_step, far_step) = image_diff(&step, &settled, 48);
    let (d_fresh, far_fresh) = image_diff(&fresh_step, &settled, 48);
    let (d_step_native, _) = image_diff(&step, &native_step, 48);
    println!(
        "taau step: first frame vs settled {d_step:.2} ({:.2}% > 48); history-free frame \
         {d_fresh:.2} ({:.2}%); vs native {d_step_native:.2}",
        far_step * 100.0,
        far_fresh * 100.0
    );
    // Reprojected history lands closer to the settled picture than none.
    assert!(
        d_step < d_fresh * 0.85 && far_step < far_fresh,
        "reprojected history smears or is lost"
    );
}

/// Something drawn over the march after it (like a vehicle) that moves
/// leaves no trail: its pixels take no history and give none.
#[test]
fn taau_moving_overlay_leaves_no_trail() {
    let _gpu = gpu_lock();
    let Some(ctx) = context() else {
        return;
    };
    let device = ctx.device();
    let mut r = farm_renderer(ctx);
    let tgt = target(device);
    let cam = views().iter().find(|v| v.0 == "field").unwrap().1;
    r.set_render_scale(TAAU_SCALE);
    r.set_temporal_upscale(true);
    let mut clean = Vec::new();
    for _ in 0..24 {
        clean = frame(ctx, &mut r, &tgt, cam);
    }
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("overlay"),
        source: wgpu::ShaderSource::Wgsl(
            "@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
                var p = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
                return vec4<f32>(p[i], 0.0, 1.0);
            }
            @fragment fn fs() -> @location(0) vec4<f32> { return vec4<f32>(1.0, 0.0, 1.0, 1.0); }"
                .into(),
        ),
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("overlay"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            targets: &[Some(FORMAT.into())],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    // A 20×20 render-pixel box sweeping right 10 px a frame.
    let boxes: Vec<u32> = (0..10).map(|k| 20 + 10 * k).collect();
    let mut img = Vec::new();
    for &x in &boxes {
        img = frame_with(ctx, &mut r, &tgt, cam, |r, rt| {
            let mut pass = rt.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: r.scene_view().expect("TAAU draws offscreen"),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_scissor_rect(x, 100, 20, 20);
            pass.draw(0..3, 0..1);
        });
    }
    // Output pixels the box covered before but not now (with a margin for
    // the upscale and the 3×3 neighbourhood).
    let to_out = |v: u32| (v as f32 / TAAU_SCALE) as i64;
    let (cur0, cur1) = (
        to_out(*boxes.last().unwrap()) - 4,
        to_out(boxes.last().unwrap() + 20) + 4,
    );
    let (y0, y1) = (to_out(100) + 4, to_out(120) - 4);
    let (x0, x1) = (to_out(boxes[0]) + 4, cur0);
    // Magenta (the overlay) shows as red and blue both rising over green.
    let magenta = |p: &[u8]| {
        let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
        (r - g).min(b - g)
    };
    let mut worst = 0i32;
    let mut trail = 0u64;
    let mut sum = 0u64;
    let mut n = 0u64;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * i64::from(WIDTH) + x) * 4) as usize;
            let tint = magenta(&img[i..i + 3]);
            let excess = tint - magenta(&clean[i..i + 3]).max(0);
            worst = worst.max(excess);
            if tint > 24 && excess > 24 {
                trail += 1;
            }
            for c in 0..3 {
                sum += u64::from(img[i + c].abs_diff(clean[i + c]));
            }
            n += 1;
        }
    }
    let mean = sum as f64 / (3 * n.max(1)) as f64;
    if let Ok(dir) = std::env::var("WORLD_PASS_PNG") {
        save_png(&format!("{dir}/taau_overlay.png"), &img);
        save_png(&format!("{dir}/taau_overlay_clean.png"), &clean);
    }
    println!(
        "taau overlay trail: {trail} magenta px (worst excess {worst}), mean diff {mean:.2} \
         over {n} px (box now at {cur0}..{cur1})"
    );
    // Uncovered pixels restart from this frame's samples: noisier than the
    // settled picture, but never tinted by the overlay.
    assert_eq!(
        trail, 0,
        "the moving overlay left a trail (worst excess {worst})"
    );
    assert!(
        mean < 16.0,
        "uncovered pixels far from the settled picture ({mean:.2})"
    );
}

/// 2×2 box downsample (display-space bytes) of a `2W × 2H` frame.
fn downsample2(big: &[u8]) -> Vec<u8> {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            for c in 0..4 {
                let at = |dx: usize, dy: usize| {
                    u32::from(big[((2 * y + dy) * 2 * w + 2 * x + dx) * 4 + c])
                };
                out[(y * w + x) * 4 + c] =
                    ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
            }
        }
    }
    out
}
