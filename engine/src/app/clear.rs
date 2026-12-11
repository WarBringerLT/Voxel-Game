//! Built-in clear-colour renderer used until WP-E06 lands a ray marcher.

use std::f64::consts::TAU;

use super::hooks::{Frame, Renderer, SurfaceInfo};

/// Clears the surface to a warm golden-hour colour that slowly pulses.
///
/// Matches the art direction's haze tint (`#D6C78F` at mid-pulse). Enough to
/// prove presentation works; replaced by the ray marcher (WP-E06).
#[derive(Debug, Default)]
pub struct ClearRenderer;

impl ClearRenderer {
    pub fn new(_surface: &SurfaceInfo<'_>) -> Self {
        Self
    }
}

impl<S> Renderer<S> for ClearRenderer {
    fn render(&mut self, frame: &mut Frame<'_, S>) {
        // One slow cycle every ~8 s of wall time (frames at ~60 Hz).
        let phase = (frame.index as f64 / 480.0) * TAU;
        let pulse = 0.5 + 0.5 * phase.sin();
        let color = wgpu::Color {
            r: 0.55 + 0.29 * pulse, // ~#8C... → #D6
            g: 0.50 + 0.28 * pulse, // ~#80... → #C7
            b: 0.30 + 0.26 * pulse, // ~#4D... → #8F
            a: 1.0,
        };
        frame
            .target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame.target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
    }
}
