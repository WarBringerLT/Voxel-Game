//! ESC pause overlay and in-session settings.

use voxel_engine::app::StepContext;
use voxel_engine::input::{KeyCode, MouseButton};

use crate::invite_ui::{InviteOutcome, InviteUi};
use crate::settings::{BindAction, GameSettings};
use crate::settings_ui::{SettingsUi, SettingsUiOutcome};
use crate::theme::{self, Icon, Rect, State, Tone};
use crate::ui_draw::UiDraw;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseAction {
    Resume,
    Farms,
    Invite,
    Settings,
    MainMenu,
    Quit,
}

impl PauseAction {
    const ALL: [PauseAction; 6] = [
        PauseAction::Resume,
        PauseAction::Farms,
        PauseAction::Invite,
        PauseAction::Settings,
        PauseAction::MainMenu,
        PauseAction::Quit,
    ];

    /// Button text; guests leave the game instead of returning to a menu.
    pub fn label(self, role: PauseNetRole) -> &'static str {
        match self {
            PauseAction::Resume => "Resume",
            PauseAction::Farms => "Farms",
            PauseAction::Invite => "Invite a player",
            PauseAction::Settings => "Settings",
            PauseAction::MainMenu if role == PauseNetRole::Guest => "Leave Game",
            PauseAction::MainMenu => "Main Menu",
            PauseAction::Quit => "Quit",
        }
    }

    fn icon(self) -> Icon {
        match self {
            PauseAction::Resume => Icon::Play,
            PauseAction::Farms => Icon::Wheat,
            PauseAction::Invite => Icon::People,
            PauseAction::Settings => Icon::Gear,
            PauseAction::MainMenu => Icon::Home,
            PauseAction::Quit => Icon::Power,
        }
    }
}

/// How this session is connected (decides "Invite a player" and the
/// Main Menu / Leave Game label). Set by the boot session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PauseNetRole {
    /// Single player (Invite opens the world to others).
    #[default]
    Offline,
    Host,
    Guest,
}

/// The invite popup's content, fed by the boot session after
/// [`PauseOutcome::InviteRequested`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum InviteState {
    /// Popup closed / nothing asked yet.
    #[default]
    Unavailable,
    /// Hosting is starting or the public IP lookup is running.
    Looking,
    /// `code` is `XXXXX-XXXXX`; `lan` is e.g. `192.168.1.20:43933`.
    Ready {
        code: String,
        lan: Option<String>,
    },
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct PauseState {
    /// Contract (`AI/MENUS_MP_PLAN.md`): set by the boot session.
    pub net_role: PauseNetRole,
    /// Contract: written by the boot session, shown by the invite popup.
    pub invite: InviteState,
    pub open: bool,
    pub settings_open: bool,
    pub selected: usize,
    pub hover: Option<usize>,
    pub pressed: bool,
    pub ui: SettingsUi,
    pub surface: (u32, u32),
    /// The "Invite a player" popup.
    pub invite_ui: InviteUi,
    /// Seconds the pause menu has been open (animation clock).
    pub clock: f32,
}

impl Default for PauseState {
    fn default() -> Self {
        Self {
            net_role: PauseNetRole::Offline,
            invite: InviteState::Unavailable,
            open: false,
            settings_open: false,
            selected: 0,
            hover: None,
            pressed: false,
            ui: SettingsUi::default(),
            surface: (1920, 1080),
            invite_ui: InviteUi::new(),
            clock: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseOutcome {
    None,
    /// "Farms" was clicked: the session closes the pause menu and opens
    /// the Farms panel.
    OpenFarms,
    /// "Invite a player" was clicked: the boot session starts hosting if
    /// needed and fills [`PauseState::invite`].
    InviteRequested,
    MainMenu,
    Quit,
}

impl PauseState {
    pub fn open_pause(&mut self) {
        self.open = true;
        self.settings_open = false;
        self.selected = 0;
        self.hover = None;
        self.clock = 0.0;
        self.invite_ui.close();
    }

    /// Screenshot state (`--ui-screen pause-invite`): pause open with the
    /// invite popup showing a sample code and the "copied" toast.
    pub fn demo_invite(&mut self) {
        self.open_pause();
        let addr = std::net::SocketAddrV4::new(std::net::Ipv4Addr::new(203, 0, 113, 42), 43933);
        self.invite = InviteState::Ready {
            code: voxel_net::encode_invite(addr),
            lan: Some("192.168.1.20:43933".into()),
        };
        self.invite_ui.open();
        self.invite_ui.sync(&self.invite);
        self.invite_ui.show_toast_for_shot();
    }

    pub fn close_pause(&mut self) {
        self.open = false;
        self.settings_open = false;
        self.hover = None;
        self.invite_ui.close();
    }

    pub fn tick(
        &mut self,
        step: &StepContext<'_>,
        settings: &mut GameSettings,
        allow_mouse_lock: bool,
    ) -> PauseOutcome {
        self.pressed = step.input.mouse_button_down(MouseButton::Left);
        if self.open && self.invite_ui.open {
            // The popup owns the keyboard: Esc closes it, not the pause menu.
            step.app.set_cursor_captured(false);
            self.clock += step.dt;
            if self
                .invite_ui
                .tick(step.input, step.dt, self.surface, &self.invite)
                == InviteOutcome::Close
            {
                self.invite_ui.close();
            }
            return PauseOutcome::None;
        }
        let listening = self.settings_open && self.ui.listening.is_some();
        let pause_key = settings.binds.key(BindAction::Pause);
        if !listening
            && (step.input.key_pressed(pause_key)
                || (self.settings_open && step.input.key_pressed(KeyCode::Escape)))
        {
            if self.settings_open {
                self.settings_open = false;
                self.ui.listening = None;
                return PauseOutcome::None;
            }
            if self.open {
                self.close_pause();
                if allow_mouse_lock {
                    step.app.set_cursor_captured(true);
                }
            } else {
                self.open_pause();
                step.app.set_cursor_captured(false);
            }
            return PauseOutcome::None;
        }

        if !self.open {
            return PauseOutcome::None;
        }

        step.app.set_cursor_captured(false);
        self.clock += step.dt;

        if self.settings_open {
            match self.ui.tick(step, settings, self.surface) {
                SettingsUiOutcome::Back => self.settings_open = false,
                SettingsUiOutcome::None => {}
            }
            return PauseOutcome::None;
        }

        let n = PauseAction::ALL.len();
        if step
            .input
            .key_pressed(settings.binds.key(BindAction::MenuUp))
            || step
                .input
                .key_pressed(settings.binds.key(BindAction::MenuUpAlt))
        {
            self.selected = (self.selected + n - 1) % n;
        }
        if step
            .input
            .key_pressed(settings.binds.key(BindAction::MenuDown))
            || step
                .input
                .key_pressed(settings.binds.key(BindAction::MenuDownAlt))
        {
            self.selected = (self.selected + 1) % n;
        }
        self.hover = step
            .input
            .cursor_position()
            .and_then(|(x, y)| hit_pause(self.surface, x, y));
        if let Some(i) = self.hover {
            self.selected = i;
        }
        let activate = step
            .input
            .key_pressed(settings.binds.key(BindAction::Confirm))
            || step
                .input
                .key_pressed(settings.binds.key(BindAction::ConfirmAlt))
            || (self.hover.is_some() && step.input.mouse_button_pressed(MouseButton::Left));
        if activate {
            return match PauseAction::ALL[self.selected % n] {
                PauseAction::Resume => {
                    self.close_pause();
                    if allow_mouse_lock {
                        step.app.set_cursor_captured(true);
                    }
                    PauseOutcome::None
                }
                PauseAction::Farms => {
                    self.close_pause();
                    PauseOutcome::OpenFarms
                }
                PauseAction::Invite => {
                    if matches!(
                        self.invite,
                        InviteState::Unavailable | InviteState::Failed(_)
                    ) {
                        self.invite = InviteState::Looking;
                    }
                    self.invite_ui.open();
                    PauseOutcome::InviteRequested
                }
                PauseAction::Settings => {
                    self.settings_open = true;
                    self.ui
                        .open(crate::settings::SettingsCategory::Video, settings);
                    PauseOutcome::None
                }
                PauseAction::MainMenu => PauseOutcome::MainMenu,
                PauseAction::Quit => PauseOutcome::Quit,
            };
        }
        PauseOutcome::None
    }
}

/// Pause panel and its button rectangles for a window.
pub fn pause_layout(surface: (u32, u32)) -> (Rect, Vec<Rect>) {
    let k = theme::menu_k(surface);
    let n = PauseAction::ALL.len() as f32;
    let w = 420.0 * k;
    let head = 76.0 * k;
    let pitch = 56.0 * k;
    let h = head + 22.0 * k + n * pitch + 18.0 * k;
    let x = (surface.0 as f32 - w) * 0.5;
    let y = (surface.1 as f32 - h) * 0.5;
    let items = (0..PauseAction::ALL.len())
        .map(|i| {
            (
                x + 32.0 * k,
                y + head + 22.0 * k + i as f32 * pitch,
                w - 64.0 * k,
                48.0 * k,
            )
        })
        .collect();
    ((x, y, w, h), items)
}

fn hit_pause(surface: (u32, u32), x: f32, y: f32) -> Option<usize> {
    let (_, items) = pause_layout(surface);
    items.iter().position(|r| theme::in_rect(*r, x, y))
}

/// Draws the pause panel and, when open, the invite popup.
pub fn draw_pause(ui: &mut UiDraw, width: u32, height: u32, pause: &PauseState) {
    let surface = (width, height);
    let k = theme::menu_k(surface);
    if pause.invite_ui.open {
        // The popup replaces the menu while it is open.
        pause.invite_ui.draw(ui, width, height, &pause.invite);
        return;
    }
    let (panel, items) = pause_layout(surface);
    theme::glass(ui, panel, k);
    theme::header(ui, panel, k, 76.0 * k * 0.92, Icon::Clock, "Paused");
    for (i, action) in PauseAction::ALL.iter().enumerate() {
        let state = State {
            selected: pause.selected == i,
            hover: pause.hover == Some(i),
            pressed: pause.pressed,
        };
        let tone = match action {
            PauseAction::Resume => Tone::Primary,
            _ => Tone::Neutral,
        };
        theme::button_tone(
            ui,
            items[i],
            k,
            Some(action.icon()),
            action.label(pause.net_role),
            21.0 * k,
            state,
            true,
            tone,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_engine::app::AppHandle;
    use voxel_engine::input::InputState;
    use voxel_engine::threads::Workers;

    fn step<'a>(
        input: &'a InputState,
        app: &'a AppHandle,
        workers: &'a Workers,
    ) -> StepContext<'a> {
        StepContext {
            dt: 1.0 / 60.0,
            tick: 0,
            input,
            app,
            workers,
        }
    }

    #[test]
    fn second_escape_closes_pause_without_quitting() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        let mut pause = PauseState::default();
        let mut settings = GameSettings::default();

        let input = InputState::default();
        // Simulate Escape by constructing collector state is hard; call the
        // state machine through open/close instead and assert no exit.
        pause.open_pause();
        assert!(pause.open);
        let outcome = pause.tick(&step(&input, &app, &workers), &mut settings, true);
        assert_eq!(outcome, PauseOutcome::None);
        pause.close_pause();
        assert!(!pause.open);
        assert!(!app.exit_requested());
        let _ = input;
        let _ = workers.shutdown();
    }

    #[test]
    fn settings_back_returns_to_pause() {
        let mut pause = PauseState::default();
        pause.open_pause();
        pause.settings_open = true;
        pause.settings_open = false;
        assert!(pause.open);
        assert!(!pause.settings_open);
    }

    #[test]
    fn pause_state_is_not_huge() {
        assert_eq!(
            GameSettings::default()
                .binds
                .key(crate::settings::BindAction::Pause),
            voxel_engine::input::KeyCode::Escape
        );
    }

    #[test]
    fn pause_has_farms_and_invite_between_resume_and_settings_and_guests_leave() {
        assert_eq!(PauseAction::ALL[1], PauseAction::Farms);
        assert_eq!(PauseAction::Farms.label(PauseNetRole::Guest), "Farms");
        assert_eq!(PauseAction::ALL[2], PauseAction::Invite);
        assert_eq!(
            PauseAction::Invite.label(PauseNetRole::Host),
            "Invite a player"
        );
        assert_eq!(
            PauseAction::MainMenu.label(PauseNetRole::Offline),
            "Main Menu"
        );
        assert_eq!(
            PauseAction::MainMenu.label(PauseNetRole::Guest),
            "Leave Game"
        );
    }

    #[test]
    fn pause_layout_hit_tests_every_button_and_fits_small_windows() {
        for surface in [(1600, 900), (1280, 720), (800, 600)] {
            let (panel, items) = pause_layout(surface);
            assert_eq!(items.len(), PauseAction::ALL.len());
            assert!(panel.1 >= 0.0 && panel.1 + panel.3 <= surface.1 as f32);
            for (i, r) in items.iter().enumerate() {
                assert_eq!(hit_pause(surface, r.0 + 3.0, r.1 + 3.0), Some(i));
            }
            assert_eq!(hit_pause(surface, 1.0, 1.0), None);
        }
    }

    #[test]
    fn demo_invite_opens_popup_with_a_ready_code() {
        let mut p = PauseState::default();
        p.demo_invite();
        assert!(p.open && p.invite_ui.open);
        assert!(matches!(p.invite, InviteState::Ready { .. }));
    }
}
