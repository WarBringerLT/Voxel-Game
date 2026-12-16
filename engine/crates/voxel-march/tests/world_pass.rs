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
}

fn target(device: &wgpu::Device) -> Target {
    target_sized(device, WIDTH, HEIGHT)
}

/// `width * 4` must be a multiple of 256 (row pitch of the readback).
fn target_sized(device: &wgpu::Device, width: u32, height: u32) -> Target {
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
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Target {
        texture,
        view,
        size: (width, height),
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
        format: FORMAT,
        width,
        height,
    };
    renderer.draw(&mut rt, camera, width as f32 / height as f32);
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
    let device = ctx.device();
    let queue = ctx.queue();
    let (_tx, rx) = upload_channel();
    let surface = SurfaceInfo {
        gpu: ctx,
        device,
        queue,
        format: FORMAT,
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
