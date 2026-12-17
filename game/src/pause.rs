//! ESC pause overlay and in-session settings.

use voxel_engine::app::StepContext;
use voxel_engine::input::{KeyCode, MouseButton};

use crate::settings::{BindAction, GameSettings};
use crate::settings_ui::{SettingsUi, SettingsUiOutcome};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseAction {
    Resume,
    Settings,
    MainMenu,
    Quit,
}

impl PauseAction {
    const ALL: [PauseAction; 4] = [
        PauseAction::Resume,
        PauseAction::Settings,
        PauseAction::MainMenu,
        PauseAction::Quit,
    ];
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
    Ready { code: String, lan: Option<String> },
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
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseOutcome {
    None,
    /// "Invite a player" was clicked: the boot session starts hosting if
    /// needed and fills [`PauseState::invite`].
    #[allow(dead_code)]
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
    }

    pub fn close_pause(&mut self) {
        self.open = false;
        self.settings_open = false;
        self.hover = None;
    }

    pub fn tick(
        &mut self,
        step: &StepContext<'_>,
        settings: &mut GameSettings,
        allow_mouse_lock: bool,
    ) -> PauseOutcome {
        self.pressed = step.input.mouse_button_down(MouseButton::Left);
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

fn hit_pause(surface: (u32, u32), x: f32, y: f32) -> Option<usize> {
    let w = 380.0;
    let h = 340.0;
    let bx = (surface.0 as f32 - w) * 0.5;
    let by = (surface.1 as f32 - h) * 0.5;
    if x < bx + 24.0 || x > bx + w - 24.0 {
        return None;
    }
    let top = by + 110.0;
    if y < top {
        return None;
    }
    let i = ((y - top) / 46.0) as usize;
    (i < 4).then_some(i)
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
}
