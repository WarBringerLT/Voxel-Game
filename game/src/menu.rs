//! In-process splash → Main Menu shell.
//!
//! English UI. Main menu, Load Save, Multiplayer (host / join) and the
//! settings and changelog panels all live here as phases of [`MenuSim`].
//! Escape on the main menu still quits.

use std::sync::{Arc, Mutex};

use voxel_engine::app::{ClearRenderer, Frame, Renderer, Simulation, StepContext, SurfaceInfo};
use voxel_engine::input::{KeyCode, MouseButton};

use crate::changelog_ui::{ChangelogOutcome, ChangelogUi, ChangelogView};
use crate::loading::LoadingSnapshot;
use crate::menu_mp::{CardId, CardMenu, CardOutcome, JoinOutcome, JoinUi};
use crate::menu_saves::{LoadSavesOutcome, LoadSavesUi, NOT_FOUND_MSG};
use crate::saves::{self, SlotInfo};
use crate::settings::{BindAction, GameSettings, SettingsCategory, key_label};
use crate::settings_ui::{
    PAD_ACTIONS, SettingsUi, SettingsUiOutcome, controls_chip_rect, controls_look_row,
    controls_row_rect, controls_sensitivity_row, settings_box, slider_fraction, slider_track,
};
use crate::theme::{self, Icon, Rect, State, Tone};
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
    /// `invite`: joined with an invite code (the address is never shown).
    Join {
        addr: std::net::SocketAddrV4,
        invite: bool,
    },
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
    /// Load Save over fake slots.
    LoadSaves,
    /// Load Save with the delete confirmation open.
    LoadSavesDelete,
    MpChoice,
    MpHost,
    MpJoin,
    /// Pause overlay with the invite popup (drawn over the menu scene).
    PauseInvite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Splash,
    MainMenu,
    Settings,
    Changelog,
    LoadSave,
    MpChoice,
    MpHost,
    MpJoin,
    /// Screenshot-only preview of the pause overlay.
    PausePreview,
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

    /// Continue and Load Save need at least one save.
    fn enabled(self, has_saves: bool) -> bool {
        has_saves || !matches!(self, Entry::Continue | Entry::LoadSave)
    }
}

/// Which sub-panel the snapshot carries.
#[derive(Debug, Clone, Default)]
pub enum PanelView {
    #[default]
    None,
    LoadSaves(Box<LoadSavesUi>),
    Cards(Box<CardMenu>),
    Join(Box<JoinUi>),
    Pause(Box<crate::pause::PauseState>),
}

/// Popup over everything (errors, "Connecting…").
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ModalView {
    #[default]
    None,
    Error(String),
    Connecting(String),
}

/// Snapshot shared with the menu renderer.
#[derive(Debug, Clone)]
pub struct MenuSnapshot {
    pub phase: Phase,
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
    /// Seconds since the menu opened (animation clock).
    pub(crate) time: f32,
    /// Hover / select glow per main entry, 0..=1.
    pub(crate) anim: [f32; 7],
    /// False greys out Continue and Load Save.
    pub(crate) has_saves: bool,
    /// "Save slot 2 · 2 hours ago" under Continue.
    pub(crate) continue_hint: String,
    pub(crate) panel: PanelView,
    pub(crate) modal: ModalView,
    pub(crate) modal_hover: bool,
}

impl MenuSnapshot {
    pub(crate) fn settings_view(settings: GameSettings, ui: &SettingsUi) -> Self {
        Self {
            phase: Phase::Settings,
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
            changelog: ChangelogView::default(),
            time: 0.0,
            anim: [0.0; 7],
            has_saves: false,
            continue_hint: String::new(),
            panel: PanelView::None,
            modal: ModalView::None,
            modal_hover: false,
        }
    }
}

/// Fake slots for the Load Save screenshots.
fn demo_slots(now: u64) -> Vec<SlotInfo> {
    const DAY: u64 = 86_400;
    [
        (3, 4, 2 * 3600, 3 * 3600 + 12 * 60),
        (1, 41, 5 * DAY, 18 * 3600 + 5 * 60),
        (2, 12, 9 * DAY, 45 * 60),
        (4, 400, 70 * DAY, 2 * DAY + 4 * 3600),
    ]
    .into_iter()
    .map(|(id, created_days, played_ago, playtime)| SlotInfo {
        id,
        created_unix: now.saturating_sub(created_days * DAY),
        last_played_unix: now.saturating_sub(played_ago),
        playtime_seconds: playtime,
        character: 0,
        seed: Some(u64::from(id)),
    })
    .collect()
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
    time: f32,
    anim: [f32; 7],
    has_saves: bool,
    world_count: usize,
    continue_hint: String,
    rescan_in: f32,
    /// Shots and tests pin the save state instead of reading the disk.
    scan_frozen: bool,
    saves_ui: Option<LoadSavesUi>,
    cards: Option<CardMenu>,
    join: Option<JoinUi>,
    pause_preview: Option<crate::pause::PauseState>,
    modal: ModalView,
    modal_hover: bool,
    cancel_join: bool,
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
            MenuShot::LoadSaves | MenuShot::LoadSavesDelete => {
                (Phase::LoadSave, SettingsCategory::Video)
            }
            MenuShot::MpChoice => (Phase::MpChoice, SettingsCategory::Video),
            MenuShot::MpHost => (Phase::MpHost, SettingsCategory::Video),
            MenuShot::MpJoin => (Phase::MpJoin, SettingsCategory::Video),
            MenuShot::PauseInvite => (Phase::PausePreview, SettingsCategory::Video),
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
            changelog_popup_done: shot == MenuShot::Changelog || !matches!(shot, MenuShot::Main),
            hover: None,
            pressed: false,
            time: 0.0,
            anim: [0.0; 7],
            has_saves: false,
            world_count: 0,
            continue_hint: String::new(),
            rescan_in: saves_rescan_secs(),
            scan_frozen: false,
            saves_ui: None,
            cards: None,
            join: None,
            pause_preview: None,
            modal: ModalView::None,
            modal_hover: false,
            cancel_join: false,
        };
        sim.rescan();
        sim.arm_shot(shot);
        // Land on Continue when there is a world to continue.
        if sim.phase == Phase::MainMenu && sim.has_saves {
            sim.selected = Entry::Continue as usize;
        }
        // A skipped splash lands straight on the main menu, which is where
        // the changelog auto-opens for a first run of a new build.
        if sim.phase == Phase::MainMenu {
            sim.maybe_auto_popup();
        }
        sim
    }

    /// Fake data for the new-panel screenshots (never touches the disk).
    fn arm_shot(&mut self, shot: MenuShot) {
        let now = saves::now_unix();
        match shot {
            MenuShot::LoadSaves | MenuShot::LoadSavesDelete => {
                self.scan_frozen = true;
                self.has_saves = true;
                let mut ui = LoadSavesUi::with_fake_slots(false, demo_slots(now), now);
                ui.select(Some(1));
                if shot == MenuShot::LoadSavesDelete {
                    ui.ask_delete();
                }
                self.saves_ui = Some(ui);
            }
            MenuShot::PauseInvite => {
                let mut pause = crate::pause::PauseState::default();
                pause.demo_invite();
                self.pause_preview = Some(pause);
            }
            MenuShot::MpChoice => self.cards = Some(CardMenu::choice()),
            MenuShot::MpHost => {
                self.scan_frozen = true;
                self.has_saves = true;
                self.world_count = 3;
                self.continue_hint = "Save slot 3 · 2 hours ago".into();
                self.cards = Some(CardMenu::host(true, &self.continue_hint, 3));
            }
            MenuShot::MpJoin => {
                let recent = vec![
                    crate::profile::RecentServer {
                        addr: std::net::SocketAddrV4::new(
                            std::net::Ipv4Addr::new(203, 0, 113, 42),
                            43933,
                        ),
                        invite: true,
                    },
                    crate::profile::RecentServer {
                        addr: std::net::SocketAddrV4::new(
                            std::net::Ipv4Addr::new(198, 51, 100, 7),
                            43933,
                        ),
                        invite: false,
                    },
                ];
                let mut join = JoinUi::new("FarmerM", recent);
                let code = voxel_net::encode_invite(std::net::SocketAddrV4::new(
                    std::net::Ipv4Addr::new(203, 0, 113, 42),
                    43933,
                ));
                join.demo(&code, None);
                self.join = Some(join);
            }
            _ => {}
        }
    }

    /// Re-reads the save folder (Continue / Load Save enabled state).
    fn rescan(&mut self) {
        if self.scan_frozen {
            return;
        }
        let list = saves::list_slots();
        self.has_saves = !list.is_empty();
        self.world_count = list.len();
        let now = saves::now_unix();
        self.continue_hint = list
            .first()
            .map(|s| {
                format!(
                    "Save slot {} · {}",
                    s.id,
                    saves::format_ago(now, s.last_played_unix)
                )
            })
            .unwrap_or_default();
        if let Some(cards) = &mut self.cards
            && self.phase == Phase::MpHost
        {
            cards.set_saves(self.has_saves, &self.continue_hint, self.world_count);
        }
        self.fix_selection();
    }

    /// Keeps the keyboard selection off disabled entries.
    fn fix_selection(&mut self) {
        if !Entry::from_index(self.selected).enabled(self.has_saves) {
            self.selected = 0;
        }
    }

    /// Opens the once-per-build changelog popup when the player has not
    /// yet acknowledged the current build.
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

    /// True when a "Continue" target exists right now.
    fn continue_target_exists(&self) -> bool {
        self.scan_frozen || saves::most_recent().is_some()
    }

    /// Back to the main menu from any sub-panel.
    fn return_to_main(&mut self) {
        self.phase = Phase::MainMenu;
        self.saves_ui = None;
        self.cards = None;
        self.join = None;
        self.status.clear();
        self.rescan();
    }

    fn open_load_saves(&mut self, host: bool) {
        let ui = LoadSavesUi::open(host);
        if ui.is_empty() {
            // Nothing to load (e.g. deleted by hand): stay put, grey out.
            self.rescan();
            return;
        }
        self.saves_ui = Some(ui);
        self.phase = Phase::LoadSave;
    }

    fn open_mp_choice(&mut self) {
        self.cards = Some(CardMenu::choice());
        self.phase = Phase::MpChoice;
    }

    fn open_mp_host(&mut self) {
        self.rescan();
        self.cards = Some(CardMenu::host(
            self.has_saves,
            &self.continue_hint,
            self.world_count,
        ));
        self.phase = Phase::MpHost;
    }

    fn activate(&mut self, step: &StepContext<'_>) {
        let entry = Entry::from_index(self.selected);
        if !entry.enabled(self.has_saves) {
            return;
        }
        match entry {
            Entry::NewGame => {
                log::info!("Main Menu: New Game → walkable test build");
                self.request_play(MenuAction::NewGame { host: false });
            }
            Entry::Continue => {
                if self.continue_target_exists() {
                    log::info!("Main Menu: Continue");
                    self.request_play(MenuAction::Continue { host: false });
                } else {
                    self.show_error(NOT_FOUND_MSG);
                    self.rescan();
                }
            }
            Entry::LoadSave => self.open_load_saves(false),
            Entry::Multiplayer => self.open_mp_choice(),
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

    fn hit_main(&self, x: f32, y: f32) -> Option<usize> {
        let layout = main_layout(self.surface_size());
        layout
            .items
            .iter()
            .position(|r| theme::in_rect(*r, x, y))
            .filter(|i| Entry::from_index(*i).enabled(self.has_saves))
    }

    /// Moves the selection to the next enabled entry.
    fn step_selection(&mut self, dir: isize) {
        let n = Entry::ALL.len() as isize;
        let mut i = self.selected as isize;
        for _ in 0..n {
            i = (i + dir).rem_euclid(n);
            if Entry::from_index(i as usize).enabled(self.has_saves) {
                self.selected = i as usize;
                return;
            }
        }
    }

    /// Contract (`AI/MENUS_MP_PLAN.md`): shows an error popup over the
    /// menu (e.g. a failed join or a vanished save).
    pub fn show_error(&mut self, message: impl Into<String>) {
        self.modal = ModalView::Error(message.into());
        self.cancel_join = false;
    }

    /// Contract: `Some(text)` shows the "Connecting…" overlay with a
    /// Cancel button while a join runs; `None` hides it.
    pub fn set_connecting(&mut self, label: Option<String>) {
        match label {
            Some(text) => {
                if !matches!(self.modal, ModalView::Connecting(_)) {
                    self.cancel_join = false;
                }
                self.modal = ModalView::Connecting(text);
            }
            None => {
                if matches!(self.modal, ModalView::Connecting(_)) {
                    self.modal = ModalView::None;
                }
            }
        }
    }

    /// Contract: true once after the player pressed Cancel on the
    /// connecting overlay.
    pub fn take_cancel_join(&mut self) -> bool {
        std::mem::take(&mut self.cancel_join)
    }

    /// Error / connecting popup input.
    fn tick_modal(&mut self, step: &StepContext<'_>) {
        let surface = self.surface_size();
        let (_, button) = modal_layout(surface);
        let at = step.input.cursor_position();
        self.modal_hover = at.is_some_and(|(x, y)| theme::in_rect(button, x, y));
        self.pressed = step.input.mouse_button_down(MouseButton::Left);
        let click = self.modal_hover && step.input.mouse_button_pressed(MouseButton::Left);
        let enter =
            step.input.key_pressed(KeyCode::Enter) || step.input.key_pressed(KeyCode::NumpadEnter);
        let esc = step.input.key_pressed(KeyCode::Escape);
        match self.modal {
            ModalView::Error(_) if click || enter || esc => self.modal = ModalView::None,
            ModalView::Connecting(_) if click || esc => self.cancel_join = true,
            _ => {}
        }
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

    /// Pins the save state (no disk reads afterwards).
    #[cfg(test)]
    pub fn force_saves_for_test(&mut self, count: usize) {
        self.scan_frozen = true;
        self.has_saves = count > 0;
        self.world_count = count;
        self.continue_hint = if count > 0 {
            "Save slot 1 · just now".into()
        } else {
            String::new()
        };
        self.fix_selection();
    }
}

fn saves_rescan_secs() -> f32 {
    crate::menu_saves::RESCAN_SECS
}

impl Simulation for MenuSim {
    type Snapshot = MenuSnapshot;

    fn fixed_update(&mut self, step: &StepContext<'_>) {
        if step.app.cursor_capture_requested() {
            step.app.set_cursor_captured(false);
        }
        let dt = step.dt;
        self.time += dt;
        for (i, a) in self.anim.iter_mut().enumerate() {
            let lit = self.phase == Phase::MainMenu
                && Entry::from_index(i).enabled(self.has_saves)
                && (self.selected == i || self.hover == Some(i));
            *a = theme::approach(*a, if lit { 1.0 } else { 0.0 }, 7.0, dt);
        }
        if matches!(self.phase, Phase::MainMenu | Phase::MpHost) {
            self.rescan_in -= dt;
            if self.rescan_in <= 0.0 {
                self.rescan_in = saves_rescan_secs();
                self.rescan();
            }
        }
        if self.modal != ModalView::None {
            self.tick_modal(step);
            return;
        }
        let size = self.surface_size();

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
                if step.input.key_pressed(binds.key(BindAction::MenuUp))
                    || step.input.key_pressed(binds.key(BindAction::MenuUpAlt))
                {
                    self.step_selection(-1);
                    self.status.clear();
                }
                if step.input.key_pressed(binds.key(BindAction::MenuDown))
                    || step.input.key_pressed(binds.key(BindAction::MenuDownAlt))
                {
                    self.step_selection(1);
                    self.status.clear();
                }
                if step.input.key_pressed(binds.key(BindAction::Confirm))
                    || step.input.key_pressed(binds.key(BindAction::ConfirmAlt))
                {
                    self.activate(step);
                }
                self.hover = None;
                self.pressed = step.input.mouse_button_down(MouseButton::Left);
                if self.phase == Phase::MainMenu
                    && let Some((cx, cy)) = step.input.cursor_position()
                    && let Some(i) = self.hit_main(cx, cy)
                {
                    self.hover = Some(i);
                    self.selected = i;
                    if step.input.mouse_button_pressed(MouseButton::Left) {
                        self.activate(step);
                    }
                }
            }
            Phase::Settings => {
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
            Phase::PausePreview => {}
            Phase::LoadSave => self.tick_load_saves(step, size),
            Phase::MpChoice => {
                let Some(cards) = &mut self.cards else {
                    return self.return_to_main();
                };
                match cards.tick(step.input, size) {
                    CardOutcome::Back => self.return_to_main(),
                    CardOutcome::Pick(CardId::HostGame) => self.open_mp_host(),
                    CardOutcome::Pick(CardId::JoinGame) => {
                        self.join = Some(JoinUi::new(
                            &crate::profile::nickname(),
                            crate::profile::recent_servers(),
                        ));
                        self.phase = Phase::MpJoin;
                    }
                    _ => {}
                }
            }
            Phase::MpHost => {
                let Some(cards) = &mut self.cards else {
                    return self.return_to_main();
                };
                match cards.tick(step.input, size) {
                    CardOutcome::Back => self.open_mp_choice(),
                    CardOutcome::Pick(CardId::NewGame) => {
                        self.request_play(MenuAction::NewGame { host: true });
                    }
                    CardOutcome::Pick(CardId::Continue) => {
                        if self.continue_target_exists() {
                            self.request_play(MenuAction::Continue { host: true });
                        } else {
                            self.show_error(NOT_FOUND_MSG);
                            self.rescan();
                        }
                    }
                    CardOutcome::Pick(CardId::LoadSave) => self.open_load_saves(true),
                    _ => {}
                }
            }
            Phase::MpJoin => {
                let Some(join) = &mut self.join else {
                    return self.return_to_main();
                };
                match join.tick(step.input, step.dt, size) {
                    JoinOutcome::None => {}
                    JoinOutcome::Back => self.open_mp_choice(),
                    JoinOutcome::Join { addr, invite } => {
                        log::info!("Multiplayer: join (invite code: {invite})");
                        self.request_play(MenuAction::Join { addr, invite });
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
        let panel = match self.phase {
            Phase::LoadSave => self
                .saves_ui
                .clone()
                .map_or(PanelView::None, |u| PanelView::LoadSaves(Box::new(u))),
            Phase::MpChoice | Phase::MpHost => self
                .cards
                .clone()
                .map_or(PanelView::None, |c| PanelView::Cards(Box::new(c))),
            Phase::MpJoin => self
                .join
                .clone()
                .map_or(PanelView::None, |j| PanelView::Join(Box::new(j))),
            Phase::PausePreview => self
                .pause_preview
                .clone()
                .map_or(PanelView::None, |p| PanelView::Pause(Box::new(p))),
            _ => PanelView::None,
        };
        MenuSnapshot {
            phase: self.phase,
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
            time: self.time,
            anim: self.anim,
            has_saves: self.has_saves,
            continue_hint: self.continue_hint.clone(),
            panel,
            modal: self.modal.clone(),
            modal_hover: self.modal_hover,
        }
    }
}

impl MenuSim {
    fn tick_load_saves(&mut self, step: &StepContext<'_>, size: (u32, u32)) {
        let Some(ui) = &mut self.saves_ui else {
            return self.return_to_main();
        };
        let host = ui.host;
        let outcome = ui.tick(step.input, step.dt, size);
        let empty = ui.is_empty();
        let mut leave = empty;
        match outcome {
            LoadSavesOutcome::None => {}
            LoadSavesOutcome::Back => leave = true,
            LoadSavesOutcome::Closed => leave = true,
            LoadSavesOutcome::Load { slot, host } => {
                log::info!("Load Save: slot {slot} (host: {host})");
                self.request_play(MenuAction::LoadSlot { slot, host });
            }
            LoadSavesOutcome::Error(msg) => self.show_error(msg),
            LoadSavesOutcome::ErrorText(msg) => self.show_error(msg),
        }
        if leave {
            self.saves_ui = None;
            if host {
                self.open_mp_host();
            } else {
                self.return_to_main();
            }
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
            _ => self.draw_photo_menu(frame, snap),
        }
    }

    fn draw_photo_menu<S>(&mut self, frame: &mut Frame<'_, S>, snap: &MenuSnapshot) {
        let w = frame.target.width;
        let h = frame.target.height;
        self.ui.begin();
        self.ui.draw_menu_background(w, h);
        self.ui
            .rect(0.0, 0.0, w as f32, h as f32, [0.0, 0.006, 0.008, 0.25]);
        let ui = &mut self.ui;
        let modal = snap.modal != ModalView::None;
        match snap.phase {
            Phase::MainMenu => {
                draw_backdrop(ui, w, h, snap.time, true);
                draw_main_board(ui, w, h, snap);
            }
            Phase::Changelog => {
                // The changelog is a popup over the main menu board.
                draw_backdrop(ui, w, h, snap.time, true);
                draw_main_board(ui, w, h, snap);
                theme::scrim(ui, (w, h), 0.55);
                crate::changelog_ui::draw_changelog(ui, w, h, &snap.changelog);
            }
            Phase::Settings => draw_settings_board(ui, w, h, snap, false),
            Phase::LoadSave | Phase::MpChoice | Phase::MpHost | Phase::MpJoin => {
                draw_backdrop(ui, w, h, snap.time, false);
                draw_brand_corner(ui, w, h, snap.time);
                match &snap.panel {
                    PanelView::LoadSaves(p) => p.draw(ui, w, h, modal),
                    PanelView::Cards(p) => p.draw(ui, w, h, snap.time),
                    PanelView::Join(p) => p.draw(ui, w, h, !modal),
                    PanelView::None | PanelView::Pause(_) => {}
                }
            }
            Phase::PausePreview => {
                draw_backdrop(ui, w, h, snap.time, false);
                if let PanelView::Pause(p) = &snap.panel {
                    draw_pause_overlay(ui, w, h, p, None);
                }
            }
            Phase::Splash => {}
        }
        if modal {
            draw_modal(
                ui,
                (w, h),
                &snap.modal,
                snap.time,
                snap.modal_hover,
                snap.pressed,
            );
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

// ---------------------------------------------------------------------
// Main menu look
// ---------------------------------------------------------------------

struct MainLayout {
    k: f32,
    panel: Rect,
    items: [Rect; 7],
}

fn main_layout(surface: (u32, u32)) -> MainLayout {
    let k = theme::menu_k(surface);
    let (sw, sh) = (surface.0 as f32, surface.1 as f32);
    let pw = (470.0 * k).min(sw - 32.0);
    let item_h = 56.0 * k;
    let gap = 8.0 * k;
    let sep = 18.0 * k;
    let head = 200.0 * k;
    let foot = 58.0 * k;
    let list_h = 7.0 * item_h + 6.0 * gap + sep;
    let ph = head + list_h + foot;
    let px = (sw * 0.075).max(24.0).min((sw - pw) * 0.5);
    let py = ((sh - ph) * 0.5).max(8.0);
    let mut items = [(0.0, 0.0, 0.0, 0.0); 7];
    let mut y = py + head;
    for (i, item) in items.iter_mut().enumerate() {
        if i == 4 {
            y += sep;
        }
        *item = (px + 26.0 * k, y, pw - 52.0 * k, item_h);
        y += item_h + gap;
    }
    MainLayout {
        k,
        panel: (px, py, pw, ph),
        items,
    }
}

fn hash(i: u32) -> u32 {
    let mut x = i.wrapping_mul(0x9E37_79B1) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^ (x >> 15)
}

fn unit(i: u32) -> f32 {
    (hash(i) & 0xFFFF) as f32 / 65535.0
}

/// Scenery over the photo: shading, a swaying wheat field and drifting
/// motes. `side_shade` darkens the left so the menu panel reads well.
fn draw_backdrop(ui: &mut UiDraw, w: u32, h: u32, time: f32, side_shade: bool) {
    let (wf, hf) = (w as f32, h as f32);
    let k = theme::menu_k((w, h));
    // Soft vertical vignette.
    ui.rounded_gradient(
        (0.0, 0.0, wf, hf * 0.35),
        0.0,
        [0.0, 0.01, 0.015, 0.45],
        [0.0, 0.01, 0.015, 0.0],
    );
    ui.rounded_gradient(
        (0.0, hf * 0.62, wf, hf * 0.38),
        0.0,
        [0.0, 0.008, 0.01, 0.0],
        [0.0, 0.008, 0.01, 0.62],
    );
    if side_shade {
        let strips = 36;
        let span = (wf * 0.62).floor();
        for i in 0..strips {
            let t = i as f32 / strips as f32;
            let a = 0.5 * (1.0 - t) * (1.0 - t);
            let x0 = (span * t).round();
            let x1 = (span * (i + 1) as f32 / strips as f32).round();
            ui.rect(x0, 0.0, x1 - x0, hf, [0.0, 0.008, 0.012, a]);
        }
    }
    draw_wheat(ui, wf, hf, k, time);
    // Pollen motes rising.
    for i in 0..26u32 {
        let s = unit(i * 3 + 1);
        let speed = 0.012 + unit(i * 3 + 2) * 0.02;
        let rise = (s + time * speed).fract();
        let x = unit(i * 3 + 3) * wf + (time * 0.7 + s * 20.0).sin() * 14.0 * k;
        let y = hf * (1.02 - rise * 0.9);
        let twinkle = 0.5 + 0.5 * (time * 1.6 + s * 30.0).sin();
        let a = 0.34 * twinkle * (rise * (1.0 - rise) * 4.0).min(1.0);
        let r = (1.4 + s * 2.2) * k;
        ui.arc(
            [x, y],
            0.0,
            r,
            0.0,
            std::f32::consts::TAU,
            8,
            theme::fade(theme::GOLD, a),
        );
    }
}

/// Two rows of wheat stalks swaying along the bottom edge.
fn draw_wheat(ui: &mut UiDraw, w: f32, h: f32, k: f32, time: f32) {
    let straw = theme::rgb(196, 160, 82, 1.0);
    let grain = theme::rgb(238, 192, 84, 1.0);
    for (layer, (pitch, height, alpha)) in [(26.0, 78.0, 0.5), (22.0, 58.0, 0.9)]
        .into_iter()
        .enumerate()
    {
        let pitch = pitch * k;
        let n = (w / pitch) as u32 + 2;
        for i in 0..n {
            let s = hash(i + layer as u32 * 977);
            let jitter = (s & 0xFF) as f32 / 255.0;
            let x = i as f32 * pitch + jitter * pitch * 0.8;
            let tall = (height + ((s >> 8) & 0x3F) as f32 * 0.9) * k;
            let sway = (time * 1.3 + x * 0.011 + layer as f32).sin() * 9.0 * k
                + (time * 0.5 + x * 0.004).sin() * 5.0 * k;
            let base = [x, h + 4.0];
            let tip = [x + sway, h - tall];
            let dim = 0.55 + 0.45 * layer as f32;
            ui.line(base, tip, 2.2 * k, theme::fade(straw, alpha * dim));
            // Grain head: pairs of leaflets down from the tip.
            for j in 0..5 {
                let t = j as f32 * 0.07;
                let p = [
                    tip[0] + (base[0] - tip[0]) * t,
                    tip[1] + (base[1] - tip[1]) * t,
                ];
                let wing = (5.5 - j as f32 * 0.5) * k;
                let col = theme::fade(grain, alpha * dim);
                ui.tri(
                    p,
                    [p[0] - wing, p[1] - 8.0 * k],
                    [p[0] - 1.0 * k, p[1] + 1.0 * k],
                    col,
                );
                ui.tri(
                    p,
                    [p[0] + wing, p[1] - 8.0 * k],
                    [p[0] + 1.0 * k, p[1] + 1.0 * k],
                    col,
                );
            }
        }
    }
}

/// Compact logo in the top-left corner of sub-menus.
fn draw_brand_corner(ui: &mut UiDraw, w: u32, h: u32, time: f32) {
    let k = theme::menu_k((w, h));
    let y = 40.0 * k;
    theme::icon(
        ui,
        Icon::Wheat,
        [46.0 * k, y + (time * 2.0).sin() * 1.5],
        34.0 * k,
    );
    theme::text_left(
        ui,
        true,
        26.0 * k,
        74.0 * k + 2.0,
        y + 2.0,
        "VOXEL-GAME",
        [0.0, 0.0, 0.0, 0.5],
    );
    theme::text_left(ui, true, 26.0 * k, 74.0 * k, y, "VOXEL-GAME", theme::GOLD);
}

/// Small keyboard-key chip followed by its meaning; returns the right edge.
fn keycap(ui: &mut UiDraw, x: f32, cy: f32, k: f32, key: &str, meaning: &str) -> f32 {
    let size = 12.0 * k;
    let kw = (ui.text_width(true, size, key) + 14.0 * k).max(22.0 * k);
    let kh = 20.0 * k;
    ui.rounded_rect(
        x,
        cy - kh * 0.5 + 1.5,
        kw,
        kh,
        5.0 * k,
        [0.0, 0.0, 0.0, 0.4],
    );
    ui.rounded_rect(
        x,
        cy - kh * 0.5,
        kw,
        kh,
        5.0 * k,
        theme::rgb(150, 160, 160, 0.8),
    );
    ui.rounded_gradient(
        (x + 1.0, cy - kh * 0.5 + 1.0, kw - 2.0, kh - 2.0),
        4.0 * k,
        theme::rgb(70, 82, 86, 1.0),
        theme::rgb(40, 50, 54, 1.0),
    );
    theme::text_center(ui, true, size, [x + kw * 0.5, cy], key, theme::INK);
    let tx = x + kw + 6.0 * k;
    theme::text_left(ui, false, 13.0 * k, tx, cy, meaning, theme::MUTED);
    tx + ui.text_width(false, 13.0 * k, meaning) + 14.0 * k
}

#[allow(clippy::too_many_arguments)]
fn draw_entry(
    ui: &mut UiDraw,
    r: Rect,
    k: f32,
    entry: Entry,
    enabled: bool,
    glow: f32,
    pressed: bool,
    sub: Option<&str>,
) {
    let (x, y, w, h) = r;
    let was = ui.opacity();
    if !enabled {
        ui.set_opacity(was * 0.4);
    }
    let glow = if enabled { glow } else { 0.0 };
    let down = pressed && glow > 0.5;
    let radius = 12.0 * k;
    let y = y - glow * 1.5 * k + if down { 2.0 * k } else { 0.0 };
    ui.rounded_rect(x, y + 3.0, w, h, radius, [0.0, 0.0, 0.0, 0.3]);
    let lerp = |a: theme::Color, b: theme::Color| -> theme::Color {
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * glow)
    };
    let border = lerp(theme::rgb(130, 150, 150, 0.4), theme::GOLD);
    ui.rounded_rect(x, y, w, h, radius, border);
    let (top, bottom) = if down {
        (theme::rgb(112, 86, 34, 0.98), theme::rgb(70, 52, 22, 0.98))
    } else {
        (
            lerp(theme::rgb(40, 52, 56, 0.92), theme::rgb(74, 98, 92, 0.96)),
            lerp(theme::rgb(22, 30, 34, 0.92), theme::rgb(36, 54, 54, 0.96)),
        )
    };
    ui.rounded_gradient(
        (x + 1.5, y + 1.5, w - 3.0, h - 3.0),
        radius - 1.5,
        top,
        bottom,
    );
    // Gold bar growing from the left edge.
    if glow > 0.01 {
        ui.rounded_rect(
            x + 3.0 * k,
            y + h * 0.18,
            (3.0 + 3.0 * glow) * k,
            h * 0.64,
            2.0 * k,
            theme::fade(theme::GOLD, glow),
        );
    }
    // Icon chip.
    let chip = [x + 14.0 * k + 19.0 * k, y + h * 0.5];
    ui.rounded_rect(
        chip[0] - 20.0 * k,
        chip[1] - 20.0 * k,
        40.0 * k,
        40.0 * k,
        10.0 * k,
        theme::rgb(8, 12, 14, 0.62),
    );
    theme::icon(ui, entry.icon(), chip, 26.0 * k);
    let tx = x + 70.0 * k;
    let ink = if !enabled {
        theme::MUTED
    } else if down {
        theme::WHITE
    } else {
        lerp(theme::INK, theme::GOLD)
    };
    let slide = glow * 3.0 * k;
    match sub {
        Some(sub) => {
            theme::text_left(
                ui,
                true,
                21.0 * k,
                tx + slide,
                y + h * 0.5 - 9.0 * k,
                entry.label(),
                ink,
            );
            let sub = theme::fit(ui, false, 14.0 * k, sub, w - 70.0 * k - 40.0 * k);
            theme::text_left(
                ui,
                false,
                14.0 * k,
                tx + slide,
                y + h * 0.5 + 13.0 * k,
                &sub,
                theme::MUTED,
            );
        }
        None => theme::text_left(
            ui,
            true,
            22.0 * k,
            tx + slide,
            y + h * 0.5,
            entry.label(),
            ink,
        ),
    }
    // Chevron slides in on hover.
    if glow > 0.02 {
        let c = [x + w - 24.0 * k + (1.0 - glow) * -8.0 * k, y + h * 0.5];
        let col = theme::fade(theme::GOLD, glow);
        ui.line(
            [c[0] - 5.0 * k, c[1] - 8.0 * k],
            [c[0] + 3.0 * k, c[1]],
            3.0 * k,
            col,
        );
        ui.line(
            [c[0] + 3.0 * k, c[1]],
            [c[0] - 5.0 * k, c[1] + 8.0 * k],
            3.0 * k,
            col,
        );
    }
    ui.set_opacity(was);
}

fn draw_main_board(ui: &mut UiDraw, width: u32, height: u32, snap: &MenuSnapshot) {
    let l = main_layout((width, height));
    let k = l.k;
    let (x, y, w, h) = l.panel;
    let time = snap.time;
    theme::glass(ui, l.panel, k);
    theme::accent(ui, l.panel, k, theme::GOLD);
    let mid = x + w * 0.5;
    // Title lockup with swaying wheat.
    let title = "VOXEL-GAME";
    let size = 46.0 * k;
    let tw = ui.text_width(true, size, title);
    theme::text_center(
        ui,
        true,
        size,
        [mid + 2.0, y + 74.0 * k + 3.0],
        title,
        [0.0, 0.0, 0.0, 0.55],
    );
    theme::text_center(ui, true, size, [mid, y + 74.0 * k], title, theme::GOLD);
    for (n, side) in [-1.0f32, 1.0].into_iter().enumerate() {
        let sway = (time * 1.8 + n as f32 * 1.7).sin();
        let at = [
            mid + side * (tw * 0.5 + 34.0 * k) + sway * 3.0 * k,
            y + 72.0 * k - sway.abs() * 1.5 * k,
        ];
        theme::icon(ui, Icon::Wheat, at, 52.0 * k);
    }
    let sub = "F A R M S T E A D";
    theme::text_center(
        ui,
        true,
        15.0 * k,
        [mid, y + 118.0 * k],
        sub,
        theme::fade(theme::INK, 0.75),
    );
    // Divider with a diamond.
    let dy = y + 146.0 * k;
    let line = theme::fade(theme::GOLD, 0.45);
    ui.rect(x + 54.0 * k, dy, w * 0.5 - 54.0 * k - 12.0 * k, 1.5, line);
    ui.rect(mid + 12.0 * k, dy, w * 0.5 - 54.0 * k - 12.0 * k, 1.5, line);
    let d = 5.0 * k;
    ui.tri([mid - d, dy], [mid, dy - d], [mid + d, dy], theme::GOLD);
    ui.tri([mid - d, dy], [mid, dy + d], [mid + d, dy], theme::GOLD);

    for (i, entry) in Entry::ALL.iter().enumerate() {
        let enabled = entry.enabled(snap.has_saves);
        let sub = match entry {
            Entry::Continue if !enabled => Some("No saved worlds yet".to_owned()),
            Entry::Continue => Some(snap.continue_hint.clone()).filter(|s| !s.is_empty()),
            Entry::LoadSave if !enabled => Some("No saved worlds yet".to_owned()),
            Entry::Multiplayer => Some("Host or join a game".to_owned()),
            _ => None,
        };
        draw_entry(
            ui,
            l.items[i],
            k,
            *entry,
            enabled,
            snap.anim[i],
            snap.pressed,
            sub.as_deref(),
        );
    }
    // Footer: key hints or the status line.
    let fy = y + h - 30.0 * k;
    if snap.status.is_empty() {
        let mut at = x + 28.0 * k;
        at = keycap(ui, at, fy, k, "↑ ↓", "Navigate");
        at = keycap(ui, at, fy, k, "Enter", "Select");
        keycap(ui, at, fy, k, "Esc", "Quit");
    } else {
        theme::text_center(ui, true, 14.0 * k, [mid, fy], &snap.status, theme::WARN);
    }
    // Version badge.
    let badge = version::version_line();
    let bw = ui.text_width(false, 13.0 * k, &badge) + 24.0 * k;
    let bh = 26.0 * k;
    let bx = width as f32 - bw - 16.0 * k;
    let by = height as f32 - bh - 14.0 * k;
    ui.rounded_rect(bx, by, bw, bh, bh * 0.5, [0.0, 0.0, 0.0, 0.45]);
    ui.rounded_rect(bx, by, bw, bh, bh * 0.5, theme::rgb(190, 158, 92, 0.25));
    ui.rounded_rect(
        bx + 1.0,
        by + 1.0,
        bw - 2.0,
        bh - 2.0,
        bh * 0.5 - 1.0,
        theme::rgb(12, 18, 20, 0.7),
    );
    theme::text_center(
        ui,
        false,
        13.0 * k,
        [bx + bw * 0.5, by + bh * 0.5],
        &badge,
        theme::MUTED,
    );
}

// ---------------------------------------------------------------------
// Error / connecting popup
// ---------------------------------------------------------------------

/// `(panel, button)` of the popup.
fn modal_layout(surface: (u32, u32)) -> (Rect, Rect) {
    let k = theme::menu_k(surface);
    let w = (540.0 * k).min(surface.0 as f32 - 24.0);
    let h = 270.0 * k;
    let x = (surface.0 as f32 - w) * 0.5;
    let y = (surface.1 as f32 - h) * 0.5;
    (
        (x, y, w, h),
        (
            x + (w - 200.0 * k) * 0.5,
            y + h - 46.0 * k - 24.0 * k,
            200.0 * k,
            46.0 * k,
        ),
    )
}

fn draw_modal(
    ui: &mut UiDraw,
    surface: (u32, u32),
    modal: &ModalView,
    time: f32,
    hover: bool,
    pressed: bool,
) {
    let k = theme::menu_k(surface);
    theme::scrim(ui, surface, 0.62);
    let (panel, button) = modal_layout(surface);
    let (x, y, w, _) = panel;
    let cx = x + w * 0.5;
    theme::panel(ui, panel, k);
    let (accent, text, label, tone) = match modal {
        ModalView::Error(msg) => (theme::BAD, msg.as_str(), "OK", Tone::Primary),
        ModalView::Connecting(msg) => (theme::INFO, msg.as_str(), "Cancel", Tone::Neutral),
        ModalView::None => return,
    };
    theme::accent(ui, panel, k, accent);
    if matches!(modal, ModalView::Connecting(_)) {
        theme::spinner(ui, [cx, y + 58.0 * k], 26.0 * k, time, theme::GOLD);
    } else {
        theme::icon(ui, Icon::Warning, [cx, y + 58.0 * k], 52.0 * k);
    }
    let lines = theme::wrap(ui, true, 20.0 * k, text, w - 72.0 * k);
    for (i, line) in lines.iter().take(3).enumerate() {
        theme::text_center(
            ui,
            true,
            20.0 * k,
            [cx, y + 116.0 * k + i as f32 * 26.0 * k],
            line,
            theme::INK,
        );
    }
    theme::button_tone(
        ui,
        button,
        k,
        None,
        label,
        20.0 * k,
        State {
            selected: true,
            hover,
            pressed,
        },
        true,
        tone,
    );
}

fn item_color(selected: bool, hover: bool, pressed: bool) -> [f32; 4] {
    State {
        selected,
        hover,
        pressed,
    }
    .ink()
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
        (
            "View distance".into(),
            format!("{:.0}%", settings.view_distance_scale * 100.0),
        ),
        ("Distance presets".into(), settings.view_distance_label()),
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
    theme::scrim(ui, (width, height), 0.35);
    if let Some(snap) = settings_open {
        draw_settings_board(ui, width, height, snap, true);
        return;
    }
    crate::pause::draw_pause(ui, width, height, pause);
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
        assert_eq!(labels[ui::VIDEO_PRESETS].0, "Distance presets");
        assert_eq!(labels[ui::VIDEO_UPSCALING].0, "Upscaling");
        assert!(ui::video_hint(ui::VIDEO_RENDER_SCALE).is_some_and(|h| h.contains("65–75%")));
        assert!(ui::video_hint(ui::VIDEO_VIEW_DISTANCE).is_some());
        assert!(ui::video_hint(ui::VIDEO_PRESETS).is_some());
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
        assert_eq!(
            *play.lock().unwrap(),
            Some(MenuAction::NewGame { host: false })
        );

        *play.lock().unwrap() = None;
        // Continue needs a save: disabled (no request) without one.
        menu.force_saves_for_test(0);
        menu.select_for_test(1);
        menu.activate_for_test(&step);
        assert_eq!(*play.lock().unwrap(), None);
        menu.force_saves_for_test(2);
        menu.select_for_test(1);
        menu.activate_for_test(&step);
        assert!(!app.exit_requested());
        assert_eq!(
            *play.lock().unwrap(),
            Some(MenuAction::Continue { host: false })
        );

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

    fn menu() -> MenuSim {
        let play = Arc::new(Mutex::new(None));
        let size = Arc::new(Mutex::new((1600, 900)));
        let settings = Arc::new(Mutex::new(GameSettings::default()));
        MenuSim::new(true, play, size, settings, MenuShot::Main)
    }

    #[test]
    fn disabled_entries_without_saves_are_skipped_and_unclickable() {
        let mut m = menu();
        m.force_saves_for_test(0);
        assert!(!Entry::Continue.enabled(false));
        assert!(!Entry::LoadSave.enabled(false));
        assert!(Entry::NewGame.enabled(false) && Entry::Multiplayer.enabled(false));
        m.selected = Entry::NewGame as usize;
        m.step_selection(1);
        assert_eq!(m.selected, Entry::Multiplayer as usize);
        m.step_selection(-1);
        assert_eq!(m.selected, Entry::NewGame as usize);
        m.step_selection(-1);
        assert_eq!(m.selected, Entry::Quit as usize);
        // Mouse: the Continue / Load Save rows do not register hovers.
        let l = main_layout((1600, 900));
        let c = l.items[Entry::Continue as usize];
        assert_eq!(m.hit_main(c.0 + 10.0, c.1 + 10.0), None);
        let n = l.items[Entry::NewGame as usize];
        assert_eq!(m.hit_main(n.0 + 10.0, n.1 + 10.0), Some(0));
        // With a save they come alive.
        m.force_saves_for_test(1);
        assert_eq!(m.hit_main(c.0 + 10.0, c.1 + 10.0), Some(1));
    }

    #[test]
    fn selection_moves_off_an_entry_that_becomes_disabled() {
        let mut m = menu();
        m.force_saves_for_test(2);
        m.selected = Entry::LoadSave as usize;
        m.force_saves_for_test(0);
        assert_eq!(m.selected, 0);
    }

    #[test]
    fn error_popup_connecting_overlay_and_cancel_contract() {
        let mut m = menu();
        assert!(!m.take_cancel_join());
        m.set_connecting(Some("Connecting…".into()));
        assert!(matches!(m.snapshot().modal, ModalView::Connecting(_)));
        m.cancel_join = true;
        assert!(m.take_cancel_join());
        assert!(!m.take_cancel_join());
        m.set_connecting(None);
        assert_eq!(m.snapshot().modal, ModalView::None);
        m.show_error("Host/Server is outdated!");
        assert_eq!(
            m.snapshot().modal,
            ModalView::Error("Host/Server is outdated!".into())
        );
        // A failed join replaces the connecting overlay.
        m.set_connecting(Some("x".into()));
        m.show_error("boom");
        assert_eq!(m.snapshot().modal, ModalView::Error("boom".into()));
        // `None` never dismisses an error.
        m.set_connecting(None);
        assert!(matches!(m.snapshot().modal, ModalView::Error(_)));
    }

    #[test]
    fn menu_actions_cover_the_contract() {
        let join = MenuAction::Join {
            addr: "1.2.3.4:43933".parse().unwrap(),
            invite: true,
        };
        assert!(join.is_join() && join.enters_play() && !join.loads_save());
        assert!(
            MenuAction::LoadSlot {
                slot: 2,
                host: true
            }
            .hosts()
        );
        assert!(
            MenuAction::LoadSlot {
                slot: 2,
                host: false
            }
            .loads_save()
        );
        assert!(MenuAction::NewGame { host: true }.hosts());
        assert!(!MenuAction::Continue { host: false }.hosts());
    }

    #[test]
    fn main_layout_fits_common_windows_without_overlap() {
        for surface in [(1600, 900), (1280, 720), (1920, 1080), (1024, 600)] {
            let l = main_layout(surface);
            let (px, py, pw, ph) = l.panel;
            assert!(px >= 0.0 && py >= 0.0 && px + pw <= surface.0 as f32);
            assert!(py + ph <= surface.1 as f32 + 1.0, "{surface:?} {py} {ph}");
            for w in l.items.windows(2) {
                assert!(w[0].1 + w[0].3 <= w[1].1, "rows overlap at {surface:?}");
            }
            let last = l.items[6];
            assert!(last.1 + last.3 <= py + ph);
        }
    }
}
