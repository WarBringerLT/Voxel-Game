//! [`MarchRenderer`] — implements `voxel_engine::app::Renderer`.

use std::sync::mpsc::Receiver;

use glam::{Mat4, Vec3};
use voxel_blocks::BlockTable;
use voxel_engine::app::{Frame, RenderTarget, Renderer, SimView, SurfaceInfo};

use crate::camera::{CameraSnapshot, MarchView};
use crate::cpu_trace::MAX_TRACE_STEPS;
use crate::upload::{
    BrickUploadBatch, GpuBrickHeader, MAX_RESIDENT_BRICKS, PAGE_TABLE_SIZE, ResidentBricks,
};

const SHADER: &str = include_str!("shaders/march.wgsl");
const UNIFORM_SIZE: u64 = 176;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniforms {
    inv_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    sun_dir: [f32; 4],
    sky_horizon: [f32; 4],
    sky_zenith: [f32; 4],
    fog_color: [f32; 4],
    fog_start: f32,
    fog_end: f32,
    brick_count: u32,
    max_steps: u32,
    _pad2: u32,
    _pad3: u32,
    /// WGSL `FrameUniforms` size is 176 bytes (struct align); keep in sync with `march.wgsl`.
    _struct_pad: [u32; 2],
}

/// Last-frame counters for E12 / acceptance HUD (walkable minimum).
#[derive(Debug, Clone, Copy, Default)]
pub struct MarchHudCounters {
    pub resident_bricks: u32,
    pub uploads_last_frame: u32,
    pub upload_bytes_total: u64,
}

/// Primary ray marcher + brick upload (WP-E05-min / WP-E06).
pub struct MarchRenderer {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    page_table_buf: wgpu::Buffer,
    headers_buf: wgpu::Buffer,
    cells_buf: wgpu::Buffer,
    _colors_buf: wgpu::Buffer,
    resident: ResidentBricks,
    upload_rx: Receiver<BrickUploadBatch>,
    pub hud: MarchHudCounters,
    fov_y: f32,
}

impl MarchRenderer {
    /// `upload_rx` receives [`BrickUploadBatch`] from the simulation thread.
    pub fn new(
        surface: &SurfaceInfo<'_>,
        upload_rx: Receiver<BrickUploadBatch>,
        blocks: &'static BlockTable,
    ) -> Self {
        let device = surface.device;
        let queue = surface.queue;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel_march_shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });

        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_march_bgl"),
            entries: &[
                uniform_entry(0),
                storage_entry(1),
                storage_entry(2),
                storage_entry(3),
                storage_entry(4),
            ],
        });

        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_march_uniforms"),
            size: UNIFORM_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let page_table_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_march_page_table"),
            size: (PAGE_TABLE_SIZE * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let header_bytes =
            std::mem::size_of::<GpuBrickHeader>() as u64 * MAX_RESIDENT_BRICKS as u64;
        let headers_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_march_headers"),
            size: header_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let cells_words = MAX_RESIDENT_BRICKS as u64 * 256;
        let cells_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_march_cells"),
            size: cells_words * 4,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let colors_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_march_block_colors"),
            size: 256 * 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        upload_block_colors(queue, &colors_buf, blocks);

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel_march_bg"),
            layout: &bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: page_table_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: headers_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: cells_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: colors_buf.as_entire_binding(),
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel_march_pl"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel_march_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface.format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            bind_group,
            uniforms,
            page_table_buf,
            headers_buf,
            cells_buf,
            _colors_buf: colors_buf,
            resident: ResidentBricks::new(),
            upload_rx,
            hud: MarchHudCounters::default(),
            fov_y: 70.0_f32.to_radians(),
        }
    }

    /// Applies any pending upload batches (call at start of each frame).
    pub fn poll_uploads(&mut self, queue: &wgpu::Queue) {
        let mut uploads = 0u32;
        while let Ok(batch) = self.upload_rx.try_recv() {
            uploads += self.resident.apply_batch(&batch);
        }
        self.hud.uploads_last_frame = uploads;
        self.hud.resident_bricks = self.resident.brick_count;
        self.hud.upload_bytes_total = self.resident.total_upload_bytes;
        if uploads > 0 || self.resident.brick_count > 0 {
            self.write_brick_buffers(queue);
        }
    }

    /// Seeds the resident set synchronously (e.g. before the render loop starts).
    pub fn upload_initial(&mut self, queue: &wgpu::Queue, batch: BrickUploadBatch) {
        self.resident.apply_batch(&batch);
        self.write_brick_buffers(queue);
        self.hud.resident_bricks = self.resident.brick_count;
        self.hud.upload_bytes_total = self.resident.total_upload_bytes;
    }

    fn write_brick_buffers(&self, queue: &wgpu::Queue) {
        let headers = self.resident.headers();
        queue.write_buffer(
            &self.page_table_buf,
            0,
            bytemuck::cast_slice(self.resident.page_table()),
        );
        queue.write_buffer(&self.headers_buf, 0, bytemuck::cast_slice(&headers));
        let cells = self.resident.cells_flat();
        queue.write_buffer(&self.cells_buf, 0, bytemuck::cast_slice(&cells));
    }

    /// Records the march pass into `target` (also used by headless tests).
    pub fn draw(&self, target: &mut RenderTarget<'_>, camera: CameraSnapshot, aspect: f32) {
        let view_proj = camera.view_projection(aspect, self.fov_y);
        let inv_view_proj = view_proj.inverse();
        let sun = Vec3::new(0.35, 0.85, 0.25).normalize();

        let uniforms = FrameUniforms {
            inv_view_proj: mat4_to_cols(inv_view_proj),
            camera_pos: [camera.eye[0], camera.eye[1], camera.eye[2], 0.0],
            sun_dir: [sun.x, sun.y, sun.z, 0.0],
            sky_horizon: [0.84, 0.78, 0.62, 0.0],
            sky_zenith: [0.45, 0.62, 0.92, 0.0],
            fog_color: [0.82, 0.78, 0.68, 0.0],
            fog_start: 120.0,
            fog_end: 480.0,
            brick_count: self.resident.brick_count,
            max_steps: MAX_TRACE_STEPS,
            _pad2: 0,
            _pad3: 0,
            _struct_pad: [0; 2],
        };
        target
            .queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));

        let mut pass = target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel_march"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.45,
                            g: 0.62,
                            b: 0.92,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    pub fn resident(&self) -> &ResidentBricks {
        &self.resident
    }
}

impl<S> Renderer<S> for MarchRenderer
where
    S: MarchView,
{
    fn render(&mut self, frame: &mut Frame<'_, S>) {
        self.poll_uploads(frame.target.queue);
        let camera = interpolated_camera(&frame.sim);
        let aspect = frame.target.width as f32 / frame.target.height.max(1) as f32;
        self.draw(&mut frame.target, camera, aspect);
    }
}

fn interpolated_camera<S: MarchView>(sim: &SimView<S>) -> CameraSnapshot {
    let a = sim.previous.march_camera();
    let b = sim.current.march_camera();
    a.lerp(b, sim.alpha)
}

fn mat4_to_cols(m: Mat4) -> [[f32; 4]; 4] {
    m.to_cols_array_2d()
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: std::num::NonZeroU64::new(176),
        },
        count: None,
    }
}

fn storage_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn upload_block_colors(queue: &wgpu::Queue, buf: &wgpu::Buffer, table: &BlockTable) {
    let mut colors = [[0.0f32; 4]; 256];
    for id in 0..256u16 {
        let c = table
            .get(id)
            .map(|b| b.base_color)
            .unwrap_or(voxel_blocks::Rgba8::TRANSPARENT);
        colors[id as usize] = [
            c.r as f32 / 255.0,
            c.g as f32 / 255.0,
            c.b as f32 / 255.0,
            c.a as f32 / 255.0,
        ];
    }
    queue.write_buffer(buf, 0, bytemuck::cast_slice(&colors));
}

#[cfg(test)]
mod size_checks {
    use super::*;

    #[test]
    fn frame_uniforms_matches_wgsl_layout() {
        assert_eq!(std::mem::size_of::<FrameUniforms>() as u64, UNIFORM_SIZE);
    }
}
