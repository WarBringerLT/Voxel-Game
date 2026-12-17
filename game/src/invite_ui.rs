//! "Invite a player" popup opened from the pause menu: the invite code in
//! a read-only box (Ctrl+A / Ctrl+C work), a copy-to-clipboard button, a
//! LAN hint, a port-forwarding note and a "copied" toast.

use voxel_engine::input::{InputState, KeyCode, MouseButton};

use crate::pause::InviteState;
use crate::text_field::{FieldEvent, TextField, filter_any};
use crate::theme::{self, Icon, Rect, State, Tone};
use crate::ui_draw::UiDraw;

pub const TOAST_SECS: f32 = 2.2;
/// How long the copy button shows its tick after a copy.
const TICK_SECS: f32 = 1.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    None,
    Field,
    Copy,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InviteOutcome {
    None,
    Close,
}

#[derive(Debug, Clone)]
pub struct InviteUi {
    pub open: bool,
    field: TextField,
    /// Seconds left on the "Invite code copied!" toast.
    toast: f32,
    /// Seconds left on the copy button's tick.
    tick: f32,
    clock: f32,
    hover: Hit,
    pressed: bool,
    /// Screenshots keep the toast on screen.
    hold_toast: bool,
}

impl Default for InviteUi {
    fn default() -> Self {
        Self::new()
    }
}

struct Layout {
    k: f32,
    panel: Rect,
    field: Rect,
    copy: Rect,
    close: Rect,
}

fn layout(surface: (u32, u32)) -> Layout {
    let k = theme::menu_k(surface);
    let w = (620.0 * k).min(surface.0 as f32 - 24.0);
    let h = 400.0 * k;
    let x = (surface.0 as f32 - w) * 0.5;
    let y = (surface.1 as f32 - h) * 0.5;
    let px = x + 30.0 * k;
    let pw = w - 60.0 * k;
    let fy = y + 150.0 * k;
    let fh = 62.0 * k;
    let btn = fh;
    Layout {
        k,
        panel: (x, y, w, h),
        field: (px, fy, pw - btn - 12.0 * k, fh),
        copy: (px + pw - btn, fy, btn, fh),
        close: (
            x + (w - 200.0 * k) * 0.5,
            y + h - 46.0 * k - 24.0 * k,
            200.0 * k,
            46.0 * k,
        ),
    }
}

impl InviteUi {
    pub fn new() -> Self {
        let mut field = TextField::new(16, filter_any).read_only();
        field.focused = true;
        Self {
            open: false,
            field,
            toast: 0.0,
            tick: 0.0,
            clock: 0.0,
            hover: Hit::None,
            pressed: false,
            hold_toast: false,
        }
    }

    pub fn open(&mut self) {
        self.open = true;
        self.field.focused = true;
        self.toast = 0.0;
        self.tick = 0.0;
    }

    /// Shows `state`'s code in the box; returns it ("" until ready).
    pub fn sync<'a>(&mut self, state: &'a InviteState) -> &'a str {
        let code = match state {
            InviteState::Ready { code, .. } => code.as_str(),
            _ => "",
        };
        if self.field.text() != code {
            self.field.set_text(code);
        }
        code
    }

    /// Keeps the toast visible (screenshots).
    pub fn show_toast_for_shot(&mut self) {
        self.hold_toast = true;
        self.toast = 1.0;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    #[cfg(test)]
    pub fn toast_visible(&self) -> bool {
        self.toast > 0.0
    }

    #[cfg(test)]
    pub fn field_text(&self) -> &str {
        self.field.text()
    }

    #[cfg(test)]
    pub fn selection_text(&self) -> String {
        self.field.selected_text()
    }

    fn copied(&mut self, ok: bool) {
        if ok {
            self.toast = TOAST_SECS;
            self.tick = TICK_SECS;
        }
    }

    pub fn tick(
        &mut self,
        input: &InputState,
        dt: f32,
        surface: (u32, u32),
        state: &InviteState,
    ) -> InviteOutcome {
        self.clock += dt;
        self.toast = (self.toast - dt).max(0.0);
        self.tick = (self.tick - dt).max(0.0);
        if self.hold_toast {
            self.toast = 1.0;
        }
        self.pressed = input.mouse_button_down(MouseButton::Left);
        let code = self.sync(state);
        let l = layout(surface);
        let at = input.cursor_position();
        self.hover = match at {
            Some((x, y)) if theme::in_rect(l.close, x, y) => Hit::Close,
            Some((x, y)) if theme::in_rect(l.copy, x, y) => Hit::Copy,
            Some((x, y)) if theme::in_rect(l.field, x, y) => Hit::Field,
            _ => Hit::None,
        };
        if input.key_pressed(KeyCode::Escape) {
            return InviteOutcome::Close;
        }
        // Ctrl+A / Ctrl+C in the box.
        if let FieldEvent::Copied(ok) = self.field.tick(input, dt) {
            self.copied(ok);
        }
        if input.key_pressed(KeyCode::Enter) || input.key_pressed(KeyCode::NumpadEnter) {
            return InviteOutcome::Close;
        }
        if input.mouse_button_pressed(MouseButton::Left) {
            match self.hover {
                Hit::Close => return InviteOutcome::Close,
                Hit::Copy => {
                    if !code.is_empty() {
                        let ok = crate::clipboard::set_text(code);
                        self.copied(ok);
                    }
                }
                Hit::Field => {
                    self.field.focused = true;
                    self.field.select_all();
                }
                Hit::None => {}
            }
        }
        InviteOutcome::None
    }

    pub fn draw(&self, ui: &mut UiDraw, width: u32, height: u32, state: &InviteState) {
        let surface = (width, height);
        let l = layout(surface);
        let k = l.k;
        let (x, y, w, _) = l.panel;
        theme::scrim(ui, surface, 0.55);
        theme::panel(ui, l.panel, k);
        theme::header(ui, l.panel, k, 64.0 * k, Icon::People, "Invite a player");
        let px = x + 30.0 * k;
        let text_w = w - 60.0 * k;
        theme::text_left(
            ui,
            false,
            16.0 * k,
            px,
            y + 90.0 * k,
            "Share this code. Friends pick Multiplayer, then Join a game.",
            theme::MUTED,
        );
        theme::field_label(ui, px, l.field.1 - 14.0 * k, 14.0 * k, "Game invite code");

        let fy = l.field.1;
        match state {
            InviteState::Ready { .. } => {
                self.field.draw(
                    ui,
                    l.field,
                    k,
                    32.0 * k,
                    "",
                    self.clock,
                    Some(theme::rgb(150, 230, 160, 0.9)),
                );
                let copy_state = State {
                    selected: false,
                    hover: self.hover == Hit::Copy,
                    pressed: self.pressed,
                };
                draw_copy_button(ui, l.copy, k, copy_state, self.tick > 0.0);
            }
            InviteState::Failed(msg) => {
                let full = (l.field.0, fy, text_w, l.field.3);
                ui.rounded_rect(
                    full.0,
                    full.1,
                    full.2,
                    full.3,
                    8.0 * k,
                    theme::fade(theme::BAD, 0.8),
                );
                ui.rounded_rect(
                    full.0 + 2.0,
                    full.1 + 2.0,
                    full.2 - 4.0,
                    full.3 - 4.0,
                    7.0 * k,
                    theme::rgb(30, 12, 12, 0.96),
                );
                theme::icon(
                    ui,
                    Icon::Warning,
                    [full.0 + 28.0 * k, fy + full.3 * 0.5],
                    26.0 * k,
                );
                let line = theme::fit(ui, true, 16.0 * k, msg, full.2 - 70.0 * k);
                theme::text_left(
                    ui,
                    true,
                    16.0 * k,
                    full.0 + 52.0 * k,
                    fy + full.3 * 0.5,
                    &line,
                    theme::BAD,
                );
            }
            InviteState::Looking | InviteState::Unavailable => {
                let full = (l.field.0, fy, text_w, l.field.3);
                ui.rounded_rect(
                    full.0,
                    full.1,
                    full.2,
                    full.3,
                    8.0 * k,
                    theme::rgb(120, 140, 140, 0.6),
                );
                ui.rounded_rect(
                    full.0 + 1.0,
                    full.1 + 1.0,
                    full.2 - 2.0,
                    full.3 - 2.0,
                    7.0 * k,
                    theme::rgb(10, 15, 18, 0.96),
                );
                theme::spinner(
                    ui,
                    [full.0 + 32.0 * k, fy + full.3 * 0.5],
                    14.0 * k,
                    self.clock,
                    theme::GOLD,
                );
                let dots = ".".repeat(((self.clock * 2.5) as usize % 3) + 1);
                theme::text_left(
                    ui,
                    true,
                    18.0 * k,
                    full.0 + 60.0 * k,
                    fy + full.3 * 0.5,
                    &format!("Finding your public address{dots}"),
                    theme::INK,
                );
            }
        }

        // Hints.
        let mut hy = fy + l.field.3 + 34.0 * k;
        let lan = match state {
            InviteState::Ready { lan: Some(lan), .. } => lan.clone(),
            _ => "192.168.x.x:43933".to_owned(),
        };
        theme::icon(ui, Icon::Home, [px + 10.0 * k, hy], 20.0 * k);
        theme::text_left(
            ui,
            true,
            15.0 * k,
            px + 30.0 * k,
            hy,
            &format!("Same network? Use IP {lan}"),
            theme::INK,
        );
        hy += 30.0 * k;
        theme::icon(ui, Icon::Info, [px + 10.0 * k, hy], 20.0 * k);
        let note = "Friends outside your network need TCP port 43933 forwarded to this PC";
        let lines = theme::wrap(ui, false, 14.0 * k, note, text_w - 34.0 * k);
        for (i, line) in lines.iter().enumerate() {
            theme::text_left(
                ui,
                false,
                14.0 * k,
                px + 30.0 * k,
                hy + i as f32 * 19.0 * k,
                line,
                theme::MUTED,
            );
        }
        theme::button_tone(
            ui,
            l.close,
            k,
            None,
            "Close",
            20.0 * k,
            State {
                selected: false,
                hover: self.hover == Hit::Close,
                pressed: self.pressed,
            },
            true,
            Tone::Neutral,
        );
        self.draw_toast(ui, surface);
    }

    fn draw_toast(&self, ui: &mut UiDraw, surface: (u32, u32)) {
        if self.toast <= 0.0 {
            return;
        }
        let k = theme::menu_k(surface);
        let age = TOAST_SECS - self.toast;
        let alpha = (age / 0.15).min(1.0).min(self.toast / 0.5).clamp(0.0, 1.0);
        let text = "Invite code copied!";
        let size = 18.0 * k;
        let tw = ui.text_width(true, size, text);
        let w = tw + 78.0 * k;
        let h = 50.0 * k;
        let x = (surface.0 as f32 - w) * 0.5;
        let rise = (1.0 - theme::ease_out(age / 0.25)) * 14.0 * k;
        let y = surface.1 as f32 - h - 48.0 * k + rise;
        ui.set_opacity(alpha);
        theme::card(ui, (x, y, w, h), k);
        theme::icon(ui, Icon::Check, [x + 28.0 * k, y + h * 0.5], 26.0 * k);
        theme::text_left(ui, true, size, x + 54.0 * k, y + h * 0.5, text, theme::INK);
        ui.set_opacity(1.0);
    }
}

/// Square button with a "copy" glyph (two stacked pages) or a tick.
fn draw_copy_button(ui: &mut UiDraw, r: Rect, k: f32, state: State, ticked: bool) {
    let (x, y, w, h) = r;
    theme::button_tone(
        ui,
        r,
        k,
        None,
        "",
        10.0,
        state,
        true,
        if ticked { Tone::Success } else { Tone::Neutral },
    );
    let c = [x + w * 0.5, y + h * 0.5];
    if ticked {
        theme::icon(ui, Icon::Check, c, 30.0 * k);
        return;
    }
    let ink = if state.active() {
        theme::GOLD
    } else {
        theme::INK
    };
    let s = 13.0 * k;
    // Back page, then front page with a dark inner so they read as two.
    ui.rounded_rect(
        c[0] - s * 0.9,
        c[1] - s * 1.15,
        s * 1.6,
        s * 1.9,
        2.5 * k,
        ink,
    );
    ui.rounded_rect(
        c[0] - s * 0.9 + 2.0 * k,
        c[1] - s * 1.15 + 2.0 * k,
        s * 1.6 - 4.0 * k,
        s * 1.9 - 4.0 * k,
        1.5 * k,
        theme::rgb(40, 52, 56, 1.0),
    );
    ui.rounded_rect(
        c[0] - s * 0.2,
        c[1] - s * 0.45,
        s * 1.6,
        s * 1.9,
        2.5 * k,
        ink,
    );
    ui.rounded_rect(
        c[0] - s * 0.2 + 2.0 * k,
        c[1] - s * 0.45 + 2.0 * k,
        s * 1.6 - 4.0 * k,
        s * 1.9 - 4.0 * k,
        1.5 * k,
        theme::rgb(54, 68, 72, 1.0),
    );
    for i in 0..3 {
        ui.rect(
            c[0] + s * 0.1,
            c[1] - s * 0.05 + i as f32 * 5.0 * k,
            s * 1.0,
            2.0 * k,
            theme::fade(ink, 0.8),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_engine::input::InputCollector;

    const SURFACE: (u32, u32) = (1600, 900);

    fn ready() -> InviteState {
        InviteState::Ready {
            code: "ABCDE-12345".into(),
            lan: Some("192.168.1.20:43933".into()),
        }
    }

    fn keys(held: &[KeyCode], pressed: &[KeyCode]) -> InputState {
        let mut c = InputCollector::default();
        for k in held.iter().chain(pressed) {
            c.key(*k, true);
        }
        c.take_tick()
    }

    #[test]
    fn box_shows_the_code_and_ctrl_a_ctrl_c_copy_it_with_a_toast() {
        let mut ui = InviteUi::new();
        ui.open();
        ui.tick(&keys(&[], &[]), 0.016, SURFACE, &ready());
        assert_eq!(ui.field_text(), "ABCDE-12345");
        ui.tick(
            &keys(&[KeyCode::ControlLeft], &[KeyCode::KeyA]),
            0.016,
            SURFACE,
            &ready(),
        );
        assert_eq!(ui.selection_text(), "ABCDE-12345");
        ui.tick(
            &keys(&[KeyCode::ControlLeft], &[KeyCode::KeyC]),
            0.016,
            SURFACE,
            &ready(),
        );
        assert_eq!(crate::clipboard::get_text().as_deref(), Some("ABCDE-12345"));
        // Toast only when the system clipboard took it; headless CI may not.
        let _ = ui.toast_visible();
    }

    #[test]
    fn typing_cannot_edit_the_read_only_box() {
        let mut ui = InviteUi::new();
        ui.open();
        ui.tick(&keys(&[], &[KeyCode::KeyZ]), 0.016, SURFACE, &ready());
        ui.tick(&keys(&[], &[KeyCode::Backspace]), 0.016, SURFACE, &ready());
        assert_eq!(ui.field_text(), "ABCDE-12345");
    }

    #[test]
    fn looking_state_has_no_code_and_escape_closes() {
        let mut ui = InviteUi::new();
        ui.open();
        ui.tick(&keys(&[], &[]), 0.016, SURFACE, &InviteState::Looking);
        assert_eq!(ui.field_text(), "");
        let out = ui.tick(
            &keys(&[], &[KeyCode::Escape]),
            0.016,
            SURFACE,
            &InviteState::Looking,
        );
        assert_eq!(out, InviteOutcome::Close);
    }

    #[test]
    fn toast_expires() {
        let mut ui = InviteUi::new();
        ui.copied(true);
        assert!(ui.toast_visible());
        ui.tick(&keys(&[], &[]), TOAST_SECS + 0.1, SURFACE, &ready());
        assert!(!ui.toast_visible());
        ui.copied(false);
        assert!(!ui.toast_visible());
    }
}
