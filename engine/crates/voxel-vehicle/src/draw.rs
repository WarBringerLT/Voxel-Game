//! Vehicle raster pass, drawn after the marcher into the same colour target
//! and depth-tested against the march depth ([`voxel_march::MarchRenderer::depth_view`]).

use voxel_engine::app::RenderTarget;
use voxel_march::{CameraSnapshot, MARCH_DEPTH_FORMAT, MARCH_DEPTH_NEAR, SceneLighting};
use wgpu::util::DeviceExt;

use crate::mesh::{MeshVertex, VoxelMesh};

const SHADER: &str = include_str!("shaders/vehicle.wgsl");
/// Instances drawn per frame (one uniform slot each).
pub const MAX_VEHICLE_INSTANCES: usize = 160;
const INSTANCE_STRIDE: u64 = 256;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniforms {
    eye: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    proj: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    ambient_sky: [f32; 4],
    ambient_ground: [f32; 4],
    fog_color: [f32; 4],
    misc: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct InstanceUniforms {
    model: [[f32; 4]; 4],
    params: [f32; 4],
    _pad: [f32; 44],
}

/// Handle to a mesh uploaded with [`VehicleDrawer::add_mesh`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshId(usize);

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    opaque: u32,
    total: u32,
}

/// One vehicle to draw this frame.
#[derive(Debug, Clone, Copy)]
pub struct VehicleInstance {
    pub mesh: MeshId,
    /// Column-major model matrix (see `VehicleState::model_matrix`).
    pub model: [[f32; 4]; 4],
    /// Lamps lit (engine running).
    pub lamps_on: bool,
    /// 0..1 beacon flash phase.
    pub beacon_phase: f32,
    /// Draw the soft ground contact shadow under this mesh.
    pub shadow: bool,
}

pub struct VehicleDrawer {
    opaque_pipeline: wgpu::RenderPipeline,
    glass_pipeline: wgpu::RenderPipeline,
    frame_buf: wgpu::Buffer,
    frame_bind: wgpu::BindGroup,
    inst_buf: wgpu::Buffer,
    inst_bind: wgpu::BindGroup,
    meshes: Vec<GpuMesh>,
    /// Soft contact shadow quad per mesh (drawn under the body).
    shadows: Vec<GpuMesh>,
    encode_srgb: bool,
}

/// Ground quad under a vehicle: `material.x = 3` marks it as a contact
/// shadow; `color_ao.xy` carries the quad's −1..1 coordinates for the
/// soft falloff.
fn shadow_quad(min: [f32; 3], max: [f32; 3]) -> VoxelMesh {
    let y = min[1] + 1.2;
    let (x0, x1, z0, z1) = (min[0] - 10.0, max[0] + 10.0, min[2] - 12.0, max[2] + 12.0);
    let v = |x: f32, z: f32, u: f32, w: f32| MeshVertex {
        pos: [x, y, z],
        normal: 2.0,
        color_ao: [u, w, 0.0, 1.0],
        material: [3.0, 0.0],
    };
    VoxelMesh {
        vertices: vec![
            v(x0, z0, -1.0, -1.0),
            v(x1, z0, 1.0, -1.0),
            v(x1, z1, 1.0, 1.0),
            v(x0, z1, -1.0, 1.0),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        opaque_indices: 0,
    }
}

impl VehicleDrawer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vehicle_shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniform_layout = |dynamic: bool| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vehicle_bgl"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: dynamic,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            })
        };
        let frame_layout = uniform_layout(false);
        let inst_layout = uniform_layout(true);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vehicle_pll"),
            bind_group_layouts: &[Some(&frame_layout), Some(&inst_layout)],
            immediate_size: 0,
        });
        let attributes = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 12,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 16,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 32,
                shader_location: 3,
            },
        ];
        let make = |glass: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(if glass {
                    "vehicle_glass"
                } else {
                    "vehicle_opaque"
                }),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<MeshVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &attributes,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: glass.then_some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face: wgpu::FrontFace::Cw,
                    // Glass is seen from inside the cab too.
                    cull_mode: if glass { None } else { Some(wgpu::Face::Back) },
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: MARCH_DEPTH_FORMAT,
                    depth_write_enabled: Some(!glass),
                    // Reverse-Z: nearer is larger.
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let opaque_pipeline = make(false);
        let glass_pipeline = make(true);
        let frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vehicle_frame"),
            size: std::mem::size_of::<FrameUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vehicle_instances"),
            size: INSTANCE_STRIDE * MAX_VEHICLE_INSTANCES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vehicle_frame_bg"),
            layout: &frame_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: frame_buf.as_entire_binding(),
            }],
        });
        let inst_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vehicle_inst_bg"),
            layout: &inst_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &inst_buf,
                    offset: 0,
                    size: wgpu::BufferSize::new(std::mem::size_of::<InstanceUniforms>() as u64),
                }),
            }],
        });
        Self {
            opaque_pipeline,
            glass_pipeline,
            frame_buf,
            frame_bind,
            inst_buf,
            inst_bind,
            meshes: Vec::new(),
            shadows: Vec::new(),
            encode_srgb: format.remove_srgb_suffix() == format,
        }
    }

    pub fn add_mesh(&mut self, device: &wgpu::Device, mesh: &VoxelMesh) -> MeshId {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for v in &mesh.vertices {
            for k in 0..3 {
                lo[k] = lo[k].min(v.pos[k]);
                hi[k] = hi[k].max(v.pos[k]);
            }
        }
        let shadow = shadow_quad(lo, hi);
        self.shadows.push(GpuMesh {
            vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vehicle_shadow_vertices"),
                contents: bytemuck::cast_slice(&shadow.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vehicle_shadow_indices"),
                contents: bytemuck::cast_slice(&shadow.indices),
                usage: wgpu::BufferUsages::INDEX,
            }),
            opaque: 0,
            total: 6,
        });
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("vehicle_vertices"),
            contents: bytemuck::cast_slice(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("vehicle_indices"),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        self.meshes.push(GpuMesh {
            vertices,
            indices,
            opaque: mesh.opaque_indices,
            total: mesh.indices.len() as u32,
        });
        MeshId(self.meshes.len() - 1)
    }

    /// Uploads every part of an articulated vehicle; ids follow its parts.
    pub fn add_articulated(
        &mut self,
        device: &wgpu::Device,
        parts: &crate::articulated::Articulated,
    ) -> Vec<MeshId> {
        parts
            .parts
            .iter()
            .map(|p| self.add_mesh(device, &crate::mesh::build_mesh(&p.model)))
            .collect()
    }

    /// Draws `instances` over the marched frame into `color` (the march's
    /// scene target, `size` pixels; the frame itself at full resolution).
    /// `depth` is the march depth of this frame.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        target: &mut RenderTarget<'_>,
        color: &wgpu::TextureView,
        size: (u32, u32),
        depth: &wgpu::TextureView,
        camera: CameraSnapshot,
        fov_y: f32,
        lighting: &SceneLighting,
        instances: &[VehicleInstance],
    ) {
        if instances.is_empty() {
            return;
        }
        let (f, r, u) = (camera.forward(), camera.right(), camera.up());
        let v4 = |v: glam::Vec3| [v.x, v.y, v.z, 0.0];
        let aspect = size.0 as f32 / size.1.max(1) as f32;
        let frame = FrameUniforms {
            eye: [camera.eye[0], camera.eye[1], camera.eye[2], 1.0],
            right: v4(r),
            up: v4(u),
            forward: v4(f),
            proj: [
                (fov_y * 0.5).tan(),
                aspect,
                MARCH_DEPTH_NEAR,
                if self.encode_srgb { 1.0 } else { 0.0 },
            ],
            sun_dir: v4(lighting.sun_dir.normalize_or(glam::Vec3::Y)),
            sun_color: v4(lighting.sun_color),
            ambient_sky: v4(lighting.ambient_sky),
            ambient_ground: v4(lighting.ambient_ground),
            fog_color: v4(lighting.haze),
            misc: [
                lighting.haze_start,
                lighting.haze_end,
                lighting.exposure,
                0.0,
            ],
        };
        target
            .queue
            .write_buffer(&self.frame_buf, 0, bytemuck::bytes_of(&frame));
        let count = instances.len().min(MAX_VEHICLE_INSTANCES);
        for (i, inst) in instances.iter().take(count).enumerate() {
            let data = InstanceUniforms {
                model: inst.model,
                params: [
                    if inst.lamps_on { 1.0 } else { 0.0 },
                    inst.beacon_phase,
                    0.0,
                    0.0,
                ],
                _pad: [0.0; 44],
            };
            target.queue.write_buffer(
                &self.inst_buf,
                i as u64 * INSTANCE_STRIDE,
                bytemuck::bytes_of(&data),
            );
        }
        let mut pass = target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vehicles"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
        pass.set_bind_group(0, &self.frame_bind, &[]);
        // Contact shadows first (blended, no depth write), so the ground
        // under each vehicle darkens; then opaque bodies, then glass.
        pass.set_pipeline(&self.glass_pipeline);
        for (i, inst) in instances.iter().take(count).enumerate() {
            if !inst.shadow {
                continue;
            }
            let Some(shadow) = self.shadows.get(inst.mesh.0) else {
                continue;
            };
            pass.set_bind_group(1, &self.inst_bind, &[(i as u64 * INSTANCE_STRIDE) as u32]);
            pass.set_vertex_buffer(0, shadow.vertices.slice(..));
            pass.set_index_buffer(shadow.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..shadow.total, 0, 0..1);
        }
        // Opaque (all instances), then glass on top.
        for glass in [false, true] {
            pass.set_pipeline(if glass {
                &self.glass_pipeline
            } else {
                &self.opaque_pipeline
            });
            for (i, inst) in instances.iter().take(count).enumerate() {
                let Some(mesh) = self.meshes.get(inst.mesh.0) else {
                    continue;
                };
                let range = if glass {
                    mesh.opaque..mesh.total
                } else {
                    0..mesh.opaque
                };
                if range.is_empty() {
                    continue;
                }
                pass.set_bind_group(1, &self.inst_bind, &[(i as u64 * INSTANCE_STRIDE) as u32]);
                pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(range, 0, 0..1);
            }
        }
    }
}

/// Instances for an articulated vehicle at `world` (drive frame → world),
/// posed by `pose`.
pub fn articulated_instances(
    parts: &crate::articulated::Articulated,
    meshes: &[MeshId],
    world: glam::Mat4,
    pose: crate::articulated::PoseInput,
    lamps_on: bool,
    beacon_phase: f32,
) -> Vec<VehicleInstance> {
    parts
        .part_matrices(pose)
        .into_iter()
        .zip(parts.parts.iter().zip(meshes))
        .map(|(m, (part, &mesh))| VehicleInstance {
            mesh,
            model: (world * m).to_cols_array_2d(),
            lamps_on,
            beacon_phase,
            shadow: part.casts_shadow,
        })
        .collect()
}
