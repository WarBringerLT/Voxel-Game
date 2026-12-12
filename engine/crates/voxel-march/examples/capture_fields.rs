//! Offline stills of harvest stubs, ploughed dirt, harrowed dirt, and tyre sink.
//!
//! ```text
//! cargo run --release -p voxel-march --example capture_fields -- out_dir [WIDTH HEIGHT]
//! ```

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use voxel_blocks::BlockTable;
use voxel_bricks::VoxelPos;
use voxel_debris::{DebrisDrawer, DebrisInstance, DebrisStore};
use voxel_engine::app::{RenderTarget, SurfaceInfo};
use voxel_engine::gpu::{GpuConfig, GpuContext};
use voxel_field::{AttachmentSpec, DriveDirt, DrivePose, FieldMap, kick_drive_dirt};
use voxel_march::{CameraSnapshot, MarchRenderer, batch_all_bricks, upload_channel};
use voxel_walkable_map::{MapRegion, build_walkable_map_region};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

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
    // The 4x farm needs ~8 GB to build and is larger than the GPU atlas;
    // the plot this frames (and its neighbours) is the same cubes as a region.
    let mut map = build_walkable_map_region(0, MapRegion::around(1100, 250, 700));
    let mut fields = FieldMap::from_builtin();
    let scan = fields.scan_world(&map.world);
    eprintln!(
        "field scan: {} columns from {} bricks in {:.2?} (map build {:.2?})",
        scan.columns,
        scan.bricks,
        built.elapsed(),
        built.elapsed()
    );

    // Pick a field column in the large plot north of the main road.
    let sample = fields
        .iter_cells()
        .find(|((x, z), _)| *x > 850 && *x < 1400 && *z > 80 && *z < 420)
        .map(|(k, _)| k)
        .expect("field column");
    eprintln!("sample field column {sample:?}");

    fields.harvest_all_growing();
    fields.stamp_all(&mut map.world);

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("capture_fields"),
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
    let mut debris_draw = DebrisDrawer::new(device, FORMAT, BlockTable::builtin());
    debris_draw.resize(device, width, height);

    let ground = map.world.max_solid_y(sample.0, sample.1).unwrap_or(24) as f32;
    let stub_cam = CameraSnapshot::new(
        [
            sample.0 as f32 - 40.0,
            ground + 38.0,
            sample.1 as f32 - 55.0,
        ],
        0.55,
        -0.42,
    );
    let mut shot = CaptureShot {
        renderer: &mut renderer,
        debris_draw: &mut debris_draw,
        device,
        queue,
        texture: &texture,
        view: &view,
        width,
        height,
    };
    capture_world(
        &mut shot,
        &map.world,
        &[],
        stub_cam,
        &out_dir.join("harvest-stubs.png"),
    );

    // Plough a band through the sample.
    let z = sample.1;
    fields.drive_work(
        DrivePose {
            x: (sample.0 - 180) as f32,
            z: z as f32,
            yaw: std::f32::consts::FRAC_PI_2,
        },
        DrivePose {
            x: (sample.0 + 180) as f32,
            z: z as f32,
            yaw: std::f32::consts::FRAC_PI_2,
        },
        AttachmentSpec::plough(),
    );
    fields.stamp_all(&mut map.world);
    let plough_y = map.world.max_solid_y(sample.0, z).unwrap_or(24) as f32;
    let plough_cam = CameraSnapshot::new(
        [sample.0 as f32 - 36.0, plough_y + 34.0, z as f32 - 48.0],
        0.62,
        -0.38,
    );
    capture_world(
        &mut shot,
        &map.world,
        &[],
        plough_cam,
        &out_dir.join("ploughed-dirt.png"),
    );

    // Harrow a neighbouring pass so both looks can be compared; this still is
    // framed on the harrowed strip.
    let hz = z + 70;
    fields.drive_work(
        DrivePose {
            x: (sample.0 - 180) as f32,
            z: hz as f32,
            yaw: std::f32::consts::FRAC_PI_2,
        },
        DrivePose {
            x: (sample.0 + 180) as f32,
            z: hz as f32,
            yaw: std::f32::consts::FRAC_PI_2,
        },
        AttachmentSpec::plough(),
    );
    fields.drive_work(
        DrivePose {
            x: (sample.0 - 180) as f32,
            z: hz as f32,
            yaw: std::f32::consts::FRAC_PI_2,
        },
        DrivePose {
            x: (sample.0 + 180) as f32,
            z: hz as f32,
            yaw: std::f32::consts::FRAC_PI_2,
        },
        AttachmentSpec::harrow(),
    );
    fields.stamp_all(&mut map.world);
    let harrow_y = map.world.max_solid_y(sample.0, hz).unwrap_or(24) as f32;
    let harrow_cam = CameraSnapshot::new(
        [sample.0 as f32 - 36.0, harrow_y + 32.0, hz as f32 - 46.0],
        0.62,
        -0.36,
    );
    capture_world(
        &mut shot,
        &map.world,
        &[],
        harrow_cam,
        &out_dir.join("harrowed-dirt.png"),
    );

    // Tractor sitting sunk in fresh plough, dirt kicked behind the tyres.
    let sink = fields.axle_sink(sample.0 as f32, z as f32, 0.0, 14.0);
    stamp_sunk_tractor(&mut map.world, sample.0, z, sink);
    let mut debris = DebrisStore::new();
    for tick in 0..8 {
        kick_drive_dirt(
            &fields,
            &map.world,
            &mut debris,
            DriveDirt {
                x: sample.0 as f32,
                z: z as f32 - tick as f32 * 3.0,
                yaw: 0.0,
                speed: 48.0,
                tick,
            },
        );
        debris.fixed_update(
            1.0 / 60.0,
            &map.world,
            &voxel_debris::DebrisConfig::default(),
        );
    }
    let tyre_y = map.world.max_solid_y(sample.0, z).unwrap_or(24) as f32;
    let tyre_cam = CameraSnapshot::new(
        [sample.0 as f32 + 28.0, tyre_y + 18.0, z as f32 - 42.0],
        -0.35,
        -0.22,
    );
    let mut instances = debris.instances();
    instances.extend(tractor_markers(sample.0, z, tyre_y, sink));
    capture_world(
        &mut shot,
        &map.world,
        &instances,
        tyre_cam,
        &out_dir.join("tyre-sink.png"),
    );
}

struct CaptureShot<'a> {
    renderer: &'a mut MarchRenderer,
    debris_draw: &'a mut DebrisDrawer,
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    texture: &'a wgpu::Texture,
    view: &'a wgpu::TextureView,
    width: u32,
    height: u32,
}

fn stamp_sunk_tractor(world: &mut voxel_bricks::BrickMap, x: i32, z: i32, sink: f32) {
    let table = BlockTable::builtin();
    let red = table.by_name("tractor_red").unwrap().id;
    let tyre = table.by_name("asphalt").unwrap().id;
    let glass = table.by_name("metal_gray").unwrap().id;
    let top = world.max_solid_y(x, z).unwrap_or(24);
    let base = top - sink.round() as i32;
    // Simple tractor: chassis + two rear tyres sunk into the plough.
    for dx in -10..=10 {
        for dz in -16..=18 {
            for dy in 4..14 {
                world.set(VoxelPos::new(x + dx, base + dy, z + dz), red);
            }
        }
    }
    for dx in -14..=-10 {
        for dz in -10..=-2 {
            for dy in 0..12 {
                world.set(VoxelPos::new(x + dx, base + dy, z + dz), tyre);
            }
        }
    }
    for dx in 10..=14 {
        for dz in -10..=-2 {
            for dy in 0..12 {
                world.set(VoxelPos::new(x + dx, base + dy, z + dz), tyre);
            }
        }
    }
    for dx in -6..=6 {
        for dz in 8..=16 {
            for dy in 14..24 {
                world.set(VoxelPos::new(x + dx, base + dy, z + dz), glass);
            }
        }
    }
}

fn tractor_markers(x: i32, z: i32, ground: f32, sink: f32) -> Vec<DebrisInstance> {
    let table = BlockTable::builtin();
    let dirt = table.by_name("soil_ploughed").map(|b| b.id).unwrap_or(30);
    vec![
        DebrisInstance::new([x as f32 - 12.0, ground - sink + 2.0, z as f32 - 6.0], dirt),
        DebrisInstance::new([x as f32 + 12.0, ground - sink + 2.0, z as f32 - 6.0], dirt),
    ]
}

fn capture_world(
    shot: &mut CaptureShot<'_>,
    world: &voxel_bricks::BrickMap,
    instances: &[DebrisInstance],
    camera: CameraSnapshot,
    path: &Path,
) {
    let started = Instant::now();
    shot.renderer
        .upload_initial(shot.device, shot.queue, batch_all_bricks(world));
    let mut encoder = shot
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("capture_fields_encoder"),
        });
    shot.renderer.draw(
        &mut RenderTarget {
            device: shot.device,
            queue: shot.queue,
            encoder: &mut encoder,
            view: shot.view,
            format: FORMAT,
            width: shot.width,
            height: shot.height,
        },
        camera,
        shot.width as f32 / shot.height as f32,
    );
    shot.queue.submit(Some(encoder.finish()));
    if !instances.is_empty() {
        let mut encoder = shot
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("capture_fields_debris"),
            });
        let aspect = shot.width as f32 / shot.height.max(1) as f32;
        let view_proj = camera.view_projection(aspect, 70.0_f32.to_radians());
        shot.debris_draw.draw(
            &mut RenderTarget {
                device: shot.device,
                queue: shot.queue,
                encoder: &mut encoder,
                view: shot.view,
                format: FORMAT,
                width: shot.width,
                height: shot.height,
            },
            view_proj,
            instances,
        );
        shot.queue.submit(Some(encoder.finish()));
    }
    save_png(
        shot.device,
        shot.queue,
        shot.texture,
        shot.width,
        shot.height,
        path,
    );
    eprintln!("{} in {:.2?}", path.display(), started.elapsed());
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
