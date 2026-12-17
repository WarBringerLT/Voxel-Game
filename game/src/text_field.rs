//! Reusable single-line text field: focus, caret, selection, typing from
//! pressed keys, clipboard (Ctrl+A / C / V), char filter, max length and a
//! read-only mode. Drawn without clipping (long text shows the window
//! around the caret), so popups can sit on top of it.

use std::sync::OnceLock;

use voxel_engine::input::{InputState, KeyCode};

use crate::theme::{self, Color};
use crate::ui_draw::UiDraw;

const SANS_BOLD_BYTES: &[u8] = include_bytes!("../../assets/fonts/LiberationSans-Bold.ttf");

fn font() -> &'static fontdue::Font {
    static BOLD: OnceLock<fontdue::Font> = OnceLock::new();
    BOLD.get_or_init(|| {
        fontdue::Font::from_bytes(SANS_BOLD_BYTES, fontdue::FontSettings::default())
            .expect("Liberation Sans Bold")
    })
}

/// Width of `text` at `size` in the bold face (matches `UiDraw::text_width`).
fn measure(size: f32, text: &str) -> f32 {
    let px = size.round().max(8.0);
    let f = font();
    text.chars().map(|c| f.metrics(c, px).advance_width).sum()
}

/// Maps a typed char to the char the field accepts, or `None`.
pub type Filter = fn(char) -> Option<char>;

pub fn filter_any(c: char) -> Option<char> {
    (!c.is_control()).then_some(c)
}

/// Invite codes: A-Z, 0-9 (upper-cased), dash and space (stripped later).
pub fn filter_invite(c: char) -> Option<char> {
    match c {
        'a'..='z' => Some(c.to_ascii_uppercase()),
        'A'..='Z' | '0'..='9' | '-' | ' ' => Some(c),
        _ => None,
    }
}

/// IPv4 text: digits and dots (a pasted `:port` is split off by the panel).
pub fn filter_ip(c: char) -> Option<char> {
    matches!(c, '0'..='9' | '.' | ':').then_some(c)
}

pub fn filter_digits(c: char) -> Option<char> {
    c.is_ascii_digit().then_some(c)
}

/// Player names: ASCII letters and digits.
pub fn filter_name(c: char) -> Option<char> {
    c.is_ascii_alphanumeric().then_some(c)
}

/// What a tick did to the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldEvent {
    None,
    Changed,
    /// Text was copied to the clipboard (`true` = system clipboard took it).
    Copied(bool),
    Submit,
    /// Tab pressed: move focus to the next field.
    TabNext,
}

const REPEAT_KEYS: [KeyCode; 4] = [
    KeyCode::Backspace,
    KeyCode::Delete,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
];
const REPEAT_DELAY: f32 = 0.4;
const REPEAT_RATE: f32 = 0.035;

#[derive(Debug, Clone)]
pub struct TextField {
    text: String,
    /// Caret position in chars.
    caret: usize,
    /// Selection anchor (selection = anchor..caret).
    anchor: Option<usize>,
    pub max_len: usize,
    filter: Filter,
    pub read_only: bool,
    pub focused: bool,
    held: Option<(KeyCode, f32)>,
}

impl TextField {
    pub fn new(max_len: usize, filter: Filter) -> Self {
        Self {
            text: String::new(),
            caret: 0,
            anchor: None,
            max_len,
            filter,
            read_only: false,
            focused: false,
            held: None,
        }
    }

    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.chars().count()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Replaces the text (filtered, truncated); caret goes to the end.
    pub fn set_text(&mut self, text: &str) {
        self.text = text
            .chars()
            .filter_map(self.filter)
            .take(self.max_len)
            .collect();
        self.caret = self.len();
        self.anchor = None;
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.caret = self.len();
    }

    /// Selected `(start, end)` char range, when non-empty.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        (a != self.caret).then(|| (a.min(self.caret), a.max(self.caret)))
    }

    pub fn selected_text(&self) -> String {
        match self.selection() {
            Some((s, e)) => self.text.chars().skip(s).take(e - s).collect(),
            None => String::new(),
        }
    }

    fn byte_at(&self, chars: usize) -> usize {
        self.text
            .char_indices()
            .nth(chars)
            .map_or(self.text.len(), |(i, _)| i)
    }

    fn delete_selection(&mut self) -> bool {
        let Some((s, e)) = self.selection() else {
            self.anchor = None;
            return false;
        };
        let (bs, be) = (self.byte_at(s), self.byte_at(e));
        self.text.replace_range(bs..be, "");
        self.caret = s;
        self.anchor = None;
        true
    }

    fn insert(&mut self, c: char) -> bool {
        let Some(c) = (self.filter)(c) else {
            return false;
        };
        let removed = self.delete_selection();
        if self.len() >= self.max_len {
            return removed;
        }
        let at = self.byte_at(self.caret);
        self.text.insert(at, c);
        self.caret += 1;
        true
    }

    fn move_caret(&mut self, to: usize, extend: bool) {
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.caret);
            }
        } else {
            self.anchor = None;
        }
        self.caret = to.min(self.len());
    }

    /// Places the caret from a click `rel_x` pixels right of the text box
    /// content origin.
    pub fn click(&mut self, rel_x: f32, size: f32, width: f32, extend: bool) {
        self.focused = true;
        let (start, _) = self.visible(size, width);
        let mut x = 0.0;
        let mut at = start;
        for c in self.text.chars().skip(start) {
            let w = measure(size, &c.to_string());
            if rel_x < x + w * 0.5 {
                break;
            }
            x += w;
            at += 1;
        }
        self.move_caret(at, extend);
    }

    /// Char window `(start, end)` that fits `width` and keeps the caret in.
    fn visible(&self, size: f32, width: f32) -> (usize, usize) {
        let chars: Vec<char> = self.text.chars().collect();
        let widths: Vec<f32> = chars
            .iter()
            .map(|c| measure(size, &c.to_string()))
            .collect();
        let total: f32 = widths.iter().sum();
        if total <= width {
            return (0, chars.len());
        }
        // Slide the start right until the caret fits in the window.
        let mut start = 0;
        let mut caret_x: f32 = widths.iter().take(self.caret).sum();
        while caret_x > width - 4.0 && start < self.caret {
            caret_x -= widths[start];
            start += 1;
        }
        let mut end = start;
        let mut used = 0.0;
        while end < chars.len() && used + widths[end] <= width {
            used += widths[end];
            end += 1;
        }
        (start, end)
    }

    /// Edits from this tick's keys when focused.
    pub fn tick(&mut self, input: &InputState, dt: f32) -> FieldEvent {
        if !self.focused {
            self.held = None;
            return FieldEvent::None;
        }
        let ctrl = input.key_down(KeyCode::ControlLeft) || input.key_down(KeyCode::ControlRight);
        let shift = input.key_down(KeyCode::ShiftLeft) || input.key_down(KeyCode::ShiftRight);
        let mut event = FieldEvent::None;
        let merge = |e: FieldEvent, event: &mut FieldEvent| {
            if e != FieldEvent::None {
                *event = e;
            }
        };
        let pressed: Vec<KeyCode> = input.pressed_keys().collect();
        for key in &pressed {
            let e = self.apply_key(*key, shift, ctrl);
            merge(e, &mut event);
        }
        // Hold-to-repeat for editing keys.
        for key in REPEAT_KEYS {
            if pressed.contains(&key) {
                self.held = Some((key, 0.0));
            }
        }
        if let Some((key, t)) = self.held {
            if !input.key_down(key) {
                self.held = None;
            } else if !pressed.contains(&key) {
                let mut t = t + dt;
                if t >= REPEAT_DELAY {
                    t -= REPEAT_RATE;
                    let e = self.apply_key(key, shift, ctrl);
                    merge(e, &mut event);
                }
                self.held = Some((key, t));
            }
        }
        event
    }

    fn apply_key(&mut self, key: KeyCode, shift: bool, ctrl: bool) -> FieldEvent {
        if ctrl {
            return match key {
                KeyCode::KeyA => {
                    self.select_all();
                    FieldEvent::None
                }
                KeyCode::KeyC | KeyCode::KeyX => {
                    let cut = key == KeyCode::KeyX && !self.read_only;
                    let text = match self.selection() {
                        Some(_) => self.selected_text(),
                        None => self.text.clone(),
                    };
                    if text.is_empty() {
                        return FieldEvent::None;
                    }
                    let ok = crate::clipboard::set_text(&text);
                    if cut {
                        self.delete_selection();
                        return FieldEvent::Changed;
                    }
                    FieldEvent::Copied(ok)
                }
                KeyCode::KeyV if !self.read_only => {
                    let Some(paste) = crate::clipboard::get_text() else {
                        return FieldEvent::None;
                    };
                    let mut changed = self.delete_selection();
                    for c in paste.chars() {
                        if self.len() >= self.max_len {
                            break;
                        }
                        changed |= self.insert(c);
                    }
                    if changed {
                        FieldEvent::Changed
                    } else {
                        FieldEvent::None
                    }
                }
                _ => FieldEvent::None,
            };
        }
        match key {
            KeyCode::ArrowLeft => {
                let to = match (self.selection(), shift) {
                    (Some((s, _)), false) => s,
                    _ => self.caret.saturating_sub(1),
                };
                self.move_caret(to, shift);
            }
            KeyCode::ArrowRight => {
                let to = match (self.selection(), shift) {
                    (Some((_, e)), false) => e,
                    _ => self.caret + 1,
                };
                self.move_caret(to, shift);
            }
            KeyCode::Home => self.move_caret(0, shift),
            KeyCode::End => self.move_caret(self.len(), shift),
            KeyCode::Tab => return FieldEvent::TabNext,
            KeyCode::Enter | KeyCode::NumpadEnter => return FieldEvent::Submit,
            KeyCode::Backspace if !self.read_only => {
                if self.delete_selection() {
                    return FieldEvent::Changed;
                }
                if self.caret > 0 {
                    let (bs, be) = (self.byte_at(self.caret - 1), self.byte_at(self.caret));
                    self.text.replace_range(bs..be, "");
                    self.caret -= 1;
                    return FieldEvent::Changed;
                }
            }
            KeyCode::Delete if !self.read_only => {
                if self.delete_selection() {
                    return FieldEvent::Changed;
                }
                if self.caret < self.len() {
                    let (bs, be) = (self.byte_at(self.caret), self.byte_at(self.caret + 1));
                    self.text.replace_range(bs..be, "");
                    return FieldEvent::Changed;
                }
            }
            other if !self.read_only => {
                if let Some(c) = key_char(other, shift)
                    && self.insert(c)
                {
                    return FieldEvent::Changed;
                }
            }
            _ => {}
        }
        FieldEvent::None
    }

    /// Draws the field in `r`. `time` drives the caret blink; `border`
    /// overrides the outline colour (e.g. red for invalid input).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        ui: &mut UiDraw,
        r: theme::Rect,
        k: f32,
        size: f32,
        placeholder: &str,
        time: f32,
        border: Option<Color>,
    ) {
        let (x, y, w, h) = r;
        let radius = (8.0 * k).min(h * 0.4);
        let outline = border.unwrap_or(if self.focused {
            theme::GOLD
        } else {
            theme::rgb(120, 140, 140, 0.7)
        });
        ui.rounded_rect(x, y, w, h, radius, outline);
        let b = if self.focused { 2.0 } else { 1.0 };
        ui.rounded_rect(
            x + b,
            y + b,
            w - b * 2.0,
            h - b * 2.0,
            radius - b,
            theme::rgb(10, 15, 18, 0.96),
        );
        let pad = 12.0 * k;
        let inner = w - pad * 2.0;
        let cy = y + h * 0.5;
        if self.text.is_empty() {
            theme::text_left(
                ui,
                true,
                size,
                x + pad,
                cy,
                placeholder,
                theme::fade(theme::MUTED, 0.55),
            );
        }
        let (start, end) = self.visible(size, inner);
        let chars: Vec<char> = self.text.chars().collect();
        let shown: String = chars[start..end].iter().collect();
        let prefix = |upto: usize| -> f32 {
            let s: String = chars[start..upto.clamp(start, end)].iter().collect();
            measure(size, &s)
        };
        if let Some((s, e)) = self.selection() {
            let (a, c) = (prefix(s), prefix(e));
            if c > a {
                ui.rect(
                    x + pad + a,
                    cy - size * 0.8,
                    c - a,
                    size * 1.6,
                    theme::rgb(70, 130, 190, 0.7),
                );
            }
        }
        theme::text_left(ui, true, size, x + pad, cy, &shown, theme::INK);
        if self.focused && !self.read_only && (time * 1.7).fract() < 0.6 {
            let cx = x + pad + prefix(self.caret);
            ui.rect(
                cx,
                cy - size * 0.8,
                (1.6 * k).max(1.0),
                size * 1.6,
                theme::GOLD,
            );
        }
    }
}

/// Printable char for a pressed key (US layout), or `None`.
pub fn key_char(key: KeyCode, shift: bool) -> Option<char> {
    use KeyCode::*;
    let letter = |c: char| Some(if shift { c.to_ascii_uppercase() } else { c });
    match key {
        KeyA => letter('a'),
        KeyB => letter('b'),
        KeyC => letter('c'),
        KeyD => letter('d'),
        KeyE => letter('e'),
        KeyF => letter('f'),
        KeyG => letter('g'),
        KeyH => letter('h'),
        KeyI => letter('i'),
        KeyJ => letter('j'),
        KeyK => letter('k'),
        KeyL => letter('l'),
        KeyM => letter('m'),
        KeyN => letter('n'),
        KeyO => letter('o'),
        KeyP => letter('p'),
        KeyQ => letter('q'),
        KeyR => letter('r'),
        KeyS => letter('s'),
        KeyT => letter('t'),
        KeyU => letter('u'),
        KeyV => letter('v'),
        KeyW => letter('w'),
        KeyX => letter('x'),
        KeyY => letter('y'),
        KeyZ => letter('z'),
        Digit0 | Numpad0 => Some('0'),
        Digit1 | Numpad1 => Some('1'),
        Digit2 | Numpad2 => Some('2'),
        Digit3 | Numpad3 => Some('3'),
        Digit4 | Numpad4 => Some('4'),
        Digit5 | Numpad5 => Some('5'),
        Digit6 | Numpad6 => Some('6'),
        Digit7 | Numpad7 => Some('7'),
        Digit8 | Numpad8 => Some('8'),
        Digit9 | Numpad9 => Some('9'),
        Period | NumpadDecimal => Some('.'),
        Minus | NumpadSubtract => Some(if shift { '_' } else { '-' }),
        Semicolon if shift => Some(':'),
        Space => Some(' '),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_engine::input::InputCollector;

    fn keys(held: &[KeyCode], pressed: &[KeyCode]) -> InputState {
        let mut c = InputCollector::default();
        for k in held {
            c.key(*k, true);
        }
        for k in pressed {
            c.key(*k, true);
        }
        c.take_tick()
    }

    #[test]
    fn types_filters_and_limits() {
        let mut f = TextField::new(5, filter_invite);
        f.focused = true;
        for k in [
            KeyCode::KeyA,
            KeyCode::Digit7,
            KeyCode::Period,
            KeyCode::KeyB,
        ] {
            f.tick(&keys(&[], &[k]), 0.016);
        }
        // '.' rejected, letters upper-cased by the filter.
        assert_eq!(f.text(), "A7B");
        f.set_text("abcdefgh");
        assert_eq!(f.text(), "ABCDE");
    }

    #[test]
    fn unfocused_ignores_keys() {
        let mut f = TextField::new(8, filter_any);
        assert_eq!(
            f.tick(&keys(&[], &[KeyCode::KeyA]), 0.016),
            FieldEvent::None
        );
        assert!(f.is_empty());
    }

    #[test]
    fn backspace_delete_and_caret_moves() {
        let mut f = TextField::new(16, filter_any);
        f.focused = true;
        f.set_text("abcd");
        f.tick(&keys(&[], &[KeyCode::Backspace]), 0.016);
        assert_eq!(f.text(), "abc");
        f.tick(&keys(&[], &[KeyCode::Home]), 0.016);
        f.tick(&keys(&[], &[KeyCode::Delete]), 0.016);
        assert_eq!(f.text(), "bc");
        f.tick(&keys(&[], &[KeyCode::End]), 0.016);
        f.tick(&keys(&[], &[KeyCode::ArrowLeft]), 0.016);
        f.tick(&keys(&[], &[KeyCode::KeyX]), 0.016);
        assert_eq!(f.text(), "bxc");
    }

    #[test]
    fn ctrl_a_selects_and_typing_replaces() {
        let mut f = TextField::new(16, filter_any);
        f.focused = true;
        f.set_text("hello");
        f.tick(&keys(&[KeyCode::ControlLeft], &[KeyCode::KeyA]), 0.016);
        assert_eq!(f.selection(), Some((0, 5)));
        assert_eq!(f.selected_text(), "hello");
        f.tick(&keys(&[], &[KeyCode::KeyZ]), 0.016);
        assert_eq!(f.text(), "z");
    }

    #[test]
    fn read_only_selects_and_copies_but_never_edits() {
        let mut f = TextField::new(16, filter_any).read_only();
        f.focused = true;
        f.set_text("ABCDE-12345");
        f.tick(&keys(&[], &[KeyCode::Backspace]), 0.016);
        f.tick(&keys(&[], &[KeyCode::KeyQ]), 0.016);
        assert_eq!(f.text(), "ABCDE-12345");
        f.tick(&keys(&[KeyCode::ControlLeft], &[KeyCode::KeyA]), 0.016);
        let e = f.tick(&keys(&[KeyCode::ControlLeft], &[KeyCode::KeyC]), 0.016);
        assert!(matches!(e, FieldEvent::Copied(_)));
        assert_eq!(crate::clipboard::get_text().as_deref(), Some("ABCDE-12345"));
    }

    #[test]
    fn paste_filters_and_tab_submit_events() {
        let mut f = TextField::new(8, filter_digits);
        f.focused = true;
        crate::clipboard::set_text("12a34 5\n");
        let e = f.tick(&keys(&[KeyCode::ControlLeft], &[KeyCode::KeyV]), 0.016);
        assert_eq!(e, FieldEvent::Changed);
        assert_eq!(f.text(), "12345");
        assert_eq!(
            f.tick(&keys(&[], &[KeyCode::Tab]), 0.016),
            FieldEvent::TabNext
        );
        assert_eq!(
            f.tick(&keys(&[], &[KeyCode::Enter]), 0.016),
            FieldEvent::Submit
        );
    }

    #[test]
    fn shift_selects_and_key_chars() {
        let mut f = TextField::new(8, filter_any);
        f.focused = true;
        f.set_text("abc");
        f.tick(&keys(&[KeyCode::ShiftLeft], &[KeyCode::ArrowLeft]), 0.016);
        assert_eq!(f.selected_text(), "c");
        assert_eq!(key_char(KeyCode::KeyQ, true), Some('Q'));
        assert_eq!(key_char(KeyCode::Semicolon, true), Some(':'));
        assert_eq!(key_char(KeyCode::Semicolon, false), None);
    }

    #[test]
    fn long_text_window_keeps_caret_visible() {
        let mut f = TextField::new(64, filter_any);
        f.set_text("MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM");
        let (s, e) = f.visible(20.0, 200.0);
        assert!(s > 0 && e == 40);
    }
}
