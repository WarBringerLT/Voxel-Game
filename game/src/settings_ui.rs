//! Shared settings interaction: tabs, sliders, rebind prompt.

use voxel_engine::app::StepContext;
use voxel_engine::input::{KeyCode, MouseButton};

use crate::settings::{BindAction, GameSettings, MAX_FOV, SettingsCategory, key_id, snap_step};

/// Outcome of one settings tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsUiOutcome {
    None,
    Back,
}

#[derive(Debug, Clone)]
struct SliderDrag {
    row: usize,
    value: f32,
}

/// Mutable settings-screen state shared by the main menu and pause.
#[derive(Debug, Clone)]
pub struct SettingsUi {
    pub category: SettingsCategory,
    pub row: usize,
    pub hover: Option<usize>,
    pub pressed: bool,
    pub cursor: Option<(f32, f32)>,
    pub hover_bind: Option<BindAction>,
    pub listening: Option<BindAction>,
    pub scroll: f32,
    drag: Option<SliderDrag>,
    /// Values shown while a slider is held. Committed on release.
    pub preview: GameSettings,
}

impl Default for SettingsUi {
    fn default() -> Self {
        Self {
            category: SettingsCategory::Video,
            row: 0,
            hover: None,
            pressed: false,
            cursor: None,
            hover_bind: None,
            listening: None,
            scroll: 0.0,
            drag: None,
            preview: GameSettings::default(),
        }
    }
}

impl SettingsUi {
    pub fn open(&mut self, category: SettingsCategory, settings: &GameSettings) {
        self.category = category;
        self.row = 0;
        self.hover = None;
        self.hover_bind = None;
        self.listening = None;
        self.scroll = 0.0;
        self.drag = None;
        self.preview = settings.clone();
    }

    pub fn shown<'a>(&'a self, committed: &'a GameSettings) -> &'a GameSettings {
        if self.drag.is_some() {
            &self.preview
        } else {
            committed
        }
    }

    pub fn tick(
        &mut self,
        step: &StepContext<'_>,
        settings: &mut GameSettings,
        surface: (u32, u32),
    ) -> SettingsUiOutcome {
        self.pressed = step.input.mouse_button_down(MouseButton::Left);
        self.cursor = step.input.cursor_position();
        self.hover_bind = None;

        if let Some(action) = self.listening {
            if step.input.key_pressed(KeyCode::Escape) {
                self.listening = None;
                return SettingsUiOutcome::None;
            }
            let mut keys: Vec<KeyCode> = step.input.pressed_keys().collect();
            keys.sort_by_key(|key| format!("{key:?}"));
            if let Some(key) = keys
                .into_iter()
                .find(|key| *key != KeyCode::Escape && crate::settings::BINDABLE.contains(key))
            {
                settings.binds.bind(action, key);
                settings.save();
                log::info!("Rebound {} to {}", action.label(), key_id(key));
                self.listening = None;
            }
            return SettingsUiOutcome::None;
        }

        if step.input.key_pressed(KeyCode::Escape) {
            self.cancel_drag();
            return SettingsUiOutcome::Back;
        }

        if step
            .input
            .key_pressed(settings.binds.key(BindAction::SettingsTab))
            || step.input.key_pressed(KeyCode::Tab)
        {
            self.category = next_category(self.category);
            self.row = 0;
            self.scroll = 0.0;
            self.cancel_drag();
        }

        let n = row_count(self.category);
        if step
            .input
            .key_pressed(settings.binds.key(BindAction::MenuUp))
            || step
                .input
                .key_pressed(settings.binds.key(BindAction::MenuUpAlt))
        {
            self.row = (self.row + n - 1) % n;
            self.ensure_row_visible(surface);
        }
        if step
            .input
            .key_pressed(settings.binds.key(BindAction::MenuDown))
            || step
                .input
                .key_pressed(settings.binds.key(BindAction::MenuDownAlt))
        {
            self.row = (self.row + 1) % n;
            self.ensure_row_visible(surface);
        }

        if step.input.key_pressed(KeyCode::ArrowLeft) {
            nudge(settings, self.category, self.row, -1);
        }
        let confirm = step
            .input
            .key_pressed(settings.binds.key(BindAction::Confirm))
            || step
                .input
                .key_pressed(settings.binds.key(BindAction::ConfirmAlt));
        if step.input.key_pressed(KeyCode::ArrowRight) || confirm {
            if is_back(self.category, self.row) {
                return SettingsUiOutcome::Back;
            }
            if self.category == SettingsCategory::Controls && self.row < BindAction::ALL.len() {
                self.listening = Some(BindAction::ALL[self.row]);
            } else {
                nudge(settings, self.category, self.row, 1);
            }
        }

        let scroll = step.input.scroll_delta().1;
        if scroll != 0.0 && self.category == SettingsCategory::Controls {
            self.scroll = (self.scroll - scroll * 18.0).max(0.0);
            self.clamp_scroll(surface);
        }

        if let Some((x, y)) = self.cursor {
            if let Some(cat) = hit_tab(surface, x, y)
                && step.input.mouse_button_pressed(MouseButton::Left)
            {
                self.category = cat;
                self.row = 0;
                self.scroll = 0.0;
                self.cancel_drag();
            }

            if let Some(i) = hit_row(surface, self.category, self.scroll, x, y) {
                self.hover = Some(i);
                self.row = i;
                if self.category == SettingsCategory::Controls && i < BindAction::ALL.len() {
                    let key_left = key_chip_left(surface);
                    if x >= key_left {
                        self.hover_bind = Some(BindAction::ALL[i]);
                        if step.input.mouse_button_pressed(MouseButton::Left) {
                            self.listening = Some(BindAction::ALL[i]);
                            return SettingsUiOutcome::None;
                        }
                    }
                }
                if step.input.mouse_button_pressed(MouseButton::Left) {
                    if is_back(self.category, i) {
                        return SettingsUiOutcome::Back;
                    }
                    if slider_spec(self.category, i).is_some() {
                        let value = slider_value_at(surface, self.category, i, x, settings);
                        self.drag = Some(SliderDrag { row: i, value });
                        self.preview = settings.clone();
                        apply_slider(&mut self.preview, self.category, i, value);
                    } else if !(self.category == SettingsCategory::Controls
                        && i < BindAction::ALL.len())
                    {
                        nudge(settings, self.category, i, 1);
                    }
                }
            } else {
                self.hover = None;
            }
        }

        if let Some(drag) = self.drag.as_mut()
            && self.pressed
            && let Some((x, _)) = self.cursor
        {
            drag.value = slider_value_at(surface, self.category, drag.row, x, settings);
            self.preview = settings.clone();
            apply_slider(&mut self.preview, self.category, drag.row, drag.value);
        }

        if step.input.mouse_button_released(MouseButton::Left)
            && let Some(drag) = self.drag.take()
        {
            apply_slider(settings, self.category, drag.row, drag.value);
            settings.clamp();
            settings.save();
            self.preview = settings.clone();
        }

        SettingsUiOutcome::None
    }

    fn cancel_drag(&mut self) {
        self.drag = None;
    }

    fn clamp_scroll(&mut self, surface: (u32, u32)) {
        let max = controls_scroll_max(surface);
        if self.scroll > max {
            self.scroll = max;
        }
    }

    fn ensure_row_visible(&mut self, surface: (u32, u32)) {
        if self.category != SettingsCategory::Controls {
            return;
        }
        let (_, top, row_h, visible) = controls_view(surface);
        let y = self.row as f32 * row_h;
        if y < self.scroll {
            self.scroll = y;
        } else if y + row_h > self.scroll + visible {
            self.scroll = y + row_h - visible;
        }
        let _ = top;
        self.clamp_scroll(surface);
    }
}

pub fn next_category(category: SettingsCategory) -> SettingsCategory {
    match category {
        SettingsCategory::Video => SettingsCategory::Audio,
        SettingsCategory::Audio => SettingsCategory::Controls,
        SettingsCategory::Controls => SettingsCategory::Video,
    }
}

pub fn row_count(category: SettingsCategory) -> usize {
    match category {
        SettingsCategory::Video => 10,
        SettingsCategory::Audio => 5,
        // Bindings, mouse sensitivity, Back.
        SettingsCategory::Controls => BindAction::ALL.len() + 2,
    }
}

pub fn is_back(category: SettingsCategory, row: usize) -> bool {
    row + 1 == row_count(category)
}

pub fn settings_box(surface: (u32, u32)) -> (f32, f32, f32, f32) {
    let w = (surface.0 as f32 * 0.62).clamp(560.0, 860.0);
    let h = (surface.1 as f32 * 0.78).clamp(460.0, 760.0);
    let x = (surface.0 as f32 - w) * 0.5;
    let y = (surface.1 as f32 - h) * 0.5;
    (x, y, w, h)
}

pub fn hit_tab(surface: (u32, u32), x: f32, y: f32) -> Option<SettingsCategory> {
    let (bx, by, _, _) = settings_box(surface);
    if y < by + 70.0 || y > by + 112.0 {
        return None;
    }
    if x >= bx + 28.0 && x <= bx + 120.0 {
        Some(SettingsCategory::Video)
    } else if x >= bx + 128.0 && x <= bx + 220.0 {
        Some(SettingsCategory::Audio)
    } else if x >= bx + 228.0 && x <= bx + 520.0 {
        Some(SettingsCategory::Controls)
    } else {
        None
    }
}

fn row_top(category: SettingsCategory, by: f32) -> f32 {
    match category {
        SettingsCategory::Video => by + 130.0,
        SettingsCategory::Audio => by + 150.0,
        SettingsCategory::Controls => by + 128.0,
    }
}

fn row_height(category: SettingsCategory) -> f32 {
    match category {
        SettingsCategory::Controls => 18.0,
        _ => 40.0,
    }
}

fn controls_view(surface: (u32, u32)) -> (f32, f32, f32, f32) {
    let (_, by, _, bh) = settings_box(surface);
    let top = row_top(SettingsCategory::Controls, by);
    let row_h = row_height(SettingsCategory::Controls);
    let visible = (by + bh - 56.0 - top).max(row_h);
    (0.0, top, row_h, visible)
}

fn controls_scroll_max(surface: (u32, u32)) -> f32 {
    let (_, _, row_h, visible) = controls_view(surface);
    let content = row_count(SettingsCategory::Controls) as f32 * row_h;
    (content - visible).max(0.0)
}

pub fn hit_row(
    surface: (u32, u32),
    category: SettingsCategory,
    scroll: f32,
    x: f32,
    y: f32,
) -> Option<usize> {
    let (bx, by, bw, bh) = settings_box(surface);
    let top = row_top(category, by);
    let row_h = row_height(category);
    if x < bx + 24.0 || x > bx + bw - 24.0 || y < top || y > by + bh - 52.0 {
        return None;
    }
    let local = if category == SettingsCategory::Controls {
        y - top + scroll
    } else {
        y - top
    };
    if local < 0.0 {
        return None;
    }
    let i = (local / row_h) as usize;
    (i < row_count(category)).then_some(i)
}

pub fn key_chip_left(surface: (u32, u32)) -> f32 {
    let (bx, _, bw, _) = settings_box(surface);
    bx + bw - 210.0
}

pub fn slider_track(
    surface: (u32, u32),
    category: SettingsCategory,
    row: usize,
) -> Option<(f32, f32, f32)> {
    slider_spec(category, row)?;
    let (bx, by, bw, _) = settings_box(surface);
    let top = row_top(category, by);
    let row_h = row_height(category);
    let y = top + row as f32 * row_h;
    let x = bx + bw * 0.46;
    let w = bw * 0.34;
    Some((x, y, w))
}

#[derive(Clone, Copy)]
struct SliderSpec {
    min: f32,
    max: f32,
    step: f32,
}

fn slider_spec(category: SettingsCategory, row: usize) -> Option<SliderSpec> {
    match category {
        SettingsCategory::Video => match row {
            2 => Some(SliderSpec {
                min: 70.0,
                max: MAX_FOV,
                step: 1.0,
            }),
            3 => Some(SliderSpec {
                min: 0.50,
                max: 1.50,
                step: 0.05,
            }),
            4 => Some(SliderSpec {
                min: 0.50,
                max: 2.00,
                step: 0.05,
            }),
            5 => Some(SliderSpec {
                min: 0.0,
                max: 6.0,
                step: 1.0,
            }),
            _ => None,
        },
        SettingsCategory::Audio => match row {
            0..=3 => Some(SliderSpec {
                min: 0.0,
                max: 1.0,
                step: 0.05,
            }),
            _ => None,
        },
        SettingsCategory::Controls if row == BindAction::ALL.len() => Some(SliderSpec {
            min: -3.0,
            max: 3.0,
            step: 0.2,
        }),
        _ => None,
    }
}

const FPS_STEPS: [u32; 7] = [0, 30, 60, 90, 120, 144, 240];

fn slider_raw(category: SettingsCategory, row: usize, settings: &GameSettings) -> f32 {
    match category {
        SettingsCategory::Video => match row {
            2 => settings.fov,
            3 => settings.render_distance,
            4 => settings.lod_distance,
            5 => FPS_STEPS
                .iter()
                .position(|v| *v == settings.max_fps)
                .unwrap_or(0) as f32,
            _ => 0.0,
        },
        SettingsCategory::Audio => match row {
            0 => settings.master_volume,
            1 => settings.music_volume,
            2 => settings.sfx_volume,
            3 => settings.ambient_volume,
            _ => 0.0,
        },
        SettingsCategory::Controls => settings.mouse_sensitivity,
    }
}

fn slider_value_at(
    surface: (u32, u32),
    category: SettingsCategory,
    row: usize,
    x: f32,
    settings: &GameSettings,
) -> f32 {
    let Some(spec) = slider_spec(category, row) else {
        return slider_raw(category, row, settings);
    };
    let Some((sx, _, sw)) = slider_track(surface, category, row) else {
        return slider_raw(category, row, settings);
    };
    let t = ((x - sx) / sw.max(1.0)).clamp(0.0, 1.0);
    spec.min + t * (spec.max - spec.min)
}

fn apply_slider(settings: &mut GameSettings, category: SettingsCategory, row: usize, value: f32) {
    let Some(spec) = slider_spec(category, row) else {
        return;
    };
    let snapped = snap_step(value, spec.min, spec.max, spec.step);
    match category {
        SettingsCategory::Video => match row {
            2 => settings.fov = snapped,
            3 => settings.render_distance = snapped,
            4 => settings.lod_distance = snapped,
            5 => {
                let i = snapped.round().clamp(0.0, 6.0) as usize;
                settings.max_fps = FPS_STEPS[i];
            }
            _ => {}
        },
        SettingsCategory::Audio => match row {
            0 => settings.master_volume = snapped,
            1 => settings.music_volume = snapped,
            2 => settings.sfx_volume = snapped,
            3 => settings.ambient_volume = snapped,
            _ => {}
        },
        SettingsCategory::Controls => settings.mouse_sensitivity = snapped,
    }
}

fn nudge(settings: &mut GameSettings, category: SettingsCategory, row: usize, dir: i32) {
    if let Some(spec) = slider_spec(category, row) {
        let current = slider_raw(category, row, settings);
        apply_slider(settings, category, row, current + spec.step * dir as f32);
        settings.clamp();
        settings.save();
        return;
    }
    match category {
        SettingsCategory::Video => match row {
            0 => settings.vsync = !settings.vsync,
            1 => settings.fullscreen = !settings.fullscreen,
            6 => settings.shadow_technique = settings.shadow_technique().next().as_str().into(),
            7 => {
                let next = match settings.shadow_quality() {
                    voxel_march::ShadowQuality::Off => voxel_march::ShadowQuality::Low,
                    voxel_march::ShadowQuality::Low => voxel_march::ShadowQuality::Medium,
                    voxel_march::ShadowQuality::Medium => voxel_march::ShadowQuality::High,
                    voxel_march::ShadowQuality::High => voxel_march::ShadowQuality::Off,
                };
                settings.shadow_quality = crate::settings::shadow_quality_key(next).into();
            }
            8 => settings.show_overlay = !settings.show_overlay,
            _ => {}
        },
        SettingsCategory::Audio => {}
        SettingsCategory::Controls => {}
    }
    settings.clamp();
    settings.save();
}

pub fn slider_fraction(
    category: SettingsCategory,
    row: usize,
    settings: &GameSettings,
) -> Option<f32> {
    let spec = slider_spec(category, row)?;
    let raw = slider_raw(category, row, settings);
    let span = (spec.max - spec.min).max(0.001);
    Some(((raw - spec.min) / span).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_release_snaps_sensitivity() {
        let mut settings = GameSettings::default();
        apply_slider(
            &mut settings,
            SettingsCategory::Controls,
            BindAction::ALL.len(),
            1.14,
        );
        assert!((settings.mouse_sensitivity - 1.2).abs() < 0.001);
    }

    #[test]
    fn controls_tab_lists_every_bind() {
        assert_eq!(
            row_count(SettingsCategory::Controls),
            BindAction::ALL.len() + 2
        );
        assert!(is_back(
            SettingsCategory::Controls,
            BindAction::ALL.len() + 1
        ));
    }
}
