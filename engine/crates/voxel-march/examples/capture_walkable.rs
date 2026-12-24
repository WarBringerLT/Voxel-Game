//! Offline still capture of the walkable test map through [`MarchRenderer`].
//!
//! Renders a few fixed camera views into an sRGB target (same as the real
//! swapchain) and writes PNGs, so shader / lighting changes can be compared
//! without a window. Runs on any Vulkan adapter, including Mesa lavapipe.
//!
//! ```text
//! cargo run --release -p voxel-march --example capture_walkable -- out_dir [WIDTH HEIGHT]
//! ```
//!
//! The full farm needs several GB of RAM. `CAPTURE_REGION` builds only part of it
//! (cubes inside match the full map): `;`-separated entries, each
//! `landmarks` (farmyard, garage, silo, main road) or `x,z,half` (a square of
//! half-size `half` cubes), e.g. `CAPTURE_REGION='landmarks;2000,800,600'`.
//!
//! `CAPTURE_MACRO=1` wires the coarse macro-word tier (T2.4) over the whole
//! map, so the far fallback reaches the coarse fill instead of the air
//! word; unset keeps the pre-coarse look. The pair is the ring-boundary
//! A/B evidence for the fallback removal. `CAPTURE_STEPS=1` writes the
//! step-count readout, `CAPTURE_JITTER=x,y;x,y` captures one still per
//! forced jitter phase (raw output, no TAA), `CAPTURE_VIEWS=a,b` filters
//! view names, `CAPTURE_TAG` suffixes the output names.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use voxel_blocks::BlockTable;
use voxel_engine::app::{RenderTarget, SurfaceInfo};
use voxel_engine::gpu::{GpuConfig, GpuContext};
use voxel_march::{
    CameraSnapshot, MacroWordBatch, MarchRenderer, SceneWeather, ShadowTechnique,
    UPLOAD_CHUNK_BRICKS, VisualFx, batch_brick_positions, batch_residency_delta, macro_channel,
    nearest_brick_positions, upload_channel,
};
use voxel_walkable_map::{
    MapRegion, WalkableMap, apply_garage_door, build_walkable_map, build_walkable_map_region,
};

/// Full farm, or the `CAPTURE_REGION` part of it (see the module docs).
fn build_map() -> WalkableMap {
    let Ok(spec) = std::env::var("CAPTURE_REGION") else {
        return build_walkable_map(0);
    };
    let mut region: Option<MapRegion> = None;
    for part in spec.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let next = if part == "landmarks" {
            MapRegion::landmarks()
        } else {
            let v: Vec<i32> = part
                .split(',')
                .filter_map(|s| s.trim().parse().ok())
                .collect();
            assert_eq!(v.len(), 3, "CAPTURE_REGION entry {part:?}: want x,z,half");
            MapRegion::around(v[0], v[1], v[2])
        };
        region = Some(match region {
            Some(r) => r.with(next),
            None => next,
        });
    }
    build_walkable_map_region(0, region.unwrap_or_else(MapRegion::landmarks))
}

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Coarse macro-word batch covering the whole map (T2.4 A/B evidence):
/// one `i32` per 64×64-cube block = its max solid world Y, `i32::MIN`
/// where empty, in toroidal slots `(kx mod side)·side + (kz mod side)` —
/// the same reduction as the game's `MacroWindow` (from
/// `BrickMap::brick_column_tops`). Side 256 spans the full map key range
/// (±94 × ±63) without aliasing, and the grid is world-fixed, so every
/// capture view shares it.
fn full_map_macro_batch(map: &WalkableMap) -> MacroWordBatch {
    const SIDE: u32 = 256;
    const MACRO_CUBES: i32 = 64;
    const BRICKS_PER_BLOCK: i32 = 8;
    let mut words = vec![i32::MIN; (SIDE * SIDE) as usize];
    let k0 = voxel_walkable_map::MAP_BOUNDS_MIN[0].div_euclid(MACRO_CUBES);
    let k1 = (voxel_walkable_map::MAP_BOUNDS_MAX[0] - 1).div_euclid(MACRO_CUBES);
    let l0 = voxel_walkable_map::MAP_BOUNDS_MIN[2].div_euclid(MACRO_CUBES);
    let l1 = (voxel_walkable_map::MAP_BOUNDS_MAX[2] - 1).div_euclid(MACRO_CUBES);
    for kz in l0..=l1 {
        for kx in k0..=k1 {
            let mut max_y = i32::MIN;
            for bz in kz * BRICKS_PER_BLOCK..kz * BRICKS_PER_BLOCK + BRICKS_PER_BLOCK {
                for bx in kx * BRICKS_PER_BLOCK..kx * BRICKS_PER_BLOCK + BRICKS_PER_BLOCK {
                    if let Some(tops) = map.world.brick_column_tops(bx, bz) {
                        let col = tops.into_iter().flatten().max().unwrap_or(i32::MIN);
                        max_y = max_y.max(col);
                    }
                }
            }
            let slot =
                (kx.rem_euclid(SIDE as i32) * SIDE as i32 + kz.rem_euclid(SIDE as i32)) as usize;
            words[slot] = max_y;
        }
    }
    MacroWordBatch {
        side: SIDE,
        whole: true,
        slots: Vec::new(),
        words,
    }
}

/// Named views over the walkable pad (cube units; yaw 0 = +Z, pitch up +).
fn views() -> Vec<(&'static str, CameraSnapshot)> {
    if let Ok(spec) = std::env::var("CAPTURE_VIEW") {
        // "x,y,z,yaw,pitch" for one-off framing.
        let v: Vec<f32> = spec
            .split(',')
            .filter_map(|s| s.trim().parse().ok())
            .collect();
        if v.len() == 5 {
            return vec![(
                "custom",
                CameraSnapshot::new([v[0], v[1], v[2]], v[3], v[4]),
            )];
        }
    }
    vec![
        // Aerial over the farmyard looking north-west across the plots.
        (
            "aerial",
            CameraSnapshot::new([3840.0, 780.0, -3640.0], -0.85, -0.48),
        ),
        (
            "expanded",
            CameraSnapshot::new([0.0, 900.0, -200.0], 0.35, -0.85),
        ),
        // Standing eye (~1.6 m) at spawn, looking at the barn and farmhouse.
        (
            "standing",
            CameraSnapshot::new([3820.0, 87.0, -1610.0], -0.98, 0.02),
        ),
        (
            "silo",
            CameraSnapshot::new([-3700.0, 78.0, 2080.0], 0.0, -0.16),
        ),
        (
            "garage",
            CameraSnapshot::new([-3940.0, 72.0, -2680.0], 0.0, 0.02),
        ),
        // Same framing with the shutter part-way (lifting and rolling back)
        // and fully open on its ceiling track.
        (
            "garage-mid",
            CameraSnapshot::new([-3940.0, 72.0, -2680.0], 0.0, 0.02),
        ),
        (
            "garage-open",
            CameraSnapshot::new([-3940.0, 72.0, -2680.0], 0.0, 0.02),
        ),
        (
            "crops",
            CameraSnapshot::new([1000.0, 70.0, 400.0], 0.2, -0.08),
        ),
        // Third-person over the yard toward the house and barn.
        (
            "farmyard",
            CameraSnapshot::new([3900.0, 420.0, -2350.0], -0.62, -0.42),
        ),
        // Low along the main road, west.
        (
            "road",
            CameraSnapshot::new([400.0, 110.0, -420.0], -1.45, -0.08),
        ),
    ]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out_dir = PathBuf::from(args.first().map_or("captures", String::as_str));
    let width: u32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(960);
    let height: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(540);
    // `CAPTURE_TAG=_j3`: suffix for the output names (jitter-phase sets).
    let tag = std::env::var("CAPTURE_TAG").unwrap_or_default();
    std::fs::create_dir_all(&out_dir).expect("create out dir");

    let ctx = GpuContext::new(&GpuConfig::default()).expect("GPU context");
    let device = ctx.device();
    let queue = ctx.queue();

    let built = Instant::now();
    let mut map = build_map();
    let sample = map.meta.landmarks.crop_sample;
    eprintln!(
        "walkable map: {} bricks, built in {:.2?}, crop {:?}",
        map.world.brick_count(),
        built.elapsed(),
        sample
    );

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("capture_target"),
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

    let (_tx, rx) = upload_channel();
    let surface = SurfaceInfo {
        gpu: &ctx,
        device,
        queue,
        format: FORMAT,
        width,
        height,
    };
    let mut renderer = MarchRenderer::new(&surface, rx, BlockTable::builtin());
    let forest = std::env::var_os("CAPTURE_NO_FOREST").is_none();
    renderer.set_backdrop_forest(forest.then_some([
        voxel_walkable_map::MAP_BOUNDS_MIN[0] as f32,
        voxel_walkable_map::MAP_BOUNDS_MIN[2] as f32,
        voxel_walkable_map::MAP_BOUNDS_MAX[0] as f32,
        voxel_walkable_map::MAP_BOUNDS_MAX[2] as f32,
    ]));
    let mut resident: Vec<voxel_bricks::BrickPos> = Vec::new();
    let mut uploaded = false;
    if std::env::var("CAPTURE_SHADOWS").is_ok_and(|v| v == "off") {
        renderer.set_shadow_technique(ShadowTechnique::Off);
    }
    if let Ok(scale) = std::env::var("CAPTURE_SHADOW_DISTANCE") {
        if let Ok(scale) = scale.parse::<f32>() {
            renderer.set_shadow_distance_scale(scale);
        }
    }
    if let Ok(level) = std::env::var("CAPTURE_HQ_SHADOW") {
        if let Ok(level) = level.parse::<u32>() {
            renderer.set_hq_shadow_level(level);
        }
    }
    if std::env::var("CAPTURE_HEATMAP").is_ok_and(|v| v == "1") {
        renderer.set_heatmap_enabled(true);
    }
    // `CAPTURE_LOD=1`: LOD debug tint (pixels by LOD ring / proxy hit).
    if std::env::var("CAPTURE_LOD").is_ok_and(|v| v == "1") {
        renderer.set_lod_debug(true);
    }
    // `CAPTURE_STEPS=1`: step readout (debug_mode 3) — primary world steps
    // encoded in r/g per pixel. T3 evidence: the coarse-band step budget and
    // the macro sky proof shorten far rays; the histogram shows the cut.
    if std::env::var("CAPTURE_STEPS").is_ok_and(|v| v == "1") {
        renderer.set_step_readout(true);
    }
    // `CAPTURE_JITTER=x,y;x,y;...`: forced primary-ray jitter phases (NDC xy)
    // for the stills — one capture per phase, raw march output (no TAA
    // accumulation). T3.1 shimmer evidence: budget truncation decorrelates
    // across phases. Empty/unset = single normal (zero-jitter) capture.
    let jitter_phases: Vec<[f32; 2]> = std::env::var("CAPTURE_JITTER")
        .map(|spec| {
            spec.split(';')
                .filter_map(|p| {
                    let v: Vec<f32> = p.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                    (v.len() == 2).then_some([v[0], v[1]])
                })
                .collect()
        })
        .unwrap_or_default();
    // `CAPTURE_MACRO=1`: the coarse macro-word tier (T2.4) over the whole
    // map. The still path draws directly (no render-loop `poll_uploads`),
    // so drain once explicitly here; the whole batch recreates + rebinds.
    if std::env::var("CAPTURE_MACRO").is_ok_and(|v| v == "1") {
        let (macro_tx, macro_rx) = macro_channel();
        renderer.set_macro_channel(macro_rx);
        let batch = full_map_macro_batch(&map);
        let non_empty = batch.words.iter().filter(|w| **w != i32::MIN).count();
        eprintln!(
            "macro tier: side {} whole batch, {non_empty} non-empty words",
            batch.side
        );
        macro_tx.send(batch).expect("send macro batch");
        renderer.poll_uploads(device, queue);
        eprintln!("macro tier: grid side now {}", renderer.macro_grid_side());
    }

    // `CAPTURE_FX=1`: the game's default effects, so stills match play.
    if std::env::var("CAPTURE_FX").is_ok_and(|v| v == "1") {
        renderer.set_visual_fx(VisualFx {
            post: true,
            fxaa: true,
            sharpness: 0.4,
            warmth: 0.5,
            saturation: 1.2,
            contrast: 1.08,
            vignette: 0.35,
            bloom: 0.3,
            ray_samples: 32,
            ray_strength: 0.6,
            fair_clouds: 0.40,
            cloud_shadows: std::env::var("CAPTURE_CLOUD_SHADOWS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.55),
        });
    }

    // `CAPTURE_RAIN=1`: overcast rain over the same light.
    if std::env::var("CAPTURE_RAIN").is_ok_and(|v| v == "1") {
        renderer.set_weather(SceneWeather {
            cloud: 0.85,
            rain: 0.8,
            wetness: 0.8,
            wind: [3.0, 1.0],
            ..SceneWeather::default()
        });
    }

    let bench: u32 = std::env::var("CAPTURE_BENCH")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut view_list = views();
    if std::env::var("CAPTURE_VIEW").is_err() {
        view_list.push((
            "crops",
            CameraSnapshot::new(
                [
                    sample.x as f32,
                    sample.y as f32 + 18.0,
                    sample.z as f32 - 40.0,
                ],
                0.0,
                -0.22,
            ),
        ));
    }
    // `CAPTURE_VIEWS=a,b`: only these view names (all when unset).
    if let Ok(spec) = std::env::var("CAPTURE_VIEWS") {
        let keep: Vec<&str> = spec.split(',').map(str::trim).collect();
        view_list.retain(|(name, _)| keep.contains(name));
    }
    for (name, camera) in view_list {
        let door = match name {
            "garage-mid" => Some(0.5),
            "garage-open" => Some(1.0),
            "garage" => Some(0.0),
            _ => None,
        };
        if let Some(open) = door {
            apply_garage_door(&mut map.world, map.meta.garage_door, open);
            // Push the edited bricks if they are already resident.
            let dirty = voxel_march::drain_upload_batch(&mut map.world);
            if uploaded && !dirty.is_empty() {
                let keep: std::collections::HashSet<_> = resident.iter().copied().collect();
                let updates: Vec<_> = dirty
                    .updates
                    .into_iter()
                    .filter(|u| keep.contains(&u.pos))
                    .collect();
                renderer.upload_initial(
                    device,
                    queue,
                    voxel_march::BrickUploadBatch {
                        updates,
                        upload_bytes: 0,
                        hint: Default::default(),
                    },
                );
            }
        }
        // Stills use the same 2 M window as the 6 GB play path. This capture
        // host keeps lavapipe buffers in RAM, so a failed upload is retried
        // with a smaller window rather than changing the play budget.
        let window = std::env::var("CAPTURE_BRICKS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(2_000_000);
        // Stream around the ground under the camera. A high overview eye would
        // otherwise fill the window with nearby air-adjacent bricks and miss
        // the fields below.
        let stream_eye = [camera.eye[0], camera.eye[1].min(90.0), camera.eye[2]];
        let kept = nearest_brick_positions(&map.world, stream_eye, window);
        if uploaded {
            let delta = batch_residency_delta(&map.world, &resident, &kept);
            let removals: Vec<_> = delta.updates.into_iter().filter(|u| u.removed).collect();
            if !removals.is_empty() {
                renderer.upload_initial(
                    device,
                    queue,
                    voxel_march::BrickUploadBatch {
                        updates: removals,
                        upload_bytes: 0,
                        hint: Default::default(),
                    },
                );
            }
        }
        let adds: Vec<_> = if uploaded {
            let have: std::collections::HashSet<_> = resident.iter().copied().collect();
            kept.iter()
                .copied()
                .filter(|pos| !have.contains(pos))
                .collect()
        } else {
            kept.clone()
        };
        for chunk in adds.chunks(UPLOAD_CHUNK_BRICKS) {
            renderer.upload_initial(device, queue, batch_brick_positions(&map.world, chunk));
        }
        uploaded = true;
        resident = kept;
        if bench > 0 {
            // GPU time proxy: N frames back-to-back, wait idle, no readback.
            let draw = |renderer: &mut MarchRenderer| {
                let mut encoder =
                    device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
                renderer.draw(
                    &mut RenderTarget {
                        device,
                        queue,
                        encoder: &mut encoder,
                        view: &view,
                        format: FORMAT,
                        width,
                        height,
                    },
                    camera,
                    width as f32 / height as f32,
                );
                queue.submit(Some(encoder.finish()));
                device
                    .poll(wgpu::PollType::Wait {
                        submission_index: None,
                        timeout: Some(Duration::from_secs(600)),
                    })
                    .expect("poll");
            };
            draw(&mut renderer); // warm-up (pipeline compile)
            let t0 = Instant::now();
            for _ in 0..bench {
                draw(&mut renderer);
            }
            eprintln!(
                "bench {name}: {:.1} ms/frame",
                t0.elapsed().as_secs_f64() * 1000.0 / f64::from(bench)
            );
        }
        // T3.1 shimmer evidence: one capture per forced jitter phase (a
        // single normal capture when no phases are set).
        let phases: Vec<[f32; 2]> = if jitter_phases.is_empty() {
            vec![[0.0; 2]]
        } else {
            jitter_phases.clone()
        };
        for (pi, phase) in phases.iter().enumerate() {
            renderer.set_forced_jitter(*phase);
            let suffix = if phases.len() > 1 {
                format!("{tag}_j{pi}")
            } else {
                tag.clone()
            };
            let started = Instant::now();
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("capture_encoder"),
            });
            renderer.draw(
                &mut RenderTarget {
                    device,
                    queue,
                    encoder: &mut encoder,
                    view: &view,
                    format: FORMAT,
                    width,
                    height,
                },
                camera,
                width as f32 / height as f32,
            );
            renderer.draw_precipitation(
                &mut RenderTarget {
                    device,
                    queue,
                    encoder: &mut encoder,
                    view: &view,
                    format: FORMAT,
                    width,
                    height,
                },
                camera,
            );
            renderer.present(&mut RenderTarget {
                device,
                queue,
                encoder: &mut encoder,
                view: &view,
                format: FORMAT,
                width,
                height,
            });
            queue.submit(Some(encoder.finish()));
            let path = out_dir.join(format!("{name}{suffix}.png"));
            save_png(device, queue, &texture, width, height, &path);
            eprintln!("{} in {:.2?}", path.display(), started.elapsed());
        }
    }
}

fn save_png(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    path: &Path,
) {
    let row = width * 4;
    let padded = row.div_ceil(256) * 256;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("capture_readback"),
        size: u64::from(padded * height),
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
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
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
            timeout: Some(Duration::from_secs(600)),
        })
        .expect("poll");
    rx.recv_timeout(Duration::from_secs(600))
        .expect("map callback")
        .expect("map ok");
    let data = readback.get_mapped_range(..).expect("mapped");
    let mut pixels = Vec::with_capacity((row * height) as usize);
    for y in 0..height {
        let start = (y * padded) as usize;
        pixels.extend_from_slice(&data[start..start + row as usize]);
    }
    drop(data);
    readback.unmap();

    let file = File::create(path).expect("create png");
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .expect("png header")
        .write_image_data(&pixels)
        .expect("png data");
}
