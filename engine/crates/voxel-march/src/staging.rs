//! Many small buffer writes sent as one staging buffer.
//!
//! `Queue::write_buffer` allocates a staging buffer per call. A streaming
//! batch changes tens of thousands of scattered page-table entries, so one
//! call per run cost hundreds of milliseconds in a single frame. Writes are
//! collected here instead and recorded as copies out of one buffer.

/// A write at least this large goes straight to the queue: one staging
/// allocation for that much data is cheap, and copying it into the shared
/// buffer first would only move it twice.
const DIRECT_BYTES: usize = 256 << 10;

/// Staged bytes that force an early flush.
const FLUSH_BYTES: usize = 16 << 20;

struct Copy<'a> {
    dst: &'a wgpu::Buffer,
    dst_offset: u64,
    src_offset: u64,
    len: u64,
}

/// Pending writes. Destinations must have `COPY_DST`, and lengths and
/// offsets must be multiples of [`wgpu::COPY_BUFFER_ALIGNMENT`].
pub(crate) struct StagedWrites<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    bytes: Vec<u8>,
    copies: Vec<Copy<'a>>,
}

impl<'a> StagedWrites<'a> {
    pub(crate) fn new(device: &'a wgpu::Device, queue: &'a wgpu::Queue) -> Self {
        Self {
            device,
            queue,
            bytes: Vec::new(),
            copies: Vec::new(),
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
        if self.bytes.len() >= FLUSH_BYTES {
            self.flush();
        }
    }

    /// Submits everything queued so far.
    pub(crate) fn flush(&mut self) {
        if self.copies.is_empty() {
            return;
        }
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
        self.queue.submit([encoder.finish()]);
        self.bytes.clear();
        self.copies.clear();
    }
}
