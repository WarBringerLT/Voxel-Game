//! In-process splash → Main Menu shell.
//!
//! English UI. New Game / Continue request play. Settings open a real
//! category panel. Escape on the main menu still quits.

use std::sync::{Arc, Mutex};

use voxel_engine::app::{ClearRenderer, Frame, Renderer, Simulation, StepContext, SurfaceInfo};
use voxel_engine::input::{KeyCode, MouseButton};

use crate::changelog_ui::{ChangelogOutcome, ChangelogUi, ChangelogView};
use crate::loading::LoadingSnapshot;
use crate::settings::{BindAction, GameSettings, SettingsCategory, key_label};
use crate::settings_ui::{
    PAD_ACTIONS, SettingsUi, SettingsUiOutcome, controls_chip_rect, controls_look_row,
    controls_row_rect, controls_sensitivity_row, settings_box, slider_fraction, slider_track,
};
use crate::theme::{self, Icon, State};
use crate::ui_draw::UiDraw;
use crate::version;

/// What the menu asks the boot session to do.
///
/// Contract shared by the menu (UI), the boot session and loading
/// (`AI/MENUS_MP_PLAN.md`). `host: true` opens the world to other players
/// (embedded host listener) as soon as play starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    #[allow(dead_code)]
    Quit,
    /// New world in a fresh save slot (character select first).
    NewGame { host: bool },
    /// Most recently played save slot.
    Continue { host: bool },
    /// A specific save slot picked in the Load Save panel.
    LoadSlot { slot: u32, host: bool },
    /// Join another player's game or a server (invite code or IP + port).
    Join { addr: std::net::SocketAddrV4 },
}

impl MenuAction {
    pub const fn enters_play(self) -> bool {
        !matches!(self, Self::Quit)
    }

    /// A brand-new world (new seed, new slot).
    pub const fn is_new_world(self) -> bool {
        matches!(self, Self::NewGame { .. })
    }

    /// Loads an existing save slot (Continue or Load Save).
    pub const fn loads_save(self) -> bool {
        matches!(self, Self::Continue { .. } | Self::LoadSlot { .. })
    }

    /// Opens the world to other players once play starts.
    pub const fn hosts(self) -> bool {
        matches!(
            self,
            Self::NewGame { host: true }
                | Self::Continue { host: true }
                | Self::LoadSlot { host: true, .. }
        )
    }

    /// Joins a remote host; nothing is read from or written to a save slot.
    pub const fn is_join(self) -> bool {
        matches!(self, Self::Join { .. })
    }
}

/// Forced screen for unattended menu captures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MenuShot {
    #[default]
    Main,
    SettingsVideo,
    SettingsEffects,
    SettingsLod,
    SettingsAudio,
    SettingsControls,
    SettingsRebind,
    Changelog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Splash,
    MainMenu,
    Settings,
    Changelog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    NewGame,
    Continue,
    LoadSave,
    Multiplayer,
    Settings,
    Changelog,
    Quit,
}

impl Entry {
    const ALL: [Entry; 7] = [
        Entry::NewGame,
        Entry::Continue,
        Entry::LoadSave,
        Entry::Multiplayer,
        Entry::Settings,
        Entry::Changelog,
        Entry::Quit,
    ];

    fn label(self) -> &'static str {
        match self {
            Entry::NewGame => "New Game",
            Entry::Continue => "Continue",
            Entry::LoadSave => "Load Save",
            Entry::Multiplayer => "Multiplayer",
            Entry::Settings => "Settings",
            Entry::Changelog => "Changelog",
            Entry::Quit => "Quit",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Entry::NewGame => Icon::Plus,
            Entry::Continue => Icon::Play,
            Entry::LoadSave => Icon::Disk,
            Entry::Multiplayer => Icon::People,
            Entry::Settings => Icon::Gear,
            Entry::Changelog => Icon::Scroll,
            Entry::Quit => Icon::Power,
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
    pub(crate) wheel_devices: Vec<voxel_input::wheel::WheelState>,
    pub(crate) wheel_capture: Option<usize>,
    pub(crate) wheel_button_capture: Option<voxel_input::PadButton>,
    pub(crate) pad_capture: Option<voxel_input::PadButton>,
    pub(crate) calibration_step: Option<voxel_input::calibration::CalibrationStep>,
    pub(crate) changelog: ChangelogView,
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
            wheel_devices: ui.wheel_devices.clone(),
            wheel_capture: ui.capturing_axis,
            wheel_button_capture: ui.capturing_button,
            pad_capture: ui.capturing_pad,
            calibration_step: ui.calibration.as_ref().map(|w| w.step()),
            changelog: ChangelogView {
                releases: Vec::new(),
                scroll: 0.0,
                selected: 0,
                expanded: Vec::new(),
                hover: None,
                pressed: false,
                cursor: None,
                has_more: false,
                total: 0,
                error: None,
            },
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
    changelog: ChangelogUi,
    /// True once the changelog auto-popped this session, so it never
    /// interrupts the player twice (closing also acknowledges the build).
    changelog_popup_done: bool,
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
            MenuShot::SettingsEffects => (Phase::Settings, SettingsCategory::Effects),
            MenuShot::SettingsLod => (Phase::Settings, SettingsCategory::Lod),
            MenuShot::SettingsAudio => (Phase::Settings, SettingsCategory::Audio),
            MenuShot::SettingsControls | MenuShot::SettingsRebind => {
                (Phase::Settings, SettingsCategory::Controls)
            }
            MenuShot::Changelog => (Phase::Changelog, SettingsCategory::Video),
        };
        let mut ui = SettingsUi::default();
        if let Ok(guard) = settings.lock() {
            ui.open(category, &guard);
        }
        if shot == MenuShot::SettingsRebind {
            ui.listening = Some(BindAction::MoveForward);
        }
        let mut sim = Self {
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
            changelog: ChangelogUi::new(),
            // A forced changelog shot is the popup itself; it must not
            // auto-open again after being closed.
            changelog_popup_done: shot == MenuShot::Changelog,
            hover: None,
            pressed: false,
        };
        // A skipped splash lands straight on the main menu, which is where
        // the changelog auto-opens for a first run of a new build.
        if sim.phase == Phase::MainMenu {
            sim.maybe_auto_popup();
        }
        sim
    }

    /// Opens the changelog once per session when the player has not yet
    /// acknowledged the current build.
    fn maybe_auto_popup(&mut self) {
        if !self.changelog_popup_done && version::needs_changelog() {
            self.changelog_popup_done = true;
            self.changelog.open();
            self.phase = Phase::Changelog;
            log::info!(
                "Main Menu: changelog auto-open (build {} unacknowledged)",
                version::BUILD
            );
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
                self.request_play(MenuAction::NewGame { host: false });
            }
            Entry::Continue => {
                log::info!("Main Menu: Continue stub → walkable test build");
                self.request_play(MenuAction::Continue { host: false });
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
            Entry::Changelog => {
                self.phase = Phase::Changelog;
                self.changelog.open();
                self.status.clear();
                log::info!("Main Menu: Changelog");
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
        // Seven entries at 42 px pitch need 464 px before the status line
        // would overlap the last button.
        let h = (height as f32 * 0.62).clamp(464.0, 640.0);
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

    /// Contract (`AI/MENUS_MP_PLAN.md`): shows an error popup over the
    /// menu (e.g. a failed join or a vanished save).
    #[allow(dead_code)]
    pub fn show_error(&mut self, message: impl Into<String>) {
        self.status = message.into();
    }

    /// Contract: `Some(text)` shows the "Connecting…" overlay with a
    /// Cancel button while a join runs; `None` hides it.
    #[allow(dead_code)]
    pub fn set_connecting(&mut self, label: Option<String>) {
        let _ = label;
    }

    /// Contract: true once after the player pressed Cancel on the
    /// connecting overlay.
    #[allow(dead_code)]
    pub fn take_cancel_join(&mut self) -> bool {
        false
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
                    self.maybe_auto_popup();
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
            Phase::Changelog => {
                let size = self.surface_size();
                match self.changelog.tick(step, size) {
                    ChangelogOutcome::None => {}
                    ChangelogOutcome::Close => {
                        // Closing records the build as seen, so the panel
                        // only auto-opens again on the next build.
                        version::write_acknowledged();
                        self.phase = Phase::MainMenu;
                        log::info!("Changelog closed (build acknowledged)");
                    }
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
            wheel_devices: self.ui.wheel_devices.clone(),
            wheel_capture: self.ui.capturing_axis,
            wheel_button_capture: self.ui.capturing_button,
            pad_capture: self.ui.capturing_pad,
            calibration_step: self.ui.calibration.as_ref().map(|w| w.step()),
            changelog: self.changelog.view(),
        }
    }
}

pub struct MenuRenderer {
    clear: ClearRenderer,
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
            ui: UiDraw::new(surface.device, surface.queue, surface.format),
            surface_size,
        }
    }

    pub fn draw_on_frame<S>(&mut self, frame: &mut Frame<'_, S>, snap: &MenuSnapshot) {
        if let Ok(mut guard) = self.surface_size.lock() {
            *guard = (frame.target.width.max(1), frame.target.height.max(1));
        }
        self.clear.render(frame);
        match snap.phase {
            Phase::Splash => {
                let size = (frame.target.width, frame.target.height);
                self.ui.begin();
                self.ui.draw_menu_background_tinted(size.0, size.1, 0.6);
                draw_splash(&mut self.ui, size.0, size.1, snap.splash_progress);
                self.ui.encode(
                    frame.target.queue,
                    frame.target.encoder,
                    frame.target.view,
                    size,
                );
            }
            Phase::MainMenu | Phase::Settings | Phase::Changelog => {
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
            .rect(0.0, 0.0, w as f32, h as f32, [0.0, 0.006, 0.008, 0.25]);
        match snap.phase {
            Phase::MainMenu => draw_main_board(&mut self.ui, w, h, snap),
            Phase::Changelog => {
                // The changelog is a popup over the main menu board.
                draw_main_board(&mut self.ui, w, h, snap);
                theme::scrim(&mut self.ui, (w, h), 0.55);
                crate::changelog_ui::draw_changelog(&mut self.ui, w, h, &snap.changelog);
            }
            Phase::Settings => draw_settings_board(&mut self.ui, w, h, snap, false),
            Phase::Splash => {}
        }
        self.ui.encode(
            frame.target.queue,
            frame.target.encoder,
            frame.target.view,
            (w, h),
        );
    }

    pub fn draw_loading_on_frame<S>(
        &mut self,
        frame: &mut Frame<'_, S>,
        loading: &LoadingSnapshot,
    ) {
        self.clear.render(frame);
        let size = (frame.target.width, frame.target.height);
        self.ui.begin();
        self.ui.draw_menu_background_tinted(size.0, size.1, 0.6);
        loading.draw(&mut self.ui, size.0, size.1);
        self.ui.encode(
            frame.target.queue,
            frame.target.encoder,
            frame.target.view,
            size,
        );
    }
}

fn draw_splash(ui: &mut UiDraw, width: u32, height: u32, progress: f32) {
    let w = 440.0f32.min(width as f32 - 32.0);
    let h = 190.0;
    let x = (width as f32 - w) * 0.5;
    let y = (height as f32 - h) * 0.5;
    theme::panel(ui, (x, y, w, h), 1.0);
    theme::header(ui, (x, y, w, h), 1.0, 66.0, Icon::Wheat, "VOXEL-GAME");
    let mid = x + w * 0.5;
    theme::text_center(ui, false, 18.0, [mid, y + 96.0], "Starting…", theme::INK);
    let bar = (x + 32.0, y + 118.0, w - 64.0, 14.0);
    theme::progress(ui, bar, progress, theme::GOOD, None);
    let skip = "Press Enter to skip";
    theme::text_center(ui, false, 13.0, [mid, y + 164.0], skip, theme::MUTED);
}

fn item_color(selected: bool, hover: bool, pressed: bool) -> [f32; 4] {
    State {
        selected,
        hover,
        pressed,
    }
    .ink()
}

fn draw_main_board(ui: &mut UiDraw, width: u32, height: u32, snap: &MenuSnapshot) {
    let w = (width as f32 * 0.34).clamp(360.0, 520.0);
    // Must match `MenuSim::board_layout` (hit tests use the same numbers).
    let h = (height as f32 * 0.62).clamp(464.0, 640.0);
    let x = (width as f32 - w) * 0.5;
    let y = (height as f32 - h) * 0.5;
    ui.notice_board(x, y, w, h);
    theme::accent(ui, (x, y, w, h), 1.0, theme::GOLD);
    let title = "VOXEL-GAME";
    let tw = ui.text_width(true, 36.0, title);
    let mid = x + w * 0.5;
    theme::text_center(ui, true, 36.0, [mid, y + 72.0], title, theme::GOLD);
    for side in [-1.0, 1.0] {
        let at = [mid + side * (tw * 0.5 + 28.0), y + 72.0];
        theme::icon(ui, Icon::Wheat, at, 38.0);
    }
    theme::text_center(ui, false, 18.0, [mid, y + 112.0], "Farmstead", theme::MUTED);
    for (i, entry) in Entry::ALL.iter().enumerate() {
        let state = State {
            selected: snap.selected == i,
            hover: snap.hover == Some(i),
            pressed: snap.pressed,
        };
        let iy = y + 150.0 + i as f32 * 42.0;
        let r = (x + 36.0, iy - 2.0, w - 72.0, 37.0);
        theme::button(ui, r, 1.0, Some(entry.icon()), entry.label(), 22.0, state);
    }
    let status = if snap.status.is_empty() {
        "Enter or click to choose"
    } else {
        snap.status.as_str()
    };
    theme::text_center(ui, false, 14.0, [mid, y + h - 13.0], status, theme::MUTED);
    theme::text_right(
        ui,
        false,
        13.0,
        width as f32 - 18.0,
        height as f32 - 18.0,
        &version::version_line(),
        theme::MUTED,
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
    theme::header(ui, (x, y, w, h), 1.0, 60.0, Icon::Gear, "Settings");
    let tabs = crate::settings_ui::TAB_X;
    draw_tab(
        ui,
        x + tabs[0],
        y + 82.0,
        "Video",
        snap.category == SettingsCategory::Video,
        snap.pressed,
    );
    let others = [
        ("Effects", SettingsCategory::Effects),
        ("LOD", SettingsCategory::Lod),
        ("Audio", SettingsCategory::Audio),
        ("Controls", SettingsCategory::Controls),
        ("Controller", SettingsCategory::Controller),
        ("Steering Wheel", SettingsCategory::SteeringWheel),
    ];
    for (i, (label, category)) in others.into_iter().enumerate() {
        draw_tab(
            ui,
            x + tabs[i + 1],
            y + 82.0,
            label,
            snap.category == category,
            snap.pressed,
        );
    }
    match snap.category {
        SettingsCategory::Video => {
            draw_value_rows(
                ui,
                (width, height),
                snap,
                video_labels(&snap.settings),
                y + 130.0,
                crate::settings_ui::row_height(SettingsCategory::Video),
                snap.scroll,
            );
            let row = snap.hover.unwrap_or(snap.settings_row);
            if let Some(hint) = crate::settings_ui::video_hint(row) {
                draw_row_hint(ui, (x, y, w, h), hint, from_pause);
            }
        }
        SettingsCategory::Effects => draw_value_rows(
            ui,
            (width, height),
            snap,
            effect_labels(&snap.settings),
            y + 130.0,
            crate::settings_ui::row_height(SettingsCategory::Effects),
            0.0,
        ),
        SettingsCategory::Lod => {
            ui.text(
                false,
                15.0,
                x + 40.0,
                y + 118.0,
                "Compare looks and FPS (F3). The tint shows the LOD of each pixel.",
                theme::MUTED,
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
                theme::MUTED,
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
                theme::MUTED,
            );
            draw_controls_rows(ui, (width, height), snap);
        }
        SettingsCategory::Controller => {
            ui.text(
                false,
                15.0,
                x + 40.0,
                y + 118.0,
                "Windows gamepad: left stick move / steer, right stick look; LT brake, RT gas. Click an action to rebind its button.",
                theme::MUTED,
            );
            let mut rows = vec![(
                "Stick sensitivity".into(),
                format!("{:.1}x", snap.settings.controller_sensitivity),
            )];
            rows.extend(PAD_ACTIONS.iter().map(|(label, action)| {
                let button = snap
                    .settings
                    .pad_bindings
                    .iter()
                    .find(|binding| binding.action == *action)
                    .map(|binding| pad_button_name(binding.button));
                (
                    label.to_string(),
                    if snap.pad_capture == Some(*action) {
                        "Press button (Esc cancels)".into()
                    } else {
                        button.unwrap_or_else(|| "Click to bind".into())
                    },
                )
            }));
            rows.push(("Back".into(), String::new()));
            draw_value_rows(
                ui,
                (width, height),
                snap,
                rows,
                y + 150.0,
                28.0,
                snap.scroll,
            );
        }
        SettingsCategory::SteeringWheel => {
            let s = &snap.settings.wheel;
            let selected = snap
                .wheel_devices
                .iter()
                .find(|w| s.selected_device.as_deref().is_none_or(|id| id == w.id));
            let axis = |row: usize, bound: Option<u8>| {
                if snap.wheel_capture == Some(row) {
                    return "Move control now (Esc cancels)".into();
                }
                bound
                    .and_then(|i| {
                        selected.and_then(|w| {
                            w.axis(Some(i)).map(|v| {
                                format!(
                                    "{}  {:.0}%",
                                    voxel_input::wheel::AXIS_NAMES[usize::from(i)],
                                    v * 100.0
                                )
                            })
                        })
                    })
                    .unwrap_or_else(|| "Click to bind".into())
            };
            let on_off = |b: bool| if b { "On" } else { "Off" }.to_string();
            ui.text(
                false,
                14.0,
                x + 40.0,
                y + 118.0,
                &selected.map_or_else(
                    || "No DirectInput wheel detected. Gearbox remains inactive.".into(),
                    |w| {
                        format!(
                            "Buttons: {:?}  |  POVs: {:?}",
                            w.buttons.iter().take(4).collect::<Vec<_>>(),
                            w.povs
                        )
                    },
                ),
                theme::MUTED,
            );
            if let Some(wheel) = selected {
                let readings = voxel_input::wheel::AXIS_NAMES
                    .iter()
                    .enumerate()
                    .filter_map(|(i, name)| {
                        wheel.axes[i].map(|v| format!("{name}:{:.0}%", v * 100.0))
                    })
                    .collect::<Vec<_>>();
                ui.text(
                    false,
                    13.0,
                    x + 40.0,
                    y + 135.0,
                    &readings.join("  "),
                    theme::MUTED,
                );
            }
            let mut rows = vec![
                (
                    "Device (click to change)".into(),
                    selected.map_or_else(|| "No wheel detected".into(), |w| w.name.clone()),
                ),
                ("Steering axis".into(), axis(1, s.steering_axis)),
                ("Accelerator axis".into(), axis(2, s.accelerator_axis)),
                ("Brake axis".into(), axis(3, s.brake_axis)),
                (
                    "Clutch axis (H-shifter only)".into(),
                    axis(4, s.clutch_axis),
                ),
                (
                    "Accelerator full travel".into(),
                    format!("{:.0}%", s.accelerator.range_pct),
                ),
                (
                    "Accelerator invert".into(),
                    s.accelerator.invert.to_string(),
                ),
                (
                    "Accelerator deadzone".into(),
                    format!("{:.0}%", s.accelerator.rest_deadzone * 100.0),
                ),
                (
                    "Brake full travel".into(),
                    format!("{:.0}%", s.brake.range_pct),
                ),
                ("Brake invert".into(), s.brake.invert.to_string()),
                (
                    "Brake deadzone".into(),
                    format!("{:.0}%", s.brake.rest_deadzone * 100.0),
                ),
                (
                    "Clutch full travel".into(),
                    format!("{:.0}%", s.clutch.range_pct),
                ),
                ("Clutch invert".into(), s.clutch.invert.to_string()),
                (
                    "Clutch deadzone".into(),
                    format!("{:.0}%", s.clutch.rest_deadzone * 100.0),
                ),
                (
                    "Transmission (gearbox pending)".into(),
                    format!("{:?}", s.transmission),
                ),
                (
                    "Steering angle".into(),
                    format!("{:.0}°", s.steering.max_angle_deg),
                ),
                (
                    "Steering sensitivity".into(),
                    format!("{:.1}x", s.steering.sensitivity),
                ),
                ("FFB enabled".into(), on_off(s.ffb.enabled)),
                (
                    "FFB strength".into(),
                    format!("{:.0}%", s.ffb.strength * 100.0),
                ),
                (
                    "FFB stiffness".into(),
                    format!("{:.0}%", s.ffb.stiffness * 100.0),
                ),
                (
                    "FFB damping".into(),
                    format!("{:.0}%", s.ffb.damping * 100.0),
                ),
                ("FFB max torque".into(), format!("{:.0}%", s.ffb.max_torque)),
                ("Idle rumble".into(), on_off(s.ffb.idle_rumble)),
                ("Plow shake".into(), on_off(s.ffb.plow_shake)),
                ("Impact kick".into(), on_off(s.ffb.impact_kick)),
                (
                    "Calibrate pedals".into(),
                    snap.calibration_step.map_or_else(
                        || "Click to start (axes required)".into(),
                        |stage| format!("{stage:?}"),
                    ),
                ),
            ];
            rows.extend(PAD_ACTIONS.iter().map(|(label, action)| {
                let control = s
                    .button_bindings
                    .iter()
                    .find(|binding| binding.action == *action)
                    .map(|binding| match binding.control {
                        voxel_input::wheel::WheelControl::Button(index) => {
                            format!("Button {index}")
                        }
                        voxel_input::wheel::WheelControl::Pov { hat, direction } => {
                            format!("POV {hat} direction {direction}")
                        }
                    });
                (
                    format!("Wheel {label}"),
                    if snap.wheel_button_capture == Some(*action) {
                        "Press button/POV (Backspace clears)".into()
                    } else {
                        control.unwrap_or_else(|| "Click to bind".into())
                    },
                )
            }));
            rows.push(("Back".into(), String::new()));
            draw_value_rows(
                ui,
                (width, height),
                snap,
                rows,
                y + 150.0,
                28.0,
                snap.scroll,
            );
        }
    }
    let hint = if from_pause {
        "Esc returns to pause"
    } else {
        "Esc returns to the main menu"
    };
    theme::text_right(
        ui,
        false,
        14.0,
        x + w - 32.0,
        y + h - 24.0,
        hint,
        theme::MUTED,
    );
    draw_bind_chrome(ui, width, height, snap);
}

/// One line of help for the selected row, bottom left of the board (left
/// of the Esc hint), with a small gold marker.
fn draw_row_hint(ui: &mut UiDraw, board: (f32, f32, f32, f32), hint: &str, from_pause: bool) {
    let (x, y, w, h) = board;
    let esc = if from_pause {
        "Esc returns to pause"
    } else {
        "Esc returns to the main menu"
    };
    let room = w - 72.0 - ui.text_width(false, 14.0, esc) - 40.0;
    let line = theme::fit(ui, false, 14.0, hint, room);
    let cy = y + h - 24.0;
    ui.rounded_rect(x + 32.0, cy - 7.0, 3.0, 14.0, 1.5, theme::GOLD);
    theme::text_left(ui, false, 14.0, x + 42.0, cy, &line, theme::INK);
}

fn draw_tab(ui: &mut UiDraw, x: f32, y: f32, label: &str, on: bool, pressed: bool) {
    let color = item_color(on, on, pressed && on);
    let tw = ui.text_width(true, 14.0, label);
    let fill = if on {
        theme::rgb(92, 116, 110, 0.7)
    } else {
        theme::WELL
    };
    ui.rounded_rect(x - 8.0, y - 5.0, tw + 16.0, 30.0, 9.0, fill);
    if on {
        ui.rounded_rect(x, y + 22.0, tw, 3.0, 1.5, theme::GOLD);
    }
    ui.text(on, 14.0, x, y, label, color);
}

/// On / off pill switch.
fn draw_switch(ui: &mut UiDraw, x: f32, cy: f32, on: bool) {
    let fill = if on { theme::GOOD } else { theme::WELL };
    ui.rounded_rect(x, cy - 9.0, 36.0, 18.0, 9.0, fill);
    let knob = if on { x + 27.0 } else { x + 9.0 };
    ui.arc(
        [knob, cy],
        0.0,
        7.0,
        0.0,
        std::f32::consts::TAU,
        16,
        theme::INK,
    );
}

/// Xbox-style face names; PlayStation pads report the same logical buttons.
fn pad_button_name(button: voxel_input::PadButton) -> String {
    use voxel_input::PadButton as B;
    match button {
        B::South => "A".into(),
        B::East => "B".into(),
        B::West => "X".into(),
        B::North => "Y".into(),
        B::Start => "Start".into(),
        B::Select => "Select".into(),
        B::LeftShoulder => "LB".into(),
        B::RightShoulder => "RB".into(),
        B::DPadUp => "D-pad ↑".into(),
        B::DPadDown => "D-pad ↓".into(),
        B::DPadLeft => "D-pad ←".into(),
        B::DPadRight => "D-pad →".into(),
    }
}

fn draw_value_rows(
    ui: &mut UiDraw,
    surface: (u32, u32),
    snap: &MenuSnapshot,
    rows: Vec<(String, String)>,
    top: f32,
    row_h: f32,
    scroll: f32,
) {
    let (x, _y, w, _h) = settings_box(surface);
    let size = if row_h < 32.0 { 18.0 } else { 20.0 };
    for (i, (label, value)) in rows.iter().enumerate() {
        let iy = top + i as f32 * row_h - scroll;
        let (_, by, _, bh) = settings_box(surface);
        if iy < top - 1.0 || iy + row_h > by + bh - 45.0 {
            continue;
        }
        let cy = iy + row_h * 0.5 - 3.0;
        let state = State {
            selected: snap.settings_row == i,
            hover: snap.hover == Some(i),
            pressed: snap.pressed,
        };
        theme::row(ui, (x + 28.0, iy - 3.0, w - 56.0, row_h - 2.0), 1.0, state);
        let color = state.ink();
        let slider = slider_fraction(snap.category, i, &snap.settings).zip(slider_track(
            surface,
            snap.category,
            i,
        ));
        let room = slider.map_or(w - 190.0, |(_, (sx, _, _))| sx - x - 50.0);
        let label = theme::fit(ui, state.active(), size, label, room);
        theme::text_left(ui, state.active(), size, x + 40.0, cy, &label, color);
        if let Some((frac, (sx, _, sw))) = slider {
            theme::progress(ui, (sx, cy - 4.0, sw, 8.0), frac, theme::GOLD, None);
            let knob = [sx + sw * frac, cy];
            let tau = std::f32::consts::TAU;
            ui.arc(knob, 0.0, 9.0, 0.0, tau, 18, theme::GOLD);
            ui.arc(knob, 0.0, 6.0, 0.0, tau, 16, color);
        }
        if !value.is_empty() {
            let vw = ui.text_width(false, size, value);
            theme::text_right(ui, false, size, x + w - 48.0, cy, value, color);
            if value == "On" || value == "Off" {
                draw_switch(ui, x + w - 96.0 - vw, cy, value == "On");
            }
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
        ui.rounded_rect(rx, ry + 1.0, rw, rh - 2.0, 5.0, [1.0, 1.0, 1.0, 0.03]);
        let state = State {
            selected: selected || listening,
            hover,
            pressed: snap.pressed && hover,
        };
        theme::row(ui, (rx, ry + 1.0, rw, rh - 2.0), 1.0, state);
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
                ui.rect(sx, track_y, sw, 6.0, theme::WELL);
                ui.rect(sx, track_y - 4.0, 2.0, 14.0, theme::MUTED);
                ui.rect(sx + sw - 2.0, track_y - 4.0, 2.0, 14.0, theme::MUTED);
                let mid = sx + sw * ((1.0 - -3.0) / 6.0);
                ui.rect(mid - 1.0, track_y - 5.0, 2.0, 16.0, theme::INK);
                ui.rect(sx, track_y, sw * frac, 6.0, theme::GOLD);
                ui.rect(sx + sw * frac - 6.0, ry + rh * 0.5 - 8.0, 12.0, 16.0, color);
            }
            let vw = ui.text_width(false, text_size, value);
            ui.text(false, text_size, rx + rw - 12.0 - vw, label_y, value, color);
            continue;
        }
        if let Some((cx, cy, cw, ch)) = controls_chip_rect(surface, i, snap.scroll) {
            let chip = if listening {
                theme::rgb(150, 112, 40, 1.0)
            } else if hover && snap.hover_bind.is_some() {
                theme::rgb(84, 112, 104, 1.0)
            } else {
                theme::WELL
            };
            ui.rounded_rect(cx, cy, cw, ch, 5.0, chip);
            ui.rect(cx + 5.0, cy, cw - 10.0, 1.0, theme::fade(theme::GOLD, 0.5));
            let vw = ui.text_width(true, 14.0, value);
            ui.text(
                true,
                14.0,
                cx + (cw - vw) * 0.5,
                cy + (ch - 14.0) * 0.5,
                value,
                theme::INK,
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
            [0.0, 0.004, 0.006, 0.75],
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
        ui.text(true, size1, x1, y1, line1, theme::GOLD);
        ui.text(false, size2, x2, y2, line2, theme::MUTED);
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
        theme::card(ui, (bx, by, box_w, box_h), 0.6);
        ui.text(
            false,
            size,
            bx + pad_x - left,
            by + pad_y - top,
            tip,
            theme::INK,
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
        ("Upscaling".into(), settings.upscaling.label().into()),
        ("View distance".into(), settings.view_distance_label()),
        ("World cache (RAM)".into(), settings.world_cache_label()),
        ("Compass".into(), on_off(settings.show_compass)),
        ("Back".into(), String::new()),
    ]
}

fn effect_labels(settings: &GameSettings) -> Vec<(String, String)> {
    let e = &settings.effects;
    let on_off = |v: bool| if v { "On" } else { "Off" }.to_string();
    let percent = |v: f32| format!("{:.0}%", v * 100.0);
    let rays = ["Off", "Low", "Medium", "High"][e.sun_rays.min(3) as usize];
    [
        ("Post effects", on_off(e.post_fx)),
        ("Anti-aliasing (FXAA)", on_off(e.fxaa)),
        ("Sharpness", percent(e.sharpness)),
        ("Warm colours", percent(e.warmth)),
        ("Saturation", percent(e.saturation)),
        ("Contrast", percent(e.contrast)),
        ("Vignette", percent(e.vignette)),
        ("Bloom", percent(e.bloom)),
        ("Sun rays", rays.to_string()),
        ("Sun ray strength", percent(e.ray_strength)),
        ("Fair-day clouds", percent(e.fair_clouds)),
        ("Cloud shadows", percent(e.cloud_shadows)),
        ("Reset effects", String::new()),
        ("Back", String::new()),
    ]
    .into_iter()
    .map(|(label, value)| (label.to_string(), value))
    .collect()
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
    pause: &crate::pause::PauseState,
    settings_open: Option<&MenuSnapshot>,
) {
    let (selected, hover, pressed) = (pause.selected, pause.hover, pause.pressed);
    theme::scrim(ui, (width, height), 0.35);
    if let Some(snap) = settings_open {
        draw_settings_board(ui, width, height, snap, true);
        return;
    }
    let w = 380.0;
    let h = 340.0;
    let x = (width as f32 - w) * 0.5;
    let y = (height as f32 - h) * 0.5;
    ui.notice_board(x, y, w, h);
    theme::header(ui, (x, y, w, h), 1.0, 72.0, Icon::Clock, "Paused");
    const ITEMS: [(&str, Icon); 4] = [
        ("Resume", Icon::Play),
        ("Settings", Icon::Gear),
        ("Main Menu", Icon::Home),
        ("Quit", Icon::Power),
    ];
    for (i, (label, mark)) in ITEMS.into_iter().enumerate() {
        let iy = y + 110.0 + i as f32 * 46.0;
        let state = State {
            selected: selected == i,
            hover: hover == Some(i),
            pressed,
        };
        let r = (x + 32.0, iy - 6.0, w - 64.0, 39.0);
        theme::button(ui, r, 1.0, Some(mark), label, 22.0, state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_engine::app::{AppHandle, StepContext};
    use voxel_engine::input::InputState;
    use voxel_engine::threads::Workers;

    #[test]
    fn video_rows_match_the_settings_rows() {
        use crate::settings_ui as ui;
        let labels = video_labels(&GameSettings::default());
        assert_eq!(labels.len(), ui::row_count(SettingsCategory::Video));
        assert_eq!(labels[ui::VIDEO_RENDER_SCALE].0, "Render Scale");
        assert_eq!(labels[ui::VIDEO_WORLD_CACHE].0, "World cache (RAM)");
        assert_eq!(labels[ui::VIDEO_VIEW_DISTANCE].0, "View distance");
        assert_eq!(labels[ui::VIDEO_UPSCALING].0, "Upscaling");
        assert!(ui::video_hint(ui::VIDEO_RENDER_SCALE).is_some_and(|h| h.contains("65–75%")));
        assert!(ui::video_hint(ui::VIDEO_VIEW_DISTANCE).is_some());
        assert_eq!(labels[ui::VIDEO_COMPASS].0, "Compass");
        assert_eq!(labels.last().unwrap().0, "Back");
        assert!(ui::video_hint(ui::VIDEO_WORLD_CACHE).is_some());
    }

    #[test]
    fn entry_labels_are_english_menu_contract() {
        assert_eq!(Entry::NewGame.label(), "New Game");
        assert_eq!(Entry::Continue.label(), "Continue");
        assert_eq!(Entry::LoadSave.label(), "Load Save");
        assert_eq!(Entry::Multiplayer.label(), "Multiplayer");
        assert_eq!(Entry::Settings.label(), "Settings");
        assert_eq!(Entry::Changelog.label(), "Changelog");
        assert_eq!(Entry::Quit.label(), "Quit");
        assert_eq!(Entry::ALL.len(), 7);
    }

    #[test]
    fn play_actions_enter_play_quit_does_not() {
        assert!(MenuAction::NewGame { host: false }.enters_play());
        assert!(MenuAction::Continue { host: false }.enters_play());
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
        assert_eq!(*play.lock().unwrap(), Some(MenuAction::NewGame { host: false }));

        *play.lock().unwrap() = None;
        menu.select_for_test(1);
        menu.activate_for_test(&step);
        assert!(!app.exit_requested());
        assert_eq!(*play.lock().unwrap(), Some(MenuAction::Continue { host: false }));

        menu.select_for_test(6);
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
