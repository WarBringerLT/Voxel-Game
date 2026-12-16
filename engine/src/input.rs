//! Keyboard and mouse state for the fixed-step simulation (WP-E04).
//!
//! The main thread feeds window events into an [`InputCollector`]. Once per
//! simulation tick the sim thread calls [`InputCollector::take_tick`], which
//! returns an [`InputState`]: what is held right now, plus everything that
//! happened since the previous tick (key and button edges, mouse motion,
//! scroll).
//!
//! Gameplay code should take `&InputState` and `dt` as plain arguments. That
//! keeps it testable without a window: build the input with an
//! `InputCollector`.
//!
//! ```
//! use voxel_engine::input::{InputCollector, KeyCode};
//!
//! let mut collector = InputCollector::default();
//! collector.key(KeyCode::KeyW, true);
//! collector.set_cursor_captured(true);
//! collector.mouse_motion(12.0, -3.0);
//!
//! let input = collector.take_tick();
//! assert!(input.key_down(KeyCode::KeyW));
//! assert!(input.key_pressed(KeyCode::KeyW));
//! assert_eq!(input.axis(KeyCode::KeyS, KeyCode::KeyW), 1.0);
//! assert_eq!(input.mouse_delta(), (12.0, -3.0));
//!
//! // Next tick: still held, but the edge and the motion were consumed.
//! let input = collector.take_tick();
//! assert!(input.key_down(KeyCode::KeyW));
//! assert!(!input.key_pressed(KeyCode::KeyW));
//! assert_eq!(input.mouse_delta(), (0.0, 0.0));
//! ```

use std::collections::HashSet;
use voxel_input::DeviceSnapshot;
pub use voxel_input::PadButton;

pub use winit::event::MouseButton;
/// Physical key position (layout-independent): `KeyCode::KeyW` is the key
/// where W sits on a US keyboard, whatever the active layout prints on it.
pub use winit::keyboard::KeyCode;

/// Input as seen by one simulation tick.
#[derive(Debug, Clone, Default)]
pub struct InputState {
    keys_down: HashSet<KeyCode>,
    keys_pressed: HashSet<KeyCode>,
    keys_released: HashSet<KeyCode>,
    buttons_down: HashSet<MouseButton>,
    buttons_pressed: HashSet<MouseButton>,
    buttons_released: HashSet<MouseButton>,
    mouse_delta: (f32, f32),
    scroll_delta: (f32, f32),
    cursor_position: Option<(f32, f32)>,
    cursor_captured: bool,
    focused: bool,
    device: DeviceSnapshot,
    pad_keys_down: HashSet<KeyCode>,
    pad_keys_pressed: HashSet<KeyCode>,
    pad_buttons_down: HashSet<PadButton>,
    pad_buttons_pressed: HashSet<PadButton>,
}

impl InputState {
    /// Most recently polled controller axes (neutral when unfocused).
    pub fn device(&self) -> &DeviceSnapshot {
        &self.device
    }

    pub fn pad_down(&self, button: PadButton) -> bool {
        self.pad_buttons_down.contains(&button)
    }

    pub fn pad_pressed(&self, button: PadButton) -> bool {
        self.pad_buttons_pressed.contains(&button)
    }
    /// The key is held at this tick.
    pub fn key_down(&self, key: KeyCode) -> bool {
        self.keys_down.contains(&key) || self.pad_keys_down.contains(&key)
    }

    /// The key went down since the previous tick. OS key repeat does not
    /// count. A tap shorter than one tick still reports `true` here (and in
    /// [`key_released`](Self::key_released)) while `key_down` is `false`.
    pub fn key_pressed(&self, key: KeyCode) -> bool {
        self.keys_pressed.contains(&key) || self.pad_keys_pressed.contains(&key)
    }

    /// The key went up since the previous tick. Losing window focus releases
    /// every held key.
    pub fn key_released(&self, key: KeyCode) -> bool {
        self.keys_released.contains(&key)
    }

    /// Keys that went down since the previous tick.
    pub fn pressed_keys(&self) -> impl Iterator<Item = KeyCode> + '_ {
        self.keys_pressed.iter().copied()
    }

    /// `+1.0` when only `positive` is held, `-1.0` when only `negative` is
    /// held, otherwise `0.0`. Example: `axis(KeyCode::KeyS, KeyCode::KeyW)`.
    pub fn axis(&self, negative: KeyCode, positive: KeyCode) -> f32 {
        match (self.key_down(negative), self.key_down(positive)) {
            (false, true) => 1.0,
            (true, false) => -1.0,
            _ => 0.0,
        }
    }

    pub fn mouse_button_down(&self, button: MouseButton) -> bool {
        self.buttons_down.contains(&button)
    }

    pub fn mouse_button_pressed(&self, button: MouseButton) -> bool {
        self.buttons_pressed.contains(&button)
    }

    pub fn mouse_button_released(&self, button: MouseButton) -> bool {
        self.buttons_released.contains(&button)
    }

    /// Raw mouse motion since the previous tick, `(x, y)` with +x right and
    /// +y down (towards the user). Units are device counts, not pixels, and
    /// are not scaled by pointer speed or acceleration. Always `(0, 0)` unless
    /// the cursor is captured, so a first-person camera can use it directly.
    pub fn mouse_delta(&self) -> (f32, f32) {
        self.mouse_delta
    }

    /// Wheel motion since the previous tick in lines, `(x, y)`; +y is away
    /// from the user.
    pub fn scroll_delta(&self) -> (f32, f32) {
        self.scroll_delta
    }

    /// Cursor position in physical pixels from the window's top-left corner.
    /// `None` when the cursor is outside the window or captured.
    pub fn cursor_position(&self) -> Option<(f32, f32)> {
        self.cursor_position
    }

    /// The cursor is hidden and held by the window (mouse-look mode). Request
    /// it with [`AppHandle::set_cursor_captured`](crate::app::AppHandle::set_cursor_captured).
    pub fn cursor_captured(&self) -> bool {
        self.cursor_captured
    }

    /// The window has keyboard focus.
    pub fn focused(&self) -> bool {
        self.focused
    }
}

/// Accumulates input events between simulation ticks.
///
/// The engine owns one and feeds it from the window. Tests can drive one by
/// hand to produce [`InputState`] values.
#[derive(Debug, Clone, Default)]
pub struct InputCollector {
    state: InputState,
}

impl InputCollector {
    pub fn is_focused(&self) -> bool {
        self.state.focused
    }
    pub fn device(&mut self, snapshot: DeviceSnapshot) {
        let pressed: HashSet<_> = snapshot.buttons.iter().copied().collect();
        self.state.pad_buttons_pressed = pressed
            .difference(&self.state.pad_buttons_down)
            .copied()
            .collect();
        self.state.pad_buttons_down = pressed;
        // Menu keys are virtual, not injected into the physical-key set.
        // Gameplay buttons are handled by context at the game layer.
        let keys: HashSet<_> = snapshot
            .buttons
            .iter()
            .filter_map(|button| match button {
                PadButton::Start | PadButton::East => Some(KeyCode::Escape),
                PadButton::DPadUp => Some(KeyCode::ArrowUp),
                PadButton::DPadDown => Some(KeyCode::ArrowDown),
                PadButton::DPadLeft => Some(KeyCode::ArrowLeft),
                PadButton::DPadRight => Some(KeyCode::ArrowRight),
                PadButton::South => Some(KeyCode::Enter),
                PadButton::West => Some(KeyCode::KeyF),
                PadButton::North => Some(KeyCode::KeyE),
                PadButton::LeftShoulder => Some(KeyCode::KeyH),
                PadButton::RightShoulder => Some(KeyCode::KeyV),
                _ => None,
            })
            .collect();
        self.state.pad_keys_pressed = keys
            .difference(&self.state.pad_keys_down)
            .copied()
            .collect();
        self.state.pad_keys_down = keys;
        self.state.device = snapshot;
    }
    /// A key changed state. Repeats of a key that is already down are ignored.
    pub fn key(&mut self, key: KeyCode, pressed: bool) {
        if pressed {
            if self.state.keys_down.insert(key) {
                self.state.keys_pressed.insert(key);
            }
        } else if self.state.keys_down.remove(&key) {
            self.state.keys_released.insert(key);
        }
    }

    pub fn mouse_button(&mut self, button: MouseButton, pressed: bool) {
        if pressed {
            if self.state.buttons_down.insert(button) {
                self.state.buttons_pressed.insert(button);
            }
        } else if self.state.buttons_down.remove(&button) {
            self.state.buttons_released.insert(button);
        }
    }

    /// Raw mouse motion. Dropped unless the cursor is captured.
    pub fn mouse_motion(&mut self, dx: f32, dy: f32) {
        if self.state.cursor_captured {
            self.state.mouse_delta.0 += dx;
            self.state.mouse_delta.1 += dy;
        }
    }

    pub fn scroll(&mut self, dx: f32, dy: f32) {
        self.state.scroll_delta.0 += dx;
        self.state.scroll_delta.1 += dy;
    }

    /// The cursor moved to `(x, y)` physical pixels inside the window.
    /// Ignored while captured.
    pub fn cursor_moved(&mut self, x: f32, y: f32) {
        if !self.state.cursor_captured {
            self.state.cursor_position = Some((x, y));
        }
    }

    pub fn cursor_left(&mut self) {
        self.state.cursor_position = None;
    }

    /// Losing focus releases every held key and button, because the window
    /// will not see their release events.
    pub fn set_focused(&mut self, focused: bool) {
        self.state.focused = focused;
        if !focused {
            self.state.device = DeviceSnapshot::default();
            self.state.pad_keys_down.clear();
            self.state.pad_keys_pressed.clear();
            self.state.pad_buttons_down.clear();
            self.state.pad_buttons_pressed.clear();
            for key in self.state.keys_down.drain() {
                self.state.keys_released.insert(key);
            }
            for button in self.state.buttons_down.drain() {
                self.state.buttons_released.insert(button);
            }
        }
    }

    pub fn set_cursor_captured(&mut self, captured: bool) {
        self.state.cursor_captured = captured;
        if captured {
            self.state.cursor_position = None;
        } else {
            self.state.mouse_delta = (0.0, 0.0);
        }
    }

    pub fn cursor_captured(&self) -> bool {
        self.state.cursor_captured
    }

    /// Returns the input for one simulation tick and starts the next one:
    /// held keys carry over; edges, mouse motion and scroll are reset.
    pub fn take_tick(&mut self) -> InputState {
        let tick = self.state.clone();
        self.state.keys_pressed.clear();
        self.state.keys_released.clear();
        self.state.buttons_pressed.clear();
        self.state.buttons_released.clear();
        self.state.mouse_delta = (0.0, 0.0);
        self.state.scroll_delta = (0.0, 0.0);
        tick
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad_edges_and_focus_are_independent_of_keyboard() {
        let mut collector = InputCollector::default();
        collector.set_focused(true);
        let pad = DeviceSnapshot {
            connected: true,
            buttons: vec![PadButton::South],
            ..Default::default()
        };
        collector.device(pad.clone());
        let first = collector.take_tick();
        assert!(first.pad_pressed(PadButton::South));
        assert!(first.key_pressed(KeyCode::Enter));
        assert!(!first.key_pressed(KeyCode::Space));
        collector.key(KeyCode::Enter, true);
        collector.device(pad);
        let second = collector.take_tick();
        assert!(!second.pad_pressed(PadButton::South));
        assert!(second.key_pressed(KeyCode::Enter)); // real key edge, not pad repeat
        collector.set_focused(false);
        assert!(!collector.take_tick().pad_down(PadButton::South));
    }

    #[test]
    fn held_keys_carry_over_and_edges_last_one_tick() {
        let mut collector = InputCollector::default();
        collector.key(KeyCode::Space, true);

        let first = collector.take_tick();
        assert!(first.key_down(KeyCode::Space));
        assert!(first.key_pressed(KeyCode::Space));
        assert!(!first.key_released(KeyCode::Space));

        let second = collector.take_tick();
        assert!(second.key_down(KeyCode::Space));
        assert!(!second.key_pressed(KeyCode::Space));

        collector.key(KeyCode::Space, false);
        let third = collector.take_tick();
        assert!(!third.key_down(KeyCode::Space));
        assert!(third.key_released(KeyCode::Space));

        let fourth = collector.take_tick();
        assert!(!fourth.key_released(KeyCode::Space));
    }

    #[test]
    fn os_key_repeat_is_not_a_new_press() {
        let mut collector = InputCollector::default();
        collector.key(KeyCode::KeyW, true);
        collector.take_tick();
        collector.key(KeyCode::KeyW, true);
        assert!(!collector.take_tick().key_pressed(KeyCode::KeyW));
    }

    #[test]
    fn a_tap_inside_one_tick_reports_both_edges() {
        let mut collector = InputCollector::default();
        collector.key(KeyCode::Space, true);
        collector.key(KeyCode::Space, false);
        let tick = collector.take_tick();
        assert!(tick.key_pressed(KeyCode::Space));
        assert!(tick.key_released(KeyCode::Space));
        assert!(!tick.key_down(KeyCode::Space));
    }

    #[test]
    fn release_without_press_is_ignored() {
        let mut collector = InputCollector::default();
        collector.key(KeyCode::KeyA, false);
        assert!(!collector.take_tick().key_released(KeyCode::KeyA));
    }

    #[test]
    fn axis_cancels_when_both_or_neither_are_held() {
        let mut collector = InputCollector::default();
        assert_eq!(
            collector.take_tick().axis(KeyCode::KeyA, KeyCode::KeyD),
            0.0
        );
        collector.key(KeyCode::KeyD, true);
        assert_eq!(
            collector.take_tick().axis(KeyCode::KeyA, KeyCode::KeyD),
            1.0
        );
        collector.key(KeyCode::KeyA, true);
        assert_eq!(
            collector.take_tick().axis(KeyCode::KeyA, KeyCode::KeyD),
            0.0
        );
        collector.key(KeyCode::KeyD, false);
        assert_eq!(
            collector.take_tick().axis(KeyCode::KeyA, KeyCode::KeyD),
            -1.0
        );
    }

    #[test]
    fn mouse_motion_counts_only_while_captured_and_sums_within_a_tick() {
        let mut collector = InputCollector::default();
        collector.mouse_motion(5.0, 5.0);
        assert_eq!(collector.take_tick().mouse_delta(), (0.0, 0.0));

        collector.set_cursor_captured(true);
        collector.mouse_motion(2.0, -1.0);
        collector.mouse_motion(3.0, -1.5);
        let tick = collector.take_tick();
        assert!(tick.cursor_captured());
        assert_eq!(tick.mouse_delta(), (5.0, -2.5));
        assert_eq!(collector.take_tick().mouse_delta(), (0.0, 0.0));
    }

    #[test]
    fn releasing_capture_discards_pending_motion() {
        let mut collector = InputCollector::default();
        collector.set_cursor_captured(true);
        collector.mouse_motion(40.0, 0.0);
        collector.set_cursor_captured(false);
        let tick = collector.take_tick();
        assert!(!tick.cursor_captured());
        assert_eq!(tick.mouse_delta(), (0.0, 0.0));
    }

    #[test]
    fn cursor_position_is_hidden_while_captured_or_outside() {
        let mut collector = InputCollector::default();
        assert_eq!(collector.take_tick().cursor_position(), None);

        collector.cursor_moved(10.0, 20.0);
        assert_eq!(collector.take_tick().cursor_position(), Some((10.0, 20.0)));

        collector.set_cursor_captured(true);
        collector.cursor_moved(11.0, 21.0);
        assert_eq!(collector.take_tick().cursor_position(), None);

        collector.set_cursor_captured(false);
        collector.cursor_moved(12.0, 22.0);
        collector.cursor_left();
        assert_eq!(collector.take_tick().cursor_position(), None);
    }

    #[test]
    fn mouse_buttons_and_scroll_follow_the_same_tick_rules() {
        let mut collector = InputCollector::default();
        collector.mouse_button(MouseButton::Left, true);
        collector.scroll(0.0, 1.0);
        collector.scroll(0.0, 2.0);

        let first = collector.take_tick();
        assert!(first.mouse_button_down(MouseButton::Left));
        assert!(first.mouse_button_pressed(MouseButton::Left));
        assert_eq!(first.scroll_delta(), (0.0, 3.0));

        collector.mouse_button(MouseButton::Left, false);
        let second = collector.take_tick();
        assert!(!second.mouse_button_down(MouseButton::Left));
        assert!(!second.mouse_button_pressed(MouseButton::Left));
        assert!(second.mouse_button_released(MouseButton::Left));
        assert_eq!(second.scroll_delta(), (0.0, 0.0));
    }

    #[test]
    fn losing_focus_releases_everything_held() {
        let mut collector = InputCollector::default();
        collector.set_focused(true);
        collector.key(KeyCode::KeyW, true);
        collector.mouse_button(MouseButton::Right, true);
        collector.take_tick();

        collector.set_focused(false);
        let tick = collector.take_tick();
        assert!(!tick.focused());
        assert!(!tick.key_down(KeyCode::KeyW));
        assert!(tick.key_released(KeyCode::KeyW));
        assert!(!tick.mouse_button_down(MouseButton::Right));
        assert!(tick.mouse_button_released(MouseButton::Right));
    }
}
