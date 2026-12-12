//! Headless render of the perf panel into an offscreen texture, read back as PNG.
//!
//! Opens the device **only** through `voxel_engine::gpu` (one bring-up per
//! process). Skips cleanly when Vulkan is missing unless `VOXEL_REQUIRE_GPU=1`.

use std::env;
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::{OnceLock, mpsc};
use std::time::Duration;

use png::Encoder;
use voxel_engine::gpu::{self, AdapterSelectError, GpuConfig, GpuContext, GpuError};
use voxel_perf_hud::{
    DisplayInfo, OverlayCost, PanelModel, PanelRenderer, PerfOverlay,
    sample::{HostSample, MetricValue},
    stats::FrameStats,
};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 540;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn gpu_required() -> bool {
    env::var("VOXEL_REQUIRE_GPU").is_ok_and(|v| v == "1")
}

fn vulkan_missing(error: &GpuError) -> bool {
    // Prefer the helper from PR #11 when present; fall back by matching.
    match error {
        GpuError::AdapterSelect(AdapterSelectError::NoAdapters) => true,
        other => {
            let msg = other.to_string();
            msg.contains("Vulkan could not be initialised") || msg.contains("no Vulkan adapter")
        }
    }
}

/// One shared context for every GPU test in this binary (never a second
/// `wgpu::Instance` outside `voxel_engine::gpu`).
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
            eprintln!("SKIPPED headless_panel: {error} (set VOXEL_REQUIRE_GPU=1 to fail instead)");
            None
        }
    }
}

fn png_out_path() -> PathBuf {
    if let Ok(p) = env::var("VOXEL_PERF_HUD_PNG") {
        return PathBuf::from(p);
    }
    let store =
        PathBuf::from("/cursor/stores/bc-6a5cb2b6-edb7-4bd4-b0b6-9fafe2e2893a/media/perf-overlay");
    let _ = std::fs::create_dir_all(&store);
    if store.exists() {
        return store.join("panel-headless.png");
    }
    PathBuf::from(env::var("CARGO_TARGET_TMPDIR").unwrap_or_else(|_| ".".into()))
        .join("panel-headless.png")
}

fn write_png(path: &std::path::Path, rgba: &[u8], width: u32, height: u32) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = File::create(path).unwrap_or_else(|e| panic!("create {}: {e}", path.display()));
    let mut encoder = Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("png header");
    writer.write_image_data(rgba).expect("png data");
}

fn readback_rgba(ctx: &GpuContext, texture: &wgpu::Texture, width: u32, height: u32) -> Vec<u8> {
    let bytes_per_row = (width * 4 + 255) & !255; // wgpu COPY alignment
    let buffer = ctx.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("perf_hud_readback"),
        size: u64::from(bytes_per_row * height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = ctx
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("perf_hud_readback_enc"),
        });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    ctx.queue().submit([encoder.finish()]);

    let (tx, rx) = mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |r| {
        let _ = tx.send(r);
    });
    ctx.device()
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(30)),
        })
        .expect("poll");
    rx.recv().expect("map callback").expect("map ok");

    let mapped = buffer.get_mapped_range(..).expect("mapped range");
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in 0..height as usize {
        let src = y * bytes_per_row as usize;
        let dst = y * (width as usize * 4);
        rgba[dst..dst + width as usize * 4].copy_from_slice(&mapped[src..src + width as usize * 4]);
    }
    drop(mapped);
    buffer.unmap();
    rgba
}

#[test]
fn renders_panel_to_png() {
    let Some(ctx) = shared_context() else {
        return;
    };

    let mut overlay = PerfOverlay::new(ctx.device(), ctx.queue(), FORMAT);
    overlay.set_display_info(DisplayInfo {
        adapter_name: ctx.adapter_summary().name.clone(),
        width: WIDTH,
        height: HEIGHT,
    });
    // Wait for the background sampler (≥1× SAMPLE_INTERVAL) so CPU/RAM show.
    std::thread::sleep(Duration::from_millis(400));
    // Seed a known ~60 FPS stream so the PNG shows real numbers.
    for _ in 0..60 {
        overlay.push_frame_time(Duration::from_nanos(16_666_667));
    }
    let host = overlay.host_sample();
    assert!(
        matches!(host.ram_process_mib, MetricValue::Value(_)),
        "RAM should be readable on Linux: {host:?}"
    );
    assert!(
        matches!(host.cpu_process_pct, MetricValue::Value(_))
            || matches!(host.cpu_system_pct, MetricValue::Value(_)),
        "CPU should be readable on Linux after one sample interval: {host:?}"
    );

    let texture = ctx.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("perf_hud_target"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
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

    let mut encoder = ctx
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("perf_hud_frame"),
        });
    // Clear to a dark green so the panel contrast is obvious in the PNG.
    {
        let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.08,
                        g: 0.14,
                        b: 0.10,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
    }
    // First draw seeds last_cost; second draw shows it on the Overlay line.
    let _ = overlay.draw(ctx.queue(), &mut encoder, &view, (WIDTH, HEIGHT));
    let cost = overlay.draw(ctx.queue(), &mut encoder, &view, (WIDTH, HEIGHT));
    ctx.queue().submit([encoder.finish()]);

    assert!(
        cost.cpu_micros < 5_000,
        "overlay CPU encode should be well under 5 ms, got {} µs",
        cost.cpu_micros
    );

    let rgba = readback_rgba(ctx, &texture, WIDTH, HEIGHT);
    // Clear colour is (0.08, 0.14, 0.10) ≈ (20, 36, 26). Panel bg is
    // (0.05, 0.06, 0.08) ≈ (13, 15, 20). Text ink is near (235, 237, 230).
    // Sample inside the panel, past the left accent strip. The box is warm
    // brown, so the check is "brown panel", not the old cool dark fill.
    let idx = ((40 * WIDTH + 48) * 4) as usize;
    let panel_pixel = [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]];
    assert!(
        panel_pixel[0] > panel_pixel[2] && panel_pixel[0] > 30 && panel_pixel[1] < 50,
        "expected warm panel background near (48,40), got {panel_pixel:?}"
    );
    let mut bright = 0u32;
    for y in 12..80 {
        for x in 12..400 {
            let i = ((y * WIDTH + x) * 4) as usize;
            if rgba[i] > 180 && rgba[i + 1] > 180 && rgba[i + 2] > 180 {
                bright += 1;
            }
        }
    }
    assert!(
        bright > 100,
        "expected glyph ink in the panel region, found {bright} bright texels"
    );

    let path = png_out_path();
    write_png(&path, &rgba, WIDTH, HEIGHT);
    eprintln!(
        "perf HUD PNG written to {} (overlay CPU {} µs, adapter {:?})",
        path.display(),
        cost.cpu_micros,
        ctx.adapter_summary().name
    );
    assert!(path.is_file(), "PNG missing at {}", path.display());

    // Touch gpu::list_adapters so we exercise the shared bring-up path once.
    let _ = gpu::list_adapters();
}

#[test]
fn panel_renderer_composites_without_perf_overlay_wrapper() {
    let Some(ctx) = shared_context() else {
        return;
    };
    let renderer = PanelRenderer::new(ctx.device(), ctx.queue(), FORMAT);
    let model = PanelModel {
        frames: FrameStats {
            fps: 90.0,
            low_avg_fps: 70.0,
            high_avg_fps: 110.0,
            frame_ms: 11.1,
            samples: 90,
            window_ms: 1000.0,
        },
        host: HostSample {
            cpu_process_pct: MetricValue::Value(5.0),
            cpu_system_pct: MetricValue::Value(15.0),
            ram_process_mib: MetricValue::Value(256.0),
            ram_process_pct_of_system: MetricValue::Value(1.5),
            ram_system_total_mib: MetricValue::Value(16384.0),
            gpu_util_pct: MetricValue::Na,
            vram_used_mib: MetricValue::Na,
            vram_total_mib: MetricValue::Na,
            taken_at: std::time::Instant::now(),
        },
        display: DisplayInfo {
            adapter_name: "test-adapter".into(),
            width: 1280,
            height: 720,
        },
        cost: OverlayCost { cpu_micros: 100 },
        enabled: true,
    };
    let texture = ctx.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("perf_hud_target2"),
        size: wgpu::Extent3d {
            width: 128,
            height: 128,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = ctx
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("perf_hud_small"),
        });
    {
        let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clear2"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
    }
    let verts = renderer.encode(ctx.queue(), &mut encoder, &view, (128, 128), &model);
    ctx.queue().submit([encoder.finish()]);
    assert!(verts > 0);
}
