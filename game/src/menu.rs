//! In-process splash → Main Menu shell.
//!
//! English UI. New Game / Continue request play. Settings open a real
//! category panel. Escape on the main menu still quits.

use std::sync::{Arc, Mutex};

use voxel_engine::app::{ClearRenderer, Frame, Renderer, Simulation, StepContext, SurfaceInfo};
use voxel_engine::input::{KeyCode, MouseButton};
use voxel_perf_hud::{PanelRenderer, TextBlock, TextLine};

use crate::settings::{BindAction, GameSettings, SettingsCategory, key_label};
use crate::settings_ui::{
    SettingsUi, SettingsUiOutcome, controls_chip_rect, controls_look_row, controls_row_rect,
    controls_sensitivity_row, settings_box, slider_fraction, slider_track,
};
use crate::ui_draw::UiDraw;

/// What the menu asks the boot session to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    #[allow(dead_code)]
    Quit,
    NewGame,
    Continue,
}

impl MenuAction {
    pub const fn enters_play(self) -> bool {
        matches!(self, Self::NewGame | Self::Continue)
    }
}

/// Forced screen for unattended menu captures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MenuShot {
    #[default]
    Main,
    SettingsVideo,
    SettingsLod,
    SettingsAudio,
    SettingsControls,
    SettingsRebind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Splash,
    MainMenu,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    NewGame,
    Continue,
    LoadSave,
    Multiplayer,
    Settings,
    Quit,
}

impl Entry {
    const ALL: [Entry; 6] = [
        Entry::NewGame,
        Entry::Continue,
        Entry::LoadSave,
        Entry::Multiplayer,
        Entry::Settings,
        Entry::Quit,
    ];

    fn label(self) -> &'static str {
        match self {
            Entry::NewGame => "New Game",
            Entry::Continue => "Continue",
            Entry::LoadSave => "Load Save",
            Entry::Multiplayer => "Multiplayer",
            Entry::Settings => "Settings",
            Entry::Quit => "Quit",
        }
    }

    fn from_index(i: usize) -> Self {
        Self::ALL[i % Self::ALL.len()]
    }
}

/// Snapshot shared with the menu renderer.
#[derive(Debug, Clone)]
pub struct MenuSnapshot {
    pub phase: Phase,
    pub(crate) selected: usize,
    pub(crate) status: String,
    pub(crate) splash_progress: f32,
    pub(crate) hover: Option<usize>,
    pub(crate) pressed: bool,
    pub(crate) settings: GameSettings,
    pub(crate) category: SettingsCategory,
    pub(crate) settings_row: usize,
    pub(crate) cursor: Option<(f32, f32)>,
    pub(crate) hover_bind: Option<BindAction>,
    pub(crate) listening: Option<BindAction>,
    pub(crate) scroll: f32,
}

impl MenuSnapshot {
    pub(crate) fn settings_view(settings: GameSettings, ui: &SettingsUi) -> Self {
        Self {
            phase: Phase::Settings,
            selected: 0,
            status: String::new(),
            splash_progress: 1.0,
            hover: ui.hover,
            pressed: ui.pressed,
            settings,
            category: ui.category,
            settings_row: ui.row,
            cursor: ui.cursor,
            hover_bind: ui.hover_bind,
            listening: ui.listening,
            scroll: ui.scroll,
        }
    }
}

pub struct MenuSim {
    phase: Phase,
    splash_ticks: u64,
    splash_duration_ticks: u64,
    selected: usize,
    status: String,
    play_intent: Arc<Mutex<Option<MenuAction>>>,
    surface_size: Arc<Mutex<(u32, u32)>>,
    logged_menu: bool,
    settings: Arc<Mutex<GameSettings>>,
    ui: SettingsUi,
    hover: Option<usize>,
    pressed: bool,
}

impl MenuSim {
    pub fn new(
        skip_splash: bool,
        play_intent: Arc<Mutex<Option<MenuAction>>>,
        surface_size: Arc<Mutex<(u32, u32)>>,
        settings: Arc<Mutex<GameSettings>>,
        shot: MenuShot,
    ) -> Self {
        let splash_duration_ticks = if skip_splash { 0 } else { 60 };
        let (phase, category) = match shot {
            MenuShot::Main => (
                if skip_splash {
                    Phase::MainMenu
                } else {
                    Phase::Splash
                },
                SettingsCategory::Video,
            ),
            MenuShot::SettingsVideo => (Phase::Settings, SettingsCategory::Video),
            MenuShot::SettingsLod => (Phase::Settings, SettingsCategory::Lod),
            MenuShot::SettingsAudio => (Phase::Settings, SettingsCategory::Audio),
            MenuShot::SettingsControls | MenuShot::SettingsRebind => {
                (Phase::Settings, SettingsCategory::Controls)
            }
        };
        let mut ui = SettingsUi::default();
        if let Ok(guard) = settings.lock() {
            ui.open(category, &guard);
        }
        if shot == MenuShot::SettingsRebind {
            ui.listening = Some(BindAction::MoveForward);
        }
        Self {
            phase,
            splash_ticks: 0,
            splash_duration_ticks,
            selected: 0,
            status: String::new(),
            play_intent,
            surface_size,
            logged_menu: false,
            settings,
            ui,
            hover: None,
            pressed: false,
        }
    }

    fn request_quit(&self, step: &StepContext<'_>) {
        step.app.request_exit();
    }

    fn request_play(&self, action: MenuAction) {
        debug_assert!(action.enters_play());
        if let Ok(mut guard) = self.play_intent.lock() {
            *guard = Some(action);
        }
    }

    fn surface_size(&self) -> (u32, u32) {
        self.surface_size.lock().map(|g| *g).unwrap_or((1920, 1080))
    }

    fn activate(&mut self, step: &StepContext<'_>) {
        match Entry::from_index(self.selected) {
            Entry::NewGame => {
                log::info!("Main Menu: New Game → walkable test build");
                self.request_play(MenuAction::NewGame);
            }
            Entry::Continue => {
                log::info!("Main Menu: Continue stub → walkable test build");
                self.request_play(MenuAction::Continue);
            }
            Entry::LoadSave => {
                self.status = "Load Save: not available yet".to_owned();
            }
            Entry::Multiplayer => {
                self.status = "Multiplayer: not available yet".to_owned();
            }
            Entry::Settings => {
                self.phase = Phase::Settings;
                let current = self.settings.lock().map(|s| s.clone()).unwrap_or_default();
                self.ui.open(SettingsCategory::Video, &current);
                self.status.clear();
                log::info!("Main Menu: Settings");
            }
            Entry::Quit => {
                log::info!("Main Menu: Quit");
                self.request_quit(step);
            }
        }
    }

    fn board_layout(&self) -> (f32, f32, f32, f32, f32) {
        let (width, height) = self.surface_size();
        let w = (width as f32 * 0.34).clamp(360.0, 520.0);
        let h = (height as f32 * 0.62).clamp(420.0, 640.0);
        let x = (width as f32 - w) * 0.5;
        let y = (height as f32 - h) * 0.5;
        let item_h = 42.0;
        (x, y, w, h, item_h)
    }

    fn hit_main(&self, x: f32, y: f32) -> Option<usize> {
        let (bx, by, bw, _bh, item_h) = self.board_layout();
        let top = by + 150.0;
        if x < bx + 28.0 || x > bx + bw - 28.0 {
            return None;
        }
        if y < top {
            return None;
        }
        let i = ((y - top) / item_h) as usize;
        (i < Entry::ALL.len()).then_some(i)
    }

    #[cfg(test)]
    pub fn select_for_test(&mut self, index: usize) {
        self.selected = index % Entry::ALL.len();
        self.phase = Phase::MainMenu;
    }

    #[cfg(test)]
    pub fn activate_for_test(&mut self, step: &StepContext<'_>) {
        self.activate(step);
    }
}

impl Simulation for MenuSim {
    type Snapshot = MenuSnapshot;

    fn fixed_update(&mut self, step: &StepContext<'_>) {
        if step.app.cursor_capture_requested() {
            step.app.set_cursor_captured(false);
        }

        match self.phase {
            Phase::Splash => {
                self.splash_ticks = self.splash_ticks.saturating_add(1);
                if self.splash_ticks >= self.splash_duration_ticks
                    || step.input.key_pressed(KeyCode::Enter)
                    || step.input.key_pressed(KeyCode::Space)
                    || step.input.mouse_button_pressed(MouseButton::Left)
                {
                    self.phase = Phase::MainMenu;
                    log::info!("Splash → Main Menu");
                }
            }
            Phase::MainMenu => {
                if !self.logged_menu {
                    self.logged_menu = true;
                    log::info!("Main Menu ready (hover / click, or Up/Down + Enter)");
                }
                if step.input.key_pressed(KeyCode::Escape) {
                    self.request_quit(step);
                }
                let binds = self
                    .settings
                    .lock()
                    .map(|s| s.binds.clone())
                    .unwrap_or_default();
                let n = Entry::ALL.len();
                if step.input.key_pressed(binds.key(BindAction::MenuUp))
                    || step.input.key_pressed(binds.key(BindAction::MenuUpAlt))
                {
                    self.selected = (self.selected + n - 1) % n;
                    self.status.clear();
                }
                if step.input.key_pressed(binds.key(BindAction::MenuDown))
                    || step.input.key_pressed(binds.key(BindAction::MenuDownAlt))
                {
                    self.selected = (self.selected + 1) % n;
                    self.status.clear();
                }
                if step.input.key_pressed(binds.key(BindAction::Confirm))
                    || step.input.key_pressed(binds.key(BindAction::ConfirmAlt))
                {
                    self.activate(step);
                }
                self.hover = None;
                self.pressed = step.input.mouse_button_down(MouseButton::Left);
                if let Some((cx, cy)) = step.input.cursor_position() {
                    if let Some(i) = self.hit_main(cx, cy) {
                        self.hover = Some(i);
                        self.selected = i;
                        if step.input.mouse_button_pressed(MouseButton::Left) {
                            self.activate(step);
                        }
                    }
                }
            }
            Phase::Settings => {
                let size = self.surface_size();
                let outcome = if let Ok(mut settings) = self.settings.lock() {
                    self.ui.tick(step, &mut settings, size)
                } else {
                    SettingsUiOutcome::None
                };
                if outcome == SettingsUiOutcome::Back {
                    self.phase = Phase::MainMenu;
                }
            }
        }
    }

    fn snapshot(&self) -> Self::Snapshot {
        let splash_progress = if self.splash_duration_ticks == 0 {
            1.0
        } else {
            (self.splash_ticks as f32 / self.splash_duration_ticks as f32).clamp(0.0, 1.0)
        };
        let committed = self.settings.lock().map(|s| s.clone()).unwrap_or_default();
        let settings = if self.phase == Phase::Settings {
            self.ui.shown(&committed).clone()
        } else {
            committed
        };
        let (hover, pressed) = if self.phase == Phase::Settings {
            (self.ui.hover, self.ui.pressed)
        } else {
            (self.hover, self.pressed)
        };
        MenuSnapshot {
            phase: self.phase,
            selected: self.selected,
            status: self.status.clone(),
            splash_progress,
            hover,
            pressed,
            settings,
            category: self.ui.category,
            settings_row: self.ui.row,
            cursor: self.ui.cursor,
            hover_bind: self.ui.hover_bind,
            listening: self.ui.listening,
            scroll: self.ui.scroll,
        }
    }
}

pub struct MenuRenderer {
    clear: ClearRenderer,
    text: PanelRenderer,
    ui: UiDraw,
    surface_size: Arc<Mutex<(u32, u32)>>,
}

impl MenuRenderer {
    pub fn new(surface: &SurfaceInfo<'_>, surface_size: Arc<Mutex<(u32, u32)>>) -> Self {
        if let Ok(mut guard) = surface_size.lock() {
            *guard = (surface.width.max(1), surface.height.max(1));
        }
        Self {
            clear: ClearRenderer::new(surface),
            text: PanelRenderer::new(surface.device, surface.queue, surface.format),
            ui: UiDraw::new(surface.device, surface.queue, surface.format),
            surface_size,
        }
    }

    fn splash_block(progress: f32) -> TextBlock {
        let bar_filled = ((progress * 20.0).round() as usize).min(20);
        let bar = format!(
            "[{}{}]",
            "#".repeat(bar_filled),
            "-".repeat(20 - bar_filled)
        );
        TextBlock {
            lines: vec![
                TextLine::new("VOXEL-GAME", [0.98, 0.90, 0.55, 1.0]),
                TextLine::new("", [1.0, 1.0, 1.0, 1.0]),
                TextLine::new("Starting...", [0.85, 0.86, 0.80, 1.0]),
                TextLine::new(bar, [0.75, 0.78, 0.55, 1.0]),
                TextLine::new("", [1.0, 1.0, 1.0, 1.0]),
                TextLine::new("Press Enter to skip", [0.55, 0.58, 0.50, 1.0]),
            ],
            scale: 4,
            pad: 32,
            origin: (0, 0),
            centered: true,
            panel_bg: Some([0.06, 0.08, 0.05, 0.78]),
            glyph_mul: 1.0,
            panel_border: None,
        }
    }

    pub fn draw_on_frame<S>(&mut self, frame: &mut Frame<'_, S>, snap: &MenuSnapshot) {
        if let Ok(mut guard) = self.surface_size.lock() {
            *guard = (frame.target.width.max(1), frame.target.height.max(1));
        }
        self.clear.render(frame);
        match snap.phase {
            Phase::Splash => {
                let block = Self::splash_block(snap.splash_progress);
                self.text.encode_text_block(
                    frame.target.queue,
                    frame.target.encoder,
                    frame.target.view,
                    (frame.target.width, frame.target.height),
                    &block,
                );
            }
            Phase::MainMenu | Phase::Settings => {
                self.draw_photo_menu(frame, snap);
            }
        }
    }

    fn draw_photo_menu<S>(&mut self, frame: &mut Frame<'_, S>, snap: &MenuSnapshot) {
        let w = frame.target.width;
        let h = frame.target.height;
        self.ui.begin();
        self.ui.draw_menu_background(w, h);
        self.ui
            .rect(0.0, 0.0, w as f32, h as f32, [0.08, 0.05, 0.02, 0.18]);
        if snap.phase == Phase::MainMenu {
            draw_main_board(&mut self.ui, w, h, snap);
        } else {
            draw_settings_board(&mut self.ui, w, h, snap, false);
        }
        self.ui.encode(
            frame.target.queue,
            frame.target.encoder,
            frame.target.view,
            (w, h),
        );
    }

    pub fn draw_block_on_frame<S>(&mut self, frame: &mut Frame<'_, S>, block: &TextBlock) {
        self.clear.render(frame);
        let target = &mut frame.target;
        self.text.encode_text_block(
            target.queue,
            target.encoder,
            target.view,
            (target.width, target.height),
            block,
        );
    }
}

fn item_color(selected: bool, hover: bool, pressed: bool) -> [f32; 4] {
    if pressed && (selected || hover) {
        [0.72, 0.48, 0.18, 1.0]
    } else if hover || selected {
        [0.99, 0.88, 0.42, 1.0]
    } else {
        [0.96, 0.90, 0.74, 1.0]
    }
}

fn draw_main_board(ui: &mut UiDraw, width: u32, height: u32, snap: &MenuSnapshot) {
    let w = (width as f32 * 0.34).clamp(360.0, 520.0);
    let h = (height as f32 * 0.62).clamp(420.0, 640.0);
    let x = (width as f32 - w) * 0.5;
    let y = (height as f32 - h) * 0.5;
    ui.notice_board(x, y, w, h);
    let title = "VOXEL-GAME";
    let tw = ui.text_width(true, 36.0, title);
    ui.text(
        true,
        36.0,
        x + (w - tw) * 0.5,
        y + 48.0,
        title,
        [0.99, 0.90, 0.55, 1.0],
    );
    let sub = "Farmstead";
    let sw = ui.text_width(false, 18.0, sub);
    ui.text(
        false,
        18.0,
        x + (w - sw) * 0.5,
        y + 96.0,
        sub,
        [0.90, 0.78, 0.52, 1.0],
    );
    for (i, entry) in Entry::ALL.iter().enumerate() {
        let hover = snap.hover == Some(i) || snap.selected == i;
        let color = item_color(snap.selected == i, snap.hover == Some(i), snap.pressed);
        let label = entry.label();
        let lw = ui.text_width(hover, 26.0, label);
        let iy = y + 150.0 + i as f32 * 42.0;
        if hover {
            ui.rect(x + 36.0, iy - 4.0, w - 72.0, 36.0, [0.22, 0.12, 0.06, 0.45]);
        }
        ui.text(hover, 26.0, x + (w - lw) * 0.5, iy, label, color);
    }
    let status = if snap.status.is_empty() {
        "Enter or click to choose"
    } else {
        snap.status.as_str()
    };
    let stw = ui.text_width(false, 15.0, status);
    ui.text(
        false,
        15.0,
        x + (w - stw) * 0.5,
        y + h - 48.0,
        status,
        [0.86, 0.74, 0.52, 1.0],
    );
}

pub fn draw_settings_board(
    ui: &mut UiDraw,
    width: u32,
    height: u32,
    snap: &MenuSnapshot,
    from_pause: bool,
) {
    let (x, y, w, h) = settings_box((width, height));
    ui.notice_board(x, y, w, h);
    ui.rect(
        x + 22.0,
        y + 22.0,
        w - 44.0,
        h - 44.0,
        [0.36, 0.21, 0.10, 0.35],
    );
    ui.text(
        true,
        30.0,
        x + 36.0,
        y + 36.0,
        "Settings",
        [0.99, 0.90, 0.55, 1.0],
    );
    let tabs = crate::settings_ui::TAB_X;
    draw_tab(
        ui,
        x + tabs[0],
        y + 82.0,
        "Video",
        snap.category == SettingsCategory::Video,
        snap.pressed,
    );
    draw_tab(
        ui,
        x + tabs[1],
        y + 82.0,
        "LOD",
        snap.category == SettingsCategory::Lod,
        snap.pressed,
    );
    draw_tab(
        ui,
        x + tabs[2],
        y + 82.0,
        "Audio",
        snap.category == SettingsCategory::Audio,
        snap.pressed,
    );
    draw_tab(
        ui,
        x + tabs[3],
        y + 82.0,
        "Controls (Mouse&Keyboard)",
        snap.category == SettingsCategory::Controls,
        snap.pressed,
    );
    match snap.category {
        SettingsCategory::Video => draw_value_rows(
            ui,
            (width, height),
            snap,
            video_labels(&snap.settings),
            y + 130.0,
            crate::settings_ui::row_height(SettingsCategory::Video),
            0.0,
        ),
        SettingsCategory::Lod => {
            ui.text(
                false,
                15.0,
                x + 40.0,
                y + 118.0,
                "Compare looks and FPS (F3). The tint shows the LOD of each pixel.",
                [0.86, 0.74, 0.52, 1.0],
            );
            draw_value_rows(
                ui,
                (width, height),
                snap,
                lod_labels(&snap.settings),
                y + 150.0,
                crate::settings_ui::row_height(SettingsCategory::Lod),
                0.0,
            );
        }
        SettingsCategory::Audio => {
            ui.text(
                false,
                15.0,
                x + 40.0,
                y + 118.0,
                "Audio is not playing yet. Levels are saved.",
                [0.86, 0.74, 0.52, 1.0],
            );
            draw_value_rows(
                ui,
                (width, height),
                snap,
                audio_labels(&snap.settings),
                y + 150.0,
                40.0,
                0.0,
            );
        }
        SettingsCategory::Controls => {
            ui.text(
                false,
                14.0,
                x + 40.0,
                y + 110.0,
                "Look uses the mouse. Click a key to rebind it.",
                [0.86, 0.74, 0.52, 1.0],
            );
            draw_controls_rows(ui, (width, height), snap);
        }
    }
    let hint = if from_pause {
        "Esc returns to pause"
    } else {
        "Esc returns to the main menu"
    };
    ui.text(
        false,
        14.0,
        x + 36.0,
        y + h - 42.0,
        hint,
        [0.86, 0.74, 0.52, 1.0],
    );
    draw_bind_chrome(ui, width, height, snap);
}

fn draw_tab(ui: &mut UiDraw, x: f32, y: f32, label: &str, on: bool, pressed: bool) {
    let color = item_color(on, on, pressed && on);
    if on {
        let tw = ui.text_width(true, 18.0, label);
        ui.rect(x - 6.0, y - 4.0, tw + 12.0, 26.0, [0.22, 0.12, 0.06, 0.45]);
    }
    ui.text(on, 18.0, x, y, label, color);
}

fn draw_value_rows(
    ui: &mut UiDraw,
    surface: (u32, u32),
    snap: &MenuSnapshot,
    rows: Vec<(String, String)>,
    top: f32,
    row_h: f32,
    _scroll: f32,
) {
    let (x, _y, w, _h) = settings_box(surface);
    for (i, (label, value)) in rows.iter().enumerate() {
        let iy = top + i as f32 * row_h;
        let selected = snap.settings_row == i;
        let hover = snap.hover == Some(i);
        if selected || hover {
            ui.rect(
                x + 28.0,
                iy - 4.0,
                w - 56.0,
                row_h - 6.0,
                [0.22, 0.12, 0.06, 0.40],
            );
        }
        let color = item_color(selected, hover, snap.pressed);
        ui.text(selected || hover, 20.0, x + 40.0, iy, label, color);
        if let Some(frac) = slider_fraction(snap.category, i, &snap.settings) {
            if let Some((sx, sy, sw)) = slider_track(surface, snap.category, i) {
                ui.rect(sx, sy + 8.0, sw, 8.0, [0.18, 0.10, 0.05, 0.9]);
                ui.rect(sx, sy + 8.0, sw * frac, 8.0, [0.78, 0.58, 0.28, 0.95]);
                ui.rect(sx + sw * frac - 5.0, sy + 4.0, 10.0, 16.0, color);
            }
        }
        if !value.is_empty() {
            let vw = ui.text_width(false, 20.0, value);
            ui.text(false, 20.0, x + w - 48.0 - vw, iy, value, color);
        }
    }
}

fn draw_controls_rows(ui: &mut UiDraw, surface: (u32, u32), snap: &MenuSnapshot) {
    let (_, by, _, bh) = settings_box(surface);
    let visible_top = by + 124.0;
    let visible_bottom = by + bh - 52.0;
    let mut rows: Vec<(String, String)> = BindAction::ALL
        .iter()
        .map(|action| {
            (
                action.label().to_string(),
                key_label(snap.settings.binds.key(*action)),
            )
        })
        .collect();
    rows.push(("Look".into(), "Mouse".into()));
    rows.push((
        "Mouse Sensitivity".into(),
        format!("{:.1}", snap.settings.mouse_sensitivity),
    ));
    rows.push(("Back".into(), String::new()));

    for (i, (label, value)) in rows.iter().enumerate() {
        let Some((rx, ry, rw, rh)) = controls_row_rect(surface, i, snap.scroll) else {
            continue;
        };
        if ry + rh < visible_top || ry > visible_bottom {
            continue;
        }
        let selected = snap.settings_row == i;
        let hover = snap.hover == Some(i);
        let listening = snap.listening == BindAction::ALL.get(i).copied();
        ui.rect(rx, ry + 1.0, rw, rh - 2.0, [0.24, 0.14, 0.07, 0.28]);
        if selected || hover || listening {
            ui.rect(rx, ry + 1.0, rw, rh - 2.0, [0.18, 0.10, 0.05, 0.55]);
            ui.rect(rx, ry + 1.0, 3.0, rh - 2.0, [0.86, 0.66, 0.32, 0.95]);
        }
        let color = item_color(selected || listening, hover, snap.pressed && hover);
        let text_size = 16.0;
        let label_y = ry + (rh - text_size) * 0.5;
        if i + 1 == rows.len() {
            let lw = ui.text_width(true, 18.0, label);
            ui.text(
                true,
                18.0,
                rx + (rw - lw) * 0.5,
                ry + (rh - 18.0) * 0.5,
                label,
                color,
            );
            continue;
        }
        ui.text(
            selected || hover,
            text_size,
            rx + 12.0,
            label_y,
            label,
            color,
        );
        if i == controls_sensitivity_row() {
            if let Some(frac) = slider_fraction(snap.category, i, &snap.settings)
                && let Some((sx, _, sw)) = slider_track(surface, snap.category, i)
            {
                let track_y = ry + rh * 0.5 - 3.0;
                ui.rect(sx, track_y, sw, 6.0, [0.16, 0.09, 0.04, 0.95]);
                ui.rect(sx, track_y - 4.0, 2.0, 14.0, [0.72, 0.54, 0.30, 0.8]);
                ui.rect(
                    sx + sw - 2.0,
                    track_y - 4.0,
                    2.0,
                    14.0,
                    [0.72, 0.54, 0.30, 0.8],
                );
                let mid = sx + sw * ((1.0 - -3.0) / 6.0);
                ui.rect(
                    mid - 1.0,
                    track_y - 5.0,
                    2.0,
                    16.0,
                    [0.94, 0.84, 0.55, 0.95],
                );
                ui.rect(sx, track_y, sw * frac, 6.0, [0.80, 0.60, 0.30, 0.98]);
                ui.rect(sx + sw * frac - 6.0, ry + rh * 0.5 - 8.0, 12.0, 16.0, color);
            }
            let vw = ui.text_width(false, text_size, value);
            ui.text(false, text_size, rx + rw - 12.0 - vw, label_y, value, color);
            continue;
        }
        if let Some((cx, cy, cw, ch)) = controls_chip_rect(surface, i, snap.scroll) {
            let chip = if listening {
                [0.46, 0.30, 0.12, 0.98]
            } else if hover && snap.hover_bind.is_some() {
                [0.34, 0.21, 0.09, 0.96]
            } else {
                [0.18, 0.10, 0.05, 0.92]
            };
            ui.rect(cx, cy, cw, ch, chip);
            ui.rect(cx, cy, cw, 1.0, [0.62, 0.44, 0.22, 0.55]);
            let vw = ui.text_width(true, 14.0, value);
            ui.text(
                true,
                14.0,
                cx + (cw - vw) * 0.5,
                cy + (ch - 14.0) * 0.5,
                value,
                [0.98, 0.90, 0.68, 1.0],
            );
        }
        let _ = controls_look_row;
    }
}

fn draw_bind_chrome(ui: &mut UiDraw, width: u32, height: u32, snap: &MenuSnapshot) {
    if snap.listening.is_some() {
        ui.rect(
            0.0,
            0.0,
            width as f32,
            height as f32,
            [0.02, 0.01, 0.01, 0.62],
        );
        let line1 = "Please press any key on your keyboard";
        let line2 = "(Press ESC to Cancel)";
        let size1 = 28.0;
        let size2 = 20.0;
        let gap = 14.0;
        let (l1, t1, r1, b1) = ui.text_ink(true, size1, line1);
        let (l2, t2, r2, b2) = ui.text_ink(false, size2, line2);
        let ink_h1 = b1 - t1;
        let ink_h2 = b2 - t2;
        let block_h = ink_h1 + gap + ink_h2;
        let block_top = (height as f32 - block_h) * 0.5;
        let x1 = (width as f32 - (r1 - l1)) * 0.5 - l1;
        let x2 = (width as f32 - (r2 - l2)) * 0.5 - l2;
        let y1 = block_top - t1;
        let y2 = block_top + ink_h1 + gap - t2;
        ui.text(true, size1, x1, y1, line1, [0.98, 0.92, 0.78, 1.0]);
        ui.text(false, size2, x2, y2, line2, [0.90, 0.78, 0.55, 1.0]);
        return;
    }
    if snap.hover_bind.is_some()
        && let Some((cx, cy)) = snap.cursor
    {
        let tip = "press LMB to change it";
        let size = 14.0;
        let (left, top, right, bottom) = ui.text_ink(false, size, tip);
        let tw = right - left;
        let th = bottom - top;
        let pad_x = 10.0;
        let pad_y = 6.0;
        let box_w = tw + pad_x * 2.0;
        let box_h = th + pad_y * 2.0;
        let mut bx = cx + 16.0;
        let mut by = cy + 18.0;
        if bx + box_w > width as f32 - 8.0 {
            bx = cx - box_w - 12.0;
        }
        if by + box_h > height as f32 - 8.0 {
            by = cy - box_h - 12.0;
        }
        bx = bx.max(8.0);
        by = by.max(8.0);
        ui.rect(bx + 2.0, by + 3.0, box_w, box_h, [0.02, 0.01, 0.01, 0.45]);
        ui.rect(bx, by, box_w, box_h, [0.12, 0.07, 0.03, 0.96]);
        ui.rect(bx, by, box_w, 1.0, [0.72, 0.52, 0.26, 0.7]);
        ui.text(
            false,
            size,
            bx + pad_x - left,
            by + pad_y - top,
            tip,
            [0.98, 0.92, 0.76, 1.0],
        );
    }
}

fn video_labels(settings: &GameSettings) -> Vec<(String, String)> {
    let fps = if settings.max_fps == 0 {
        "Unlimited".into()
    } else {
        format!("{}", settings.max_fps)
    };
    vec![
        ("VSync".into(), on_off(settings.vsync)),
        ("Fullscreen".into(), on_off(settings.fullscreen)),
        ("FOV".into(), format!("{:.0}°", settings.fov)),
        (
            "Render Distance".into(),
            format!("{:.0}%", settings.render_distance * 100.0),
        ),
        (
            "LOD Distance".into(),
            format!("{:.0}%", settings.lod_distance * 100.0),
        ),
        ("Max FPS".into(), fps),
        (
            "Shadow Distance".into(),
            format!("{:.0}%", settings.shadow_distance * 100.0),
        ),
        (
            "HQ close shadow render distance".into(),
            if settings.hq_close_shadow == 0 {
                "Off".into()
            } else {
                format!("{}", settings.hq_close_shadow)
            },
        ),
        (
            "Shadows".into(),
            settings.shadow_technique().label().to_string(),
        ),
        ("Shadow Quality".into(), settings.shadow_quality.clone()),
        ("Performance Overlay".into(), on_off(settings.show_overlay)),
        (
            "Render Scale".into(),
            format!("{:.0}%", settings.render_scale * 100.0),
        ),
        ("Compass".into(), on_off(settings.show_compass)),
        ("Lens FX".into(), on_off(settings.lens_fx)),
        ("Vignette".into(), on_off(settings.vignette)),
        ("God Rays".into(), on_off(settings.god_rays)),
        ("Back".into(), String::new()),
    ]
}

fn lod_labels(settings: &GameSettings) -> Vec<(String, String)> {
    vec![
        (
            "Far Brick LOD (8× boxes)".into(),
            on_off(settings.far_brick_lod),
        ),
        (
            "Far Field Proxy (fields as one surface)".into(),
            on_off(settings.field_proxy),
        ),
        (
            "Far LOD Distance".into(),
            format!("{:.0}%", settings.far_lod_distance * 100.0),
        ),
        ("LOD Debug Tint".into(), on_off(settings.lod_debug_tint)),
        ("Back".into(), String::new()),
    ]
}

fn audio_labels(settings: &GameSettings) -> Vec<(String, String)> {
    vec![
        ("Master Volume".into(), pct(settings.master_volume)),
        ("Music Volume".into(), pct(settings.music_volume)),
        ("Effects Volume".into(), pct(settings.sfx_volume)),
        ("Ambient Volume".into(), pct(settings.ambient_volume)),
        ("Back".into(), String::new()),
    ]
}

fn on_off(v: bool) -> String {
    if v { "On".into() } else { "Off".into() }
}

fn pct(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

impl Renderer<MenuSnapshot> for MenuRenderer {
    fn resize(&mut self, surface: &SurfaceInfo<'_>) {
        if let Ok(mut guard) = self.surface_size.lock() {
            *guard = (surface.width.max(1), surface.height.max(1));
        }
    }

    fn render(&mut self, frame: &mut Frame<'_, MenuSnapshot>) {
        let snap = frame.sim.current.as_ref().clone();
        self.draw_on_frame(frame, &snap);
    }
}

/// Shared settings painter used by pause.
pub fn draw_pause_overlay(
    ui: &mut UiDraw,
    width: u32,
    height: u32,
    selected: usize,
    hover: Option<usize>,
    pressed: bool,
    settings_open: Option<&MenuSnapshot>,
) {
    ui.rect(0.0, 0.0, width as f32, height as f32, [0.0, 0.0, 0.0, 0.30]);
    if let Some(snap) = settings_open {
        draw_settings_board(ui, width, height, snap, true);
        return;
    }
    let w = 380.0;
    let h = 340.0;
    let x = (width as f32 - w) * 0.5;
    let y = (height as f32 - h) * 0.5;
    ui.notice_board(x, y, w, h);
    let title = "Paused";
    let tw = ui.text_width(true, 30.0, title);
    ui.text(
        true,
        30.0,
        x + (w - tw) * 0.5,
        y + 40.0,
        title,
        [0.99, 0.90, 0.55, 1.0],
    );
    const ITEMS: [&str; 4] = ["Resume", "Settings", "Main Menu", "Quit"];
    for (i, label) in ITEMS.iter().enumerate() {
        let iy = y + 110.0 + i as f32 * 46.0;
        let is_hover = hover == Some(i) || selected == i;
        if is_hover {
            ui.rect(x + 32.0, iy - 6.0, w - 64.0, 38.0, [0.22, 0.12, 0.06, 0.45]);
        }
        let color = item_color(selected == i, hover == Some(i), pressed);
        let lw = ui.text_width(is_hover, 24.0, label);
        ui.text(is_hover, 24.0, x + (w - lw) * 0.5, iy, label, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_engine::app::{AppHandle, StepContext};
    use voxel_engine::input::InputState;
    use voxel_engine::threads::Workers;

    #[test]
    fn entry_labels_are_english_menu_contract() {
        assert_eq!(Entry::NewGame.label(), "New Game");
        assert_eq!(Entry::Continue.label(), "Continue");
        assert_eq!(Entry::LoadSave.label(), "Load Save");
        assert_eq!(Entry::Multiplayer.label(), "Multiplayer");
        assert_eq!(Entry::Settings.label(), "Settings");
        assert_eq!(Entry::Quit.label(), "Quit");
    }

    #[test]
    fn play_actions_enter_play_quit_does_not() {
        assert!(MenuAction::NewGame.enters_play());
        assert!(MenuAction::Continue.enters_play());
        assert!(!MenuAction::Quit.enters_play());
    }

    #[test]
    fn continue_and_new_game_do_not_request_event_loop_exit() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        let input = InputState::default();
        let step = StepContext {
            dt: 1.0 / 60.0,
            tick: 0,
            input: &input,
            app: &app,
            workers: &workers,
        };

        let play = Arc::new(Mutex::new(None));
        let size = Arc::new(Mutex::new((800, 600)));
        let settings = Arc::new(Mutex::new(GameSettings::default()));
        let mut menu = MenuSim::new(true, Arc::clone(&play), size, settings, MenuShot::Main);

        menu.select_for_test(0);
        menu.activate_for_test(&step);
        assert!(!app.exit_requested());
        assert_eq!(*play.lock().unwrap(), Some(MenuAction::NewGame));

        *play.lock().unwrap() = None;
        menu.select_for_test(1);
        menu.activate_for_test(&step);
        assert!(!app.exit_requested());
        assert_eq!(*play.lock().unwrap(), Some(MenuAction::Continue));

        menu.select_for_test(5);
        menu.activate_for_test(&step);
        assert!(app.exit_requested());

        let _ = workers.shutdown();
    }

    #[test]
    fn settings_from_menu_is_not_a_stub() {
        let play = Arc::new(Mutex::new(None));
        let size = Arc::new(Mutex::new((800, 600)));
        let settings = Arc::new(Mutex::new(GameSettings::default()));
        let mut menu = MenuSim::new(true, play, size, settings, MenuShot::Main);
        menu.select_for_test(4);
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        let input = InputState::default();
        let step = StepContext {
            dt: 1.0 / 60.0,
            tick: 0,
            input: &input,
            app: &app,
            workers: &workers,
        };
        menu.activate_for_test(&step);
        assert_eq!(menu.phase, Phase::Settings);
        let _ = workers.shutdown();
    }
}
