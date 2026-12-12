//! Offline still capture of the walkable test map through [`MarchRenderer`].
//!
//! Renders a few fixed camera views into an sRGB target (same as the real
//! swapchain) and writes PNGs, so shader / lighting changes can be compared
//! without a window. Runs on any Vulkan adapter, including Mesa lavapipe.
//!
//! ```text
//! cargo run --release -p voxel-march --example capture_walkable -- out_dir [WIDTH HEIGHT]
//! ```

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use voxel_blocks::BlockTable;
use voxel_engine::app::{RenderTarget, SurfaceInfo};
use voxel_engine::gpu::{GpuConfig, GpuContext};
use voxel_march::{
    CameraSnapshot, MarchRenderer, ShadowTechnique, batch_all_bricks, upload_channel,
};
use voxel_walkable_map::build_walkable_map;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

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
            CameraSnapshot::new([2000.0, 1100.0, -1500.0], -0.75, -0.5),
        ),
        // Standing eye (~1.6 m) at spawn in the farmyard, looking north.
        (
            "standing",
            CameraSnapshot::new([1150.0, 87.0, -690.0], 0.0, -0.04),
        ),
        // Third-person over the yard toward the house, barn and tractor.
        (
            "farmyard",
            CameraSnapshot::new([1000.0, 300.0, -500.0], 2.35, -0.35),
        ),
        // Low along the main road, west.
        (
            "road",
            CameraSnapshot::new([400.0, 110.0, -440.0], -1.45, -0.08),
        ),
    ]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out_dir = PathBuf::from(args.first().map_or("captures", String::as_str));
    let width: u32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(960);
    let height: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(540);
    std::fs::create_dir_all(&out_dir).expect("create out dir");

    let ctx = GpuContext::new(&GpuConfig::default()).expect("GPU context");
    let device = ctx.device();
    let queue = ctx.queue();

    let built = Instant::now();
    let map = build_walkable_map(0);
    let batch = batch_all_bricks(&map.world);
    eprintln!(
        "walkable map: {} bricks, built in {:.2?}",
        map.world.brick_count(),
        built.elapsed()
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
    renderer.upload_initial(device, queue, batch);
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

    let bench: u32 = std::env::var("CAPTURE_BENCH")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    for (name, camera) in views() {
        if bench > 0 {
            // GPU time proxy: N frames back-to-back, wait idle, no readback.
            let draw = |renderer: &MarchRenderer| {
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
            draw(&renderer); // warm-up (pipeline compile)
            let t0 = Instant::now();
            for _ in 0..bench {
                draw(&renderer);
            }
            eprintln!(
                "bench {name}: {:.1} ms/frame",
                t0.elapsed().as_secs_f64() * 1000.0 / f64::from(bench)
            );
        }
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
        queue.submit(Some(encoder.finish()));
        let path = out_dir.join(format!("{name}.png"));
        save_png(device, queue, &texture, width, height, &path);
        eprintln!("{} in {:.2?}", path.display(), started.elapsed());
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
