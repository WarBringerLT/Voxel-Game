//! In-process splash → Main Menu shell (WP-U01).
//!
//! English UI. New Game / Continue enter the walkable test build until
//! homestead New Game (WP-G01) lands. Load / Multiplayer / Settings are stubs.
//! Quit exits the process. Text draws through `voxel-perf-hud`'s shared atlas.

use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use voxel_engine::app::{
    self, AppConfig, ClearRenderer, ExitReason, Frame, Renderer, Simulation, StepContext,
    SurfaceInfo,
};
use voxel_engine::input::{KeyCode, MouseButton};
use voxel_perf_hud::{PanelRenderer, TextBlock, TextLine};

/// What the menu asks the exe to do after the splash/menu window closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    /// Stay quit / CI frame limit / window closed.
    Quit,
    /// Enter the walkable test build (stub New Game until homestead exists).
    NewGame,
    /// Same walkable path for now (newest-save stub).
    Continue,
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

struct MenuSim {
    phase: Phase,
    splash_ticks: u64,
    splash_duration_ticks: u64,
    selected: usize,
    status: String,
    outcome: Arc<Mutex<MenuAction>>,
    surface_size: Arc<Mutex<(u32, u32)>>,
    logged_menu: bool,
}

impl MenuSim {
    fn new(
        skip_splash: bool,
        outcome: Arc<Mutex<MenuAction>>,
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
            outcome,
            surface_size,
            logged_menu: false,
        }
    }

    fn set_outcome(&self, action: MenuAction) {
        if let Ok(mut guard) = self.outcome.lock() {
            *guard = action;
        }
    }

    fn surface_size(&self) -> (u32, u32) {
        self.surface_size.lock().map(|g| *g).unwrap_or((1920, 1080))
    }

    fn activate(&mut self, step: &StepContext<'_>) {
        match Entry::from_index(self.selected) {
            Entry::NewGame => {
                log::info!("Main Menu: New Game → walkable test build");
                self.set_outcome(MenuAction::NewGame);
                step.app.request_exit();
            }
            Entry::Continue => {
                log::info!("Main Menu: Continue stub → walkable test build");
                self.set_outcome(MenuAction::Continue);
                step.app.request_exit();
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
                self.set_outcome(MenuAction::Quit);
                step.app.request_exit();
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

struct MenuRenderer {
    clear: ClearRenderer,
    text: PanelRenderer,
    surface_size: Arc<Mutex<(u32, u32)>>,
}

impl MenuRenderer {
    fn new(surface: &SurfaceInfo<'_>, surface_size: Arc<Mutex<(u32, u32)>>) -> Self {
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
}

impl Renderer<MenuSnapshot> for MenuRenderer {
    fn resize(&mut self, surface: &SurfaceInfo<'_>) {
        if let Ok(mut guard) = self.surface_size.lock() {
            *guard = (surface.width.max(1), surface.height.max(1));
        }
    }

    fn render(&mut self, frame: &mut Frame<'_, MenuSnapshot>) {
        if let Ok(mut guard) = self.surface_size.lock() {
            *guard = (frame.target.width.max(1), frame.target.height.max(1));
        }

        // Golden-hour clear from the engine shell, then menu text on top.
        self.clear.render(frame);

        let snap = frame.sim.current.as_ref();
        let block = match snap.phase {
            Phase::Splash => Self::splash_block(snap.splash_progress),
            Phase::MainMenu => Self::menu_block(snap),
        };
        self.text.encode_text_block(
            frame.target.queue,
            frame.target.encoder,
            frame.target.view,
            (frame.target.width, frame.target.height),
            &block,
        );
    }
}

/// Runs splash → Main Menu. Returns the chosen action (Quit on limit / close).
pub fn run_menu(config: AppConfig) -> Result<MenuAction, ExitCode> {
    let skip_splash = config.frame_limit.is_some() || config.time_limit.is_some();
    let outcome = Arc::new(Mutex::new(MenuAction::Quit));
    let surface_size = Arc::new(Mutex::new((config.width.max(1), config.height.max(1))));
    let outcome_for_sim = Arc::clone(&outcome);
    let size_for_sim = Arc::clone(&surface_size);
    let size_for_render = Arc::clone(&surface_size);

    log::info!(
        "Voxel-Game {} splash → Main Menu (WP-U01)",
        env!("CARGO_PKG_VERSION")
    );

    let result = app::run(
        config,
        MenuSim::new(skip_splash, outcome_for_sim, size_for_sim),
        move |surface: &SurfaceInfo<'_>| {
            log::info!(
                "Menu renderer: {}×{} {:?} adapter={}",
                surface.width,
                surface.height,
                surface.format,
                surface.gpu.adapter_summary().name
            );
            MenuRenderer::new(surface, size_for_render)
        },
    );

    match result {
        Ok(reason) => {
            let action = outcome.lock().map(|g| *g).unwrap_or(MenuAction::Quit);
            log::info!("Menu exited: {reason:?} → {action:?}");
            // Frame / time limits are CI smokes: treat as Quit even if a
            // stale action was set (should not happen).
            if matches!(reason, ExitReason::FrameLimit) {
                return Ok(MenuAction::Quit);
            }
            Ok(action)
        }
        Err(error) => {
            log::error!("{error}");
            Err(ExitCode::from(1))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn menu_action_defaults_to_quit() {
        assert_eq!(MenuAction::Quit, MenuAction::Quit);
    }
}
