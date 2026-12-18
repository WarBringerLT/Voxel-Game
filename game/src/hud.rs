//! In-play HUD: vehicle gauges (speedometer, tachometer, fuel), the
//! interaction prompt and a small crosshair.

use crate::drive::VehicleHud;
use crate::theme::{self, Icon};
use crate::ui_draw::UiDraw;

const INK: [f32; 4] = theme::INK;
const DIM: [f32; 4] = theme::MUTED;
const RED: [f32; 4] = theme::BAD;
const AMBER: [f32; 4] = theme::WARN;
const GREEN: [f32; 4] = theme::GOOD;
const DIAL_FACE: [f32; 4] = theme::rgb(20, 28, 32, 0.9);

/// Dial sweep: 225° clockwise from lower-left (screen angles, y down).
const SWEEP_START: f32 = std::f32::consts::PI * 0.75;
const SWEEP: f32 = std::f32::consts::PI * 1.5;

#[allow(clippy::too_many_arguments)]
fn dial(
    ui: &mut UiDraw,
    c: [f32; 2],
    r: f32,
    value: f32,
    max: f32,
    major: u32,
    red_from: Option<f32>,
    label_every: u32,
    scale_label: f32,
) {
    // Face.
    ui.arc(c, 0.0, r, 0.0, std::f32::consts::TAU, 48, DIAL_FACE);
    ui.arc(
        c,
        r - 3.0,
        r,
        0.0,
        std::f32::consts::TAU,
        48,
        theme::fade(theme::GOLD, 0.85),
    );
    // Red zone.
    if let Some(red) = red_from {
        let a0 = SWEEP_START + SWEEP * (red / max);
        ui.arc(
            c,
            r * 0.80,
            r * 0.88,
            a0,
            SWEEP_START + SWEEP,
            12,
            [0.85, 0.15, 0.1, 0.9],
        );
    }
    // Ticks + numbers.
    let ticks = major * 2;
    for i in 0..=ticks {
        let f = i as f32 / ticks as f32;
        let a = SWEEP_START + SWEEP * f;
        let (s, co) = a.sin_cos();
        let long = i % 2 == 0;
        let (r0, r1) = if long {
            (r * 0.74, r * 0.9)
        } else {
            (r * 0.82, r * 0.9)
        };
        ui.line(
            [c[0] + co * r0, c[1] + s * r0],
            [c[0] + co * r1, c[1] + s * r1],
            if long { 2.5 } else { 1.5 },
            INK,
        );
        if long && (i / 2) % label_every == 0 {
            let v = (max * f / scale_label).round() as u32;
            let txt = v.to_string();
            let size = (r * 0.15).clamp(10.0, 18.0);
            let w = ui.text_width(false, size, &txt);
            let rr = r * 0.58;
            ui.text(
                false,
                size,
                c[0] + co * rr - w * 0.5,
                c[1] + s * rr - size * 0.55,
                &txt,
                INK,
            );
        }
    }
    // Needle.
    let f = (value / max).clamp(0.0, 1.04);
    let a = SWEEP_START + SWEEP * f;
    let (s, co) = a.sin_cos();
    let tip = [c[0] + co * r * 0.86, c[1] + s * r * 0.86];
    let side = [-s * 3.5, co * 3.5];
    let tail = [c[0] - co * r * 0.14, c[1] - s * r * 0.14];
    ui.tri(
        [tail[0] + side[0], tail[1] + side[1]],
        tip,
        [tail[0] - side[0], tail[1] - side[1]],
        RED,
    );
    ui.arc(
        c,
        0.0,
        r * 0.08,
        0.0,
        std::f32::consts::TAU,
        16,
        [0.2, 0.2, 0.22, 1.0],
    );
}

/// Speedometer + tachometer + fuel gauge + status, bottom-left... centre.
pub fn draw_vehicle_hud(ui: &mut UiDraw, screen: (u32, u32), hud: &VehicleHud) {
    let k = (screen.1 as f32 / 1080.0).clamp(0.6, 2.0);
    let r = 92.0 * k;
    let base_y = screen.1 as f32 - r - 28.0 * k;
    let cx = screen.0 as f32 * 0.5;
    let speed_c = [cx - r * 1.15, base_y];
    let rpm_c = [cx + r * 1.15, base_y];
    // Speed: 0..50 km/h, labels every 10.
    dial(ui, speed_c, r, hud.speed_kmh.abs(), 50.0, 5, None, 1, 1.0);
    let spd = format!("{:.0}", hud.speed_kmh.abs());
    let size = 30.0 * k;
    let w = ui.text_width(true, size, &spd);
    ui.text(
        true,
        size,
        speed_c[0] - w * 0.5,
        speed_c[1] + r * 0.26,
        &spd,
        INK,
    );
    let unit = "km/h";
    let uw = ui.text_width(false, 13.0 * k, unit);
    ui.text(
        false,
        13.0 * k,
        speed_c[0] - uw * 0.5,
        speed_c[1] + r * 0.58,
        unit,
        DIM,
    );

    // Tachometer: ×100 rpm labels.
    dial(
        ui,
        rpm_c,
        r,
        hud.rpm,
        2500.0,
        5,
        Some(hud.max_rpm * 0.92),
        1,
        100.0,
    );
    let rl = "rpm ×100";
    let rw = ui.text_width(false, 13.0 * k, rl);
    ui.text(
        false,
        13.0 * k,
        rpm_c[0] - rw * 0.5,
        rpm_c[1] + r * 0.58,
        rl,
        DIM,
    );
    // Gear indicator in the tacho.
    let gear_color = match hud.gear {
        "R" => AMBER,
        "F" => GREEN,
        _ => DIM,
    };
    let gw = ui.text_width(true, 28.0 * k, hud.gear);
    ui.text(
        true,
        28.0 * k,
        rpm_c[0] - gw * 0.5,
        rpm_c[1] + r * 0.22,
        hud.gear,
        gear_color,
    );

    // Fuel gauge: vertical bar between the dials.
    let fw = 26.0 * k;
    let fh = r * 1.5;
    let fx = cx - fw * 0.5;
    let fy = base_y - fh * 0.55;
    theme::card(ui, (fx - 4.0, fy - 4.0, fw + 8.0, fh + 8.0), k * 0.6);
    ui.rect(fx, fy, fw, fh, theme::WELL);
    let fill = hud.fuel_frac.clamp(0.0, 1.0);
    let fuel_color = if fill < 0.12 {
        RED
    } else if fill < 0.25 {
        AMBER
    } else {
        GREEN
    };
    ui.rect(
        fx + 3.0,
        fy + 3.0 + (fh - 6.0) * (1.0 - fill),
        fw - 6.0,
        (fh - 6.0) * fill,
        fuel_color,
    );
    for q in 1..4 {
        let ty = fy + fh * q as f32 / 4.0;
        ui.rect(fx, ty, fw * 0.35, 2.0, INK);
    }
    ui.text(
        true,
        14.0 * k,
        fx + fw * 0.5 - 5.0 * k,
        fy - 22.0 * k,
        "F",
        DIM,
    );
    ui.text(
        true,
        14.0 * k,
        fx + fw * 0.5 - 5.0 * k,
        fy + fh + 6.0 * k,
        "E",
        DIM,
    );
    let litres = format!("{:.0} L", hud.fuel_l);
    let lw = ui.text_width(false, 13.0 * k, &litres);
    ui.text(
        false,
        13.0 * k,
        cx - lw * 0.5,
        fy + fh + 26.0 * k,
        &litres,
        INK,
    );
    if fill < 0.12 {
        let warn = "LOW FUEL";
        let ww = ui.text_width(true, 16.0 * k, warn);
        ui.text(true, 16.0 * k, cx - ww * 0.5, fy - 48.0 * k, warn, RED);
    }

    // Engine lamp + controls strip.
    let (engine_text, engine_color) = if hud.engine_on {
        ("ENGINE ON", GREEN)
    } else if hud.fuel_l <= 0.0 {
        ("OUT OF FUEL", RED)
    } else {
        ("ENGINE OFF — press E", AMBER)
    };
    let ew = ui.text_width(true, 16.0 * k, engine_text);
    let ey = base_y - r - 34.0 * k;
    let lamp = (cx - ew * 0.5 - 12.0, ey - 5.0 * k, ew + 24.0, 28.0 * k);
    theme::card(ui, lamp, k * 0.7);
    ui.text(true, 16.0 * k, cx - ew * 0.5, ey, engine_text, engine_color);
    let help = if hud.chase {
        "W/S drive · A/D steer · Space brake · E engine · F exit · V cab view"
    } else {
        "W/S drive · A/D steer · Space brake · E engine · F exit · V chase view"
    };
    let hw = ui.text_width(false, 14.0 * k, help);
    let mid = screen.0 as f32 * 0.5;
    let cy = screen.1 as f32 - 10.0 * k;
    ui.rounded_rect(
        mid - hw * 0.5 - 10.0 * k,
        cy - 9.0 * k,
        hw + 20.0 * k,
        18.0 * k,
        9.0 * k,
        theme::WELL,
    );
    theme::text_center(ui, false, 14.0 * k, [mid, cy], help, INK);
}

/// Centred prompt (e.g. "Press F to drive the tractor").
pub fn draw_prompt(ui: &mut UiDraw, screen: (u32, u32), text: &str) {
    let k = theme::scale(screen);
    let size = 20.0 * k;
    // Long porch prompts shrink to the window.
    let full = ui.text_width(true, size, text);
    let size = size * ((screen.0 as f32 - 48.0 * k) / full.max(1.0)).min(1.0);
    let w = ui.text_width(true, size, text);
    let x = screen.0 as f32 * 0.5 - w * 0.5;
    let y = screen.1 as f32 * 0.5 + 60.0 * k;
    let r = (x - 16.0 * k, y - 10.0 * k, w + 32.0 * k, size + 20.0 * k);
    theme::card(ui, r, k);
    theme::text_left(ui, true, size, x, y + size * 0.5, text, INK);
}

/// Small crosshair dot so "look at the tractor" is aimable.
pub fn draw_crosshair(ui: &mut UiDraw, screen: (u32, u32), active: bool) {
    let c = [screen.0 as f32 * 0.5, screen.1 as f32 * 0.5];
    let color = if active {
        [1.0, 0.86, 0.4, 0.95]
    } else {
        [1.0, 1.0, 1.0, 0.55]
    };
    ui.arc(
        c,
        0.0,
        3.0,
        0.0,
        std::f32::consts::TAU,
        12,
        [0.0, 0.0, 0.0, 0.5],
    );
    ui.arc(c, 0.0, 2.0, 0.0, std::f32::consts::TAU, 12, color);
}

/// Where the vehicle status panel goes: left of the minimap, or on
/// top of it when the window is too narrow to clear the dials.
pub(crate) fn side_panel_origin(screen: (u32, u32), w: f32, h: f32) -> (f32, f32) {
    let k = theme::scale(screen);
    let (sw, sh) = (screen.0 as f32, screen.1 as f32);
    let margin = 22.0 * k;
    let minimap = crate::map_ui::MINIMAP_D * k + margin;
    let x = sw - minimap - w - 16.0 * k;
    let dials_right = sw * 0.5 + 92.0 * k * 2.15;
    if x < dials_right + 8.0 * k {
        // The plot label above the minimap is in unscaled pixels.
        (sw - margin - w, sh - minimap - 36.0 - h)
    } else {
        (x, sh - h - margin)
    }
}

/// Text colour role inside a status box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Ink,
    Dim,
    Good,
    Warn,
    Bad,
}

impl Tone {
    fn color(self) -> [f32; 4] {
        match self {
            Tone::Ink => INK,
            Tone::Dim => DIM,
            Tone::Good => GREEN,
            Tone::Warn => AMBER,
            Tone::Bad => RED,
        }
    }
}

/// One HUD box: a vehicle or one of its attachments.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusBox {
    pub icon: Icon,
    pub title: String,
    /// Right-aligned in the title row (e.g. "Lowered", "Collecting").
    pub status: Option<(String, Tone)>,
    /// Wear 0..1, drawn as a labelled bar "Condition  87%".
    pub condition: Option<f32>,
    /// Extra line under the condition bar, e.g. "Yield 64%".
    pub yield_pct: Option<f32>,
    /// Label / value rows, e.g. ("Load", "420 / 800 L").
    pub rows: Vec<(String, String, Tone)>,
    /// Available keys only: (key label, action), e.g. ("X", "Lower").
    pub keys: Vec<(String, String)>,
    /// Red banner, e.g. "Needs repair: take it to the garage".
    pub alert: Option<String>,
}

/// The driven vehicle's box with its attachments' boxes stacked above it
/// (first attachment directly above the vehicle box).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StatusStack {
    pub vehicle: Option<StatusBox>,
    pub attachments: Vec<StatusBox>,
}

/// A key chip placed inside a box (offsets from the keys block origin).
struct Chip {
    x: f32,
    y: f32,
    key_w: f32,
}

/// Measured layout of one box, shared by sizing and drawing.
#[derive(Default)]
struct BoxLayout {
    h: f32,
    cond_y: f32,
    yield_y: f32,
    rows_y: f32,
    label_w: f32,
    alert_y: f32,
    alert_h: f32,
    alert_lines: Vec<String>,
    keys_y: f32,
    chips: Vec<Chip>,
}

const PAD: f32 = 12.0;
const LINE: f32 = 22.0;
const CHIP_H: f32 = 20.0;
const CHIP_ROW: f32 = 26.0;
const CHIP_GAP: f32 = 14.0;

fn pct(frac: f32) -> String {
    format!("{:.0}%", (frac * 100.0).clamp(0.0, 100.0))
}

/// Widest row label (and "Yield" when shown), for the value column.
fn label_width(ui: &mut UiDraw, b: &StatusBox, k: f32) -> f32 {
    let mut w = b
        .rows
        .iter()
        .map(|(label, _, _)| ui.text_width(false, 15.0 * k, label))
        .fold(0.0, f32::max);
    if b.yield_pct.is_some() {
        w = w.max(ui.text_width(false, 15.0 * k, "Yield"));
    }
    w
}

/// Chip width: key cap, a small gap, then the action text.
fn chip_size(ui: &mut UiDraw, key: &str, action: &str, k: f32) -> (f32, f32) {
    let key_w = (ui.text_width(true, 13.0 * k, key) + 12.0 * k).max(20.0 * k);
    let w = key_w + 6.0 * k + ui.text_width(false, 14.0 * k, action);
    (key_w, w)
}

/// Width this box's content needs without wrapping.
fn min_width(ui: &mut UiDraw, b: &StatusBox, k: f32) -> f32 {
    let mut need = 28.0 * k + ui.text_width(true, 19.0 * k, &b.title);
    if let Some((text, _)) = &b.status {
        need += 20.0 * k + ui.text_width(false, 15.0 * k, text);
    }
    let value_w = b
        .rows
        .iter()
        .map(|(_, value, _)| ui.text_width(false, 15.0 * k, value))
        .fold(0.0, f32::max);
    let label_w = label_width(ui, b, k);
    if value_w > 0.0 {
        need = need.max(label_w + 16.0 * k + value_w);
    }
    for (key, action) in &b.keys {
        need = need.max(chip_size(ui, key, action, k).1);
    }
    need + 2.0 * PAD * k
}

/// Positions every section of `b` inside a box `w` wide.
fn layout(ui: &mut UiDraw, b: &StatusBox, w: f32, k: f32) -> BoxLayout {
    let (pad, line) = (PAD * k, LINE * k);
    let mut l = BoxLayout {
        label_w: label_width(ui, b, k),
        ..BoxLayout::default()
    };
    let mut y = pad + line + 4.0 * k;
    if b.condition.is_some() {
        l.cond_y = y;
        y += line + 10.0 * k;
    }
    if b.yield_pct.is_some() {
        l.yield_y = y;
        y += line;
    }
    l.rows_y = y;
    y += line * b.rows.len() as f32;
    if let Some(text) = &b.alert {
        l.alert_lines = theme::wrap(ui, false, 14.0 * k, text, w - 2.0 * pad - 34.0 * k);
        l.alert_y = y + 2.0 * k;
        l.alert_h = (l.alert_lines.len() as f32 * 18.0 * k + 12.0 * k).max(28.0 * k);
        y = l.alert_y + l.alert_h + 6.0 * k;
    }
    if !b.keys.is_empty() {
        l.keys_y = y + 2.0 * k;
        let avail = w - 2.0 * pad;
        let (mut cx, mut row) = (0.0_f32, 0.0_f32);
        for (key, action) in &b.keys {
            let (key_w, cw) = chip_size(ui, key, action, k);
            if cx > 0.0 && cx + cw > avail {
                row += 1.0;
                cx = 0.0;
            }
            l.chips.push(Chip {
                x: cx,
                y: row * CHIP_ROW * k,
                key_w,
            });
            cx += cw + CHIP_GAP * k;
        }
        y = l.keys_y + (row + 1.0) * CHIP_ROW * k;
    }
    l.h = y + 8.0 * k;
    l
}

/// Draws one measured box at `(x, y)`.
fn draw_box(
    ui: &mut UiDraw,
    b: &StatusBox,
    l: &BoxLayout,
    at: (f32, f32, f32),
    k: f32,
    accent: [f32; 4],
) {
    let (x, y, w) = at;
    let (pad, line) = (PAD * k, LINE * k);
    let rect = (x, y, w, l.h);
    theme::card(ui, rect, k);
    theme::accent(ui, rect, k, accent);
    let ty = y + pad;
    theme::icon(ui, b.icon, [x + pad + 11.0 * k, ty + 11.0 * k], 24.0 * k);
    ui.text(true, 19.0 * k, x + pad + 30.0 * k, ty, &b.title, INK);
    if let Some((text, tone)) = &b.status {
        let sw = ui.text_width(false, 15.0 * k, text);
        ui.text(
            false,
            15.0 * k,
            x + w - pad - sw,
            ty + 3.0 * k,
            text,
            tone.color(),
        );
    }
    let value_x = x + pad + l.label_w + 16.0 * k;
    let right = x + w - pad;
    if let Some(c) = b.condition {
        let cy = y + l.cond_y;
        let color = if c >= 0.5 {
            GREEN
        } else if c >= 0.2 {
            AMBER
        } else {
            RED
        };
        ui.text(false, 15.0 * k, x + pad, cy, "Condition", DIM);
        let p = pct(c);
        let pw = ui.text_width(true, 15.0 * k, &p);
        ui.text(true, 15.0 * k, right - pw, cy, &p, color);
        theme::progress(
            ui,
            (x + pad, cy + line - 1.0 * k, w - 2.0 * pad, 7.0 * k),
            c,
            color,
            None,
        );
    }
    if let Some(yp) = b.yield_pct {
        let cy = y + l.yield_y;
        ui.text(false, 15.0 * k, x + pad, cy, "Yield", DIM);
        let tone = if yp < 0.995 { AMBER } else { INK };
        ui.text(false, 15.0 * k, value_x, cy, &pct(yp), tone);
    }
    for (i, (label, value, tone)) in b.rows.iter().enumerate() {
        let ry = y + l.rows_y + i as f32 * line;
        ui.text(false, 15.0 * k, x + pad, ry, label, DIM);
        ui.text(false, 15.0 * k, value_x, ry, value, tone.color());
    }
    if b.alert.is_some() {
        let (ax, ay, aw) = (x + pad, y + l.alert_y, w - 2.0 * pad);
        let r = 7.0 * k;
        ui.rounded_rect(ax, ay, aw, l.alert_h, r, theme::fade(RED, 0.8));
        ui.rounded_rect(
            ax + 1.5,
            ay + 1.5,
            aw - 3.0,
            l.alert_h - 3.0,
            r - 1.0,
            theme::rgb(92, 26, 22, 0.92),
        );
        theme::icon(
            ui,
            Icon::Warning,
            [ax + 16.0 * k, ay + l.alert_h * 0.5],
            20.0 * k,
        );
        for (i, text) in l.alert_lines.iter().enumerate() {
            ui.text(
                false,
                14.0 * k,
                ax + 32.0 * k,
                ay + 6.0 * k + i as f32 * 18.0 * k,
                text,
                INK,
            );
        }
    }
    for (chip, (key, action)) in l.chips.iter().zip(&b.keys) {
        let (cx, cy) = (x + pad + chip.x, y + l.keys_y + chip.y);
        let ch = CHIP_H * k;
        ui.rounded_rect(cx, cy, chip.key_w, ch, 5.0 * k, [1.0, 1.0, 1.0, 0.45]);
        ui.rounded_rect(
            cx + 1.2,
            cy + 1.2,
            chip.key_w - 2.4,
            ch - 2.4,
            4.0 * k,
            theme::rgb(22, 30, 34, 1.0),
        );
        theme::text_center(
            ui,
            true,
            13.0 * k,
            [cx + chip.key_w * 0.5, cy + ch * 0.5],
            key,
            INK,
        );
        theme::text_left(
            ui,
            false,
            14.0 * k,
            cx + chip.key_w + 6.0 * k,
            cy + ch * 0.5,
            action,
            DIM,
        );
    }
}

/// Draws the vehicle box at the side-panel spot with attachment boxes
/// stacked upwards above it, all sharing one width. Draws nothing for an
/// empty stack.
pub fn draw_status_stack(ui: &mut UiDraw, screen: (u32, u32), stack: &StatusStack) {
    let k = theme::scale(screen);
    // Bottom-up: vehicle first, then each attachment.
    let boxes: Vec<(&StatusBox, [f32; 4])> = stack
        .vehicle
        .iter()
        .map(|b| (b, theme::GOLD))
        .chain(stack.attachments.iter().map(|b| (b, theme::INFO)))
        .collect();
    if boxes.is_empty() {
        return;
    }
    let w = boxes
        .iter()
        .map(|(b, _)| min_width(ui, b, k))
        .fold(300.0 * k, f32::max);
    let layouts: Vec<BoxLayout> = boxes.iter().map(|(b, _)| layout(ui, b, w, k)).collect();
    let (x, mut y) = side_panel_origin(screen, w, layouts[0].h);
    for (i, ((b, accent), l)) in boxes.iter().zip(&layouts).enumerate() {
        if i > 0 {
            y -= l.h + 8.0 * k;
        }
        draw_box(ui, b, l, (x, y, w), k, *accent);
    }
}

/// The nickname / money panel.
pub fn identity_rect(screen: (u32, u32)) -> theme::Rect {
    let k = theme::scale(screen);
    (18.0 * k, 78.0 * k, 250.0 * k, 56.0 * k)
}

/// Nickname and money, top-left under the perf overlay.
pub fn draw_identity(ui: &mut UiDraw, screen: (u32, u32), name: &str, money: &str) {
    let k = theme::scale(screen);
    let r = identity_rect(screen);
    let (x, y, w, h) = r;
    theme::card(ui, r, k);
    theme::icon(ui, Icon::Coin, [x + 28.0 * k, y + h * 0.5], 34.0 * k);
    let tx = x + 54.0 * k;
    let name = theme::fit(ui, false, 14.0 * k, name, w - 64.0 * k);
    theme::text_left(ui, false, 14.0 * k, tx, y + 17.0 * k, &name, DIM);
    theme::text_left(ui, true, 21.0 * k, tx, y + 39.0 * k, money, theme::GOLD);
}

/// Top-right game clock: big time over "1 Jun 2026 · Summer". `night`
/// tints the time cool so dusk reads at a glance. Returns the panel's left
/// edge (the weather panel sits beside it).
pub fn draw_clock(ui: &mut UiDraw, screen: (u32, u32), time: &str, date: &str, night: bool) -> f32 {
    let k = (screen.1 as f32 / 1080.0).clamp(0.6, 2.0);
    let pad = 12.0 * k;
    let date_size = 14.0 * k;
    let time_size = 22.0 * k;
    let w = (ui.text_width(false, date_size, date))
        .max(ui.text_width(true, time_size, time))
        .max(150.0 * k)
        + pad * 2.0;
    let h = 58.0 * k;
    let x = screen.0 as f32 - 18.0 * k - w;
    let y = 14.0 * k;
    theme::card(ui, (x, y, w, h), k);
    let ink = if night { theme::INFO } else { theme::GOLD };
    ui.text(true, time_size, x + pad, y + 4.0 * k, time, ink);
    ui.text(false, date_size, x + pad, y + 34.0 * k, date, INK);
    x
}

/// Weather panel left of the clock (right edge at `right`): a small icon,
/// the kind and the temperature.
#[allow(clippy::too_many_arguments)]
pub fn draw_weather(
    ui: &mut UiDraw,
    screen: (u32, u32),
    right: f32,
    kind: voxel_weather::WeatherKind,
    label: &str,
    temp: &str,
    night: bool,
) {
    let k = (screen.1 as f32 / 1080.0).clamp(0.6, 2.0);
    let pad = 10.0 * k;
    let icon = 34.0 * k;
    let label_size = 14.0 * k;
    let temp_size = 20.0 * k;
    let text_w = ui
        .text_width(false, label_size, label)
        .max(ui.text_width(true, temp_size, temp));
    let w = pad * 3.0 + icon + text_w;
    let h = 58.0 * k;
    let x = right - 8.0 * k - w;
    let y = 14.0 * k;
    theme::card(ui, (x, y, w, h), k);
    draw_weather_icon(ui, [x + pad + icon * 0.5, y + h * 0.5], icon, kind, night);
    let tx = x + pad * 2.0 + icon;
    ui.text(true, temp_size, tx, y + 4.0 * k, temp, INK);
    ui.text(false, label_size, tx, y + 34.0 * k, label, DIM);
}

/// Sun / moon, cloud, rain lines, snow dots, lightning: plain shapes.
fn draw_weather_icon(
    ui: &mut UiDraw,
    c: [f32; 2],
    size: f32,
    kind: voxel_weather::WeatherKind,
    night: bool,
) {
    use voxel_weather::WeatherKind as K;
    let s = size / 34.0;
    let tau = std::f32::consts::TAU;
    let sun = [1.0, 0.78, 0.22, 1.0];
    let moon = [0.80, 0.86, 1.0, 1.0];
    let cloud_light = [0.86, 0.88, 0.92, 1.0];
    let cloud_dark = [0.58, 0.62, 0.68, 1.0];
    let blue = [0.45, 0.70, 1.0, 1.0];
    let disc = |ui: &mut UiDraw, p: [f32; 2], r: f32, col: [f32; 4]| {
        ui.arc(p, 0.0, r, 0.0, tau, 18, col);
    };
    let cloud = |ui: &mut UiDraw, p: [f32; 2], col: [f32; 4]| {
        disc(ui, [p[0] - 6.0 * s, p[1] + 1.0 * s], 6.0 * s, col);
        disc(ui, [p[0] + 1.0 * s, p[1] - 3.0 * s], 8.0 * s, col);
        disc(ui, [p[0] + 8.0 * s, p[1] + 2.0 * s], 5.5 * s, col);
        ui.rect(p[0] - 6.0 * s, p[1] + 1.0 * s, 14.0 * s, 6.5 * s, col);
    };
    match kind {
        K::Clear => {
            if night {
                ui.arc(c, 7.0 * s, 11.0 * s, -2.2, 1.6, 14, moon);
            } else {
                disc(ui, c, 7.5 * s, sun);
                for i in 0..8 {
                    let a = i as f32 / 8.0 * tau;
                    let (sa, ca) = a.sin_cos();
                    ui.line(
                        [c[0] + ca * 10.5 * s, c[1] + sa * 10.5 * s],
                        [c[0] + ca * 14.5 * s, c[1] + sa * 14.5 * s],
                        2.0 * s,
                        sun,
                    );
                }
            }
        }
        K::Cloudy => {
            if night {
                ui.arc(
                    [c[0] - 5.0 * s, c[1] - 6.0 * s],
                    5.0 * s,
                    8.0 * s,
                    -2.2,
                    1.6,
                    12,
                    moon,
                );
            } else {
                disc(ui, [c[0] - 5.0 * s, c[1] - 6.0 * s], 7.0 * s, sun);
            }
            cloud(ui, [c[0] + 1.0 * s, c[1] + 2.0 * s], cloud_light);
        }
        K::Rain | K::Storm => {
            let col = if kind == K::Storm {
                cloud_dark
            } else {
                cloud_light
            };
            cloud(ui, [c[0], c[1] - 5.0 * s], col);
            for i in 0..3 {
                let x = c[0] - 7.0 * s + i as f32 * 7.0 * s;
                ui.line(
                    [x, c[1] + 6.0 * s],
                    [x - 3.0 * s, c[1] + 13.0 * s],
                    2.0 * s,
                    blue,
                );
            }
            if kind == K::Storm {
                let y = c[1] + 3.0 * s;
                ui.tri(
                    [c[0] + 2.0 * s, y],
                    [c[0] - 3.0 * s, y + 8.0 * s],
                    [c[0] + 1.0 * s, y + 8.0 * s],
                    sun,
                );
                ui.tri(
                    [c[0] + 1.0 * s, y + 6.0 * s],
                    [c[0] + 4.0 * s, y + 6.0 * s],
                    [c[0] - 2.0 * s, y + 15.0 * s],
                    sun,
                );
            }
        }
        K::Snow => {
            cloud(ui, [c[0], c[1] - 5.0 * s], cloud_light);
            for (dx, dy) in [
                (-8.0, 8.0),
                (0.0, 10.0),
                (8.0, 8.0),
                (-4.0, 14.0),
                (4.0, 14.0),
            ] {
                disc(ui, [c[0] + dx * s, c[1] + dy * s], 1.8 * s, [1.0; 4]);
            }
        }
    }
}

/// Top-of-screen compass. Marks are gear the farm already has.
pub fn draw_compass(
    ui: &mut UiDraw,
    screen: (u32, u32),
    yaw: f32,
    marks: &[crate::field_hud::CompassMark],
) {
    let k = (screen.1 as f32 / 1080.0).clamp(0.6, 2.0);
    let w = 460.0 * k;
    let h = 36.0 * k;
    let x = screen.0 as f32 * 0.5 - w * 0.5;
    let y = 14.0 * k;
    theme::card(ui, (x, y, w, h), k);
    let mid = x + w * 0.5;
    // Heading strip: N at yaw 0 (+Z). Always draw the nearest cardinal so a
    // heading between two marks still shows a letter.
    let heading = yaw;
    let visible = 1.15;
    let strip = w * 0.46;
    let tick_color = [0.82, 0.78, 0.68, 0.9];
    let major_tick = [0.96, 0.94, 0.88, 0.95];
    for step in -12..=12 {
        let angle = step as f32 * (std::f32::consts::PI / 12.0);
        let mut rel = angle - heading;
        while rel > std::f32::consts::PI {
            rel -= std::f32::consts::TAU;
        }
        while rel < -std::f32::consts::PI {
            rel += std::f32::consts::TAU;
        }
        if rel.abs() > visible {
            continue;
        }
        let px = mid + rel / visible * strip;
        let major = step % 3 == 0;
        let tick_h = if major { h * 0.28 } else { h * 0.16 };
        let tick_w = if major { 2.0 } else { 1.0 };
        ui.rect(
            px - tick_w * 0.5,
            y + h - tick_h - 3.0 * k,
            tick_w,
            tick_h,
            if major { major_tick } else { tick_color },
        );
    }
    let mut nearest = ("N", f32::MAX);
    for (label, angle) in [
        ("N", 0.0),
        ("E", std::f32::consts::FRAC_PI_2),
        ("S", std::f32::consts::PI),
        ("W", -std::f32::consts::FRAC_PI_2),
    ] {
        let mut rel = angle - heading;
        while rel > std::f32::consts::PI {
            rel -= std::f32::consts::TAU;
        }
        while rel < -std::f32::consts::PI {
            rel += std::f32::consts::TAU;
        }
        if rel.abs() < nearest.1 {
            nearest = (label, rel.abs());
        }
        if rel.abs() > visible {
            continue;
        }
        let px = mid + rel / visible * strip;
        let size = (18.0 * k).max(12.0);
        let tw = ui.text_width(true, size, label);
        ui.text(true, size, px - tw * 0.5, y + 4.0 * k, label, INK);
    }
    if nearest.1 > visible {
        let size = (18.0 * k).max(12.0);
        let tw = ui.text_width(true, size, nearest.0);
        ui.text(true, size, mid - tw * 0.5, y + 4.0 * k, nearest.0, INK);
    }
    // Heading tick sits under the letters so it does not cut through N.
    ui.rect(mid - 1.0, y + h * 0.62, 2.0, h * 0.32, AMBER);
    for mark in marks {
        let px = mid + mark.bearing / visible * strip;
        let tw = ui.text_width(true, 13.0 * k, mark.label);
        ui.text(
            true,
            13.0 * k,
            px - tw * 0.5,
            y + 20.0 * k,
            mark.label,
            GREEN,
        );
    }
}

/// Bearing (radians, 0 = north +Z, clockwise) from `me` to `to`, relative
/// to `yaw`, wrapped to -pi..pi. Positive = to the right.
pub fn relative_bearing(yaw: f32, me: [f32; 3], to: [f32; 3]) -> f32 {
    let mut rel = (to[0] - me[0]).atan2(to[2] - me[2]) - yaw;
    while rel > std::f32::consts::PI {
        rel -= std::f32::consts::TAU;
    }
    while rel < -std::f32::consts::PI {
        rel += std::f32::consts::TAU;
    }
    rel
}

/// Short compass label: names over 9 chars are cut with an ellipsis.
pub fn short_name(name: &str) -> String {
    if name.chars().count() > 9 {
        let cut: String = name.chars().take(8).collect();
        format!("{cut}…")
    } else {
        name.to_string()
    }
}

/// Other players on the compass strip: a small person icon in the farm
/// colour at their bearing with the short name and distance underneath.
/// Players outside the visible arc stick to the strip's ends, dimmed.
pub fn draw_compass_players(
    ui: &mut UiDraw,
    screen: (u32, u32),
    yaw: f32,
    me: [f32; 3],
    markers: &[crate::map_ui::PlayerMarker],
) {
    let k = (screen.1 as f32 / 1080.0).clamp(0.6, 2.0);
    let w = 460.0 * k;
    let h = 36.0 * k;
    let x = screen.0 as f32 * 0.5 - w * 0.5;
    let y = 14.0 * k;
    let mid = x + w * 0.5;
    let visible = 1.15;
    let strip = w * 0.46;
    // Far ones first so near ones draw on top.
    let mut list: Vec<(f32, &crate::map_ui::PlayerMarker)> = markers
        .iter()
        .map(|m| ((m.pos[0] - me[0]).hypot(m.pos[2] - me[2]), m))
        .collect();
    list.sort_by(|a, b| b.0.total_cmp(&a.0));
    let was = ui.opacity();
    for (dist, m) in list {
        let rel = relative_bearing(yaw, me, m.pos);
        let off = rel.abs() > visible;
        let px = mid + rel.clamp(-visible, visible) / visible * strip;
        let alpha = if m.stale {
            0.55
        } else if off {
            0.7
        } else {
            1.0
        };
        ui.set_opacity(was * alpha);
        let col = if m.stale {
            [0.62, 0.64, 0.64, 1.0]
        } else {
            m.colour
        };
        // Person icon on the strip's lower edge.
        let r = 5.5 * k;
        let cy = y + h + 9.0 * k;
        ui.rounded_rect(
            px - r - 3.0 * k,
            cy - r - 3.0 * k,
            (r + 3.0 * k) * 2.0,
            (r + 3.0 * k) * 2.0 + 4.0 * k,
            5.0 * k,
            [0.02, 0.03, 0.03, 0.8],
        );
        ui.arc(
            [px, cy - r * 0.55],
            0.0,
            r * 0.62,
            0.0,
            std::f32::consts::TAU,
            12,
            col,
        );
        ui.rounded_rect(px - r, cy + r * 0.05, r * 2.0, r * 1.1, r * 0.5, col);
        let metres = dist * voxel_bricks::VOXEL_SIZE_M;
        let label = format!("{} · {:.0} m", short_name(&m.name), metres);
        let size = 13.0 * k;
        let tw = ui.text_width(true, size, &label);
        let lx = (px - tw * 0.5).clamp(x, x + w - tw);
        ui.rounded_rect(
            lx - 4.0 * k,
            cy + r + 4.0 * k,
            tw + 8.0 * k,
            size + 6.0 * k,
            4.0 * k,
            [0.02, 0.03, 0.03, 0.72],
        );
        theme::text_left(
            ui,
            true,
            size,
            lx,
            cy + r + 4.0 * k + (size + 6.0 * k) * 0.5,
            &label,
            [1.0, 1.0, 1.0, 1.0],
        );
    }
    ui.set_opacity(was);
}

/// Field card while looking at or standing on a field.
pub fn draw_field_hud(ui: &mut UiDraw, screen: (u32, u32), field: &crate::field_hud::FieldHud) {
    let k = (screen.1 as f32 / 1080.0).clamp(0.6, 2.0);
    let w = 250.0 * k;
    let h = 130.0 * k;
    let x = 18.0 * k;
    let y = 142.0 * k;
    theme::card(ui, (x, y, w, h), k);
    theme::accent(ui, (x, y, w, h), k, theme::GOOD);
    theme::icon(ui, Icon::Wheat, [x + 22.0 * k, y + 19.0 * k], 22.0 * k);
    ui.text(true, 17.0 * k, x + 40.0 * k, y + 10.0 * k, &field.crop, INK);
    let fert = if field.fertilized {
        "Fertilized"
    } else {
        "Not fertilized"
    };
    let rows = [
        (
            format!("Stage     {}", field.stage),
            if field.ready { GREEN } else { INK },
        ),
        (field.eta.clone(), INK),
        (format!("Yield     {}", field.yield_text), INK),
        (fert.to_string(), if field.fertilized { GREEN } else { INK }),
    ];
    for (i, (row, color)) in rows.iter().enumerate() {
        ui.text(
            false,
            14.0 * k,
            x + 12.0 * k,
            y + 34.0 * k + i as f32 * 22.0 * k,
            row,
            *color,
        );
    }
}

#[cfg(test)]
mod compass_player_tests {
    use super::*;

    #[test]
    fn bearing_is_relative_to_the_view() {
        let me = [0.0, 0.0, 0.0];
        // Facing north: a player due east is +90 degrees (right).
        let r = relative_bearing(0.0, me, [100.0, 0.0, 0.0]);
        assert!((r - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        // Turn to face east: the same player is dead ahead.
        let r = relative_bearing(std::f32::consts::FRAC_PI_2, me, [100.0, 0.0, 0.0]);
        assert!(r.abs() < 1e-4);
        // Behind wraps into -pi..pi.
        assert!(relative_bearing(0.0, me, [0.0, 0.0, -50.0]).abs() > 3.0);
    }

    #[test]
    fn long_names_are_shortened() {
        assert_eq!(short_name("Marta"), "Marta");
        assert_eq!(short_name("VeryLongPlayerName"), "VeryLong…");
    }
}
