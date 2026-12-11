//! Save a presented frame to disk (binary PPM) for unattended verification.
//!
//! The render thread calls [`FrameGrab::begin`] after the draw hook (copy into
//! the same encoder), submits, presents, then [`FrameGrab::finish`]. That is
//! the seam later packages use when they need a GPU-side screenshot; an OS
//! screenshot of a Vulkan window is not reliable.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

/// GPU work prepared by [`FrameGrab::begin`]: submit the encoder, present if
/// you want, then [`FrameGrab::finish`].
pub struct FrameGrab {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    padded_bytes_per_row: u32,
    bgra: bool,
    path: PathBuf,
}

impl FrameGrab {
    /// Appends a texture→buffer copy to `encoder`. After `queue.submit`, call
    /// [`finish`](Self::finish).
    pub fn begin(
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
        format: wgpu::TextureFormat,
        path: impl Into<PathBuf>,
    ) -> Result<Self, CaptureError> {
        let width = texture.width();
        let height = texture.height();
        if width == 0 || height == 0 {
            return Err(CaptureError::EmptyTexture);
        }
        let unpadded = width * 4;
        let padded = unpadded.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame_capture"),
            size: u64::from(padded) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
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
        let bgra = matches!(
            format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        Ok(Self {
            buffer,
            width,
            height,
            padded_bytes_per_row: padded,
            bgra,
            path: path.into(),
        })
    }

    /// Maps the readback buffer and writes a binary PPM (`P6`). Call after
    /// submit.
    pub fn finish(self, device: &wgpu::Device) -> Result<(), CaptureError> {
        let (sender, receiver) = mpsc::channel();
        self.buffer
            .map_async(wgpu::MapMode::Read, .., move |result| {
                let _ = sender.send(result);
            });
        device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(30)),
        })?;
        receiver
            .try_recv()
            .map_err(|_| CaptureError::MapCallbackMissing)??;

        let data = self.buffer.get_mapped_range(..)?;
        write_ppm(
            &self.path,
            self.width,
            self.height,
            self.padded_bytes_per_row,
            &data,
            self.bgra,
        )?;
        drop(data);
        self.buffer.unmap();
        log::info!(
            "Wrote frame capture {}×{} to {}",
            self.width,
            self.height,
            self.path.display()
        );
        Ok(())
    }
}

fn write_ppm(
    path: &Path,
    width: u32,
    height: u32,
    padded_bytes_per_row: u32,
    data: &[u8],
    bgra: bool,
) -> Result<(), CaptureError> {
    let file = File::create(path)?;
    let mut out = BufWriter::new(file);
    write!(out, "P6\n{width} {height}\n255\n")?;
    let unpadded = (width * 4) as usize;
    let padded = padded_bytes_per_row as usize;
    for row in 0..height as usize {
        let start = row * padded;
        let row_bytes = &data[start..start + unpadded];
        for px in row_bytes.chunks_exact(4) {
            if bgra {
                out.write_all(&[px[2], px[1], px[0]])?;
            } else {
                out.write_all(&px[..3])?;
            }
        }
    }
    out.flush()?;
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("cannot capture an empty surface texture")]
    EmptyTexture,
    #[error("waiting for the GPU failed: {0}")]
    Poll(#[from] wgpu::PollError),
    #[error("mapping the readback buffer failed: {0}")]
    Map(#[from] wgpu::BufferAsyncError),
    #[error("reading the mapped buffer failed: {0}")]
    MapRange(#[from] wgpu::MapRangeError),
    #[error("the GPU never reported the readback buffer as mapped")]
    MapCallbackMissing,
    #[error("writing the capture file failed: {0}")]
    Io(#[from] io::Error),
}
