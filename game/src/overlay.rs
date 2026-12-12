//! Shared march + F3 overlay renderer used by walkable, smokes, and the boot session.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Receiver;

use voxel_blocks::BlockTable;
use voxel_engine::app::{Frame, Renderer, StepContext, SurfaceInfo};
use voxel_march::{MarchRenderer, MarchView, ShadowTechnique};
use voxel_perf_hud::{DisplayInfo, PerfOverlay};
use voxel_player::PlayerInput;

use crate::settings::{BindAction, ControlBinds};

/// Shared on/off for the F3 overlay (sim toggles, render reads).
pub fn new_overlay_flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(true))
}

/// Applies one F3 edge to the shared flag. Returns the new enabled state.
pub fn apply_f3_toggle(flag: &AtomicBool, f3_pressed: bool) -> bool {
    if f3_pressed {
        let was = flag.fetch_xor(true, Ordering::SeqCst);
        !was
    } else {
        flag.load(Ordering::SeqCst)
    }
}

pub fn player_input_from_step(step: &StepContext<'_>, binds: &ControlBinds) -> PlayerInput {
    PlayerInput {
        move_x: step.input.axis(
            binds.key(BindAction::MoveLeft),
            binds.key(BindAction::MoveRight),
        ),
        move_z: step.input.axis(
            binds.key(BindAction::MoveBack),
            binds.key(BindAction::MoveForward),
        ),
        jump: step.input.key_pressed(binds.key(BindAction::Jump)),
        sprint: step.input.key_down(binds.key(BindAction::Sprint)),
        look_delta: step.input.mouse_delta(),
    }
}

pub fn handle_debug_toggles(
    step: &StepContext<'_>,
    overlay_enabled: &AtomicBool,
    heatmap_enabled: &AtomicBool,
    shadow_technique: &AtomicU32,
    pause_open: bool,
    binds: &ControlBinds,
) {
    if step.input.key_pressed(binds.key(BindAction::Overlay)) {
        let on = apply_f3_toggle(overlay_enabled, true);
        log::info!("F3: performance overlay {}", if on { "on" } else { "off" });
    }
    if step.input.key_pressed(binds.key(BindAction::Heatmap)) {
        let on = apply_f3_toggle(heatmap_enabled, true);
        log::info!("F4: ray-step heatmap {}", if on { "on" } else { "off" });
    }
    if step.input.key_pressed(binds.key(BindAction::CycleShadows)) {
        let cur = ShadowTechnique::from_packed(shadow_technique.load(Ordering::Relaxed))
            .unwrap_or(ShadowTechnique::Cascades);
        let next = cur.next();
        shadow_technique.store(next.pack(), Ordering::Relaxed);
        log::info!("F5: shadow technique → {}", next.label());
    }
    if !pause_open
        && step
            .input
            .mouse_button_pressed(voxel_engine::input::MouseButton::Left)
        && !step.input.cursor_captured()
    {
        step.app.set_cursor_captured(true);
    }
}

/// March pass + WP-E12 perf overlay composited on top.
pub struct MarchOverlayRenderer {
    march: MarchRenderer,
    overlay: PerfOverlay,
    overlay_enabled: Arc<AtomicBool>,
    heatmap_enabled: Arc<AtomicBool>,
    shadow_technique: Arc<AtomicU32>,
    adapter_name: String,
    log_overlay_once: bool,
}

impl MarchOverlayRenderer {
    pub fn new(
        surface: &SurfaceInfo<'_>,
        upload_rx: Receiver<voxel_march::BrickUploadBatch>,
        initial: voxel_march::BrickUploadBatch,
        overlay_enabled: Arc<AtomicBool>,
        heatmap_enabled: Arc<AtomicBool>,
        shadow_technique: Arc<AtomicU32>,
        initial_shadow: ShadowTechnique,
    ) -> Self {
        let mut march = MarchRenderer::new(surface, upload_rx, BlockTable::builtin());
        march.upload_initial(surface.device, surface.queue, initial);
        march.set_shadow_technique(initial_shadow);
        shadow_technique.store(initial_shadow.pack(), Ordering::Relaxed);
        log::info!(
            "march: {} bricks resident on GPU (skips on; F4 = heatmap; F5 = shadow; technique={})",
            march.hud.resident_bricks,
            initial_shadow.label()
        );
        Self {
            march,
            overlay: PerfOverlay::new(surface.device, surface.queue, surface.format),
            overlay_enabled,
            heatmap_enabled,
            shadow_technique,
            adapter_name: surface.gpu.adapter_summary().name.clone(),
            log_overlay_once: true,
        }
    }
}

impl MarchOverlayRenderer {
    /// Ingests pending brick uploads without drawing (loading screen).
    /// Returns the resident brick count.
    pub fn poll_uploads(&mut self, target: &voxel_engine::app::RenderTarget<'_>) -> u32 {
        self.march.poll_uploads(target.device, target.queue);
        self.march.hud.resident_bricks
    }

    /// Live graphics knobs from the settings menu. Defaults keep the shipped look.
    pub fn apply_settings(&mut self, settings: &crate::settings::GameSettings) {
        self.march.set_fov_degrees(settings.fov);
        self.march
            .set_render_distance_scale(settings.render_distance);
        self.march
            .set_lod_distance_scale(settings.render_distance * settings.lod_distance);
        self.march.set_shadow_technique(settings.shadow_technique());
        self.march.set_shadow_quality(settings.shadow_quality());
        self.march
            .set_shadow_distance_scale(settings.shadow_distance);
        self.march.set_hq_shadow_level(settings.hq_close_shadow);
        self.shadow_technique
            .store(settings.shadow_technique().pack(), Ordering::Relaxed);
    }
}

impl<S> Renderer<S> for MarchOverlayRenderer
where
    S: MarchView,
{
    fn render(&mut self, frame: &mut Frame<'_, S>) {
        self.march
            .set_heatmap_enabled(self.heatmap_enabled.load(Ordering::Relaxed));
        if let Some(tech) =
            ShadowTechnique::from_packed(self.shadow_technique.load(Ordering::Relaxed))
        {
            self.march.set_shadow_technique(tech);
        }
        self.march.render(frame);

        let enabled = self.overlay_enabled.load(Ordering::Relaxed);
        self.overlay.set_enabled(enabled);
        if !enabled {
            return;
        }
        self.overlay.set_display_info(DisplayInfo {
            adapter_name: self.adapter_name.clone(),
            width: frame.target.width,
            height: frame.target.height,
        });
        if !frame.dt.is_zero() {
            self.overlay.push_frame_time(frame.dt);
        }
        let cost = self.overlay.draw(
            frame.target.queue,
            frame.target.encoder,
            frame.target.view,
            (frame.target.width, frame.target.height),
        );
        if self.log_overlay_once && frame.index == 1 {
            self.log_overlay_once = false;
            log::info!(
                "perf overlay draw ok (CPU encode {} µs, adapter {:?})",
                cost.cpu_micros,
                self.adapter_name
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f3_toggles_overlay_flag_on_by_default() {
        let flag = new_overlay_flag();
        assert!(flag.load(Ordering::SeqCst));
        assert!(!apply_f3_toggle(&flag, true));
        assert!(!flag.load(Ordering::SeqCst));
        assert!(apply_f3_toggle(&flag, true));
        assert!(flag.load(Ordering::SeqCst));
        assert!(apply_f3_toggle(&flag, false));
    }
}
