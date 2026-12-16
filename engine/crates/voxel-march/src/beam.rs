//! Beam pre-pass: one conservative cone per screen tile (`cs_beam` in
//! `shaders/march.wgsl`) finds how far every primary ray of the tile may
//! skip before the full-resolution march starts. Tiles proven empty up to
//! the far clip go straight to sky / haze / backdrop.

/// Render pixels per beam tile edge.
pub(crate) const BEAM_TILE: u32 = 8;

/// Beam tiles covering a `width × height` render target.
pub(crate) fn beam_tiles(width: u32, height: u32) -> (u32, u32) {
    (
        width.max(1).div_ceil(BEAM_TILE),
        height.max(1).div_ceil(BEAM_TILE),
    )
}

struct BeamTarget {
    _texture: wgpu::Texture,
    write: wgpu::BindGroup,
    read: wgpu::BindGroup,
    tiles: (u32, u32),
}

pub(crate) struct BeamPass {
    pipeline: wgpu::ComputePipeline,
    frame_layout: wgpu::BindGroupLayout,
    write_layout: wgpu::BindGroupLayout,
    /// Group 1 of the march render pipeline (the tile distances).
    pub(crate) read_layout: wgpu::BindGroupLayout,
    frame_group: wgpu::BindGroup,
    target: BeamTarget,
}

impl BeamPass {
    pub(crate) fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        uniforms: &wgpu::Buffer,
        uniform_size: u64,
        columns: &wgpu::Buffer,
    ) -> Self {
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_beam_frame_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(uniform_size),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let write_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_beam_write_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::R32Float,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            }],
        });
        let read_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_beam_read_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel_beam_pl"),
            bind_group_layouts: &[Some(&frame_layout), Some(&write_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("voxel_beam"),
            layout: Some(&layout),
            module: shader,
            entry_point: Some("cs_beam"),
            compilation_options: Default::default(),
            cache: None,
        });
        let frame_group = frame_group(device, &frame_layout, uniforms, columns);
        let target = make_target(device, &write_layout, &read_layout, (1, 1));
        Self {
            pipeline,
            frame_layout,
            write_layout,
            read_layout,
            frame_group,
            target,
        }
    }

    /// The column buffer was reallocated.
    pub(crate) fn rebind(
        &mut self,
        device: &wgpu::Device,
        uniforms: &wgpu::Buffer,
        columns: &wgpu::Buffer,
    ) {
        self.frame_group = frame_group(device, &self.frame_layout, uniforms, columns);
    }

    /// Sizes the tile texture (`tiles` per axis); no-op when unchanged.
    pub(crate) fn ensure(&mut self, device: &wgpu::Device, tiles: (u32, u32)) {
        if self.target.tiles != tiles {
            self.target = make_target(device, &self.write_layout, &self.read_layout, tiles);
        }
    }

    /// Bind group 1 of the march pass.
    pub(crate) fn read_group(&self) -> &wgpu::BindGroup {
        &self.target.read
    }

    /// Records the pre-pass (uniforms must already hold this frame's camera).
    pub(crate) fn dispatch(&self, encoder: &mut wgpu::CommandEncoder) {
        let (tx, ty) = self.target.tiles;
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("voxel_beam"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.frame_group, &[]);
        pass.set_bind_group(1, &self.target.write, &[]);
        pass.dispatch_workgroups(tx.div_ceil(8), ty.div_ceil(8), 1);
    }
}

fn frame_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    columns: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("voxel_beam_frame_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: columns.as_entire_binding(),
            },
        ],
    })
}

fn make_target(
    device: &wgpu::Device,
    write_layout: &wgpu::BindGroupLayout,
    read_layout: &wgpu::BindGroupLayout,
    tiles: (u32, u32),
) -> BeamTarget {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("voxel_beam_tiles"),
        size: wgpu::Extent3d {
            width: tiles.0.max(1),
            height: tiles.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Float,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let write = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("voxel_beam_write_bg"),
        layout: write_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 1,
            resource: wgpu::BindingResource::TextureView(&view),
        }],
    });
    let read = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("voxel_beam_read_bg"),
        layout: read_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&view),
        }],
    });
    BeamTarget {
        _texture: texture,
        write,
        read,
        tiles,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_cover_the_target() {
        assert_eq!(beam_tiles(1920, 1080), (240, 135));
        assert_eq!(beam_tiles(1921, 1), (241, 1));
        assert_eq!(beam_tiles(0, 0), (1, 1));
    }
}
