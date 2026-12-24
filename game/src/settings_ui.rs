//! Shared settings interaction: tabs, sliders, rebind prompt.

use voxel_engine::app::StepContext;
use voxel_engine::input::{KeyCode, MouseButton};
use voxel_input::PadButton;
use voxel_input::wheel::{WheelButtonBinding, WheelControl};

use crate::settings::{BindAction, GameSettings, MAX_FOV, SettingsCategory, key_id, snap_step};

/// The 12 logical pad actions, in menu order. Shared by the Controller tab
/// (physical button remap) and the Wheel tab (button/POV bindings).
pub const PAD_ACTIONS: [(&str, PadButton); 12] = [
    ("Confirm / Jump", PadButton::South),
    ("Back", PadButton::East),
    ("Interact", PadButton::West),
    ("Engine", PadButton::North),
    ("Pause", PadButton::Start),
    ("Select", PadButton::Select),
    ("Hitch", PadButton::LeftShoulder),
    ("Camera", PadButton::RightShoulder),
    ("Menu up", PadButton::DPadUp),
    ("Menu down", PadButton::DPadDown),
    ("Menu left", PadButton::DPadLeft),
    ("Menu right", PadButton::DPadRight),
];

/// Video tab rows past the shadow block (menu order; see
/// `menu::video_labels`).
pub const VIDEO_RENDER_SCALE: usize = 10;
pub const VIDEO_UPSCALING: usize = 11;
pub const VIDEO_VIEW_DISTANCE: usize = 12;
pub const VIDEO_PRESETS: usize = 13;
pub const VIDEO_WORLD_CACHE: usize = 14;
pub const VIDEO_COMPASS: usize = 15;

/// One line of help under the Video rows for the selected row.
pub fn video_hint(row: usize) -> Option<&'static str> {
    match row {
        VIDEO_RENDER_SCALE | VIDEO_UPSCALING => {
            Some("With Temporal, 65–75% render scale looks near-native and is much faster.")
        }
        VIDEO_VIEW_DISTANCE => Some(
            "Scales the clip, GPU budget and land together; the clip never runs past the streamed land. Live.",
        ),
        VIDEO_PRESETS => {
            Some("Click to cycle distance presets: jumps the slider and the budget together. Live.")
        }
        VIDEO_WORLD_CACHE => {
            Some("RAM for land already built: driving back never rebuilds it. Live.")
        }
        _ => None,
    }
}

/// Tabs whose rows scroll inside the board.
fn scrollable(category: SettingsCategory) -> bool {
    matches!(
        category,
        SettingsCategory::Video | SettingsCategory::Controller | SettingsCategory::SteeringWheel
    )
}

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
    pub wheel_devices: Vec<voxel_input::wheel::WheelState>,
    pub capturing_axis: Option<usize>,
    capture_baseline: [Option<f32>; 8],
    pub capturing_button: Option<PadButton>,
    button_baseline: Vec<u8>,
    pov_baseline: [Option<u8>; 4],
    /// Raw physical gamepad buttons, refreshed each tick for the capture UI.
    pub pad_buttons: Vec<PadButton>,
    /// Buttons held when a pad capture started; a press outside this set
    /// completes the capture.
    pad_baseline: Vec<PadButton>,
    /// Logical action waiting for a physical pad button (Controller tab).
    pub capturing_pad: Option<PadButton>,
    pub calibration: Option<voxel_input::calibration::CalibrationWizard>,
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
            wheel_devices: Vec::new(),
            capturing_axis: None,
            capture_baseline: [None; 8],
            capturing_button: None,
            button_baseline: Vec::new(),
            pov_baseline: [None; 4],
            pad_buttons: Vec::new(),
            pad_baseline: Vec::new(),
            capturing_pad: None,
            calibration: None,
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
        self.capturing_axis = None;
        self.capturing_button = None;
        self.capturing_pad = None;
        self.calibration = None;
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
        self.wheel_devices = step.app.wheel_devices();
        step.app.set_wheel_profile(settings.wheel.profile());
        self.pad_buttons = step.app.pad_buttons();
        step.app.set_pad_bindings(settings.pad_bindings.clone());
        self.cursor = step.input.cursor_position();
        self.hover_bind = None;

        if let Some(row) = self.capturing_axis {
            if step.input.key_pressed(KeyCode::Escape) {
                self.capturing_axis = None;
            } else if let Some((axis, rest, moved)) =
                self.selected_wheel(settings).and_then(|wheel| {
                    (0..8).find_map(|i| {
                        wheel.axes[i]
                            .zip(self.capture_baseline[i])
                            .filter(|(now, initial)| (now - initial).abs() > 0.25)
                            .map(|(now, initial)| (i, initial, now))
                    })
                })
            {
                *wheel_axis_mut(settings, row) = Some(axis as u8);
                if row >= 2 {
                    let pedal = match row {
                        2 => &mut settings.wheel.accelerator,
                        3 => &mut settings.wheel.brake,
                        _ => &mut settings.wheel.clutch,
                    };
                    // Capture started at rest. Establish a safe zero before
                    // using the new axis in vehicle physics.
                    pedal.invert = moved < rest;
                    pedal.rest = if pedal.invert { 1.0 - rest } else { rest };
                } else {
                    settings.wheel.steering_offset = rest * 2.0 - 1.0;
                }
                settings.save();
                self.capturing_axis = None;
            }
            return SettingsUiOutcome::None;
        }
        if let Some(action) = self.capturing_button {
            if step.input.key_pressed(KeyCode::Escape) {
                self.capturing_button = None;
            } else if step.input.key_pressed(KeyCode::Backspace) {
                settings
                    .wheel
                    .button_bindings
                    .retain(|binding| binding.action != action);
                settings.save();
                self.capturing_button = None;
            } else if let Some(control) = self.selected_wheel(settings).and_then(|wheel| {
                wheel
                    .buttons
                    .iter()
                    .find(|button| !self.button_baseline.contains(button))
                    .map(|&button| WheelControl::Button(button))
                    .or_else(|| {
                        wheel.povs.iter().enumerate().find_map(|(hat, direction)| {
                            direction
                                .filter(|&value| self.pov_baseline[hat] != Some(value))
                                .map(|direction| WheelControl::Pov {
                                    hat: hat as u8,
                                    direction,
                                })
                        })
                    })
            }) {
                settings
                    .wheel
                    .button_bindings
                    .retain(|binding| binding.action != action && binding.control != control);
                settings
                    .wheel
                    .button_bindings
                    .push(WheelButtonBinding { control, action });
                settings.save();
                self.capturing_button = None;
            }
            return SettingsUiOutcome::None;
        }
        if let Some(action) = self.capturing_pad {
            // Check the pad first: the pressed button also fires its current
            // action's virtual key (East/Start map to Escape), which must not
            // cancel the capture.
            let physical = self
                .pad_buttons
                .iter()
                .copied()
                .find(|button| !self.pad_baseline.contains(button));
            if let Some(physical) = physical {
                voxel_input::bindings::rebind_pad_button(
                    &mut settings.pad_bindings,
                    action,
                    physical,
                );
                settings.save();
                self.capturing_pad = None;
            } else if step.input.key_pressed(KeyCode::Escape) {
                self.capturing_pad = None;
            }
            return SettingsUiOutcome::None;
        }
        if let Some(wizard) = self.calibration.as_mut() {
            if step.input.key_pressed(KeyCode::Escape) {
                self.calibration = None;
            } else if let Some(wheel) = self.wheel_devices.iter().find(|wheel| {
                settings
                    .wheel
                    .selected_device
                    .as_deref()
                    .is_none_or(|id| id == wheel.id)
            }) {
                let sample = [
                    wheel.axis(settings.wheel.accelerator_axis).unwrap_or(0.0),
                    wheel.axis(settings.wheel.brake_axis).unwrap_or(0.0),
                    wheel.axis(settings.wheel.clutch_axis).unwrap_or(0.0),
                ];
                wizard.feed(sample);
                if wizard.is_done() {
                    let [accel, brake, clutch] = wizard.finish();
                    settings.wheel.accelerator = accel;
                    settings.wheel.brake = brake;
                    settings.wheel.clutch = clutch;
                    settings.save();
                    self.calibration = None;
                }
            }
            return SettingsUiOutcome::None;
        }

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

        if step.input.key_pressed(KeyCode::ArrowLeft)
            && !self.wheel_action(settings, self.row, -1)
            && !self.pad_action(self.row)
        {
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
            } else if !self.wheel_action(settings, self.row, 1) && !self.pad_action(self.row) {
                nudge(settings, self.category, self.row, 1);
            }
        }

        let scroll = step.input.scroll_delta().1;
        if scroll != 0.0
            && (self.category == SettingsCategory::Controls || scrollable(self.category))
        {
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
                if self.category == SettingsCategory::Controls
                    && i < BindAction::ALL.len()
                    && controls_chip_rect(surface, i, self.scroll).is_some_and(
                        |(cx, cy, cw, ch)| x >= cx && x <= cx + cw && y >= cy && y <= cy + ch,
                    )
                {
                    self.hover_bind = Some(BindAction::ALL[i]);
                    if step.input.mouse_button_pressed(MouseButton::Left) {
                        self.listening = Some(BindAction::ALL[i]);
                        return SettingsUiOutcome::None;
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
                        && !self.wheel_action(settings, i, 1)
                        && !self.pad_action(i)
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

    fn selected_wheel<'a>(
        &'a self,
        settings: &GameSettings,
    ) -> Option<&'a voxel_input::wheel::WheelState> {
        match &settings.wheel.selected_device {
            Some(id) => self.wheel_devices.iter().find(|w| &w.id == id),
            None => self.wheel_devices.first(),
        }
    }

    fn wheel_action(&mut self, settings: &mut GameSettings, row: usize, dir: i32) -> bool {
        if self.category != SettingsCategory::SteeringWheel {
            return false;
        }
        match row {
            0 => {
                if self.wheel_devices.is_empty() {
                    return true;
                }
                let index = self
                    .wheel_devices
                    .iter()
                    .position(|w| Some(&w.id) == settings.wheel.selected_device.as_ref())
                    .map(|i| i as i32);
                let next = index
                    .map_or(0, |i| i + dir)
                    .rem_euclid(self.wheel_devices.len() as i32)
                    as usize;
                settings.wheel.selected_device = Some(self.wheel_devices[next].id.clone());
                settings.save();
            }
            1..=4 => {
                if let Some(wheel) = self.selected_wheel(settings).cloned() {
                    self.capture_baseline = wheel.axes;
                    settings.wheel.selected_device = Some(wheel.id.clone());
                    self.capturing_axis = Some(row);
                }
            }
            25 => {
                if self.selected_wheel(settings).is_some()
                    && settings.wheel.accelerator_axis.is_some()
                    && settings.wheel.brake_axis.is_some()
                {
                    self.calibration = Some(voxel_input::calibration::CalibrationWizard::new(
                        settings.wheel.clutch_axis.is_some(),
                    ));
                }
            }
            26..=37 => {
                if let Some(wheel) = self.selected_wheel(settings).cloned() {
                    self.button_baseline = wheel.buttons;
                    self.pov_baseline = wheel.povs;
                    settings.wheel.selected_device = Some(wheel.id);
                    self.capturing_button = Some(PAD_ACTIONS[row - 26].1);
                }
            }
            _ => return false,
        }
        true
    }

    /// Controller tab: rows 1..=12 start a physical-button capture for the
    /// matching logical action. Returns `true` when the row was consumed.
    fn pad_action(&mut self, row: usize) -> bool {
        if self.category != SettingsCategory::Controller {
            return false;
        }
        if row >= 1 && row <= PAD_ACTIONS.len() {
            self.pad_baseline = self.pad_buttons.clone();
            self.capturing_pad = Some(PAD_ACTIONS[row - 1].1);
            true
        } else {
            false
        }
    }

    fn cancel_drag(&mut self) {
        self.drag = None;
    }

    fn clamp_scroll(&mut self, surface: (u32, u32)) {
        let max = if scrollable(self.category) {
            let (_, by, _, bh) = settings_box(surface);
            (row_top(self.category, by)
                + row_height(self.category) * row_count(self.category) as f32
                - (by + bh - 56.0))
                .max(0.0)
        } else {
            controls_scroll_max(surface)
        };
        if self.scroll > max {
            self.scroll = max;
        }
    }

    fn ensure_row_visible(&mut self, surface: (u32, u32)) {
        if scrollable(self.category) {
            let (_, by, _, bh) = settings_box(surface);
            let top = row_top(self.category, by);
            let y = top + self.row as f32 * row_height(self.category) - self.scroll;
            if y < top {
                self.scroll -= top - y;
            }
            if y + row_height(self.category) > by + bh - 56.0 {
                self.scroll += y + row_height(self.category) - (by + bh - 56.0);
            }
            self.clamp_scroll(surface);
            return;
        }
        if self.category != SettingsCategory::Controls {
            return;
        }
        let (_, by, _, bh) = settings_box(surface);
        if let Some((_, y, _, h)) = controls_row_rect(surface, self.row, self.scroll) {
            if y < by + 128.0 {
                self.scroll -= by + 128.0 - y;
            } else if y + h > by + bh - 56.0 {
                self.scroll += y + h - (by + bh - 56.0);
            }
        }
        self.clamp_scroll(surface);
    }
}

fn wheel_axis_mut(settings: &mut GameSettings, row: usize) -> &mut Option<u8> {
    match row {
        1 => &mut settings.wheel.steering_axis,
        2 => &mut settings.wheel.accelerator_axis,
        3 => &mut settings.wheel.brake_axis,
        4 => &mut settings.wheel.clutch_axis,
        _ => unreachable!("only axis capture rows"),
    }
}

pub fn next_category(category: SettingsCategory) -> SettingsCategory {
    match category {
        SettingsCategory::Video => SettingsCategory::Effects,
        SettingsCategory::Effects => SettingsCategory::Lod,
        SettingsCategory::Lod => SettingsCategory::Audio,
        SettingsCategory::Audio => SettingsCategory::Controls,
        SettingsCategory::Controls => SettingsCategory::Controller,
        SettingsCategory::Controller => SettingsCategory::SteeringWheel,
        SettingsCategory::SteeringWheel => SettingsCategory::Video,
    }
}

pub fn row_count(category: SettingsCategory) -> usize {
    match category {
        SettingsCategory::Video => VIDEO_COMPASS + 2,
        // Twelve effect knobs, Reset, Back.
        SettingsCategory::Effects => 14,
        // Brick boxes, field proxy, far LOD distance, debug tint, Back.
        SettingsCategory::Lod => 5,
        SettingsCategory::Audio => 5,
        // Bindings, Look, mouse sensitivity, Back.
        SettingsCategory::Controls => BindAction::ALL.len() + 3,
        // Stick sensitivity, 12 physical-button actions, Back.
        SettingsCategory::Controller => 1 + PAD_ACTIONS.len() + 1,
        // Device, 4 axes, 12 pedal/steering/transmission rows, 8 force-feedback
        // rows, calibrate, then the wheel button/POV actions and Back.
        SettingsCategory::SteeringWheel => 26 + PAD_ACTIONS.len() + 1,
    }
}

pub fn is_back(category: SettingsCategory, row: usize) -> bool {
    row + 1 == row_count(category)
}

pub fn settings_box(surface: (u32, u32)) -> (f32, f32, f32, f32) {
    let w = (surface.0 as f32 * 0.62).clamp(560.0, 860.0);
    // Tall enough for every video row where the window allows it.
    let h = (surface.1 as f32 * 0.78)
        .clamp(460.0, 760.0)
        .max((surface.1 as f32 - 16.0).min(540.0));
    let x = (surface.0 as f32 - w) * 0.5;
    let y = (surface.1 as f32 - h) * 0.5;
    (x, y, w, h)
}

/// Left edge of each settings tab label (Video, Effects, LOD, Audio, Controls),
/// relative to the board. Shared by the hit test and the drawing.
pub const TAB_X: [f32; 7] = [24.0, 97.0, 176.0, 225.0, 288.0, 370.0, 470.0];

pub fn hit_tab(surface: (u32, u32), x: f32, y: f32) -> Option<SettingsCategory> {
    let (bx, by, _, _) = settings_box(surface);
    if y < by + 70.0 || y > by + 112.0 {
        return None;
    }
    // The last tab (Controls) has the long label.
    let right = bx + TAB_X[6] + 110.0;
    let tabs = [
        SettingsCategory::Video,
        SettingsCategory::Effects,
        SettingsCategory::Lod,
        SettingsCategory::Audio,
        SettingsCategory::Controls,
        SettingsCategory::Controller,
        SettingsCategory::SteeringWheel,
    ];
    tabs.iter().enumerate().find_map(|(i, &tab)| {
        let from = bx + TAB_X[i] - if i == 0 { 0.0 } else { 6.0 };
        let to = TAB_X.get(i + 1).map_or(right, |next| bx + next - 6.0);
        (x >= from && x < to).then_some(tab)
    })
}

fn row_top(category: SettingsCategory, by: f32) -> f32 {
    match category {
        SettingsCategory::Video | SettingsCategory::Effects => by + 130.0,
        SettingsCategory::Lod => by + 150.0,
        SettingsCategory::Audio => by + 150.0,
        SettingsCategory::Controls => by + 128.0,
        SettingsCategory::Controller | SettingsCategory::SteeringWheel => by + 150.0,
    }
}

pub fn row_height(category: SettingsCategory) -> f32 {
    match category {
        SettingsCategory::Controls => 26.0,
        // The tighter pitch keeps most video rows on the board (they scroll).
        SettingsCategory::Video => 28.0,
        SettingsCategory::Effects => 27.0,
        SettingsCategory::Lod => 40.0,
        SettingsCategory::Audio => 40.0,
        // Fourteen rows need the tighter pitch so Back stays reachable.
        SettingsCategory::Controller => 28.0,
        SettingsCategory::SteeringWheel => 28.0,
    }
}

/// Two bind columns, then Look, sensitivity, and Back across the board.
#[derive(Clone, Copy)]
pub struct ControlsLayout {
    pub left: f32,
    pub right_col: f32,
    pub col_w: f32,
    pub top: f32,
    pub row_h: f32,
    pub full_left: f32,
    pub full_w: f32,
}

/// Bind rows in the taller (left) column.
fn controls_column_rows() -> usize {
    BindAction::ALL.len().div_ceil(2)
}

pub fn controls_look_row() -> usize {
    BindAction::ALL.len()
}

pub fn controls_sensitivity_row() -> usize {
    BindAction::ALL.len() + 1
}

pub fn controls_layout(surface: (u32, u32)) -> ControlsLayout {
    let (bx, by, bw, bh) = settings_box(surface);
    let full_left = bx + 28.0;
    let full_w = bw - 56.0;
    let gap = 18.0;
    let col_w = ((full_w - gap) * 0.5).max(180.0);
    let header = by + 132.0;
    let footer = by + bh - 58.0;
    let rows = controls_column_rows() as f32;
    let lower = 3.0;
    let spare = (footer - header).max(120.0);
    let row_h = ((spare - 16.0) / (rows + lower)).clamp(22.0, 30.0);
    let block = row_h * (rows + lower) + 16.0;
    let top = header + ((spare - block) * 0.5).max(0.0);
    ControlsLayout {
        left: full_left,
        right_col: full_left + col_w + gap,
        col_w,
        top,
        row_h,
        full_left,
        full_w,
    }
}

pub fn controls_row_rect(
    surface: (u32, u32),
    row: usize,
    scroll: f32,
) -> Option<(f32, f32, f32, f32)> {
    if row >= row_count(SettingsCategory::Controls) {
        return None;
    }
    let layout = controls_layout(surface);
    let split = controls_column_rows();
    let (x, w, local) = if row < split {
        (layout.left, layout.col_w, row)
    } else if row < BindAction::ALL.len() {
        (layout.right_col, layout.col_w, row - split)
    } else {
        let lower = row - BindAction::ALL.len();
        (layout.full_left, layout.full_w, split + lower)
    };
    let y = layout.top + local as f32 * layout.row_h - scroll;
    Some((x, y, w, layout.row_h))
}

pub fn controls_chip_rect(
    surface: (u32, u32),
    row: usize,
    scroll: f32,
) -> Option<(f32, f32, f32, f32)> {
    if row >= BindAction::ALL.len() && row != controls_look_row() {
        return None;
    }
    let (x, y, w, h) = controls_row_rect(surface, row, scroll)?;
    let chip_w = (w * 0.40).clamp(72.0, 128.0);
    let chip_h = (h - 6.0).max(16.0);
    Some((x + w - chip_w - 6.0, y + (h - chip_h) * 0.5, chip_w, chip_h))
}

fn controls_scroll_max(surface: (u32, u32)) -> f32 {
    let (_, by, _, bh) = settings_box(surface);
    let last = row_count(SettingsCategory::Controls).saturating_sub(1);
    let Some((_, y, _, h)) = controls_row_rect(surface, last, 0.0) else {
        return 0.0;
    };
    (y + h - (by + bh - 56.0)).max(0.0)
}

pub fn hit_row(
    surface: (u32, u32),
    category: SettingsCategory,
    scroll: f32,
    x: f32,
    y: f32,
) -> Option<usize> {
    if category == SettingsCategory::Controls {
        for i in 0..row_count(category) {
            if let Some((rx, ry, rw, rh)) = controls_row_rect(surface, i, scroll)
                && x >= rx
                && x <= rx + rw
                && y >= ry
                && y <= ry + rh
            {
                return Some(i);
            }
        }
        return None;
    }
    let (bx, by, bw, bh) = settings_box(surface);
    let top = row_top(category, by);
    let row_h = row_height(category);
    let scrollable = scrollable(category);
    let bottom = if scrollable {
        by + bh - 45.0
    } else {
        by + bh - 24.0
    };
    if x < bx + 24.0 || x > bx + bw - 24.0 || y < top || y > bottom {
        return None;
    }
    let local = y - top + if scrollable { scroll } else { 0.0 };
    if local < 0.0 {
        return None;
    }
    let i = (local / row_h) as usize;
    (i < row_count(category)).then_some(i)
}

pub fn slider_track(
    surface: (u32, u32),
    category: SettingsCategory,
    row: usize,
) -> Option<(f32, f32, f32)> {
    slider_spec(category, row)?;
    if category == SettingsCategory::Controls {
        let (rx, ry, rw, _) = controls_row_rect(surface, row, 0.0)?;
        let x = rx + rw * 0.38;
        let w = (rw * 0.40).max(80.0);
        return Some((x, ry, w));
    }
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
                max: 2.00,
                step: 0.05,
            }),
            VIDEO_RENDER_SCALE => Some(SliderSpec {
                min: 0.50,
                max: 1.50,
                step: 0.05,
            }),
            4 => Some(SliderSpec {
                min: 0.0,
                max: 6.0,
                step: 1.0,
            }),
            5 => Some(SliderSpec {
                min: 0.50,
                max: 2.00,
                step: 0.05,
            }),
            6 => Some(SliderSpec {
                min: 0.0,
                max: 16.0,
                step: 1.0,
            }),
            // The "View distance" slider: one scale for clip + budget +
            // radii (plan P1.2); the presets row cycles on top of it.
            VIDEO_VIEW_DISTANCE => Some(SliderSpec {
                min: 0.50,
                max: 2.00,
                step: 0.05,
            }),
            _ => None,
        },
        SettingsCategory::Effects => {
            let (min, max) = match row {
                2 | 3 | 6 | 7 | 9 | 11 => (0.0, 1.0),
                4 => (0.50, 1.60),
                5 => (0.80, 1.30),
                10 => (0.0, 0.60),
                _ => return None,
            };
            Some(SliderSpec {
                min,
                max,
                step: 0.05,
            })
        }
        SettingsCategory::Lod => match row {
            2 => Some(SliderSpec {
                min: 0.50,
                max: 2.00,
                step: 0.05,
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
        SettingsCategory::Controls if row == controls_sensitivity_row() => Some(SliderSpec {
            min: -3.0,
            max: 3.0,
            step: 0.2,
        }),
        SettingsCategory::Controller if row == 0 => Some(SliderSpec {
            min: 0.2,
            max: 2.0,
            step: 0.1,
        }),
        SettingsCategory::SteeringWheel => match row {
            5 | 8 | 11 => Some(SliderSpec {
                min: 10.0,
                max: 100.0,
                step: 5.0,
            }),
            7 | 10 | 13 => Some(SliderSpec {
                min: 0.0,
                max: 0.3,
                step: 0.01,
            }),
            15 => Some(SliderSpec {
                min: 180.0,
                max: 1080.0,
                step: 30.0,
            }),
            16 => Some(SliderSpec {
                min: 0.2,
                max: 2.0,
                step: 0.1,
            }),
            // FFB strength, stiffness and damping (0..1) plus max torque (0..100%).
            18..=20 => Some(SliderSpec {
                min: 0.0,
                max: 1.0,
                step: 0.05,
            }),
            21 => Some(SliderSpec {
                min: 0.0,
                max: 100.0,
                step: 5.0,
            }),
            _ => None,
        },
        _ => None,
    }
}

const FPS_STEPS: [u32; 7] = [0, 30, 60, 90, 120, 144, 240];

fn slider_raw(category: SettingsCategory, row: usize, settings: &GameSettings) -> f32 {
    match category {
        SettingsCategory::Video => match row {
            2 => settings.fov,
            3 => settings.lod_distance,
            VIDEO_RENDER_SCALE => settings.render_scale,
            4 => FPS_STEPS
                .iter()
                .position(|v| *v == settings.max_fps)
                .unwrap_or(0) as f32,
            5 => settings.shadow_distance,
            6 => settings.hq_close_shadow as f32,
            VIDEO_VIEW_DISTANCE => settings.view_distance_scale,
            _ => 0.0,
        },
        SettingsCategory::Effects => {
            let e = &settings.effects;
            match row {
                2 => e.sharpness,
                3 => e.warmth,
                4 => e.saturation,
                5 => e.contrast,
                6 => e.vignette,
                7 => e.bloom,
                9 => e.ray_strength,
                10 => e.fair_clouds,
                11 => e.cloud_shadows,
                _ => 0.0,
            }
        }
        SettingsCategory::Lod => match row {
            2 => settings.far_lod_distance,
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
        SettingsCategory::Controller => settings.controller_sensitivity,
        SettingsCategory::SteeringWheel => match row {
            5 => settings.wheel.accelerator.range_pct,
            7 => settings.wheel.accelerator.rest_deadzone,
            8 => settings.wheel.brake.range_pct,
            10 => settings.wheel.brake.rest_deadzone,
            11 => settings.wheel.clutch.range_pct,
            13 => settings.wheel.clutch.rest_deadzone,
            15 => settings.wheel.steering.max_angle_deg,
            16 => settings.wheel.steering.sensitivity,
            18 => settings.wheel.ffb.strength,
            19 => settings.wheel.ffb.stiffness,
            20 => settings.wheel.ffb.damping,
            21 => settings.wheel.ffb.max_torque,
            _ => 0.0,
        },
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
            3 => settings.lod_distance = snapped,
            VIDEO_RENDER_SCALE => settings.render_scale = snapped,
            4 => {
                let i = snapped.round().clamp(0.0, 6.0) as usize;
                settings.max_fps = FPS_STEPS[i];
            }
            5 => settings.shadow_distance = snapped,
            6 => settings.hq_close_shadow = snapped.round().clamp(0.0, 16.0) as u32,
            VIDEO_VIEW_DISTANCE => settings.view_distance_scale = snapped,
            _ => {}
        },
        SettingsCategory::Effects => {
            let e = &mut settings.effects;
            match row {
                2 => e.sharpness = snapped,
                3 => e.warmth = snapped,
                4 => e.saturation = snapped,
                5 => e.contrast = snapped,
                6 => e.vignette = snapped,
                7 => e.bloom = snapped,
                9 => e.ray_strength = snapped,
                10 => e.fair_clouds = snapped,
                11 => e.cloud_shadows = snapped,
                _ => {}
            }
        }
        SettingsCategory::Lod => {
            if row == 2 {
                settings.far_lod_distance = snapped;
            }
        }
        SettingsCategory::Audio => match row {
            0 => settings.master_volume = snapped,
            1 => settings.music_volume = snapped,
            2 => settings.sfx_volume = snapped,
            3 => settings.ambient_volume = snapped,
            _ => {}
        },
        SettingsCategory::Controls => settings.mouse_sensitivity = snapped,
        SettingsCategory::Controller => settings.controller_sensitivity = snapped,
        SettingsCategory::SteeringWheel => match row {
            5 => settings.wheel.accelerator.range_pct = snapped,
            7 => settings.wheel.accelerator.rest_deadzone = snapped,
            8 => settings.wheel.brake.range_pct = snapped,
            10 => settings.wheel.brake.rest_deadzone = snapped,
            11 => settings.wheel.clutch.range_pct = snapped,
            13 => settings.wheel.clutch.rest_deadzone = snapped,
            15 => settings.wheel.steering.max_angle_deg = snapped,
            16 => settings.wheel.steering.sensitivity = snapped,
            18 => settings.wheel.ffb.strength = snapped,
            19 => settings.wheel.ffb.stiffness = snapped,
            20 => settings.wheel.ffb.damping = snapped,
            21 => settings.wheel.ffb.max_torque = snapped,
            _ => {}
        },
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
            7 => settings.shadow_technique = settings.shadow_technique().next().as_str().into(),
            8 => {
                let next = match settings.shadow_quality() {
                    voxel_march::ShadowQuality::Off => voxel_march::ShadowQuality::Low,
                    voxel_march::ShadowQuality::Low => voxel_march::ShadowQuality::Medium,
                    voxel_march::ShadowQuality::Medium => voxel_march::ShadowQuality::High,
                    voxel_march::ShadowQuality::High => voxel_march::ShadowQuality::Off,
                };
                settings.shadow_quality = crate::settings::shadow_quality_key(next).into();
            }
            9 => settings.show_overlay = !settings.show_overlay,
            VIDEO_UPSCALING => settings.upscaling = settings.upscaling.toggled(),
            // Presets are the quick path: cycling one jumps the slider and
            // the budget together (scale resets to 1.0, plan P1.2).
            VIDEO_PRESETS => {
                settings.view_distance = settings.view_distance.step(dir);
                settings.view_distance_scale = 1.0;
            }
            VIDEO_WORLD_CACHE => settings.step_world_cache(dir),
            VIDEO_COMPASS => settings.show_compass = !settings.show_compass,
            _ => {}
        },
        SettingsCategory::Effects => match row {
            0 => settings.effects.post_fx = !settings.effects.post_fx,
            1 => settings.effects.fxaa = !settings.effects.fxaa,
            8 => {
                // Right goes up a level, left goes down, both wrap.
                let levels = crate::settings::SUN_RAY_SAMPLES.len() as i32;
                let next = (settings.effects.sun_rays as i32 + dir).rem_euclid(levels);
                settings.effects.sun_rays = next as u32;
            }
            12 => settings.effects = Default::default(),
            _ => {}
        },
        SettingsCategory::Lod => match row {
            0 => settings.far_brick_lod = !settings.far_brick_lod,
            1 => settings.field_proxy = !settings.field_proxy,
            3 => settings.lod_debug_tint = !settings.lod_debug_tint,
            _ => {}
        },
        SettingsCategory::Audio => {}
        SettingsCategory::Controls => {}
        SettingsCategory::Controller => {}
        SettingsCategory::SteeringWheel => match row {
            6 => settings.wheel.accelerator.invert = !settings.wheel.accelerator.invert,
            9 => settings.wheel.brake.invert = !settings.wheel.brake.invert,
            12 => settings.wheel.clutch.invert = !settings.wheel.clutch.invert,
            14 => {
                settings.wheel.transmission = match settings.wheel.transmission {
                    crate::settings::TransmissionMode::Automatic => {
                        crate::settings::TransmissionMode::Sequential
                    }
                    crate::settings::TransmissionMode::Sequential => {
                        crate::settings::TransmissionMode::HShifter
                    }
                    crate::settings::TransmissionMode::HShifter => {
                        crate::settings::TransmissionMode::Automatic
                    }
                };
            }
            17 => settings.wheel.ffb.enabled = !settings.wheel.ffb.enabled,
            22 => settings.wheel.ffb.idle_rumble = !settings.wheel.ffb.idle_rumble,
            23 => settings.wheel.ffb.plow_shake = !settings.wheel.ffb.plow_shake,
            24 => settings.wheel.ffb.impact_kick = !settings.wheel.ffb.impact_kick,
            _ => {}
        },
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
    fn wheel_and_controller_tabs_persist_calibration_values() {
        let mut s = GameSettings::default();
        s.wheel.selected_device = Some("hid://wheel-unit-1".into());
        s.wheel.accelerator_axis = Some(6);
        s.wheel.button_bindings.push(WheelButtonBinding {
            control: WheelControl::Pov {
                hat: 0,
                direction: 2,
            },
            action: PadButton::DPadRight,
        });
        apply_slider(&mut s, SettingsCategory::SteeringWheel, 5, 60.0);
        s.wheel.accelerator.invert = true;
        apply_slider(&mut s, SettingsCategory::Controller, 0, 1.5);
        assert_eq!(s.wheel.accelerator.range_pct, 60.0);
        assert!(s.wheel.accelerator.invert);
        assert_eq!(s.controller_sensitivity, 1.5);
        let restored: GameSettings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(restored.wheel, s.wheel);
        assert_eq!(restored.controller_sensitivity, 1.5);
        assert_eq!(restored.wheel.profile().accelerator_axis, Some(6));
        assert_eq!(
            restored.wheel.profile().button_bindings,
            s.wheel.button_bindings
        );
    }

    #[test]
    fn ffb_rows_round_trip_and_toggles_have_no_slider() {
        let mut s = GameSettings::default();
        // Sliders: strength, stiffness, damping, max torque.
        apply_slider(&mut s, SettingsCategory::SteeringWheel, 18, 0.5);
        apply_slider(&mut s, SettingsCategory::SteeringWheel, 19, 0.25);
        apply_slider(&mut s, SettingsCategory::SteeringWheel, 20, 0.75);
        apply_slider(&mut s, SettingsCategory::SteeringWheel, 21, 80.0);
        assert!((s.wheel.ffb.strength - 0.5).abs() < 1e-4);
        assert!((s.wheel.ffb.stiffness - 0.25).abs() < 1e-4);
        assert!((s.wheel.ffb.damping - 0.75).abs() < 1e-4);
        assert!((s.wheel.ffb.max_torque - 80.0).abs() < 1e-4);
        // Toggle rows are flipped by nudge, so they carry no slider spec.
        for row in [17, 22, 23, 24] {
            assert!(slider_spec(SettingsCategory::SteeringWheel, row).is_none());
        }
        for row in [18, 19, 20, 21] {
            assert!(slider_spec(SettingsCategory::SteeringWheel, row).is_some());
        }
        let restored: GameSettings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(restored.wheel.ffb, s.wheel.ffb);
    }

    #[test]
    fn slider_release_snaps_sensitivity() {
        let mut settings = GameSettings::default();
        apply_slider(
            &mut settings,
            SettingsCategory::Controls,
            controls_sensitivity_row(),
            1.14,
        );
        assert!((settings.mouse_sensitivity - 1.2).abs() < 0.001);
    }

    #[test]
    fn every_effects_row_fits_and_every_slider_round_trips() {
        let surface = (1280, 720);
        let (bx, by, _, bh) = settings_box(surface);
        let category = SettingsCategory::Effects;
        let last = row_count(category) - 1;
        let y = row_top(category, by) + (last as f32 + 0.5) * row_height(category);
        assert!(y < by + bh - 24.0, "Back stays on the board");
        assert_eq!(hit_row(surface, category, 0.0, bx + 100.0, y), Some(last));
        let mut settings = GameSettings::default();
        for row in 0..row_count(category) {
            if let Some(spec) = slider_spec(category, row) {
                apply_slider(&mut settings, category, row, spec.max);
                assert!((slider_raw(category, row, &settings) - spec.max).abs() < 1e-4);
            }
        }
        let mut clamped = settings.clone();
        clamped.clamp();
        assert_eq!(
            clamped.effects, settings.effects,
            "sliders match the clamps"
        );
    }

    #[test]
    fn controls_tab_lists_every_bind() {
        assert_eq!(
            row_count(SettingsCategory::Controls),
            BindAction::ALL.len() + 3
        );
        assert!(is_back(
            SettingsCategory::Controls,
            BindAction::ALL.len() + 2
        ));
        assert!(slider_spec(SettingsCategory::Controls, controls_sensitivity_row()).is_some());
    }

    #[test]
    fn controls_rows_hit_their_own_rects() {
        let surface = (1280, 720);
        for row in 0..row_count(SettingsCategory::Controls) {
            let (x, y, w, h) = controls_row_rect(surface, row, 0.0).expect("row");
            assert_eq!(
                hit_row(
                    surface,
                    SettingsCategory::Controls,
                    0.0,
                    x + w * 0.5,
                    y + h * 0.5
                ),
                Some(row)
            );
        }
        let (cx, cy, cw, ch) = controls_chip_rect(surface, 0, 0.0).expect("chip");
        assert!(cx + cw * 0.5 > cx && cy + ch * 0.5 > cy);
    }

    #[test]
    fn controller_tab_lists_every_action_and_back() {
        let surface = (1280, 720);
        assert_eq!(
            row_count(SettingsCategory::Controller),
            1 + PAD_ACTIONS.len() + 1
        );
        let last = row_count(SettingsCategory::Controller) - 1;
        assert!(is_back(SettingsCategory::Controller, last));
        // Fourteen rows do not fit the board, so Back stays reachable via
        // scroll like the wheel tab.
        let mut ui = SettingsUi {
            category: SettingsCategory::Controller,
            row: last,
            ..Default::default()
        };
        ui.ensure_row_visible(surface);
        let (bx, by, _, _) = settings_box(surface);
        let y =
            row_top(ui.category, by) + (ui.row as f32 + 0.5) * row_height(ui.category) - ui.scroll;
        assert_eq!(
            hit_row(surface, ui.category, ui.scroll, bx + 100.0, y),
            Some(ui.row)
        );
        // Only the sensitivity row carries a slider.
        assert!(slider_spec(SettingsCategory::Controller, 0).is_some());
        for row in 1..=PAD_ACTIONS.len() {
            assert!(slider_spec(SettingsCategory::Controller, row).is_none());
        }
    }

    #[test]
    fn pad_bindings_round_trip_and_recover_from_an_empty_list() {
        let mut s = GameSettings::default();
        assert_eq!(
            s.pad_bindings,
            voxel_input::bindings::default_pad_bindings()
        );
        voxel_input::bindings::rebind_pad_button(
            &mut s.pad_bindings,
            PadButton::South,
            PadButton::East,
        );
        let restored: GameSettings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(restored.pad_bindings, s.pad_bindings);
        // An empty list (old settings file) must not leave the pad dead.
        let mut cleared = GameSettings::default();
        cleared.pad_bindings.clear();
        cleared.clamp();
        assert_eq!(
            cleared.pad_bindings,
            voxel_input::bindings::default_pad_bindings()
        );
    }

    #[test]
    fn wheel_action_rows_remain_reachable_when_scrolled() {
        let surface = (1280, 720);
        let mut ui = SettingsUi {
            category: SettingsCategory::SteeringWheel,
            row: row_count(SettingsCategory::SteeringWheel) - 1,
            ..Default::default()
        };
        ui.ensure_row_visible(surface);
        let (bx, by, _, _) = settings_box(surface);
        let y =
            row_top(ui.category, by) + (ui.row as f32 + 0.5) * row_height(ui.category) - ui.scroll;
        assert_eq!(
            hit_row(surface, ui.category, ui.scroll, bx + 100.0, y),
            Some(ui.row)
        );
        assert!(is_back(ui.category, ui.row));
        assert_eq!(row_count(ui.category), 26 + PAD_ACTIONS.len() + 1);
    }
}
