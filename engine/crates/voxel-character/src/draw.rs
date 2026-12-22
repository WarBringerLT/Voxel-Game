//! Character raster pass, drawn after the marcher into the same colour
//! target and depth-tested against the march depth
//! ([`voxel_march::MarchRenderer::depth_view`]). Mirrors
//! [`voxel_vehicle`]'s vehicle drawer: one instanced opaque pass, same
//! reverse-Z depth test, same `SceneLighting` golden-hour grade.

use voxel_engine::app::RenderTarget;
use voxel_march::{CameraSnapshot, MARCH_DEPTH_FORMAT, MARCH_DEPTH_NEAR, SceneLighting};
use voxel_vehicle::{MeshVertex, VoxelMesh, build_mesh};
use wgpu::util::DeviceExt;

use crate::humanoid::CharacterParts;
use crate::pose::{PART_COUNT, PartKind};
use crate::rig::CharacterRig;

const SHADER: &str = include_str!("shaders/character.wgsl");
/// Instances drawn per frame (one uniform slot each). The character-select
/// preview draws 8 characters × 10 parts = 80; 96 leaves headroom for MP.
/// The instance buffer is 256 B per slot, so the uniform cap (256 slots) is
/// nowhere near reached.
pub const MAX_CHARACTER_INSTANCES: usize = 96;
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
    /// Reserved for future per-instance flags.
    params: [f32; 4],
    _pad: [f32; 44],
}

/// Handle to a part mesh uploaded with [`CharacterDrawer::add_parts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterMeshId(usize);

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    total: u32,
}

/// One character body part to draw this frame.
#[derive(Debug, Clone, Copy)]
pub struct CharacterInstance {
    pub mesh: CharacterMeshId,
    /// Column-major model matrix (character space → world).
    pub model: [[f32; 4]; 4],
}

/// The ten uploaded part meshes of one character, in [`PartKind`] order.
#[derive(Debug, Clone, Copy)]
pub struct CharacterMeshes {
    pub head: CharacterMeshId,
    pub torso: CharacterMeshId,
    pub arm_l_upper: CharacterMeshId,
    pub arm_l_fore: CharacterMeshId,
    pub arm_r_upper: CharacterMeshId,
    pub arm_r_fore: CharacterMeshId,
    pub leg_l_thigh: CharacterMeshId,
    pub leg_l_shin: CharacterMeshId,
    pub leg_r_thigh: CharacterMeshId,
    pub leg_r_shin: CharacterMeshId,
}

impl CharacterMeshes {
    /// Ids in [`PartKind`] order: head, torso, arm_l_upper, arm_l_fore,
    /// arm_r_upper, arm_r_fore, leg_l_thigh, leg_l_shin, leg_r_thigh,
    /// leg_r_shin.
    pub fn parts(&self) -> [CharacterMeshId; PART_COUNT] {
        [
            self.head,
            self.torso,
            self.arm_l_upper,
            self.arm_l_fore,
            self.arm_r_upper,
            self.arm_r_fore,
            self.leg_l_thigh,
            self.leg_l_shin,
            self.leg_r_thigh,
            self.leg_r_shin,
        ]
    }
}

pub struct CharacterDrawer {
    pipeline: wgpu::RenderPipeline,
    frame_buf: wgpu::Buffer,
    frame_bind: wgpu::BindGroup,
    inst_buf: wgpu::Buffer,
    inst_bind: wgpu::BindGroup,
    meshes: Vec<GpuMesh>,
    encode_srgb: bool,
}

impl CharacterDrawer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("character_shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniform_layout = |dynamic: bool| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("character_bgl"),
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
            label: Some("character_pll"),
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
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("character_opaque"),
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
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Cw,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: MARCH_DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                // Reverse-Z: nearer is larger.
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("character_frame"),
            size: std::mem::size_of::<FrameUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("character_instances"),
            size: INSTANCE_STRIDE * MAX_CHARACTER_INSTANCES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("character_frame_bg"),
            layout: &frame_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: frame_buf.as_entire_binding(),
            }],
        });
        let inst_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("character_inst_bg"),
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
            pipeline,
            frame_buf,
            frame_bind,
            inst_buf,
            inst_bind,
            meshes: Vec::new(),
            encode_srgb: format.remove_srgb_suffix() == format,
        }
    }

    fn add_mesh(&mut self, device: &wgpu::Device, mesh: &VoxelMesh) -> CharacterMeshId {
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("character_vertices"),
            contents: bytemuck::cast_slice(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("character_indices"),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        self.meshes.push(GpuMesh {
            vertices,
            indices,
            total: mesh.indices.len() as u32,
        });
        CharacterMeshId(self.meshes.len() - 1)
    }

    /// Uploads all ten parts of one body; ids follow [`PartKind`] order.
    pub fn add_parts(&mut self, device: &wgpu::Device, parts: &CharacterParts) -> CharacterMeshes {
        let ids = parts
            .parts()
            .map(|model| self.add_mesh(device, &build_mesh(model)));
        CharacterMeshes {
            head: ids[PartKind::Head.index()],
            torso: ids[PartKind::Torso.index()],
            arm_l_upper: ids[PartKind::ArmLUpper.index()],
            arm_l_fore: ids[PartKind::ArmLFore.index()],
            arm_r_upper: ids[PartKind::ArmRUpper.index()],
            arm_r_fore: ids[PartKind::ArmRFore.index()],
            leg_l_thigh: ids[PartKind::LegLThigh.index()],
            leg_l_shin: ids[PartKind::LegLShin.index()],
            leg_r_thigh: ids[PartKind::LegRThigh.index()],
            leg_r_shin: ids[PartKind::LegRShin.index()],
        }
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
        instances: &[CharacterInstance],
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
        let count = instances.len().min(MAX_CHARACTER_INSTANCES);
        for (i, inst) in instances.iter().take(count).enumerate() {
            let data = InstanceUniforms {
                model: inst.model,
                params: [0.0; 4],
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
                label: Some("characters"),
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
        pass.set_pipeline(&self.pipeline);
        for (i, inst) in instances.iter().take(count).enumerate() {
            let Some(mesh) = self.meshes.get(inst.mesh.0) else {
                continue;
            };
            pass.set_bind_group(1, &self.inst_bind, &[(i as u64 * INSTANCE_STRIDE) as u32]);
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.total, 0, 0..1);
        }
    }
}

/// Instances for one character at `world` (character space → world), posed
/// by `pose`. `hide_head` skips the head for first-person views.
pub fn character_instances(
    meshes: &CharacterMeshes,
    world: glam::Mat4,
    rig: &CharacterRig,
    pose: &crate::CharacterPose,
    hide_head: bool,
) -> Vec<CharacterInstance> {
    pose.part_matrices(rig)
        .into_iter()
        .zip(meshes.parts())
        .enumerate()
        .filter(|(i, _)| !(hide_head && *i == PartKind::Head.index()))
        .map(|(_, (m, mesh))| CharacterInstance {
            mesh,
            model: (world * m).to_cols_array_2d(),
        })
        .collect()
}
