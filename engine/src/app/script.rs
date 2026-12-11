//! Scripted input for unattended runs (CI, owner's PC without grabbing devices).
//!
//! Actions go through the same [`InputCollector`](crate::input::InputCollector)
//! as the window, so gameplay code cannot tell scripted input from a real
//! keyboard or mouse. A run can hold W, turn the view, dump a frame and exit
//! without touching the owner's real mouse and keyboard.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use super::handle::lock;
use crate::input::{InputCollector, KeyCode, MouseButton};

/// One scripted action, scheduled at a simulation time.
#[derive(Debug, Clone)]
pub enum ScriptAction {
    /// Press or release a key.
    Key { key: KeyCode, pressed: bool },
    /// Press or release a mouse button.
    MouseButton { button: MouseButton, pressed: bool },
    /// Add raw mouse motion (same units as a captured mouse). Implies capture
    /// for the rest of that tick's input.
    MouseMotion { dx: f32, dy: f32 },
    /// Ask the window to capture or release the cursor.
    CaptureCursor(bool),
    /// Ask the render thread to write the next presented frame to `path`
    /// (PPM, binary P6). Parent directories must already exist.
    CaptureFrame { path: String },
    /// End the loop ([`super::AppHandle::request_exit`]).
    Exit,
}

/// A timed action. `at` is simulation time from the start of the run
/// (`tick * dt`).
#[derive(Debug, Clone)]
pub struct ScriptEvent {
    pub at: Duration,
    pub action: ScriptAction,
}

/// Builder for a list of [`ScriptEvent`]s.
#[derive(Debug, Default, Clone)]
pub struct InputScript {
    events: Vec<ScriptEvent>,
}

impl InputScript {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn at(mut self, at: Duration, action: ScriptAction) -> Self {
        self.events.push(ScriptEvent { at, action });
        self
    }

    /// Hold `key` from `start` for `duration`, then release.
    pub fn hold_key(self, start: Duration, duration: Duration, key: KeyCode) -> Self {
        self.at(start, ScriptAction::Key { key, pressed: true }).at(
            start + duration,
            ScriptAction::Key {
                key,
                pressed: false,
            },
        )
    }

    /// Turn the view by `(dx, dy)` mouse units at `at`.
    pub fn look(self, at: Duration, dx: f32, dy: f32) -> Self {
        self.at(at, ScriptAction::MouseMotion { dx, dy })
    }

    pub fn capture_frame(self, at: Duration, path: impl Into<String>) -> Self {
        self.at(at, ScriptAction::CaptureFrame { path: path.into() })
    }

    pub fn exit_at(self, at: Duration) -> Self {
        self.at(at, ScriptAction::Exit)
    }

    pub fn events(&self) -> &[ScriptEvent] {
        &self.events
    }

    pub(crate) fn into_queue(mut self) -> ScriptQueue {
        self.events
            .sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.at.cmp(&b.at)));
        ScriptQueue {
            pending: Mutex::new(self.events.into()),
        }
    }
}

/// Runtime queue drained by the simulation thread each tick.
pub(crate) struct ScriptQueue {
    pending: Mutex<VecDeque<ScriptEvent>>,
}

/// Side effects a scripted action asks of the rest of the app.
#[derive(Debug, Default)]
pub(crate) struct ScriptEffects {
    pub capture_cursor: Option<bool>,
    pub capture_frame: Option<String>,
    pub exit: bool,
}

impl ScriptQueue {
    /// Applies every event due at or before `sim_time` to `input`.
    pub fn apply(&self, sim_time: Duration, input: &mut InputCollector) -> ScriptEffects {
        let mut effects = ScriptEffects::default();
        let mut pending = lock(&self.pending);
        while pending.front().is_some_and(|event| event.at <= sim_time) {
            let event = pending.pop_front().expect("front checked");
            match event.action {
                ScriptAction::Key { key, pressed } => input.key(key, pressed),
                ScriptAction::MouseButton { button, pressed } => {
                    input.mouse_button(button, pressed);
                }
                ScriptAction::MouseMotion { dx, dy } => {
                    // Scripted look must work without a real grab.
                    if !input.cursor_captured() {
                        input.set_cursor_captured(true);
                    }
                    input.mouse_motion(dx, dy);
                }
                ScriptAction::CaptureCursor(captured) => {
                    input.set_cursor_captured(captured);
                    effects.capture_cursor = Some(captured);
                }
                ScriptAction::CaptureFrame { path } => effects.capture_frame = Some(path),
                ScriptAction::Exit => effects.exit = true,
            }
        }
        effects
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_and_look_feed_the_same_collector_as_the_window() {
        let script = InputScript::new()
            .hold_key(
                Duration::from_millis(0),
                Duration::from_millis(50),
                KeyCode::KeyW,
            )
            .look(Duration::from_millis(10), 12.0, -3.0)
            .exit_at(Duration::from_millis(100));
        let queue = script.into_queue();
        let mut input = InputCollector::default();

        let effects = queue.apply(Duration::from_millis(0), &mut input);
        assert!(!effects.exit);
        let tick = input.take_tick();
        assert!(tick.key_down(KeyCode::KeyW));
        assert!(tick.key_pressed(KeyCode::KeyW));

        let effects = queue.apply(Duration::from_millis(10), &mut input);
        assert!(effects.capture_frame.is_none());
        let tick = input.take_tick();
        assert!(tick.key_down(KeyCode::KeyW));
        assert!(!tick.key_pressed(KeyCode::KeyW));
        assert_eq!(tick.mouse_delta(), (12.0, -3.0));

        let effects = queue.apply(Duration::from_millis(50), &mut input);
        let tick = input.take_tick();
        assert!(!tick.key_down(KeyCode::KeyW));
        assert!(tick.key_released(KeyCode::KeyW));
        assert!(!effects.exit);

        let effects = queue.apply(Duration::from_millis(100), &mut input);
        assert!(effects.exit);
    }
}
