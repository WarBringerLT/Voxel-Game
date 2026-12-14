//! Character select screen (CHARACTERS.md P4): sits between New Game and
//! the loading screen. A 4×2 grid (male row, female row) with a rotating 3D
//! preview of the highlighted farmer; Enter / click confirms, Esc backs out
//! to the main menu. The confirmed id is persisted by the session through
//! [`crate::profile`].

use std::sync::Arc;
use std::sync::Mutex;

use voxel_engine::app::{ClearRenderer, Frame, Renderer, Simulation, StepContext};
use voxel_engine::input::{KeyCode, MouseButton};
use voxel_march::{CameraSnapshot, SceneLighting};

use crate::ui_draw::UiDraw;

/// Outcome of the select screen, polled by the boot session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectResult {
    /// The highlighted character was confirmed; carries its catalog id.
    Confirm(u8),
    /// Esc: back out to the main menu.
    Cancel,
}

/// What the renderer needs from the sim.
#[derive(Debug, Clone)]
pub struct CharacterSelectSnapshot {
    /// Highlighted catalog index (0..8).
    pub selected: usize,
    /// Seconds since the screen opened (drives the preview rotation).
    pub time: f32,
}

/// Grid geometry in pixels: eight cells plus the preview panel. Shared by
/// the sim (click hit-testing) and the renderer (drawing).
fn layout(width: u32, height: u32) -> (Vec<[f32; 4]>, [f32; 4]) {
    let w = width.max(1) as f32;
    let h = height.max(1) as f32;
    let gap = h * 0.025;
    let grid_x = w * 0.05;
    let grid_y = h * 0.24;
    let grid_w = w * 0.48;
    let grid_h = h * 0.58;
    let cw = (grid_w - gap * 3.0) / 4.0;
    let ch = (grid_h - gap) / 2.0;
    let cells = (0..8)
        .map(|i| {
            let col = (i % 4) as f32;
            let row = (i / 4) as f32;
            [grid_x + col * (cw + gap), grid_y + row * (ch + gap), cw, ch]
        })
        .collect();
    let preview = [w * 0.57, h * 0.18, w * 0.39, h * 0.64];
    (cells, preview)
}

fn point_in(cell: &[f32; 4], x: f32, y: f32) -> bool {
    x >= cell[0] && x < cell[0] + cell[2] && y >= cell[1] && y < cell[1] + cell[3]
}

pub struct CharacterSelectSim {
    selected: usize,
    time: f32,
    result: Option<SelectResult>,
    surface_size: Arc<Mutex<(u32, u32)>>,
}

impl CharacterSelectSim {
    /// `preselect_id` highlights the matching catalog entry (default 1).
    pub fn new(preselect_id: u8, surface_size: Arc<Mutex<(u32, u32)>>) -> Self {
        let selected = voxel_character::CharacterCatalog::all()
            .iter()
            .position(|def| def.id == preselect_id)
            .unwrap_or(0);
        Self {
            selected,
            time: 0.0,
            result: None,
            surface_size,
        }
    }

    /// The highlighted character's catalog id.
    pub fn selected_id(&self) -> u8 {
        voxel_character::CharacterCatalog::all()[self.selected].id
    }

    /// Takes the pending outcome (if any) for the boot session.
    pub fn take_result(&mut self) -> Option<SelectResult> {
        self.result.take()
    }
}

impl Simulation for CharacterSelectSim {
    type Snapshot = CharacterSelectSnapshot;

    fn fixed_update(&mut self, step: &StepContext<'_>) {
        self.time += step.dt;
        // Arrows / WASD move around the 4×2 grid, wrapping at the edges.
        if step.input.key_pressed(KeyCode::ArrowLeft) || step.input.key_pressed(KeyCode::KeyA) {
            self.selected = (self.selected + 7) % 8;
        }
        if step.input.key_pressed(KeyCode::ArrowRight) || step.input.key_pressed(KeyCode::KeyD) {
            self.selected = (self.selected + 1) % 8;
        }
        if step.input.key_pressed(KeyCode::ArrowUp) || step.input.key_pressed(KeyCode::KeyW) {
            self.selected = (self.selected + 4) % 8;
        }
        if step.input.key_pressed(KeyCode::ArrowDown) || step.input.key_pressed(KeyCode::KeyS) {
            self.selected = (self.selected + 4) % 8;
        }
        if step.input.key_pressed(KeyCode::Enter) || step.input.key_pressed(KeyCode::Space) {
            self.result = Some(SelectResult::Confirm(self.selected_id()));
            return;
        }
        if step.input.key_pressed(KeyCode::Escape) {
            self.result = Some(SelectResult::Cancel);
            return;
        }
        // Mouse: click selects, a click on the highlighted cell confirms
        // (mirrors the main menu's click-to-activate).
        if step.input.mouse_button_pressed(MouseButton::Left)
            && let Some((cx, cy)) = step.input.cursor_position()
            && let Ok(size) = self.surface_size.lock()
        {
            let (cells, _) = layout(size.0, size.1);
            for (i, cell) in cells.iter().enumerate() {
                if point_in(cell, cx, cy) {
                    if i == self.selected {
                        self.result = Some(SelectResult::Confirm(self.selected_id()));
                    } else {
                        self.selected = i;
                    }
                    break;
                }
            }
        }
    }

    fn snapshot(&self) -> CharacterSelectSnapshot {
        CharacterSelectSnapshot {
            selected: self.selected,
            time: self.time,
        }
    }
}

/// Draws the select screen: golden-hour clear, the rotating 3D preview of
/// the highlighted farmer, then the 2D grid and prompts on top.
pub struct CharacterSelectRenderer {
    clear: ClearRenderer,
    ui: UiDraw,
    /// All eight catalog bodies, uploaded once at start-up.
    preview: voxel_character::CharacterPreview,
    /// Depth for the preview pass, rebuilt when the surface resizes.
    depth: Option<(wgpu::Texture, wgpu::TextureView, u32, u32)>,
    surface_size: Arc<Mutex<(u32, u32)>>,
}

impl CharacterSelectRenderer {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        surface_size: Arc<Mutex<(u32, u32)>>,
    ) -> Self {
        Self {
            clear: ClearRenderer,
            ui: UiDraw::new(device, &device.queue(), format),
            preview: voxel_character::CharacterPreview::new(device, format),
            depth: None,
            surface_size,
        }
    }

    fn ensure_depth(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> wgpu::TextureView {
        let (w, h) = (width.max(1), height.max(1));
        if let Some((_, view, dw, dh)) = &self.depth
            && *dw == w
            && *dh == h
        {
            return view.clone();
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("character-select-depth"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: voxel_march::MARCH_DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.depth = Some((texture, view.clone(), w, h));
        view
    }

    /// Draws one frame of the select screen. Generic over the snapshot type
    /// like the menu renderer, so the boot session can call it directly.
    pub fn draw_on_frame<S>(&mut self, frame: &mut Frame<'_, S>, snap: &CharacterSelectSnapshot) {
        if let Ok(mut guard) = self.surface_size.lock() {
            *guard = (frame.target.width.max(1), frame.target.height.max(1));
        }
        self.clear.render(frame);
        let (width, height) = (frame.target.width, frame.target.height);
        // 3D preview first: the highlighted farmer walks in place and turns
        // slowly. The camera sits left of the body so it lands in the
        // right-hand panel (screen right is +X at yaw 0).
        let depth = self.ensure_depth(frame.target.device, width, height);
        // The preview drawer depth-tests with reverse-Z `Greater` and loads
        // this attachment (`LoadOp::Load`); unlike the in-game path nothing
        // else writes it on this screen, so clear it to the far plane (0.0,
        // the march convention) every frame. Without this, frame 2+ loads
        // stale depth and the rotating character is eaten away.
        {
            let _depth_clear =
                frame
                    .target
                    .encoder
                    .begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("character-select-depth-clear"),
                        color_attachments: &[],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &depth,
                            depth_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Clear(0.0),
                                store: wgpu::StoreOp::Store,
                            }),
                            stencil_ops: None,
                        }),
                        ..Default::default()
                    });
        }
        if let Some(entry) = self.preview.entry(snap.selected) {
            let camera = CameraSnapshot::from_pose([-48.0, 44.0, -130.0], 0.0, -0.06);
            let pose = voxel_character::CharacterPose {
                walk_phase: snap.time * 6.0,
                swing_amplitude: 0.5,
                speed: 0.0,
                pitch_lean: 0.0,
                idle_sway: 0.0,
            };
            let world = glam::Mat4::from_rotation_y(snap.time * 0.5);
            let instances = voxel_character::character_instances(
                &entry.meshes,
                world,
                &entry.rig,
                &pose,
                false,
            );
            let color = frame.target.view;
            self.preview.drawer().draw(
                &mut frame.target,
                color,
                (width, height),
                &depth,
                camera,
                0.95,
                &SceneLighting::default(),
                &instances,
            );
        }
        // 2D UI on top.
        self.ui.begin();
        let (cells, preview) = layout(width, height);
        let title = "CHOOSE YOUR FARMER";
        let title_size = (height as f32 * 0.06).max(18.0);
        let title_w = self.ui.text_width(true, title_size, title);
        self.ui.text(
            true,
            title_size,
            (width as f32 - title_w) / 2.0,
            height as f32 * 0.06,
            title,
            [0.98, 0.90, 0.55, 1.0],
        );
        for (i, cell) in cells.iter().enumerate() {
            let def = &voxel_character::CharacterCatalog::all()[i];
            let selected = i == snap.selected;
            // Border, then fill: the highlight is a golden frame.
            let border = if selected {
                [0.98, 0.82, 0.35, 0.95]
            } else {
                [0.45, 0.40, 0.28, 0.6]
            };
            self.ui
                .rounded_rect(cell[0], cell[1], cell[2], cell[3], 10.0, border);
            let fill = if selected {
                [0.18, 0.15, 0.08, 0.9]
            } else {
                [0.06, 0.08, 0.05, 0.82]
            };
            self.ui.rounded_rect(
                cell[0] + 3.0,
                cell[1] + 3.0,
                cell[2] - 6.0,
                cell[3] - 6.0,
                8.0,
                fill,
            );
            let name_size = (cell[3] * 0.3).min(cell[2] * 0.17).max(12.0);
            let name_w = self.ui.text_width(true, name_size, def.name);
            let ink = if selected {
                [1.0, 0.95, 0.75, 1.0]
            } else {
                [0.85, 0.86, 0.80, 1.0]
            };
            self.ui.text(
                true,
                name_size,
                cell[0] + (cell[2] - name_w) / 2.0,
                cell[1] + cell[3] * 0.3,
                def.name,
                ink,
            );
            let sex = match def.sex {
                voxel_character::Sex::Male => "Male",
                voxel_character::Sex::Female => "Female",
            };
            let sex_size = name_size * 0.66;
            let sex_w = self.ui.text_width(false, sex_size, sex);
            self.ui.text(
                false,
                sex_size,
                cell[0] + (cell[2] - sex_w) / 2.0,
                cell[1] + cell[3] * 0.62,
                sex,
                [0.62, 0.64, 0.58, 1.0],
            );
        }
        // Preview panel frame (translucent so the 3D shows through).
        self.ui.rounded_rect(
            preview[0],
            preview[1],
            preview[2],
            preview[3],
            12.0,
            [0.78, 0.58, 0.28, 0.9],
        );
        self.ui.rounded_rect(
            preview[0] + 3.0,
            preview[1] + 3.0,
            preview[2] - 6.0,
            preview[3] - 6.0,
            10.0,
            [0.04, 0.05, 0.03, 0.25],
        );
        let hint = "Arrows select    Enter confirm    Esc back    Click select / confirm";
        let hint_size = (height as f32 * 0.028).max(12.0);
        let hint_w = self.ui.text_width(false, hint_size, hint);
        self.ui.text(
            false,
            hint_size,
            (width as f32 - hint_w) / 2.0,
            height as f32 * 0.9,
            hint,
            [0.72, 0.74, 0.66, 1.0],
        );
        self.ui.encode(
            frame.target.queue,
            frame.target.encoder,
            frame.target.view,
            (width, height),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_selection_is_character_one() {
        let sim = CharacterSelectSim::new(1, Arc::new(Mutex::new((1280, 720))));
        assert_eq!(sim.selected_id(), 1);
        let snap = sim.snapshot();
        assert_eq!(snap.selected, 0);
    }

    #[test]
    fn preselect_finds_the_matching_entry() {
        let sim = CharacterSelectSim::new(5, Arc::new(Mutex::new((1280, 720))));
        // Daisy is catalog id 5 (first female).
        assert_eq!(sim.selected_id(), 5);
        assert_eq!(sim.snapshot().selected, 4);
    }

    #[test]
    fn unknown_preselect_falls_back_to_the_first() {
        let sim = CharacterSelectSim::new(99, Arc::new(Mutex::new((1280, 720))));
        assert_eq!(sim.selected_id(), 1);
    }

    #[test]
    fn grid_navigation_wraps() {
        let mut sim = CharacterSelectSim::new(1, Arc::new(Mutex::new((1280, 720))));
        // Left from the first cell wraps to the last.
        sim.selected = (sim.selected + 7) % 8;
        assert_eq!(sim.selected_id(), 8);
        // Down from the male row lands on the female row.
        sim.selected = 0;
        sim.selected = (sim.selected + 4) % 8;
        assert_eq!(sim.selected_id(), 5);
    }

    #[test]
    fn layout_covers_the_left_half_and_the_preview_panel() {
        let (cells, preview) = layout(1280, 720);
        assert_eq!(cells.len(), 8);
        for cell in &cells {
            assert!(cell[0] + cell[2] < preview[0], "cell overlaps preview");
            assert!(cell[1] >= 0.0 && cell[1] + cell[3] <= 720.0);
        }
        assert!(preview[0] + preview[2] <= 1280.0);
    }

    #[test]
    fn click_hit_test_matches_the_cell_rects() {
        let (cells, _) = layout(1280, 720);
        let cell = cells[3];
        let cx = cell[0] + cell[2] / 2.0;
        let cy = cell[1] + cell[3] / 2.0;
        assert!(point_in(&cell, cx, cy));
        assert!(!point_in(&cell, cell[0] - 1.0, cy));
        assert!(!point_in(&cell, cx, cell[1] + cell[3] + 1.0));
    }

    #[test]
    fn results_are_taken_once() {
        let mut sim = CharacterSelectSim::new(1, Arc::new(Mutex::new((1280, 720))));
        assert_eq!(sim.take_result(), None);
        // Enter is handled in fixed_update; drive the flag directly here
        // (the input plumbing is covered by the engine).
        sim.result = Some(SelectResult::Confirm(1));
        assert_eq!(sim.take_result(), Some(SelectResult::Confirm(1)));
        assert_eq!(sim.take_result(), None);
    }
}
