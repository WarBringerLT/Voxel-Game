//! The march shader's LOD ring choice (`select_lod` / `select_lod_near` in
//! `shaders/march.wgsl`) must match the CPU rings in `voxel_march::lod`.
//!
//! The two WGSL functions are cut out of the real shader and run in a tiny
//! compute pass over a table of (previous ring, distance) pairs. A swapped
//! `select()` once made the shader jump from 1× straight to 4× at the ring-1
//! edge and back to 1× a brick later, so crop walls 10–20 m away were drawn
//! as solid 4× blocks with 1× stripes (see docs/research/FAR_LOD.md).
//!
//! Skips (prints `SKIPPED`) without a Vulkan adapter unless
//! `VOXEL_REQUIRE_GPU=1`.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use voxel_engine::gpu::{AdapterSelectError, GpuConfig, GpuContext, GpuError};
use voxel_march::{LodConfig, LodScale, select_lod};

const SHADER: &str = include_str!("../src/shaders/march.wgsl");

/// Source of `fn <name>(` up to its closing brace at column 0. Accepts LF or
/// CRLF line endings so the test passes on `core.autocrlf=true` checkouts too.
fn wgsl_fn(name: &str) -> &'static str {
    let start = SHADER
        .find(&format!("\nfn {name}("))
        .unwrap_or_else(|| panic!("fn {name} not in march.wgsl"))
        + 1;
    let len = SHADER[start..]
        .find("\n}\n")
        .or_else(|| SHADER[start..].find("\n}\r\n"))
        .unwrap_or_else(|| panic!("fn {name} has no closing brace"));
    &SHADER[start..start + len + 2]
}

fn gpu_context() -> Option<GpuContext> {
    match GpuContext::new(&GpuConfig::default()) {
        Ok(ctx) => Some(ctx),
        Err(error) => {
            let missing = matches!(
                error,
                GpuError::AdapterSelect(AdapterSelectError::NoAdapters)
            ) || error
                .to_string()
                .contains("Vulkan could not be initialised")
                || error.to_string().contains("no Vulkan adapter");
            if !missing || std::env::var("VOXEL_REQUIRE_GPU").is_ok_and(|v| v == "1") {
                panic!("GPU context creation failed: {error}");
            }
            eprintln!("SKIPPED shader_lod_rings: {error}");
            None
        }
    }
}

/// Runs the shader's `select_lod(prev, d)` for every `(prev, d)` pair.
fn gpu_select_lod(
    ctx: &GpuContext,
    enter: f32,
    exit: f32,
    ring3: f32,
    pairs: &[(i32, f32)],
) -> Vec<i32> {
    let source = format!(
        "struct Frame {{ lod_enter: f32, lod_exit: f32, pad0: f32, pad1: f32, far_lod: vec4<f32> }}\n\
         @group(0) @binding(0) var<uniform> frame: Frame;\n\
         @group(0) @binding(1) var<storage, read> pairs: array<vec2<f32>>;\n\
         @group(0) @binding(2) var<storage, read_write> rings: array<i32>;\n\
         {near}\n{far}\n\
         @compute @workgroup_size(64)\n\
         fn main(@builtin(global_invocation_id) id: vec3<u32>) {{\n\
             if (id.x < arrayLength(&pairs)) {{\n\
                 let p = pairs[id.x];\n\
                 rings[id.x] = select_lod(i32(p.x), p.y);\n\
             }}\n\
         }}\n",
        near = wgsl_fn("select_lod_near"),
        far = wgsl_fn("select_lod"),
    );
    let device = ctx.device();
    let queue = ctx.queue();
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("lod_rings"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("lod_rings"),
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });

    let frame: [f32; 8] = [enter, exit, 0.0, 0.0, ring3, 0.0, 0.0, 0.0];
    let input: Vec<f32> = pairs.iter().flat_map(|&(p, d)| [p as f32, d]).collect();
    let out_size = (pairs.len() * 4) as u64;
    let buffer = |label, size: u64, usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let uniform = buffer(
        "frame",
        32,
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let pairs_buf = buffer(
        "pairs",
        (input.len() * 4) as u64,
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    );
    let rings = buffer(
        "rings",
        out_size,
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    );
    let readback = buffer(
        "readback",
        out_size,
        wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
    );
    queue.write_buffer(&uniform, 0, bytemuck::cast_slice(&frame));
    queue.write_buffer(&pairs_buf, 0, bytemuck::cast_slice(&input));

    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("lod_rings"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: pairs_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: rings.as_entire_binding(),
            },
        ],
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("lod_rings"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("lod_rings"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.dispatch_workgroups((pairs.len() as u32).div_ceil(64), 1, 1);
    }
    encoder.copy_buffer_to_buffer(&rings, 0, &readback, 0, out_size);
    queue.submit(Some(encoder.finish()));

    let (tx, rx) = mpsc::channel();
    readback.map_async(wgpu::MapMode::Read, .., move |r| {
        tx.send(r).ok();
    });
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        match rx.try_recv() {
            Ok(mapped) => {
                mapped.expect("map ok");
                break;
            }
            Err(mpsc::TryRecvError::Disconnected) => panic!("map callback dropped"),
            Err(mpsc::TryRecvError::Empty) => {}
        }
        assert!(Instant::now() < deadline, "GPU readback timed out");
        match device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(1)),
        }) {
            Ok(_) | Err(wgpu::PollError::Timeout) => {}
            Err(error) => panic!("poll: {error}"),
        }
    }
    let data = readback.get_mapped_range(..).expect("mapped range");
    let out: Vec<i32> = bytemuck::cast_slice(&data).to_vec();
    drop(data);
    readback.unmap();
    out
}

fn scale_of(ring: i32) -> LodScale {
    match ring {
        1 => LodScale::Fine,
        2 => LodScale::Coarse2,
        4 => LodScale::Coarse4,
        other => panic!("not a near ring: {other}"),
    }
}

#[test]
fn shader_rings_match_cpu_rings() {
    let Some(ctx) = gpu_context() else {
        return;
    };
    let cfg = LodConfig::default();
    let mut pairs = Vec::new();
    for prev in [1, 2, 4] {
        let mut d = 0.0;
        while d < 4.0 * cfg.ring1_enter {
            pairs.push((prev, d));
            d += 3.5;
        }
        // Exactly on every threshold too.
        for edge in [
            cfg.ring1_exit,
            cfg.ring1_enter,
            cfg.ring2_exit(),
            cfg.ring2_enter(),
        ] {
            pairs.push((prev, edge));
        }
    }
    // Ring 3 off: the near rings alone.
    let got = gpu_select_lod(&ctx, cfg.ring1_enter, cfg.ring1_exit, 0.0, &pairs);
    for (&(prev, d), &ring) in pairs.iter().zip(&got) {
        let want = select_lod(scale_of(prev), d, cfg).as_i32();
        assert_eq!(
            ring, want,
            "shader ring {ring} != CPU ring {want} for prev {prev}× at {d} cubes"
        );
    }

    // A ray walking out from the eye passes 1× → 2× → 4× (the shader
    // once went 1× → 4× → 1× → 4× and never drew 2×).
    let lookup = |prev: i32, d: f32| {
        pairs
            .iter()
            .position(|&p| p == (prev, d))
            .map(|i| got[i])
            .expect("walk distance in the table")
    };
    let mut ring = 1;
    let mut seen = vec![1];
    let mut d = 0.0;
    while d < 4.0 * cfg.ring1_enter {
        ring = lookup(ring, d);
        if seen.last() != Some(&ring) {
            seen.push(ring);
        }
        d += 3.5;
    }
    assert_eq!(seen, vec![1, 2, 4], "rings along one ray");
}

#[test]
fn shader_ring3_wraps_the_near_rings() {
    let Some(ctx) = gpu_context() else {
        return;
    };
    let cfg = LodConfig::default();
    let enter3 = 3000.0;
    let pairs = [
        (4, enter3),
        (1, enter3 + 10.0),
        (8, enter3 * 0.9),
        (8, enter3 * 0.8),
        (4, enter3 * 0.8),
    ];
    let got = gpu_select_lod(&ctx, cfg.ring1_enter, cfg.ring1_exit, enter3, &pairs);
    assert_eq!(got, vec![8, 8, 8, 4, 4]);
}
