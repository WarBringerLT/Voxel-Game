//! Shared UI look: palette, spacing, panels, buttons, progress bars and
//! icons. Everything is drawn in code on [`UiDraw`]; there are no art assets.

use crate::ui_draw::UiDraw;

pub type Color = [f32; 4];
/// `(x, y, width, height)` in screen pixels.
pub type Rect = (f32, f32, f32, f32);

/// sRGB bytes to the linear values the sRGB surface expects (close to
/// gamma 2.2, but usable in constants).
pub const fn rgb(r: u8, g: u8, b: u8, a: f32) -> Color {
    const fn lin(v: u8) -> f32 {
        let c = v as f32 / 255.0;
        c * c * (0.78 + 0.22 * c)
    }
    [lin(r), lin(g), lin(b), a]
}

pub const INK: Color = rgb(244, 241, 232, 1.0);
pub const MUTED: Color = rgb(170, 180, 178, 1.0);
pub const GOLD: Color = rgb(255, 205, 92, 1.0);
pub const GOOD: Color = rgb(110, 214, 122, 1.0);
/// Vivid lime for highlighting (e.g. the latest changelog entry).
pub const LIME: Color = rgb(168, 255, 40, 1.0);
pub const WARN: Color = rgb(255, 170, 56, 1.0);
pub const BAD: Color = rgb(240, 92, 76, 1.0);
pub const INFO: Color = rgb(96, 180, 240, 1.0);
pub const WHITE: Color = [1.0, 1.0, 1.0, 1.0];
const DARK: Color = rgb(22, 26, 28, 1.0);
const BORDER: Color = rgb(150, 132, 88, 0.85);
const PANEL_TOP: Color = rgb(48, 62, 66, 0.97);
const PANEL_BOTTOM: Color = rgb(24, 31, 36, 0.98);
const CARD_TOP: Color = rgb(36, 48, 52, 0.86);
const CARD_BOTTOM: Color = rgb(16, 22, 26, 0.88);
pub const WELL: Color = rgb(8, 12, 14, 0.75);

/// Inner padding and corner radius at scale 1.
pub const PAD: f32 = 14.0;
pub const RADIUS: f32 = 12.0;

/// HUD scale for a window.
pub fn scale(screen: (u32, u32)) -> f32 {
    (screen.1 as f32 / 1080.0).clamp(0.6, 2.0)
}

/// `color` with its alpha multiplied by `a`.
pub fn fade(color: Color, a: f32) -> Color {
    [color[0], color[1], color[2], color[3] * a.clamp(0.0, 1.0)]
}

/// Darkens the whole screen behind a dialog.
pub fn scrim(ui: &mut UiDraw, screen: (u32, u32), alpha: f32) {
    ui.rect(
        0.0,
        0.0,
        screen.0 as f32,
        screen.1 as f32,
        [0.0, 0.004, 0.006, alpha],
    );
}

fn shadow(ui: &mut UiDraw, (x, y, w, h): Rect, radius: f32, k: f32) {
    for i in 1..=3 {
        let g = i as f32 * 3.0 * k;
        ui.rounded_rect(
            x - g,
            y - g + 5.0 * k,
            w + g * 2.0,
            h + g * 2.0,
            radius + g,
            [0.0, 0.0, 0.0, 0.11],
        );
    }
}

fn surface(ui: &mut UiDraw, r: Rect, k: f32, top: Color, bottom: Color, border: Color) {
    let (x, y, w, h) = r;
    let radius = RADIUS * k;
    shadow(ui, r, radius, k);
    ui.rounded_rect(x, y, w, h, radius, border);
    let b = (1.5 * k).max(1.0);
    ui.rounded_gradient(
        (x + b, y + b, w - b * 2.0, h - b * 2.0),
        radius - b,
        top,
        bottom,
    );
    ui.rect(
        x + radius,
        y + b,
        w - radius * 2.0,
        1.0,
        [1.0, 1.0, 1.0, 0.09],
    );
}

/// Window / dialog panel.
pub fn panel(ui: &mut UiDraw, r: Rect, k: f32) {
    surface(ui, r, k, PANEL_TOP, PANEL_BOTTOM, BORDER);
}

/// Translucent in-play HUD card.
pub fn card(ui: &mut UiDraw, r: Rect, k: f32) {
    surface(ui, r, k, CARD_TOP, CARD_BOTTOM, fade(BORDER, 0.6));
}

/// Gold accent bar along the top of a panel or card.
pub fn accent(ui: &mut UiDraw, (x, y, w, _): Rect, k: f32, color: Color) {
    let inset = RADIUS * k;
    ui.rounded_rect(x + inset, y, w - inset * 2.0, 4.0 * k, 2.0 * k, color);
}

/// Accent bar, icon, title and divider at the top of a panel. The header
/// is `height` pixels tall.
pub fn header(ui: &mut UiDraw, r: Rect, k: f32, height: f32, mark: Icon, title: &str) {
    let (x, y, w, _) = r;
    accent(ui, r, k, GOLD);
    let cy = y + height * 0.5 + 2.0 * k;
    let pad = PAD * k;
    let mark_size = (height * 0.56).min(34.0 * k.max(1.0));
    icon(ui, mark, [x + pad + mark_size * 0.5, cy], mark_size);
    let tx = x + pad * 2.0 + mark_size;
    let size = height * 0.44;
    let title = fit(ui, true, size, title, x + w - pad - tx);
    text_left(ui, true, size, tx, cy, &title, GOLD);
    ui.rect(x + pad, y + height, w - pad * 2.0, 1.0, fade(BORDER, 0.6));
}

/// Text with its capitals centred on `cy`.
pub fn text_left(
    ui: &mut UiDraw,
    bold: bool,
    size: f32,
    x: f32,
    cy: f32,
    text: &str,
    color: Color,
) {
    ui.text(bold, size, x, cy - size * 0.64, text, color);
}

/// Text centred on `(cx, cy)`.
pub fn text_center(
    ui: &mut UiDraw,
    bold: bool,
    size: f32,
    [cx, cy]: [f32; 2],
    text: &str,
    color: Color,
) {
    let w = ui.text_width(bold, size, text);
    text_left(ui, bold, size, cx - w * 0.5, cy, text, color);
}

/// Text ending at `right`, centred on `cy`.
pub fn text_right(
    ui: &mut UiDraw,
    bold: bool,
    size: f32,
    right: f32,
    cy: f32,
    text: &str,
    color: Color,
) {
    let w = ui.text_width(bold, size, text);
    text_left(ui, bold, size, right - w, cy, text, color);
}

/// `text`, cut with an ellipsis when wider than `max`.
pub fn fit(ui: &mut UiDraw, bold: bool, size: f32, text: &str, max: f32) -> String {
    if ui.text_width(bold, size, text) <= max {
        return text.to_string();
    }
    let mut out = text.to_string();
    while out.pop().is_some() {
        let cut = format!("{}…", out.trim_end());
        if ui.text_width(bold, size, &cut) <= max {
            return cut;
        }
    }
    String::new()
}

/// Greedy word wrap to `max` pixels.
pub fn wrap(ui: &mut UiDraw, bold: bool, size: f32, text: &str, max: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let joined = match lines.last() {
            Some(last) => format!("{last} {word}"),
            None => word.to_string(),
        };
        match lines.last_mut() {
            Some(last) if ui.text_width(bold, size, &joined) <= max => *last = joined,
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct State {
    pub selected: bool,
    pub hover: bool,
    pub pressed: bool,
}

impl State {
    pub fn active(self) -> bool {
        self.selected || self.hover
    }

    pub fn down(self) -> bool {
        self.pressed && self.active()
    }

    /// Label colour on a button or row in this state.
    pub fn ink(self) -> Color {
        if self.down() {
            WHITE
        } else if self.active() {
            GOLD
        } else {
            INK
        }
    }
}

/// Rounded-rectangle outline of `thickness` pixels, straddling the rect
/// edge: four straight sides plus quarter-circle corners.
pub fn rounded_border(
    ui: &mut UiDraw,
    (x, y, w, h): Rect,
    radius: f32,
    thickness: f32,
    color: Color,
) {
    let r = radius.max(thickness).min(w * 0.5).min(h * 0.5);
    let t = thickness.max(0.5);
    let half = t * 0.5;
    ui.line([x + r, y], [x + w - r, y], t, color);
    ui.line([x + r, y + h], [x + w - r, y + h], t, color);
    ui.line([x, y + r], [x, y + h - r], t, color);
    ui.line([x + w, y + r], [x + w, y + h - r], t, color);
    let pi = std::f32::consts::PI;
    ui.arc([x + r, y + r], r - half, r + half, pi, pi * 1.5, 6, color);
    ui.arc(
        [x + w - r, y + r],
        r - half,
        r + half,
        pi * 1.5,
        pi * 2.0,
        6,
        color,
    );
    ui.arc(
        [x + w - r, y + h - r],
        r - half,
        r + half,
        0.0,
        pi * 0.5,
        6,
        color,
    );
    ui.arc(
        [x + r, y + h - r],
        r - half,
        r + half,
        pi * 0.5,
        pi,
        6,
        color,
    );
}

/// List row background; only draws when hovered or selected.
pub fn row(ui: &mut UiDraw, (x, y, w, h): Rect, k: f32, state: State) {
    if !state.active() {
        return;
    }
    let radius = (7.0 * k).min(h * 0.4);
    let fill = if state.down() {
        rgb(120, 92, 36, 0.75)
    } else {
        rgb(92, 116, 110, 0.55)
    };
    ui.rounded_rect(x, y, w, h, radius, fill);
    ui.rounded_rect(
        x + 2.0,
        y + h * 0.18,
        (3.0 * k).max(2.0),
        h * 0.64,
        1.5,
        GOLD,
    );
}

/// Raised button with hover, selected and pressed looks. The label is
/// centred; an icon sits at the left.
pub fn button(
    ui: &mut UiDraw,
    r: Rect,
    k: f32,
    mark: Option<Icon>,
    label: &str,
    size: f32,
    state: State,
) {
    let (x, y, w, h) = r;
    let radius = (10.0 * k).min(h * 0.4);
    let sink = if state.down() { 1.5 } else { 0.0 };
    ui.rounded_rect(x, y + 3.0, w, h, radius, [0.0, 0.0, 0.0, 0.35]);
    let border = if state.active() {
        GOLD
    } else {
        fade(BORDER, 0.55)
    };
    ui.rounded_rect(x, y + sink, w, h, radius, border);
    let (top, bottom) = if state.down() {
        (rgb(104, 80, 32, 1.0), rgb(134, 104, 42, 1.0))
    } else if state.active() {
        (rgb(84, 112, 104, 1.0), rgb(44, 66, 66, 1.0))
    } else {
        (rgb(62, 76, 80, 1.0), rgb(36, 46, 52, 1.0))
    };
    let b = if state.active() { 2.0 } else { 1.0 };
    ui.rounded_gradient(
        (x + b, y + b + sink, w - b * 2.0, h - b * 2.0),
        radius - b,
        top,
        bottom,
    );
    let cy = y + h * 0.5 + sink;
    let mut room = w - PAD;
    if let Some(mark) = mark {
        let s = (h * 0.62).min(size * 1.35);
        icon(ui, mark, [x + h * 0.55, cy], s);
        room = w - h * 2.2;
    }
    let label = fit(ui, true, size, label, room);
    text_center(ui, true, size, [x + w * 0.5, cy], &label, state.ink());
}

/// Rounded progress bar. `time` runs a soft shine along the filled part.
pub fn progress(ui: &mut UiDraw, r: Rect, frac: f32, color: Color, time: Option<f32>) {
    let (x, y, w, h) = r;
    let radius = h * 0.5;
    ui.rounded_rect(x, y, w, h, radius, WELL);
    let fill = w * frac.clamp(0.0, 1.0);
    if fill < 1.0 {
        return;
    }
    let fill = fill.max(h.min(w));
    let dark = [color[0] * 0.55, color[1] * 0.55, color[2] * 0.55, color[3]];
    ui.rounded_gradient((x, y, fill, h), radius, color, dark);
    ui.rect(
        x + radius,
        y + h * 0.18,
        fill - radius * 2.0,
        (h * 0.16).max(1.0),
        [1.0, 1.0, 1.0, 0.22],
    );
    if let Some(time) = time {
        let band = h * 2.5;
        let at = x + (time * 0.45).fract() * (fill + band) - band;
        let from = at.max(x + radius);
        let to = (at + band).min(x + fill - radius);
        if to > from {
            ui.rect(from, y, to - from, h, [1.0, 1.0, 1.0, 0.14]);
        }
    }
}

/// Code-drawn colour icons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Coin,
    Wheat,
    Tractor,
    Harvester,
    Implement,
    SeedBag,
    FertilizerBag,
    Check,
    Lock,
    Flag,
    Clock,
    Gear,
    Home,
    Play,
    Plus,
    Disk,
    People,
    Power,
    Cart,
    Warning,
    Info,
    Map,
    Scroll,
    /// Leader's crown.
    Crown,
    Pencil,
    /// One person (head and shoulders).
    #[allow(dead_code)]
    Person,
    /// Envelope (invites).
    Mail,
}

/// Draws `which` inside a `size` square centred on `c`.
pub fn icon(ui: &mut UiDraw, which: Icon, c: [f32; 2], size: f32) {
    let u = size / 24.0;
    let p = |x: f32, y: f32| [c[0] + x * u, c[1] + y * u];
    let tau = std::f32::consts::TAU;
    let pi = std::f32::consts::PI;
    let disc = |ui: &mut UiDraw, x: f32, y: f32, r: f32, col: Color| {
        ui.arc(p(x, y), 0.0, r * u, 0.0, tau, 18, col);
    };
    let block = |ui: &mut UiDraw, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color| {
        let at = p(x, y);
        ui.rounded_rect(at[0], at[1], w * u, h * u, r * u, col);
    };
    let stroke = |ui: &mut UiDraw, a: [f32; 2], b: [f32; 2], w: f32, col: Color| {
        ui.line(p(a[0], a[1]), p(b[0], b[1]), w * u, col);
    };
    let tri = |ui: &mut UiDraw, a: [f32; 2], b: [f32; 2], d: [f32; 2], col: Color| {
        ui.tri(p(a[0], a[1]), p(b[0], b[1]), p(d[0], d[1]), col);
    };
    let red = rgb(214, 66, 48, 1.0);
    let green = rgb(92, 178, 74, 1.0);
    let tan = rgb(206, 164, 104, 1.0);
    let steel = rgb(176, 188, 196, 1.0);
    let glass = rgb(150, 214, 240, 1.0);
    let wheel = |ui: &mut UiDraw, x: f32, y: f32, r: f32| {
        disc(ui, x, y, r, DARK);
        disc(ui, x, y, r * 0.55, GOLD);
        disc(ui, x, y, r * 0.2, DARK);
    };
    match which {
        Icon::Coin => {
            disc(ui, 0.0, 0.0, 11.0, rgb(188, 126, 26, 1.0));
            disc(ui, 0.0, -0.5, 9.5, GOLD);
            ui.arc(p(0.0, -0.5), 6.8 * u, 7.8 * u, 0.0, tau, 18, tan);
            text_center(ui, true, 13.0 * u, p(0.0, -0.3), "£", rgb(122, 76, 8, 1.0));
        }
        Icon::Wheat => {
            stroke(ui, [0.0, 11.0], [0.0, -6.0], 1.8, tan);
            stroke(ui, [0.0, 9.0], [-7.0, 2.0], 2.2, green);
            for y in [-5.0, -0.5, 4.0] {
                stroke(ui, [0.0, y + 1.0], [-4.5, y - 3.0], 3.4, GOLD);
                stroke(ui, [0.0, y + 1.0], [4.5, y - 3.0], 3.4, GOLD);
            }
            stroke(ui, [0.0, -5.0], [0.0, -11.0], 3.4, GOLD);
        }
        Icon::Tractor => {
            block(ui, -4.0, -10.0, 9.0, 10.0, 1.5, red);
            block(ui, -2.5, -8.5, 6.0, 5.0, 0.5, glass);
            block(ui, -9.0, -2.0, 19.0, 7.0, 2.0, red);
            block(ui, 7.0, -9.0, 2.0, 7.0, 0.5, steel);
            wheel(ui, -5.0, 4.0, 7.0);
            wheel(ui, 7.5, 6.0, 4.5);
        }
        Icon::Harvester => {
            block(ui, -6.0, -8.0, 16.0, 12.0, 2.5, green);
            block(ui, -3.0, -6.0, 6.0, 5.0, 0.5, glass);
            block(ui, -12.0, 2.0, 7.0, 6.0, 1.0, GOLD);
            stroke(ui, [-12.0, 8.0], [-5.0, 2.0], 1.4, DARK);
            wheel(ui, -1.0, 5.0, 5.0);
            wheel(ui, 8.0, 6.0, 4.0);
        }
        Icon::Implement => {
            stroke(ui, [-10.0, -8.0], [3.0, -1.0], 2.4, steel);
            block(ui, -9.0, -2.0, 19.0, 4.0, 1.0, red);
            for x in [-7.0, -1.0, 5.0] {
                tri(ui, [x, 1.0], [x + 5.0, 1.0], [x + 1.0, 11.0], steel);
            }
        }
        Icon::SeedBag | Icon::FertilizerBag => {
            let body = if which == Icon::SeedBag { tan } else { INFO };
            block(ui, -8.0, -6.0, 16.0, 17.0, 4.0, body);
            tri(ui, [-6.0, -11.0], [0.0, -5.0], [-6.0, -5.0], body);
            tri(ui, [6.0, -11.0], [6.0, -5.0], [0.0, -5.0], body);
            block(ui, -6.0, -6.5, 12.0, 2.0, 0.5, DARK);
            disc(ui, 0.0, 3.0, 4.6, INK);
            if which == Icon::SeedBag {
                tri(ui, [-3.0, 4.0], [3.0, 0.0], [1.0, 5.0], green);
                stroke(ui, [-2.0, 6.0], [1.0, 3.0], 1.2, green);
            } else {
                for (x, y) in [(-1.8, 2.0), (1.8, 2.5), (0.0, 5.0)] {
                    disc(ui, x, y, 1.3, green);
                }
            }
        }
        Icon::Check => {
            disc(ui, 0.0, 0.0, 10.0, green);
            stroke(ui, [-5.0, 0.0], [-1.0, 4.0], 2.8, WHITE);
            stroke(ui, [-1.6, 3.8], [5.5, -3.5], 2.8, WHITE);
        }
        Icon::Lock => {
            ui.arc(p(0.0, -3.0), 4.0 * u, 6.5 * u, pi, tau, 12, steel);
            block(ui, -8.0, -3.0, 16.0, 13.0, 3.0, rgb(132, 142, 150, 1.0));
            disc(ui, 0.0, 2.0, 2.2, DARK);
            block(ui, -1.0, 2.0, 2.0, 4.5, 0.5, DARK);
        }
        Icon::Flag => {
            stroke(ui, [-7.0, -10.0], [-7.0, 11.0], 2.2, steel);
            tri(ui, [-6.0, -10.0], [10.0, -5.0], [-6.0, 1.0], GOLD);
            disc(ui, -7.0, -10.5, 1.8, red);
        }
        Icon::Clock => {
            disc(ui, 0.0, 0.0, 11.0, INFO);
            disc(ui, 0.0, 0.0, 8.5, INK);
            stroke(ui, [0.0, 0.5], [0.0, -6.0], 2.0, DARK);
            stroke(ui, [0.0, 0.0], [4.5, 2.0], 2.0, DARK);
        }
        Icon::Gear => {
            for i in 0..8 {
                let (s, co) = (i as f32 / 8.0 * tau).sin_cos();
                stroke(ui, [0.0, 0.0], [co * 11.0, s * 11.0], 4.0, steel);
            }
            disc(ui, 0.0, 0.0, 7.5, steel);
            disc(ui, 0.0, 0.0, 3.2, DARK);
        }
        Icon::Home => {
            block(ui, -7.0, -1.0, 14.0, 11.0, 1.0, tan);
            tri(ui, [-11.0, 0.0], [0.0, -10.0], [11.0, 0.0], red);
            block(ui, -2.5, 3.0, 5.0, 7.0, 1.0, DARK);
        }
        Icon::Play => {
            disc(ui, 0.0, 0.0, 11.0, green);
            tri(ui, [-3.5, -6.0], [6.5, 0.0], [-3.5, 6.0], WHITE);
        }
        Icon::Plus => {
            disc(ui, 0.0, 0.0, 11.0, GOLD);
            block(ui, -6.0, -1.8, 12.0, 3.6, 1.0, DARK);
            block(ui, -1.8, -6.0, 3.6, 12.0, 1.0, DARK);
        }
        Icon::Disk => {
            block(ui, -10.0, -10.0, 20.0, 20.0, 3.0, INFO);
            block(ui, -5.0, -10.0, 10.0, 7.0, 1.0, DARK);
            block(ui, -6.5, 1.0, 13.0, 9.0, 1.0, INK);
        }
        Icon::People => {
            disc(ui, 5.0, -4.0, 4.0, INFO);
            block(ui, 0.0, 1.0, 11.0, 8.0, 4.0, INFO);
            disc(ui, -4.0, -3.0, 4.8, GOLD);
            block(ui, -11.0, 2.0, 14.0, 9.0, 4.5, GOLD);
        }
        Icon::Power => {
            ui.arc(p(0.0, 1.0), 6.5 * u, 9.5 * u, -1.0, pi + 1.0, 20, red);
            block(ui, -1.6, -11.0, 3.2, 11.0, 1.0, red);
        }
        Icon::Cart => {
            stroke(ui, [-11.0, -8.0], [-7.0, -7.0], 2.0, steel);
            tri(ui, [-8.0, -6.0], [11.0, -6.0], [7.0, 4.0], GOLD);
            tri(ui, [-8.0, -6.0], [7.0, 4.0], [-5.0, 4.0], GOLD);
            disc(ui, -4.0, 8.0, 2.6, steel);
            disc(ui, 6.0, 8.0, 2.6, steel);
        }
        Icon::Warning => {
            tri(ui, [0.0, -11.0], [11.0, 9.0], [-11.0, 9.0], WARN);
            block(ui, -1.4, -4.0, 2.8, 7.5, 1.0, DARK);
            disc(ui, 0.0, 6.0, 1.6, DARK);
        }
        Icon::Info => {
            disc(ui, 0.0, 0.0, 10.5, INFO);
            disc(ui, 0.0, -5.0, 1.8, WHITE);
            block(ui, -1.5, -1.5, 3.0, 8.0, 1.0, WHITE);
        }
        Icon::Map => {
            tri(ui, [-11.0, -8.0], [-4.0, -10.0], [-4.0, 9.0], tan);
            tri(ui, [-11.0, -8.0], [-4.0, 9.0], [-11.0, 11.0], tan);
            tri(ui, [-4.0, -10.0], [4.0, -7.0], [4.0, 11.0], green);
            tri(ui, [-4.0, -10.0], [4.0, 11.0], [-4.0, 9.0], green);
            tri(ui, [4.0, -7.0], [11.0, -10.0], [11.0, 8.0], tan);
            tri(ui, [4.0, -7.0], [11.0, 8.0], [4.0, 11.0], tan);
            disc(ui, 1.0, -2.0, 3.0, red);
        }
        Icon::Crown => {
            block(ui, -10.0, 4.0, 20.0, 5.0, 1.2, GOLD);
            tri(ui, [-10.0, 4.0], [-10.0, -7.0], [-3.5, 0.0], GOLD);
            tri(ui, [-4.0, 4.0], [0.0, -10.0], [4.0, 4.0], GOLD);
            tri(ui, [10.0, 4.0], [10.0, -7.0], [3.5, 0.0], GOLD);
            disc(ui, -10.0, -7.5, 1.9, rgb(255, 236, 170, 1.0));
            disc(ui, 0.0, -10.5, 1.9, rgb(255, 236, 170, 1.0));
            disc(ui, 10.0, -7.5, 1.9, rgb(255, 236, 170, 1.0));
            disc(ui, 0.0, 6.5, 1.3, rgb(188, 126, 26, 1.0));
        }
        Icon::Pencil => {
            stroke(ui, [-6.0, 6.0], [6.0, -6.0], 5.0, GOLD);
            stroke(ui, [4.5, -7.5], [7.5, -4.5], 5.0, rgb(232, 110, 96, 1.0));
            tri(ui, [-10.0, 10.0], [-8.5, 3.5], [-3.5, 8.5], tan);
            tri(ui, [-10.0, 10.0], [-9.2, 7.0], [-7.0, 9.2], DARK);
        }
        Icon::Person => {
            disc(ui, 0.0, -4.5, 5.0, INK);
            block(ui, -8.0, 2.0, 16.0, 9.0, 4.5, INK);
        }
        Icon::Mail => {
            block(ui, -10.0, -7.0, 20.0, 14.0, 2.0, INK);
            tri(ui, [-10.0, -6.0], [10.0, -6.0], [0.0, 2.5], tan);
            stroke(ui, [-9.0, 6.0], [-3.0, -0.5], 1.4, tan);
            stroke(ui, [9.0, 6.0], [3.0, -0.5], 1.4, tan);
        }
        Icon::Scroll => {
            // Parchment sheet between two rolled rods.
            block(ui, -7.0, -8.0, 14.0, 17.0, 1.0, tan);
            block(ui, -9.0, -11.0, 18.0, 4.0, 2.0, DARK);
            block(ui, -9.0, 8.0, 18.0, 4.0, 2.0, DARK);
            stroke(ui, [-4.0, -3.0], [4.0, -3.0], 1.6, DARK);
            stroke(ui, [-4.0, 1.0], [4.0, 1.0], 1.6, DARK);
            stroke(ui, [-4.0, 5.0], [2.0, 5.0], 1.6, DARK);
        }
    }
}

/// Single-colour glyphs for round map badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    House,
    FuelPump,
    Sprout,
    Tractor,
    Plough,
    Wrench,
    Silo,
    Sheaf,
    Barn,
    Windpump,
    Tower,
}

/// Draws `which` inside a `size` square centred on `c` in `fg`; cut-outs use
/// `bg` (the colour behind the glyph).
pub fn glyph(ui: &mut UiDraw, which: Glyph, c: [f32; 2], size: f32, fg: Color, bg: Color) {
    let u = size / 24.0;
    let p = |x: f32, y: f32| [c[0] + x * u, c[1] + y * u];
    let tau = std::f32::consts::TAU;
    let pi = std::f32::consts::PI;
    let disc = |ui: &mut UiDraw, x: f32, y: f32, r: f32, col: Color| {
        ui.arc(p(x, y), 0.0, r * u, 0.0, tau, 14, col);
    };
    let block = |ui: &mut UiDraw, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color| {
        let at = p(x, y);
        ui.rounded_rect(at[0], at[1], w * u, h * u, r * u, col);
    };
    let stroke = |ui: &mut UiDraw, a: [f32; 2], b: [f32; 2], w: f32, col: Color| {
        ui.line(p(a[0], a[1]), p(b[0], b[1]), w * u, col);
    };
    let tri = |ui: &mut UiDraw, a: [f32; 2], b: [f32; 2], d: [f32; 2], col: Color| {
        ui.tri(p(a[0], a[1]), p(b[0], b[1]), p(d[0], d[1]), col);
    };
    match which {
        Glyph::House => {
            tri(ui, [-11.0, 0.0], [0.0, -10.0], [11.0, 0.0], fg);
            block(ui, -7.0, -1.0, 14.0, 11.0, 1.0, fg);
            block(ui, -2.2, 3.0, 4.4, 7.0, 0.8, bg);
        }
        Glyph::FuelPump => {
            block(ui, -7.0, -10.0, 10.0, 20.0, 1.5, fg);
            block(ui, -5.0, -8.0, 6.0, 6.0, 0.8, bg);
            block(ui, -9.0, 8.0, 14.0, 3.0, 1.0, fg);
            stroke(ui, [3.0, -6.0], [7.5, -3.0], 1.8, fg);
            stroke(ui, [7.5, -3.0], [7.5, 5.0], 1.8, fg);
            disc(ui, 7.5, 5.5, 2.0, fg);
        }
        Glyph::Sprout => {
            stroke(ui, [0.0, 8.0], [0.0, -1.0], 2.0, fg);
            tri(ui, [0.0, 1.0], [-10.0, -2.0], [-7.0, -9.0], fg);
            tri(ui, [0.0, -2.0], [10.0, -6.0], [9.0, 2.0], fg);
            block(ui, -8.0, 8.0, 16.0, 3.0, 1.2, fg);
        }
        Glyph::Tractor => {
            block(ui, -10.0, -1.0, 16.0, 6.0, 1.5, fg);
            block(ui, -3.0, -9.0, 8.0, 9.0, 1.2, fg);
            block(ui, -1.5, -7.5, 5.0, 4.5, 0.6, bg);
            block(ui, 6.5, -8.0, 1.8, 7.0, 0.6, fg);
            disc(ui, -4.5, 6.0, 5.2, fg);
            disc(ui, -4.5, 6.0, 2.0, bg);
            disc(ui, 7.5, 7.5, 3.4, fg);
        }
        Glyph::Plough => {
            stroke(ui, [-10.0, -8.0], [3.0, -2.0], 2.2, fg);
            block(ui, -9.0, -3.0, 19.0, 3.4, 0.8, fg);
            for x in [-8.0, -2.0, 4.0] {
                tri(ui, [x, 0.0], [x + 5.0, 0.0], [x + 1.0, 10.0], fg);
            }
        }
        Glyph::Wrench => {
            stroke(ui, [-7.5, 7.5], [3.0, -3.0], 4.2, fg);
            disc(ui, 5.0, -5.0, 6.0, fg);
            tri(ui, [5.0, -5.0], [11.0, -5.0], [8.0, -12.0], bg);
            tri(ui, [5.0, -5.0], [11.0, -11.0], [11.0, -4.0], bg);
        }
        Glyph::Silo => {
            block(ui, -5.0, -4.0, 10.0, 15.0, 0.6, fg);
            ui.arc(p(0.0, -4.0), 0.0, 5.0 * u, pi, tau, 12, fg);
            block(ui, -5.0, 0.0, 10.0, 1.2, 0.0, bg);
            block(ui, -5.0, 4.5, 10.0, 1.2, 0.0, bg);
            block(ui, -8.0, 9.0, 16.0, 2.0, 0.6, fg);
        }
        Glyph::Sheaf => {
            stroke(ui, [0.0, 9.0], [-6.0, -7.0], 2.0, fg);
            stroke(ui, [0.0, 9.0], [0.0, -9.0], 2.0, fg);
            stroke(ui, [0.0, 9.0], [6.0, -7.0], 2.0, fg);
            disc(ui, -6.0, -7.5, 2.4, fg);
            disc(ui, 0.0, -9.5, 2.4, fg);
            disc(ui, 6.0, -7.5, 2.4, fg);
            stroke(ui, [-4.0, 3.0], [4.0, 3.0], 1.8, bg);
        }
        Glyph::Barn => {
            tri(ui, [-9.5, -1.0], [0.0, -9.0], [9.5, -1.0], fg);
            block(ui, -8.0, -1.0, 16.0, 11.0, 0.8, fg);
            block(ui, -3.0, 3.0, 6.0, 7.0, 0.8, bg);
            block(ui, -1.6, -5.5, 3.2, 3.2, 0.6, bg);
        }
        Glyph::Windpump => {
            stroke(ui, [-6.0, 10.0], [-1.0, -2.0], 1.8, fg);
            stroke(ui, [6.0, 10.0], [1.0, -2.0], 1.8, fg);
            stroke(ui, [-4.0, 5.0], [4.0, 5.0], 1.3, fg);
            stroke(ui, [0.0, -6.0], [0.0, -11.5], 1.6, fg);
            stroke(ui, [0.0, -6.0], [0.0, -0.5], 1.6, fg);
            stroke(ui, [0.0, -6.0], [-5.5, -6.0], 1.6, fg);
            stroke(ui, [0.0, -6.0], [5.5, -6.0], 1.6, fg);
            disc(ui, 0.0, -6.0, 2.0, fg);
        }
        Glyph::Tower => {
            block(ui, -6.0, -8.0, 12.0, 8.0, 1.5, fg);
            tri(ui, [-6.5, -8.0], [0.0, -12.0], [6.5, -8.0], fg);
            block(ui, -6.0, -4.6, 12.0, 1.0, 0.0, bg);
            stroke(ui, [-5.0, 0.0], [-6.5, 10.0], 1.8, fg);
            stroke(ui, [5.0, 0.0], [6.5, 10.0], 1.8, fg);
            stroke(ui, [-5.8, 5.0], [5.8, 5.0], 1.3, fg);
        }
    }
}

/// Round map badge: dark outline, white ring, `fill`, white `which` glyph.
pub fn badge(ui: &mut UiDraw, which: Glyph, c: [f32; 2], size: f32, fill: Color) {
    let tau = std::f32::consts::TAU;
    let r = size * 0.5;
    ui.arc(c, 0.0, r, 0.0, tau, 28, [0.04, 0.03, 0.02, 0.9]);
    ui.arc(c, 0.0, r - 1.0, 0.0, tau, 28, WHITE);
    ui.arc(c, 0.0, r - 2.2, 0.0, tau, 28, fill);
    glyph(ui, which, c, size * 0.64, WHITE, fill);
}

// ---------------------------------------------------------------------
// Menu kit: glass panel, toned buttons, tabs, spinner, photo placeholder.
// ---------------------------------------------------------------------

/// Point-in-rect test shared by every menu hit test.
pub fn in_rect(r: Rect, x: f32, y: f32) -> bool {
    x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3
}

/// Quadratic ease-out, `t` in 0..=1.
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t)
}

/// Moves `value` toward `target` at `rate` per second (never overshoots).
pub fn approach(value: f32, target: f32, rate: f32, dt: f32) -> f32 {
    let step = rate * dt;
    if (target - value).abs() <= step {
        target
    } else {
        value + step * (target - value).signum()
    }
}

/// Translucent warm-dark panel with a soft gold edge: the menu "glass".
pub fn glass(ui: &mut UiDraw, r: Rect, k: f32) {
    surface(
        ui,
        r,
        k,
        rgb(40, 52, 56, 0.86),
        rgb(14, 20, 24, 0.90),
        rgb(190, 158, 92, 0.75),
    );
}

/// What a button means; colours the face.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    /// Gold call-to-action.
    Primary,
    /// Green (confirm / safe).
    Success,
    /// Red (destructive).
    Danger,
}

impl Tone {
    fn faces(self, down: bool, active: bool) -> (Color, Color, Color) {
        // (top, bottom, border)
        match (self, down, active) {
            (Tone::Neutral, true, _) => (rgb(104, 80, 32, 1.0), rgb(134, 104, 42, 1.0), GOLD),
            (Tone::Neutral, _, true) => (rgb(84, 112, 104, 1.0), rgb(44, 66, 66, 1.0), GOLD),
            (Tone::Neutral, _, _) => (
                rgb(62, 76, 80, 1.0),
                rgb(36, 46, 52, 1.0),
                fade(BORDER, 0.55),
            ),
            (Tone::Primary, true, _) => (rgb(150, 104, 24, 1.0), rgb(190, 136, 36, 1.0), WHITE),
            (Tone::Primary, _, true) => (rgb(226, 170, 52, 1.0), rgb(170, 118, 28, 1.0), WHITE),
            (Tone::Primary, _, _) => (rgb(196, 146, 44, 1.0), rgb(136, 94, 24, 1.0), GOLD),
            (Tone::Success, true, _) => (rgb(42, 112, 58, 1.0), rgb(60, 140, 74, 1.0), WHITE),
            (Tone::Success, _, true) => (rgb(92, 190, 104, 1.0), rgb(52, 130, 66, 1.0), WHITE),
            (Tone::Success, _, _) => (
                rgb(72, 160, 86, 1.0),
                rgb(40, 104, 54, 1.0),
                rgb(150, 230, 160, 0.9),
            ),
            (Tone::Danger, true, _) => (rgb(120, 34, 30, 1.0), rgb(160, 48, 42, 1.0), WHITE),
            (Tone::Danger, _, true) => (rgb(238, 100, 86, 1.0), rgb(170, 52, 44, 1.0), WHITE),
            (Tone::Danger, _, _) => (
                rgb(206, 72, 60, 1.0),
                rgb(138, 40, 36, 1.0),
                rgb(255, 150, 138, 0.9),
            ),
        }
    }
}

/// Button with a [`Tone`] and an enabled flag. Disabled buttons are
/// greyed, flat and ignore hover / selection.
#[allow(clippy::too_many_arguments)]
pub fn button_tone(
    ui: &mut UiDraw,
    r: Rect,
    k: f32,
    mark: Option<Icon>,
    label: &str,
    size: f32,
    state: State,
    enabled: bool,
    tone: Tone,
) {
    let (x, y, w, h) = r;
    let was = ui.opacity();
    if !enabled {
        ui.set_opacity(was * 0.38);
    }
    let state = if enabled { state } else { State::default() };
    let radius = (10.0 * k).min(h * 0.4);
    let sink = if state.down() { 1.5 } else { 0.0 };
    ui.rounded_rect(x, y + 3.0, w, h, radius, [0.0, 0.0, 0.0, 0.35]);
    let (top, bottom, border) = if enabled {
        tone.faces(state.down(), state.active())
    } else {
        (
            rgb(58, 66, 68, 1.0),
            rgb(34, 40, 42, 1.0),
            fade(BORDER, 0.35),
        )
    };
    ui.rounded_rect(x, y + sink, w, h, radius, border);
    let b = if state.active() { 2.0 } else { 1.0 };
    ui.rounded_gradient(
        (x + b, y + b + sink, w - b * 2.0, h - b * 2.0),
        radius - b,
        top,
        bottom,
    );
    ui.rect(
        x + radius,
        y + b + sink,
        w - radius * 2.0,
        1.0,
        [1.0, 1.0, 1.0, 0.16],
    );
    let cy = y + h * 0.5 + sink;
    let mut room = w - PAD;
    if let Some(mark) = mark {
        let s = (h * 0.58).min(size * 1.3);
        icon(ui, mark, [x + h * 0.55, cy], s);
        room = w - h * 2.2;
    }
    let ink = if !enabled {
        MUTED
    } else if tone == Tone::Neutral {
        state.ink()
    } else {
        WHITE
    };
    let label = fit(ui, true, size, label, room);
    text_center(ui, true, size, [x + w * 0.5, cy], &label, ink);
    ui.set_opacity(was);
}

/// Tab header: lit underline and gold text when `on`.
pub fn tab(ui: &mut UiDraw, r: Rect, k: f32, label: &str, on: bool, hover: bool) {
    let (x, y, w, h) = r;
    let radius = (9.0 * k).min(h * 0.4);
    if on {
        ui.rounded_gradient(r, radius, rgb(86, 104, 98, 0.95), rgb(44, 58, 60, 0.95));
        ui.rounded_rect(
            x + w * 0.2,
            y + h - 3.0 * k,
            w * 0.6,
            3.0 * k,
            1.5 * k,
            GOLD,
        );
    } else if hover {
        ui.rounded_rect(x, y, w, h, radius, rgb(70, 88, 86, 0.5));
    } else {
        ui.rounded_rect(x, y, w, h, radius, rgb(10, 15, 18, 0.55));
    }
    let ink = if on {
        GOLD
    } else if hover {
        INK
    } else {
        MUTED
    };
    text_center(
        ui,
        true,
        17.0 * k,
        [x + w * 0.5, y + h * 0.5 - 1.0],
        label,
        ink,
    );
}

/// Spinning arc (busy indicator).
pub fn spinner(ui: &mut UiDraw, c: [f32; 2], radius: f32, time: f32, color: Color) {
    let tau = std::f32::consts::TAU;
    ui.arc(c, radius * 0.78, radius, 0.0, tau, 28, fade(color, 0.18));
    let a = time * 4.2;
    ui.arc(c, radius * 0.78, radius, a, a + tau * 0.28, 12, color);
}

/// Empty picture slot: dark frame with a faint landscape and camera
/// glyph. Used as the save-slot thumbnail placeholder.
pub fn photo_placeholder(ui: &mut UiDraw, r: Rect, k: f32, glow: bool) {
    let (x, y, w, h) = r;
    let radius = (8.0 * k).min(h * 0.3);
    ui.rounded_rect(
        x,
        y,
        w,
        h,
        radius,
        if glow {
            fade(GOLD, 0.85)
        } else {
            rgb(120, 140, 140, 0.55)
        },
    );
    ui.rounded_gradient(
        (x + 1.5, y + 1.5, w - 3.0, h - 3.0),
        radius - 1.5,
        rgb(30, 42, 50, 1.0),
        rgb(14, 20, 24, 1.0),
    );
    let faint = rgb(120, 150, 150, 0.22);
    let base = y + h * 0.78;
    // Mountains and a sun.
    ui.tri(
        [x + w * 0.18, base],
        [x + w * 0.40, y + h * 0.42],
        [x + w * 0.62, base],
        faint,
    );
    ui.tri(
        [x + w * 0.46, base],
        [x + w * 0.66, y + h * 0.52],
        [x + w * 0.86, base],
        fade(faint, 0.8),
    );
    ui.arc(
        [x + w * 0.74, y + h * 0.28],
        0.0,
        h * 0.09,
        0.0,
        std::f32::consts::TAU,
        14,
        faint,
    );
    ui.rect(x + w * 0.12, base, w * 0.76, 2.0 * k, faint);
}

/// Dim label above a form field.
pub fn field_label(ui: &mut UiDraw, x: f32, cy: f32, size: f32, text: &str) {
    text_left(ui, true, size, x, cy, text, MUTED);
}

/// Scale for menu panels: 1.0 at 900 px window height.
pub fn menu_k(screen: (u32, u32)) -> f32 {
    (screen.1 as f32 / 900.0).clamp(0.7, 1.6)
}

/// Map / panel colours of the eight farm colour slots (`Farm::colour`).
pub fn farm_colour(index: u8) -> Color {
    const PALETTE: [Color; 8] = [
        rgb(38, 170, 160, 1.0),
        rgb(236, 130, 48, 1.0),
        rgb(156, 112, 226, 1.0),
        rgb(226, 74, 66, 1.0),
        rgb(74, 146, 238, 1.0),
        rgb(124, 204, 72, 1.0),
        rgb(236, 104, 164, 1.0),
        rgb(236, 204, 62, 1.0),
    ];
    PALETTE[index as usize % PALETTE.len()]
}

/// Small rounded label (rank, open / invite only, counts). Text is drawn
/// at `size`, bold, centred; `fill` is the pill, `ink` the text.
pub fn pill(ui: &mut UiDraw, r: Rect, size: f32, text: &str, fill: Color, ink: Color) {
    let (x, y, w, h) = r;
    ui.rounded_rect(x, y, w, h, h * 0.5, fade(fill, 0.95));
    ui.rounded_rect(
        x + 1.0,
        y + 1.0,
        w - 2.0,
        h * 0.5,
        h * 0.25,
        [1.0, 1.0, 1.0, 0.10],
    );
    let t = fit(ui, true, size, text, w - h * 0.5);
    text_center(ui, true, size, [x + w * 0.5, y + h * 0.5], &t, ink);
}
