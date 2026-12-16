//! Many small buffer writes sent as one staging buffer.
//!
//! `Queue::write_buffer` allocates a staging buffer per call. A streaming
//! batch changes tens of thousands of scattered page-table entries, so one
//! call per run cost hundreds of milliseconds in a single frame. Writes are
//! collected here instead and recorded as copies out of one buffer.
//!
//! Tiny writes (a page-table entry, a skip-grid column) are not copies at
//! all: each copy command costs ~0.5 µs to record, and a frame of driving
//! made ~3,700 of them. With a [`Scatter`] they become (word index, value)
//! pairs written by one compute dispatch per destination buffer.

/// A write at least this large goes straight to the queue: one staging
/// allocation for that much data is cheap, and copying it into the shared
/// buffer first would only move it twice.
const DIRECT_BYTES: usize = 256 << 10;

/// Staged bytes that force an early flush.
const FLUSH_BYTES: usize = 16 << 20;

/// Writes up to this size go through the scatter pass (when available).
const SCATTER_MAX_BYTES: usize = 64;

/// Threads per scatter workgroup (must match `SCATTER_WGSL`).
const SCATTER_GROUP: u32 = 64;

const SCATTER_WGSL: &str = r#"
@group(0) @binding(0) var<storage, read> pairs: array<vec2<u32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<u32>;

@compute @workgroup_size(64)
fn main(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(num_workgroups) groups: vec3<u32>,
) {
    let i = id.x + id.y * groups.x * 64u;
    if (i >= arrayLength(&pairs)) {
        return;
    }
    let p = pairs[i];
    dst[p.x] = p.y;
}
"#;

/// Compute pass that writes scattered words: `dst[index] = value`.
pub(crate) struct Scatter {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    max_binding: u64,
}

impl Scatter {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel_march_scatter"),
            source: wgpu::ShaderSource::Wgsl(SCATTER_WGSL.into()),
        });
        let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_march_scatter"),
            entries: &[storage(0, true), storage(1, false)],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel_march_scatter"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("voxel_march_scatter"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        Self {
            pipeline,
            layout,
            max_binding: device.limits().max_storage_buffer_binding_size,
        }
    }

    fn accepts(&self, dst: &wgpu::Buffer) -> bool {
        dst.usage().contains(wgpu::BufferUsages::STORAGE) && dst.size() <= self.max_binding
    }
}

struct Copy<'a> {
    dst: &'a wgpu::Buffer,
    dst_offset: u64,
    src_offset: u64,
    len: u64,
}

/// Scattered words for one destination buffer.
struct Points<'a> {
    dst: &'a wgpu::Buffer,
    pairs: Vec<[u32; 2]>,
}

/// Pending writes. Destinations must have `COPY_DST`, and lengths and
/// offsets must be multiples of [`wgpu::COPY_BUFFER_ALIGNMENT`].
pub(crate) struct StagedWrites<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    scatter: Option<&'a Scatter>,
    bytes: Vec<u8>,
    copies: Vec<Copy<'a>>,
    points: Vec<Points<'a>>,
    point_count: usize,
}

impl<'a> StagedWrites<'a> {
    pub(crate) fn new(
        device: &'a wgpu::Device,
        queue: &'a wgpu::Queue,
        scatter: Option<&'a Scatter>,
    ) -> Self {
        Self {
            device,
            queue,
            scatter,
            bytes: Vec::new(),
            copies: Vec::new(),
            points: Vec::new(),
            point_count: 0,
        }
    }

    /// Queues `data` for `dst` at byte `dst_offset`. Writes made through one
    /// `StagedWrites` must not overlap: large ones reach the GPU first.
    pub(crate) fn write(&mut self, dst: &'a wgpu::Buffer, dst_offset: u64, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        debug_assert_eq!(data.len() as u64 % wgpu::COPY_BUFFER_ALIGNMENT, 0);
        if data.len() >= DIRECT_BYTES {
            self.queue.write_buffer(dst, dst_offset, data);
            return;
        }
        if data.len() <= SCATTER_MAX_BYTES
            && let Some(scatter) = self.scatter
            && scatter.accepts(dst)
            && !self.continues_copy(dst, dst_offset)
        {
            self.scatter_words(dst, dst_offset, data);
        } else {
            self.copy(dst, dst_offset, data);
        }
        if self.bytes.len() + self.point_count * 8 >= FLUSH_BYTES {
            self.flush();
        }
    }

    /// Whether `dst_offset` extends the last copy (cheaper to grow it).
    fn continues_copy(&self, dst: &wgpu::Buffer, dst_offset: u64) -> bool {
        self.copies
            .last()
            .is_some_and(|last| last.dst == dst && last.dst_offset + last.len == dst_offset)
    }

    fn scatter_words(&mut self, dst: &'a wgpu::Buffer, dst_offset: u64, data: &[u8]) {
        let first = (dst_offset / 4) as u32;
        let i = match self.points.iter().position(|p| p.dst == dst) {
            Some(i) => i,
            None => {
                self.points.push(Points {
                    dst,
                    pairs: Vec::new(),
                });
                self.points.len() - 1
            }
        };
        let pairs = &mut self.points[i].pairs;
        for (k, word) in data.chunks_exact(4).enumerate() {
            let value = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
            pairs.push([first + k as u32, value]);
        }
        self.point_count += data.len() / 4;
    }

    fn copy(&mut self, dst: &'a wgpu::Buffer, dst_offset: u64, data: &[u8]) {
        let src_offset = self.bytes.len() as u64;
        let len = data.len() as u64;
        self.bytes.extend_from_slice(data);
        match self.copies.last_mut() {
            // Continues the previous write: one copy covers both.
            Some(last) if last.dst == dst && last.dst_offset + last.len == dst_offset => {
                last.len += len;
            }
            _ => self.copies.push(Copy {
                dst,
                dst_offset,
                src_offset,
                len,
            }),
        }
    }

    /// Copy commands queued so far (tests / profiling).
    #[cfg(test)]
    pub(crate) fn copy_count(&self) -> usize {
        self.copies.len()
    }

    /// Submits everything queued so far.
    pub(crate) fn flush(&mut self) {
        if self.copies.is_empty() && self.points.is_empty() {
            return;
        }
        // Scatter pairs ride in the same staging buffer, after the copies.
        let points = std::mem::take(&mut self.points);
        let mut point_ranges = Vec::with_capacity(points.len());
        for p in &points {
            let start = self.bytes.len() as u64;
            self.bytes.extend_from_slice(bytemuck::cast_slice(&p.pairs));
            point_ranges.push((start, self.bytes.len() as u64 - start));
        }
        self.point_count = 0;
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_march_staging"),
            size: self.bytes.len() as u64,
            usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::MAP_WRITE,
            mapped_at_creation: true,
        });
        let Ok(mut mapped) = staging.slice(..).get_mapped_range_mut() else {
            // A buffer mapped at creation should always map; if it does not,
            // fall back to one write per run so nothing is lost.
            for copy in &self.copies {
                let start = copy.src_offset as usize;
                let data = &self.bytes[start..start + copy.len as usize];
                self.queue.write_buffer(copy.dst, copy.dst_offset, data);
            }
            for p in &points {
                for &[index, value] in &p.pairs {
                    self.queue
                        .write_buffer(p.dst, u64::from(index) * 4, &value.to_le_bytes());
                }
            }
            self.bytes.clear();
            self.copies.clear();
            return;
        };
        mapped.copy_from_slice(&self.bytes);
        drop(mapped);
        staging.unmap();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("voxel_march_upload"),
            });
        for copy in &self.copies {
            encoder.copy_buffer_to_buffer(
                &staging,
                copy.src_offset,
                copy.dst,
                copy.dst_offset,
                copy.len,
            );
        }
        if let Some(scatter) = self.scatter {
            let mut groups = Vec::with_capacity(points.len());
            for (p, &(start, len)) in points.iter().zip(&point_ranges) {
                let pairs_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("voxel_march_scatter_pairs"),
                    size: len,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                encoder.copy_buffer_to_buffer(&staging, start, &pairs_buf, 0, len);
                let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("voxel_march_scatter"),
                    layout: &scatter.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: pairs_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: p.dst.as_entire_binding(),
                        },
                    ],
                });
                groups.push((bind, p.pairs.len() as u32));
            }
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("voxel_march_scatter"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&scatter.pipeline);
            for (bind, count) in &groups {
                let total = count.div_ceil(SCATTER_GROUP);
                let x = total.min(65_535);
                let y = total.div_ceil(x);
                pass.set_bind_group(0, bind, &[]);
                pass.dispatch_workgroups(x, y, 1);
            }
        }
        self.queue.submit([encoder.finish()]);
        self.bytes.clear();
        self.copies.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scatter_shader_validates() {
        let module = naga::front::wgsl::parse_str(SCATTER_WGSL).expect("parse");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("valid");
    }

    fn read_words(device: &wgpu::Device, queue: &wgpu::Queue, buf: &wgpu::Buffer) -> Vec<u32> {
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: buf.size(),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(buf, 0, &read, 0, buf.size());
        queue.submit([enc.finish()]);
        read.slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        let view = read.slice(..).get_mapped_range().expect("mapped");
        bytemuck::cast_slice(&view).to_vec()
    }

    /// Mixed scattered and contiguous writes land exactly (needs Vulkan,
    /// e.g. lavapipe; skipped without it).
    #[test]
    fn scattered_and_copied_writes_match_a_cpu_model() {
        let Ok(ctx) = voxel_engine::gpu::GpuContext::new(&voxel_engine::gpu::GpuConfig::default())
        else {
            eprintln!("SKIPPED: no Vulkan");
            return;
        };
        let (device, queue) = (ctx.device(), ctx.queue());
        const N: usize = 300_000;
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (N * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let mut model: Vec<u32> = (0..N as u32).map(|i| i ^ 0x5555).collect();
        queue.write_buffer(&buf, 0, bytemuck::cast_slice(&model));
        let scatter = Scatter::new(device);
        let mut staged = StagedWrites::new(device, queue, Some(&scatter));
        let mut seed = 12345u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed
        };
        // Disjoint regions: writes must not overlap.
        let mut at = 0usize;
        while at + 200 < N {
            let len = match (next() >> 16) % 4 {
                0 => 1,
                1 => 2,
                2 => 16,
                _ => 40, // 160 bytes: a copy, not a scatter
            };
            let data: Vec<u32> = (0..len).map(|_| next()).collect();
            model[at..at + len].copy_from_slice(&data);
            staged.write(&buf, at as u64 * 4, bytemuck::cast_slice(&data));
            at += len + ((next() >> 16) % 50) as usize;
        }
        assert!(staged.copy_count() > 0);
        staged.flush();
        assert_eq!(read_words(device, queue, &buf), model);
    }
}
