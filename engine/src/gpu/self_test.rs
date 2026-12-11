//! Headless proof that the device executes work: clear an offscreen texture,
//! copy it to a buffer, read it back and compare.

use std::sync::mpsc;
use std::time::Duration;

use super::GpuContext;

const SIZE: u32 = 64;
const BYTES_PER_PIXEL: u32 = 4;
/// Four distinct channel values so a channel swap is caught.
const PROBE_RGBA: [u8; 4] = [0xD6, 0xC7, 0x8F, 0xFF];
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
pub enum SelfTestError {
    #[error("waiting for the GPU failed: {0}")]
    Poll(#[from] wgpu::PollError),
    #[error("mapping the readback buffer failed: {0}")]
    Map(#[from] wgpu::BufferAsyncError),
    #[error("reading the mapped buffer failed: {0}")]
    MapRange(#[from] wgpu::MapRangeError),
    #[error("the GPU never reported the readback buffer as mapped")]
    MapCallbackMissing,
    #[error("pixel {index} read back as {got:?}, expected {expected:?}")]
    PixelMismatch {
        index: usize,
        got: [u8; 4],
        expected: [u8; 4],
    },
}

/// Runs the clear-and-readback check on `ctx`.
pub fn run(ctx: &GpuContext) -> Result<(), SelfTestError> {
    let device = ctx.device();
    let extent = wgpu::Extent3d {
        width: SIZE,
        height: SIZE,
        depth_or_array_layers: 1,
    };

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("self_test target"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

    // 64 px * 4 bytes = 256, which is wgpu's required row alignment for copies.
    let bytes_per_row = SIZE * BYTES_PER_PIXEL;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("self_test readback"),
        size: u64::from(bytes_per_row * SIZE),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("self_test"),
    });
    let [r, g, b, a] = PROBE_RGBA.map(|channel| f64::from(channel) / 255.0);
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("self_test clear"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(SIZE),
            },
        },
        extent,
    );
    ctx.queue().submit([encoder.finish()]);

    let (sender, receiver) = mpsc::channel();
    readback.map_async(wgpu::MapMode::Read, .., move |result| {
        let _ = sender.send(result);
    });
    device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(TIMEOUT),
    })?;
    receiver
        .try_recv()
        .map_err(|_| SelfTestError::MapCallbackMissing)??;

    let data = readback.get_mapped_range(..)?;
    for (index, pixel) in data.chunks_exact(BYTES_PER_PIXEL as usize).enumerate() {
        let got: [u8; 4] = pixel.try_into().expect("chunks are four bytes");
        if got != PROBE_RGBA {
            return Err(SelfTestError::PixelMismatch {
                index,
                got,
                expected: PROBE_RGBA,
            });
        }
    }
    Ok(())
}
