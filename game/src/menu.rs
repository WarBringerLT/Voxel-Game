//! In-process splash → Main Menu shell (WP-U01).
//!
//! English UI. New Game / Continue request play (walkable stub until homestead
//! New Game / WP-G01). Load / Multiplayer / Settings are stubs. Quit exits.
//!
//! **Event-loop invariant:** New Game / Continue must *not* tear down the
//! winit [`EventLoop`](winit::event_loop::EventLoop). The boot session
//! ([`crate::session`]) switches mode inside the same `app::run`. Calling
//! `app::run` again after the menu would panic with
//! `EventLoop can't be recreated`.

use std::sync::{Arc, Mutex};

use voxel_engine::app::{
    ClearRenderer, Frame, RenderTarget, Renderer, Simulation, StepContext, SurfaceInfo,
};
use voxel_engine::input::{KeyCode, MouseButton};
use voxel_perf_hud::{PanelRenderer, TextBlock, TextLine};

/// What the menu asks the boot session to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    /// Stay quit / CI frame limit / window closed.
    /// Constructed in tests and `enters_play`; runtime Quit calls `request_exit`.
    #[allow(dead_code)]
    Quit,
    /// Enter the walkable test build (stub New Game until homestead exists).
    NewGame,
    /// Same walkable path for now (newest-save stub).
    Continue,
}

impl MenuAction {
    /// New Game / Continue enter play; Quit does not.
    pub const fn enters_play(self) -> bool {
        matches!(self, Self::NewGame | Self::Continue)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Splash,
    MainMenu,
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

const MENU_SCALE: u32 = 3;
const MENU_PAD: u32 = 24;
const MENU_MAX_COLS: u32 = 28;
/// Title + blank + hint precede the six entries.
const MENU_HEADER_LINES: u32 = 3;

/// Snapshot shared with the menu renderer.
#[derive(Debug, Clone)]
pub struct MenuSnapshot {
    phase: Phase,
    selected: usize,
    status: String,
    splash_progress: f32,
}

/// Simulation for splash → Main Menu. Owned by the boot [`crate::session`].
pub struct MenuSim {
    phase: Phase,
    splash_ticks: u64,
    splash_duration_ticks: u64,
    selected: usize,
    status: String,
    /// New Game / Continue — consumed by the session without exiting the loop.
    play_intent: Arc<Mutex<Option<MenuAction>>>,
    surface_size: Arc<Mutex<(u32, u32)>>,
    logged_menu: bool,
}

impl MenuSim {
    pub fn new(
        skip_splash: bool,
        play_intent: Arc<Mutex<Option<MenuAction>>>,
        surface_size: Arc<Mutex<(u32, u32)>>,
    ) -> Self {
        let splash_duration_ticks = if skip_splash { 0 } else { 60 }; // ~1 s @ 60 Hz
        Self {
            phase: if skip_splash {
                Phase::MainMenu
            } else {
                Phase::Splash
            },
            splash_ticks: 0,
            splash_duration_ticks,
            selected: 0,
            status: String::new(),
            play_intent,
            surface_size,
            logged_menu: false,
        }
    }

    fn request_quit(&self, step: &StepContext<'_>) {
        // Quit is the only menu action that ends the one process EventLoop.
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
                // Do not request_exit: winit allows only one EventLoop per process.
                self.request_play(MenuAction::NewGame);
            }
            Entry::Continue => {
                log::info!("Main Menu: Continue stub → walkable test build");
                self.request_play(MenuAction::Continue);
            }
            Entry::LoadSave => {
                self.status = "Load Save: not available yet".to_owned();
                log::info!("{}", self.status);
            }
            Entry::Multiplayer => {
                self.status = "Multiplayer: not available yet".to_owned();
                log::info!("{}", self.status);
            }
            Entry::Settings => {
                self.status = "Settings: not available yet".to_owned();
                log::info!("{}", self.status);
            }
            Entry::Quit => {
                log::info!("Main Menu: Quit");
                self.request_quit(step);
            }
        }
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<usize> {
        let (width, height) = self.surface_size();
        let scale = MENU_SCALE;
        let pad = MENU_PAD;
        let line_h = PanelRenderer::line_height(scale);
        let char_w = PanelRenderer::char_width(scale);
        let lines = menu_line_count();
        let panel_w = pad * 2 + MENU_MAX_COLS * char_w;
        let panel_h = pad * 2 + lines as u32 * line_h;
        let origin_x = width.saturating_sub(panel_w) / 2;
        let origin_y = height.saturating_sub(panel_h) / 2;

        let px = x as u32;
        let py = y as u32;
        if px < origin_x + pad || px >= origin_x + panel_w.saturating_sub(pad) {
            return None;
        }
        if py < origin_y + pad {
            return None;
        }
        let row = (py - origin_y - pad) / line_h;
        if row < MENU_HEADER_LINES {
            return None;
        }
        let entry_i = (row - MENU_HEADER_LINES) as usize;
        if entry_i < Entry::ALL.len() {
            Some(entry_i)
        } else {
            None
        }
    }

    /// Selects a menu row (for unit tests).
    #[cfg(test)]
    pub fn select_for_test(&mut self, index: usize) {
        self.selected = index % Entry::ALL.len();
        self.phase = Phase::MainMenu;
    }

    /// Activates the current selection (for unit tests).
    #[cfg(test)]
    pub fn activate_for_test(&mut self, step: &StepContext<'_>) {
        self.activate(step);
    }
}

fn menu_line_count() -> usize {
    // title, blank, hint, 6 entries, blank, status
    MENU_HEADER_LINES as usize + Entry::ALL.len() + 2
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
                    log::info!("Main Menu ready (Up/Down + Enter, or click; Quit exits)");
                }

                let n = Entry::ALL.len();
                if step.input.key_pressed(KeyCode::ArrowUp) || step.input.key_pressed(KeyCode::KeyW)
                {
                    self.selected = (self.selected + n - 1) % n;
                    self.status.clear();
                }
                if step.input.key_pressed(KeyCode::ArrowDown)
                    || step.input.key_pressed(KeyCode::KeyS)
                {
                    self.selected = (self.selected + 1) % n;
                    self.status.clear();
                }
                if step.input.key_pressed(KeyCode::Enter) || step.input.key_pressed(KeyCode::Space)
                {
                    self.activate(step);
                }

                if let Some((cx, cy)) = step.input.cursor_position() {
                    if let Some(i) = self.hit_test(cx, cy) {
                        self.selected = i;
                        if step.input.mouse_button_pressed(MouseButton::Left) {
                            self.activate(step);
                        }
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
        MenuSnapshot {
            phase: self.phase,
            selected: self.selected,
            status: self.status.clone(),
            splash_progress,
        }
    }
}

/// Menu clear + atlas text. Also used by the boot session renderer.
pub struct MenuRenderer {
    clear: ClearRenderer,
    text: PanelRenderer,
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
        }
    }

    fn menu_block(snap: &MenuSnapshot) -> TextBlock {
        let idle = [0.88, 0.90, 0.84, 1.0];
        let selected = [0.98, 0.86, 0.35, 1.0];
        let muted = [0.55, 0.58, 0.50, 1.0];
        let mut lines = Vec::with_capacity(menu_line_count());
        lines.push(TextLine::new("VOXEL-GAME", [0.98, 0.90, 0.55, 1.0]));
        lines.push(TextLine::new("", idle));
        lines.push(TextLine::new("Up/Down  Enter   Esc quits", muted));
        for (i, entry) in Entry::ALL.iter().enumerate() {
            let mark = if i == snap.selected { ">" } else { " " };
            let color = if i == snap.selected { selected } else { idle };
            lines.push(TextLine::new(format!("{mark} {}", entry.label()), color));
        }
        lines.push(TextLine::new("", idle));
        let status = if snap.status.is_empty() {
            "New Game opens the walkable test map"
        } else {
            snap.status.as_str()
        };
        lines.push(TextLine::new(status, muted));
        TextBlock {
            lines,
            scale: MENU_SCALE,
            pad: MENU_PAD,
            origin: (0, 0),
            centered: true,
            panel_bg: Some([0.05, 0.07, 0.06, 0.82]),
        }
    }

    /// Draws splash or menu into an existing session frame (any snapshot type).
    pub fn draw_on_frame<S>(&mut self, frame: &mut Frame<'_, S>, snap: &MenuSnapshot) {
        if let Ok(mut guard) = self.surface_size.lock() {
            *guard = (frame.target.width.max(1), frame.target.height.max(1));
        }
        self.clear.render(frame);
        self.encode_text(&mut frame.target, snap);
    }

    /// Clear + one centred text panel (loading screen).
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

    fn encode_text(&mut self, target: &mut RenderTarget<'_>, snap: &MenuSnapshot) {
        let block = match snap.phase {
            Phase::Splash => Self::splash_block(snap.splash_progress),
            Phase::MainMenu => Self::menu_block(snap),
        };
        self.text.encode_text_block(
            target.queue,
            target.encoder,
            target.view,
            (target.width, target.height),
            &block,
        );
    }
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
        let mut menu = MenuSim::new(true, Arc::clone(&play), size);

        // New Game is index 0.
        menu.select_for_test(0);
        menu.activate_for_test(&step);
        assert!(
            !app.exit_requested(),
            "New Game must keep the process EventLoop alive"
        );
        assert_eq!(*play.lock().unwrap(), Some(MenuAction::NewGame));

        // Continue is index 1.
        *play.lock().unwrap() = None;
        menu.select_for_test(1);
        menu.activate_for_test(&step);
        assert!(!app.exit_requested());
        assert_eq!(*play.lock().unwrap(), Some(MenuAction::Continue));

        // Quit must exit the one EventLoop.
        menu.select_for_test(5);
        menu.activate_for_test(&step);
        assert!(app.exit_requested());

        let _ = workers.shutdown();
    }
}
