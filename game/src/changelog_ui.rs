//! The in-game changelog window: a two-pane reader. The left sidebar lists
//! the releases as compact cards, the right pane shows the selected release
//! (hero, summary, one coloured section card per category).
//!
//! The panel is owned by [`crate::menu::MenuSim`] (simulation thread) and
//! drawn from a [`ChangelogView`] clone carried in the menu snapshot, so the
//! renderer never touches the sim state. Wrapped-text heights decide both the
//! scroll limits (tick) and the drawing, so text is measured here with the
//! same embedded fonts the renderer uses ([`fontdue`], pure CPU) and the
//! detail pane is described once as a list of [`Op`]s that tick and draw
//! share.

use std::f32::consts::TAU;
use std::sync::OnceLock;

use voxel_engine::app::StepContext;
use voxel_engine::input::{KeyCode, MouseButton};

use crate::changelog::{Category, ChangelogDoc, Release};
use crate::theme::{self, Color, Icon, Rect, State};
use crate::ui_draw::UiDraw;
use crate::version;

const SANS_BYTES: &[u8] = include_bytes!("../../assets/fonts/LiberationSans-Regular.ttf");
const SANS_BOLD_BYTES: &[u8] = include_bytes!("../../assets/fonts/LiberationSans-Bold.ttf");

/// Outcome of one changelog tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangelogOutcome {
    None,
    Close,
}

/// Scroll easing rate (per second): higher is snappier.
const SCROLL_EASE: f32 = 12.0;
/// Detail fade / slide-in duration in seconds.
const ANIM_SECS: f32 = 0.2;
/// Wheel units to pixels (at scale 1).
const WHEEL_STEP: f32 = 22.0;
/// Title lines shown on a sidebar card before the ellipsis.
const CARD_TITLE_LINES: usize = 2;

/// Panel rectangle for a window, clamped so it fits 1280x720 .. 2560x1440.
pub fn panel_rect(width: u32, height: u32) -> Rect {
    let (wf, hf) = (width as f32, height as f32);
    let w = (wf * 0.78).clamp(880.0_f32.min(wf - 24.0), 1700.0);
    let h = (hf * 0.86).clamp(520.0_f32.min(hf - 24.0), 1000.0);
    ((wf - w) * 0.5, (hf - h) * 0.5, w, h)
}

/// Every rectangle of the window, computed from the surface size.
struct Layout {
    k: f32,
    panel: Rect,
    header_h: f32,
    footer_h: f32,
    side: Rect,
    detail: Rect,
    close: Rect,
    okay: Rect,
}

fn layout(surface: (u32, u32)) -> Layout {
    let k = theme::menu_k(surface);
    let panel = panel_rect(surface.0, surface.1);
    let (px, py, pw, ph) = panel;
    let pad = 18.0 * k;
    let header_h = 68.0 * k;
    let footer_h = 64.0 * k;
    let body_y = py + header_h + 12.0 * k;
    let body_h = ph - header_h - footer_h - 12.0 * k;
    let side_w = (pw * 0.31).clamp(240.0 * k.min(1.0), 440.0 * k);
    let side = (px + pad, body_y, side_w, body_h);
    let dx = px + pad + side_w + 14.0 * k;
    let detail = (dx, body_y, px + pw - pad - dx, body_h);
    let close = (px + pw - pad - 32.0 * k, py + 20.0 * k, 32.0 * k, 32.0 * k);
    let okay = (
        px + pw - pad - 170.0 * k,
        py + ph - footer_h + (footer_h - 40.0 * k) * 0.5,
        170.0 * k,
        40.0 * k,
    );
    Layout {
        k,
        panel,
        header_h,
        footer_h,
        side,
        detail,
        close,
        okay,
    }
}

fn in_rect(r: Rect, x: f32, y: f32) -> bool {
    theme::in_rect(r, x, y)
}

fn font(bold: bool) -> &'static fontdue::Font {
    static SANS: OnceLock<fontdue::Font> = OnceLock::new();
    static BOLD: OnceLock<fontdue::Font> = OnceLock::new();
    if bold {
        BOLD.get_or_init(|| {
            fontdue::Font::from_bytes(SANS_BOLD_BYTES, fontdue::FontSettings::default())
                .expect("Liberation Sans Bold")
        })
    } else {
        SANS.get_or_init(|| {
            fontdue::Font::from_bytes(SANS_BYTES, fontdue::FontSettings::default())
                .expect("Liberation Sans")
        })
    }
}

/// Pixel width of `text`, matching `UiDraw::text_width` (same fonts, same
/// per-character advance, no kerning).
fn text_width(bold: bool, size: f32, text: &str) -> f32 {
    let px = size.round().max(8.0);
    let f = font(bold);
    text.chars().map(|ch| f.metrics(ch, px).advance_width).sum()
}

/// Greedy word wrap, same algorithm as `theme::wrap`.
fn wrap(bold: bool, size: f32, text: &str, max: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let joined = match lines.last() {
            Some(last) => format!("{last} {word}"),
            None => word.to_string(),
        };
        match lines.last_mut() {
            Some(last) if text_width(bold, size, &joined) <= max => *last = joined,
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

/// `text` cut with an ellipsis when wider than `max`.
fn fit(bold: bool, size: f32, text: &str, max: f32) -> String {
    if text_width(bold, size, text) <= max {
        return text.to_string();
    }
    let mut out = text.to_string();
    while out.pop().is_some() {
        let cut = format!("{}…", out.trim_end());
        if text_width(bold, size, &cut) <= max {
            return cut;
        }
    }
    String::new()
}

/// Wrapped title for a sidebar card: at most [`CARD_TITLE_LINES`] lines, the
/// last one ellipsised when the title is longer.
fn card_title_lines(title: &str, size: f32, max: f32) -> Vec<String> {
    let mut lines = wrap(false, size, title, max);
    if lines.len() > CARD_TITLE_LINES {
        let rest = lines[CARD_TITLE_LINES - 1..].join(" ");
        lines.truncate(CARD_TITLE_LINES);
        lines[CARD_TITLE_LINES - 1] = fit(false, size, &format!("{rest} …"), max);
        let last = &mut lines[CARD_TITLE_LINES - 1];
        if !last.ends_with('…') {
            last.push('…');
        }
    }
    lines
}

/// Whether `build` is newer than the build the player last acknowledged.
/// Without an acknowledgement (first run) nothing is flagged NEW.
pub fn is_new(build: u32, ack: Option<u32>) -> bool {
    ack.is_some_and(|seen| build > seen)
}

/// Selection index after moving by `delta` among `n` releases.
pub fn step_selection(selected: usize, delta: i32, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    (selected as i64 + delta as i64).clamp(0, n as i64 - 1) as usize
}

/// `scroll` limited to `0..=content - view`.
pub fn clamp_scroll(scroll: f32, content: f32, view: f32) -> f32 {
    scroll.clamp(0.0, (content - view).max(0.0))
}

/// Scroll value that brings `[top, top + h]` into a viewport of `view`
/// pixels currently scrolled to `scroll`, keeping `margin` around it.
pub fn scroll_to_show(scroll: f32, top: f32, h: f32, view: f32, margin: f32) -> f32 {
    if top - margin < scroll {
        (top - margin).max(0.0)
    } else if top + h + margin > scroll + view {
        top + h + margin - view
    } else {
        scroll
    }
}

// ---------------------------------------------------------------- sidebar

/// `(top, height)` of every sidebar card relative to the content top, and
/// the total content height.
fn side_cards(releases: &[Release], side_w: f32, k: f32) -> (Vec<(f32, f32)>, f32) {
    let tw = card_w(side_w, k) - 28.0 * k;
    let mut out = Vec::with_capacity(releases.len());
    let mut y = 4.0 * k;
    for r in releases {
        let lines = card_title_lines(&r.title, 14.0 * k, tw).len() as f32;
        let h = (14.0 + 20.0 + 18.0 + 4.0 + 12.0) * k + lines * 19.0 * k;
        out.push((y, h));
        y += h + 8.0 * k;
    }
    (out, y + 4.0 * k)
}

fn card_w(side_w: f32, k: f32) -> f32 {
    side_w - 12.0 * k
}

// ----------------------------------------------------------------- detail

/// One drawing primitive of the detail pane, positioned relative to the
/// content's top-left corner.
#[derive(Debug, Clone)]
enum Op {
    Round(Rect, f32, Color),
    Gradient(Rect, f32, Color, Color),
    Border(Rect, f32, f32, Color),
    Text {
        x: f32,
        cy: f32,
        size: f32,
        bold: bool,
        color: Color,
        text: String,
    },
    Dot(f32, f32, f32, Color),
    CatIcon(f32, f32, f32, Category),
    Calendar(f32, f32, f32),
    Pill(f32, f32, f32, &'static str, Color),
}

/// Width of a status pill with `label` at text size `size`.
fn pill_w(label: &str, size: f32) -> f32 {
    text_width(true, size, label) + size * 1.1
}

const BODY_DIM: Color = theme::rgb(196, 204, 200, 1.0);
const BODY_INK: Color = theme::rgb(222, 226, 220, 1.0);

/// Builds the detail pane for `release` at content width `cw`; returns the
/// ops and the total content height.
fn detail_ops(release: &Release, cw: f32, k: f32, latest: bool, new: bool) -> (Vec<Op>, f32) {
    let mut hero: Vec<Op> = Vec::new();
    let pad = 22.0 * k;
    let tw = cw - pad * 2.0;
    let mut y = 18.0 * k;

    // Version row with status pills.
    let label = format!("ALPHA V1.0.{}", release.build);
    let vsize = 30.0 * k;
    hero.push(Op::Text {
        x: pad,
        cy: y + 19.0 * k,
        size: vsize,
        bold: true,
        color: theme::GOLD,
        text: label.clone(),
    });
    let psize = 12.5 * k;
    let mut px = pad + text_width(true, vsize, &label) + 14.0 * k;
    if latest {
        hero.push(Op::Pill(px, y + 19.0 * k, psize, "LATEST", theme::LIME));
        px += pill_w("LATEST", psize) + 8.0 * k;
    }
    if new {
        hero.push(Op::Pill(px, y + 19.0 * k, psize, "NEW", theme::INFO));
    }
    y += 40.0 * k;

    for line in wrap(true, 20.0 * k, &release.title, tw) {
        hero.push(Op::Text {
            x: pad,
            cy: y + 13.0 * k,
            size: 20.0 * k,
            bold: true,
            color: theme::INK,
            text: line,
        });
        y += 27.0 * k;
    }
    y += 6.0 * k;
    hero.push(Op::Calendar(pad + 8.0 * k, y + 11.0 * k, 17.0 * k));
    hero.push(Op::Text {
        x: pad + 24.0 * k,
        cy: y + 11.0 * k,
        size: 14.0 * k,
        bold: false,
        color: theme::MUTED,
        text: release.date.clone(),
    });
    y += 22.0 * k;
    if !release.summary.is_empty() {
        y += 12.0 * k;
        for line in wrap(false, 15.5 * k, &release.summary, tw) {
            hero.push(Op::Text {
                x: pad,
                cy: y + 11.5 * k,
                size: 15.5 * k,
                bold: false,
                color: BODY_INK,
                text: line,
            });
            y += 23.5 * k;
        }
    }
    y += 18.0 * k;

    let mut ops = vec![
        Op::Gradient(
            (0.0, 0.0, cw, y),
            12.0 * k,
            theme::rgb(70, 62, 40, 0.80),
            theme::rgb(30, 34, 34, 0.80),
        ),
        Op::Border(
            (0.5, 0.5, cw - 1.0, y - 1.0),
            12.0 * k,
            1.2,
            theme::fade(theme::GOLD, 0.45),
        ),
        Op::Round((0.0, 14.0 * k, 4.0 * k, y - 28.0 * k), 2.0 * k, theme::GOLD),
    ];
    ops.append(&mut hero);
    y += 14.0 * k;

    // One section card per category.
    let ipad = 18.0 * k;
    let hang = 22.0 * k;
    let bw = cw - ipad * 2.0 - hang;
    let lh = 22.5 * k;
    let bsize = 15.0 * k;
    for (cat, bullets) in &release.categories {
        let color = cat.color();
        let top = y;
        let mut inner: Vec<Op> = Vec::new();
        let mut cy = y + 14.0 * k;
        inner.push(Op::CatIcon(ipad + 11.0 * k, cy + 15.0 * k, 24.0 * k, *cat));
        inner.push(Op::Text {
            x: ipad + 34.0 * k,
            cy: cy + 15.0 * k,
            size: 17.0 * k,
            bold: true,
            color,
            text: cat.label().to_string(),
        });
        let count = format!(
            "{} change{}",
            bullets.len(),
            if bullets.len() == 1 { "" } else { "s" }
        );
        let cwid = text_width(false, 12.5 * k, &count);
        inner.push(Op::Text {
            x: cw - ipad - cwid,
            cy: cy + 15.0 * k,
            size: 12.5 * k,
            bold: false,
            color: theme::MUTED,
            text: count,
        });
        cy += 30.0 * k + 8.0 * k;
        for bullet in bullets {
            let lines = wrap(false, bsize, bullet, bw);
            inner.push(Op::Dot(ipad + 5.0 * k, cy + lh * 0.5, 3.2 * k, color));
            for line in &lines {
                inner.push(Op::Text {
                    x: ipad + hang,
                    cy: cy + lh * 0.5,
                    size: bsize,
                    bold: false,
                    color: theme::INK,
                    text: line.clone(),
                });
                cy += lh;
            }
            cy += 7.0 * k;
        }
        cy += 5.0 * k;
        let h = cy - top;
        ops.push(Op::Round(
            (0.0, top, cw, h),
            10.0 * k,
            theme::rgb(8, 12, 14, 0.55),
        ));
        ops.push(Op::Border(
            (0.5, top + 0.5, cw - 1.0, h - 1.0),
            10.0 * k,
            1.0,
            theme::fade(color, 0.38),
        ));
        ops.push(Op::Round(
            (0.0, top + 12.0 * k, 3.5 * k, h - 24.0 * k),
            1.5 * k,
            color,
        ));
        ops.append(&mut inner);
        y = cy + 12.0 * k;
    }
    (ops, y + 6.0 * k)
}

/// Content width of the detail pane (room kept for the scrollbar).
fn detail_cw(detail: Rect, k: f32) -> f32 {
    detail.2 - 16.0 * k
}

/// Render state cloned into the menu snapshot each frame.
#[derive(Debug, Clone, Default)]
pub struct ChangelogView {
    pub releases: Vec<Release>,
    /// Sidebar scroll in pixels.
    pub scroll: f32,
    pub detail_scroll: f32,
    pub selected: usize,
    /// Detail fade-in progress, 0..=1.
    pub anim: f32,
    /// Seconds since the window opened (ambient animation).
    pub time: f32,
    /// Last build the player acknowledged (drives the NEW badges).
    pub ack: Option<u32>,
    pub hover: Option<usize>,
    pub pressed: bool,
    pub cursor: Option<(f32, f32)>,
    pub has_more: bool,
    pub total: usize,
    pub error: Option<String>,
}

/// Mutable changelog panel state, ticked by the menu simulation.
#[derive(Debug)]
pub struct ChangelogUi {
    doc: ChangelogDoc,
    /// Sidebar / detail scroll; each eases toward its wheel `target`.
    scroll: f32,
    target: f32,
    detail_scroll: f32,
    detail_target: f32,
    selected: usize,
    anim: f32,
    time: f32,
    ack: Option<u32>,
    hover: Option<usize>,
    pressed: bool,
    cursor: Option<(f32, f32)>,
}

impl Default for ChangelogUi {
    fn default() -> Self {
        Self::new()
    }
}

impl ChangelogUi {
    /// A panel over the shipped changelog.
    pub fn new() -> Self {
        let mut doc = ChangelogDoc::new();
        let _ = doc.load_initial();
        let mut ui = Self::from_doc(doc);
        ui.ack = version::read_ack(&version::versionfile_path());
        ui
    }

    /// A panel over an already parsed document (tests use inline fixtures).
    pub fn from_doc(doc: ChangelogDoc) -> Self {
        Self {
            doc,
            scroll: 0.0,
            target: 0.0,
            detail_scroll: 0.0,
            detail_target: 0.0,
            selected: 0,
            anim: 1.0,
            time: 0.0,
            ack: None,
            hover: None,
            pressed: false,
            cursor: None,
        }
    }

    /// (Re)open the panel: back to the top with the newest release selected.
    pub fn open(&mut self) {
        self.scroll = 0.0;
        self.target = 0.0;
        self.detail_scroll = 0.0;
        self.detail_target = 0.0;
        self.selected = 0;
        self.anim = 0.0;
        self.time = 0.0;
        self.hover = None;
        self.ack = version::read_ack(&version::versionfile_path());
        if self.doc.loaded() == 0 && self.doc.error().is_none() {
            let _ = self.doc.load_initial();
        }
    }

    pub fn view(&self) -> ChangelogView {
        ChangelogView {
            releases: self.doc.releases().to_vec(),
            scroll: self.scroll,
            detail_scroll: self.detail_scroll,
            selected: self.selected,
            anim: self.anim,
            time: self.time,
            ack: self.ack,
            hover: self.hover,
            pressed: self.pressed,
            cursor: self.cursor,
            has_more: self.doc.has_more(),
            total: self.doc.total(),
            error: self.doc.error().map(|e| e.to_string()),
        }
    }

    fn side_content(&self, l: &Layout) -> (Vec<(f32, f32)>, f32) {
        let (cards, h) = side_cards(self.doc.releases(), l.side.2, l.k);
        let hint = if self.doc.has_more() { 30.0 * l.k } else { 0.0 };
        (cards, h + hint)
    }

    fn detail_content_h(&self, l: &Layout) -> f32 {
        match self.doc.releases().get(self.selected) {
            Some(r) => {
                detail_ops(
                    r,
                    detail_cw(l.detail, l.k),
                    l.k,
                    self.selected == 0,
                    is_new(r.build, self.ack),
                )
                .1
            }
            None => 0.0,
        }
    }

    /// Select release `i`: detail back to the top and fades in again.
    fn select(&mut self, i: usize) {
        if i != self.selected {
            self.selected = i;
            self.detail_scroll = 0.0;
            self.detail_target = 0.0;
            self.anim = 0.0;
        }
    }

    /// One simulation tick. Returns [`ChangelogOutcome::Close`] when the
    /// player dismissed the panel (Escape, Enter, the X button or Okay).
    pub fn tick(&mut self, step: &StepContext<'_>, surface: (u32, u32)) -> ChangelogOutcome {
        let l = layout(surface);
        self.pressed = step.input.mouse_button_down(MouseButton::Left);
        self.cursor = step.input.cursor_position();
        self.time += step.dt;

        if step.input.key_pressed(KeyCode::Escape) || step.input.key_pressed(KeyCode::Enter) {
            return ChangelogOutcome::Close;
        }

        // Lazy-load the next page when the sidebar nears its end.
        if self.doc.has_more() {
            let (_, content) = self.side_content(&l);
            if self.scroll + l.side.3 >= content - 48.0 * l.k {
                let _ = self.doc.load_more();
            }
        }

        // Wheel: whichever pane the cursor is over.
        let (_, dy) = step.input.scroll_delta();
        if dy != 0.0 {
            let over_detail = self.cursor.is_some_and(|(x, y)| in_rect(l.detail, x, y));
            if over_detail {
                self.detail_target -= dy * WHEEL_STEP * l.k;
            } else {
                self.target -= dy * WHEEL_STEP * l.k;
            }
        }

        // Keyboard.
        let n = self.doc.loaded();
        let mut moved = false;
        if n > 0 {
            let mut delta = 0;
            if step.input.key_pressed(KeyCode::ArrowUp) {
                delta -= 1;
            }
            if step.input.key_pressed(KeyCode::ArrowDown) {
                delta += 1;
            }
            if delta != 0 {
                self.select(step_selection(self.selected, delta, n));
                moved = true;
            }
        }
        let page = l.detail.3 * 0.85;
        if step.input.key_pressed(KeyCode::PageDown) {
            self.detail_target += page;
        }
        if step.input.key_pressed(KeyCode::PageUp) {
            self.detail_target -= page;
        }

        // Sidebar follows the keyboard selection only when it moved.
        let (cards, side_h) = self.side_content(&l);
        if moved && let Some(&(top, h)) = cards.get(self.selected) {
            self.target = scroll_to_show(self.target, top, h, l.side.3, 6.0 * l.k);
        }

        // Ease both panes toward their targets, then clamp.
        let ease = 1.0 - (-step.dt * SCROLL_EASE).exp();
        let detail_h = self.detail_content_h(&l);
        self.target = clamp_scroll(self.target, side_h, l.side.3);
        self.detail_target = clamp_scroll(self.detail_target, detail_h, l.detail.3);
        self.scroll += (self.target - self.scroll) * ease;
        self.detail_scroll += (self.detail_target - self.detail_scroll) * ease;
        if (self.target - self.scroll).abs() < 0.05 {
            self.scroll = self.target;
        }
        if (self.detail_target - self.detail_scroll).abs() < 0.05 {
            self.detail_scroll = self.detail_target;
        }
        self.scroll = clamp_scroll(self.scroll, side_h, l.side.3);
        self.detail_scroll = clamp_scroll(self.detail_scroll, detail_h, l.detail.3);
        self.anim = (self.anim + step.dt / ANIM_SECS).min(1.0);

        // Mouse.
        let click = step.input.mouse_button_pressed(MouseButton::Left);
        self.hover = None;
        if let Some((cx, cy)) = self.cursor {
            if click && (in_rect(l.close, cx, cy) || in_rect(l.okay, cx, cy)) {
                return ChangelogOutcome::Close;
            }
            if in_rect(l.side, cx, cy) {
                let ly = cy - l.side.1 + self.scroll;
                let cw = card_w(l.side.2, l.k);
                if cx <= l.side.0 + cw
                    && let Some(i) = cards.iter().position(|&(t, h)| ly >= t && ly < t + h)
                {
                    self.hover = Some(i);
                    if click {
                        self.select(i);
                    }
                }
            }
        }
        ChangelogOutcome::None
    }
}

// ------------------------------------------------------------------- draw

fn pill(ui: &mut UiDraw, x: f32, cy: f32, size: f32, label: &str, color: Color, glow: f32) {
    let w = pill_w(label, size);
    let h = size * 1.6;
    if glow > 0.0 {
        ui.rounded_rect(
            x - 2.0,
            cy - h * 0.5 - 2.0,
            w + 4.0,
            h + 4.0,
            h * 0.5 + 2.0,
            theme::fade(color, 0.22 * glow),
        );
    }
    ui.rounded_rect(x, cy - h * 0.5, w, h, h * 0.5, theme::fade(color, 0.85));
    ui.rounded_rect(
        x + 1.0,
        cy - h * 0.5 + 1.0,
        w - 2.0,
        h - 2.0,
        h * 0.5 - 1.0,
        theme::rgb(14, 22, 22, 0.88),
    );
    theme::text_center(ui, true, size, [x + w * 0.5, cy], label, color);
}

fn calendar(ui: &mut UiDraw, cx: f32, cy: f32, s: f32) {
    let (x, y) = (cx - s * 0.5, cy - s * 0.5);
    ui.rounded_rect(x, y, s, s, s * 0.18, theme::rgb(176, 188, 196, 1.0));
    ui.rounded_rect(
        x + 1.0,
        y + s * 0.3,
        s - 2.0,
        s * 0.7 - 1.0,
        s * 0.14,
        theme::rgb(30, 40, 44, 1.0),
    );
    ui.rounded_rect(x, y, s, s * 0.34, s * 0.18, theme::INFO);
    ui.rect(x, y + s * 0.2, s, s * 0.14, theme::INFO);
    for dx in [0.28, 0.72] {
        ui.rounded_rect(
            x + s * dx - s * 0.06,
            y - s * 0.12,
            s * 0.12,
            s * 0.26,
            s * 0.05,
            theme::INK,
        );
    }
    for (gx, gy) in [
        (0.26, 0.56),
        (0.5, 0.56),
        (0.74, 0.56),
        (0.26, 0.8),
        (0.5, 0.8),
    ] {
        ui.rect(
            x + s * gx - s * 0.06,
            y + s * gy - s * 0.06,
            s * 0.12,
            s * 0.12,
            theme::fade(theme::INK, 0.75),
        );
    }
}

fn cat_icon(ui: &mut UiDraw, cx: f32, cy: f32, s: f32, cat: Category) {
    let color = cat.color();
    ui.arc(
        [cx, cy],
        0.0,
        s * 0.5,
        0.0,
        TAU,
        24,
        theme::fade(color, 0.22),
    );
    ui.arc(
        [cx, cy],
        s * 0.46,
        s * 0.5,
        0.0,
        TAU,
        24,
        theme::fade(color, 0.8),
    );
    let u = s / 24.0;
    let w = 2.4 * u;
    match cat {
        Category::New => {
            ui.line([cx - 6.0 * u, cy], [cx + 6.0 * u, cy], w, color);
            ui.line([cx, cy - 6.0 * u], [cx, cy + 6.0 * u], w, color);
        }
        Category::Changed => {
            ui.line(
                [cx - 6.0 * u, cy - 3.0 * u],
                [cx + 5.0 * u, cy - 3.0 * u],
                w,
                color,
            );
            ui.tri(
                [cx + 7.5 * u, cy - 3.0 * u],
                [cx + 3.0 * u, cy - 6.5 * u],
                [cx + 3.0 * u, cy + 0.5 * u],
                color,
            );
            ui.line(
                [cx + 6.0 * u, cy + 3.0 * u],
                [cx - 5.0 * u, cy + 3.0 * u],
                w,
                color,
            );
            ui.tri(
                [cx - 7.5 * u, cy + 3.0 * u],
                [cx - 3.0 * u, cy + 6.5 * u],
                [cx - 3.0 * u, cy - 0.5 * u],
                color,
            );
        }
        Category::Removed => {
            ui.line([cx - 6.0 * u, cy], [cx + 6.0 * u, cy], w, color);
        }
    }
}

fn scrollbar(ui: &mut UiDraw, r: Rect, scroll: f32, content: f32, k: f32) {
    if content <= r.3 + 0.5 {
        return;
    }
    let w = 5.0 * k;
    let x = r.0 + r.2 - w - 2.0 * k;
    ui.rounded_rect(
        x,
        r.1 + 2.0,
        w,
        r.3 - 4.0,
        w * 0.5,
        theme::fade(theme::WHITE, 0.07),
    );
    let track = r.3 - 4.0;
    let thumb = (track * r.3 / content).max(32.0 * k).min(track);
    let max = content - r.3;
    let ty = r.1 + 2.0 + (track - thumb) * (scroll / max).clamp(0.0, 1.0);
    ui.rounded_rect(x, ty, w, thumb, w * 0.5, theme::fade(theme::GOLD, 0.6));
}

fn key_hint(ui: &mut UiDraw, x: f32, cy: f32, k: f32, key: &str, label: &str) -> f32 {
    let size = 12.5 * k;
    let kw = text_width(true, size, key) + 16.0 * k;
    let kh = 22.0 * k;
    ui.rounded_rect(
        x,
        cy - kh * 0.5 + 2.0,
        kw,
        kh,
        6.0 * k,
        [0.0, 0.0, 0.0, 0.35],
    );
    ui.rounded_rect(
        x,
        cy - kh * 0.5,
        kw,
        kh,
        6.0 * k,
        theme::rgb(150, 132, 88, 0.7),
    );
    ui.rounded_rect(
        x + 1.0,
        cy - kh * 0.5 + 1.0,
        kw - 2.0,
        kh - 2.0,
        6.0 * k - 1.0,
        theme::rgb(52, 64, 68, 1.0),
    );
    theme::text_center(ui, true, size, [x + kw * 0.5, cy], key, theme::INK);
    let lx = x + kw + 8.0 * k;
    theme::text_left(ui, false, 13.0 * k, lx, cy, label, theme::MUTED);
    lx + text_width(false, 13.0 * k, label) + 22.0 * k - x
}

/// Draws the window from a snapshot view.
pub fn draw_changelog(ui: &mut UiDraw, width: u32, height: u32, view: &ChangelogView) {
    let l = layout((width, height));
    let k = l.k;
    let (px, py, pw, ph) = l.panel;
    theme::panel(ui, l.panel, k);
    theme::accent(ui, l.panel, k, theme::GOLD);
    let pad = 18.0 * k;

    // Header: icon, title + subtitle, version pill, close X.
    theme::icon(
        ui,
        Icon::Scroll,
        [px + pad + 17.0 * k, py + 36.0 * k],
        36.0 * k,
    );
    let tx = px + pad + 46.0 * k;
    theme::text_left(
        ui,
        true,
        26.0 * k,
        tx,
        py + 28.0 * k,
        "Changelog",
        theme::GOLD,
    );
    theme::text_left(
        ui,
        false,
        13.5 * k,
        tx,
        py + 50.0 * k,
        "What's new in Voxel-Game",
        theme::MUTED,
    );
    let vlabel = version::version_label();
    let vw = pill_w(&vlabel, 13.0 * k);
    pill(
        ui,
        l.close.0 - 16.0 * k - vw,
        py + 36.0 * k,
        13.0 * k,
        &vlabel,
        theme::GOLD,
        0.0,
    );
    let close_hover = view.cursor.is_some_and(|(x, y)| in_rect(l.close, x, y));
    if close_hover {
        ui.rounded_rect(
            l.close.0,
            l.close.1,
            l.close.2,
            l.close.3,
            8.0 * k,
            theme::fade(theme::BAD, 0.28),
        );
    }
    let cc = [l.close.0 + l.close.2 * 0.5, l.close.1 + l.close.3 * 0.5];
    let cclr = if close_hover {
        theme::WHITE
    } else {
        theme::MUTED
    };
    ui.line(
        [cc[0] - 7.0 * k, cc[1] - 7.0 * k],
        [cc[0] + 7.0 * k, cc[1] + 7.0 * k],
        2.5,
        cclr,
    );
    ui.line(
        [cc[0] - 7.0 * k, cc[1] + 7.0 * k],
        [cc[0] + 7.0 * k, cc[1] - 7.0 * k],
        2.5,
        cclr,
    );
    ui.rect(
        px + pad,
        py + l.header_h,
        pw - pad * 2.0,
        1.0,
        theme::fade(theme::GOLD, 0.25),
    );

    // Footer: key hints and the Okay button.
    let fy = py + ph - l.footer_h;
    ui.rect(
        px + pad,
        fy,
        pw - pad * 2.0,
        1.0,
        theme::fade(theme::GOLD, 0.2),
    );
    let hcy = fy + l.footer_h * 0.5;
    let mut hx = px + pad;
    for (key, label) in [
        ("↑ ↓", "Select update"),
        ("Wheel", "Scroll"),
        ("Esc", "Close"),
    ] {
        hx += key_hint(ui, hx, hcy, k, key, label);
    }
    let okay_hover = view.cursor.is_some_and(|(x, y)| in_rect(l.okay, x, y));
    theme::button_tone(
        ui,
        l.okay,
        k,
        Some(Icon::Check),
        "Okay",
        17.0 * k,
        State {
            selected: false,
            hover: okay_hover,
            pressed: view.pressed && okay_hover,
        },
        true,
        theme::Tone::Primary,
    );

    // Pane backgrounds.
    ui.rounded_rect(
        l.side.0,
        l.side.1,
        l.side.2,
        l.side.3,
        10.0 * k,
        theme::WELL,
    );
    ui.rounded_rect(
        l.detail.0,
        l.detail.1,
        l.detail.2,
        l.detail.3,
        10.0 * k,
        theme::rgb(8, 12, 14, 0.35),
    );

    if view.releases.is_empty() {
        let (msg, color) = match &view.error {
            Some(error) => (format!("Changelog failed to load: {error}"), theme::BAD),
            None => ("No releases yet.".to_string(), theme::MUTED),
        };
        let b = (px + pad, l.side.1, pw - pad * 2.0, l.side.3);
        theme::text_center(
            ui,
            false,
            16.0 * k,
            [b.0 + b.2 * 0.5, b.1 + b.3 * 0.5],
            &msg,
            color,
        );
        return;
    }

    draw_sidebar(ui, &l, view);
    draw_detail(ui, &l, view);
    ui.clear_clip();
}

fn draw_sidebar(ui: &mut UiDraw, l: &Layout, view: &ChangelogView) {
    let k = l.k;
    let (cards, mut content) = side_cards(&view.releases, l.side.2, k);
    if view.has_more || view.error.is_some() {
        content += 30.0 * k;
    }
    let (sx, sy, sw, sh) = l.side;
    ui.begin_clip(l.side);
    let cw = card_w(sw, k);
    let tw = cw - 28.0 * k;
    let pulse = 0.5 + 0.5 * (view.time * 2.4).sin();
    for (i, release) in view.releases.iter().enumerate() {
        let (top, h) = cards[i];
        let y = sy + top - view.scroll;
        if y + h < sy || y > sy + sh {
            continue;
        }
        let x = sx + 4.0 * k;
        let w = cw - 4.0 * k;
        let selected = view.selected == i;
        let hover = view.hover == Some(i);
        let radius = 9.0 * k;
        if selected {
            ui.rounded_rect(x, y, w, h, radius, theme::GOLD);
            ui.rounded_gradient(
                (x + 1.5 * k, y + 1.5 * k, w - 3.0 * k, h - 3.0 * k),
                radius - 1.5 * k,
                theme::rgb(84, 70, 38, 0.97),
                theme::rgb(44, 42, 30, 0.97),
            );
            ui.rounded_rect(
                x + 5.0 * k,
                y + h * 0.16,
                4.0 * k,
                h * 0.68,
                2.0 * k,
                theme::GOLD,
            );
        } else {
            let border = if hover {
                theme::fade(theme::GOLD, 0.55)
            } else {
                theme::rgb(150, 132, 88, 0.30)
            };
            ui.rounded_rect(x, y, w, h, radius, border);
            let fill = if hover {
                theme::rgb(70, 88, 84, 0.92)
            } else {
                theme::rgb(22, 30, 34, 0.92)
            };
            ui.rounded_rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, radius - 1.0, fill);
        }
        let ix = x + 16.0 * k;
        let rcy = y + 14.0 * k + 10.0 * k;
        let label = format!("ALPHA V1.0.{}", release.build);
        theme::text_left(ui, true, 16.0 * k, ix, rcy, &label, theme::GOLD);
        // Pills, right aligned; NEW dropped when the row is too narrow.
        let psize = 11.0 * k;
        let latest = i == 0;
        let new = is_new(release.build, view.ack);
        let room = tw + 14.0 * k - text_width(true, 16.0 * k, &label) - 10.0 * k;
        let mut right = x + w - 12.0 * k;
        let mut pills: Vec<(&str, Color)> = Vec::new();
        if latest {
            pills.push(("LATEST", theme::LIME));
        }
        if new {
            pills.push(("NEW", theme::INFO));
        }
        let need: f32 = pills.iter().map(|p| pill_w(p.0, psize) + 6.0 * k).sum();
        if need > room {
            pills.retain(|p| p.0 == "LATEST");
        }
        for (label, color) in pills.into_iter().rev() {
            let pw = pill_w(label, psize);
            let glow = if label == "LATEST" { pulse } else { 0.0 };
            pill(ui, right - pw, rcy, psize, label, color, glow);
            right -= pw + 6.0 * k;
        }
        theme::text_left(
            ui,
            false,
            12.5 * k,
            ix,
            y + 14.0 * k + 20.0 * k + 9.0 * k,
            &release.date,
            theme::MUTED,
        );
        let mut ty = y + 14.0 * k + 38.0 * k + 4.0 * k + 9.5 * k;
        for line in card_title_lines(&release.title, 14.0 * k, tw) {
            let color = if selected { theme::INK } else { BODY_DIM };
            theme::text_left(ui, false, 14.0 * k, ix, ty, &line, color);
            ty += 19.0 * k;
        }
    }
    let bottom = sy + content - view.scroll;
    if let Some(error) = &view.error {
        let msg = fit(false, 12.5 * k, &format!("Stopped: {error}"), sw - 16.0 * k);
        theme::text_center(
            ui,
            false,
            12.5 * k,
            [sx + sw * 0.5, bottom - 16.0 * k],
            &msg,
            theme::BAD,
        );
    } else if view.has_more {
        let msg = format!("Loading more… ({} of {})", view.releases.len(), view.total);
        theme::text_center(
            ui,
            false,
            12.5 * k,
            [sx + sw * 0.5, bottom - 16.0 * k],
            &msg,
            theme::MUTED,
        );
    }
    scrollbar(ui, l.side, view.scroll, content, k);
}

fn draw_detail(ui: &mut UiDraw, l: &Layout, view: &ChangelogView) {
    let k = l.k;
    let Some(release) = view.releases.get(view.selected) else {
        return;
    };
    let (dx, dy, _, dh) = l.detail;
    let (ops, content) = detail_ops(
        release,
        detail_cw(l.detail, k),
        k,
        view.selected == 0,
        is_new(release.build, view.ack),
    );
    ui.begin_clip(l.detail);
    let t = theme::ease_out(view.anim);
    let slide = (1.0 - t) * 14.0 * k;
    let ox = dx + 2.0 * k;
    let oy = dy - view.detail_scroll + slide;
    let was = ui.opacity();
    ui.set_opacity(was * t);
    for op in &ops {
        match op {
            Op::Round(r, rad, c) => {
                if r.1 + oy - dy > dh || r.1 + r.3 + oy < dy {
                    continue;
                }
                ui.rounded_rect(r.0 + ox, r.1 + oy, r.2, r.3, *rad, *c);
            }
            Op::Gradient(r, rad, top, bottom) => {
                ui.rounded_gradient((r.0 + ox, r.1 + oy, r.2, r.3), *rad, *top, *bottom);
            }
            Op::Border(r, rad, th, c) => {
                theme::rounded_border(ui, (r.0 + ox, r.1 + oy, r.2, r.3), *rad, *th, *c);
            }
            Op::Text {
                x,
                cy,
                size,
                bold,
                color,
                text,
            } => {
                let y = cy + oy;
                if y < dy - 40.0 * k || y > dy + dh + 40.0 * k {
                    continue;
                }
                theme::text_left(ui, *bold, *size, x + ox, y, text, *color);
            }
            Op::Dot(x, y, r, c) => {
                ui.arc([x + ox, y + oy], 0.0, *r, 0.0, TAU, 12, *c);
            }
            Op::CatIcon(x, y, s, cat) => cat_icon(ui, x + ox, y + oy, *s, *cat),
            Op::Calendar(x, y, s) => calendar(ui, x + ox, y + oy, *s),
            Op::Pill(x, y, size, label, c) => {
                let glow = if *label == "LATEST" {
                    0.5 + 0.5 * (view.time * 2.4).sin()
                } else {
                    0.0
                };
                pill(ui, x + ox, y + oy, *size, label, *c, glow);
            }
        }
    }
    ui.set_opacity(was);
    scrollbar(ui, l.detail, view.detail_scroll, content, k);
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_engine::app::{AppHandle, StepContext};
    use voxel_engine::input::InputCollector;
    use voxel_engine::threads::Workers;

    const FIXTURE: &str = "\
## 10 — Newest release
2026-01-03
Summary of the newest release.

### What's New?
- First bullet.

## 9 — Middle release
2026-01-02
Summary of the middle release.

### What has changed?
- Second bullet.

## 8 — Oldest release
2026-01-01
Summary of the oldest release.

### What has been removed?
- Third bullet.
";

    const SURFACE: (u32, u32) = (1280, 800);

    fn panel() -> ChangelogUi {
        let mut doc = ChangelogDoc::from_source(FIXTURE);
        doc.load_initial().unwrap();
        ChangelogUi::from_doc(doc)
    }

    fn long_panel() -> ChangelogUi {
        let mut source = String::new();
        for build in (1..=20).rev() {
            source.push_str(&format!(
                "## {build} — Release {build}\n2026-01-01\nSummary {build}.\n\n### What's New?\n- Bullet.\n\n"
            ));
        }
        let mut doc = ChangelogDoc::from_source(Box::leak(source.into_boxed_str()));
        doc.load_initial().unwrap();
        ChangelogUi::from_doc(doc)
    }

    fn step<'a>(
        input: &'a voxel_engine::input::InputState,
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

    fn press(key: KeyCode) -> voxel_engine::input::InputState {
        let mut c = InputCollector::default();
        c.key(key, true);
        c.key(key, false);
        c.take_tick()
    }

    fn click_at(x: f32, y: f32) -> voxel_engine::input::InputState {
        let mut c = InputCollector::default();
        c.cursor_moved(x, y);
        c.mouse_button(MouseButton::Left, true);
        c.mouse_button(MouseButton::Left, false);
        c.take_tick()
    }

    #[test]
    fn opens_on_the_newest_release() {
        let view = panel().view();
        assert_eq!(view.releases.len(), 3);
        assert_eq!(view.selected, 0);
        assert!(!view.has_more);
    }

    #[test]
    fn new_badge_logic() {
        assert!(is_new(131, Some(130)));
        assert!(!is_new(130, Some(130)));
        assert!(!is_new(129, Some(130)));
        assert!(!is_new(133, None), "first run flags nothing");
    }

    #[test]
    fn selection_steps_clamp() {
        assert_eq!(step_selection(0, -1, 3), 0);
        assert_eq!(step_selection(0, 1, 3), 1);
        assert_eq!(step_selection(2, 1, 3), 2);
        assert_eq!(step_selection(0, 1, 0), 0);
    }

    #[test]
    fn scroll_clamping_and_visibility() {
        assert_eq!(clamp_scroll(-5.0, 500.0, 200.0), 0.0);
        assert_eq!(clamp_scroll(999.0, 500.0, 200.0), 300.0);
        assert_eq!(
            clamp_scroll(50.0, 100.0, 200.0),
            0.0,
            "no overflow, no scroll"
        );
        // Below the viewport: scroll down just enough (plus margin).
        assert_eq!(scroll_to_show(0.0, 300.0, 80.0, 200.0, 6.0), 186.0);
        // Above: scroll up to the top (minus margin).
        assert_eq!(scroll_to_show(300.0, 100.0, 80.0, 200.0, 6.0), 94.0);
        // Already visible: unchanged.
        assert_eq!(scroll_to_show(100.0, 120.0, 40.0, 200.0, 6.0), 100.0);
    }

    #[test]
    fn card_titles_ellipsise_after_two_lines() {
        let long = "word ".repeat(60);
        let lines = card_title_lines(&long, 14.0, 200.0);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with('…'));
        assert!(text_width(false, 14.0, &lines[1]) <= 200.0);
        assert_eq!(card_title_lines("Short", 14.0, 200.0), vec!["Short"]);
    }

    #[test]
    fn escape_and_enter_close() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        for key in [KeyCode::Escape, KeyCode::Enter] {
            let input = press(key);
            let mut ui = panel();
            assert_eq!(
                ui.tick(&step(&input, &app, &workers), SURFACE),
                ChangelogOutcome::Close
            );
        }
        let _ = workers.shutdown();
    }

    #[test]
    fn arrow_keys_change_selection_and_reset_detail() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        let mut ui = panel();
        ui.detail_scroll = 40.0;
        ui.detail_target = 40.0;
        let input = press(KeyCode::ArrowDown);
        ui.tick(&step(&input, &app, &workers), SURFACE);
        assert_eq!(ui.selected, 1);
        assert_eq!(ui.detail_scroll, 0.0, "detail resets on selection change");
        assert!(ui.anim < 1.0, "detail fades in again");
        let input = press(KeyCode::ArrowUp);
        ui.tick(&step(&input, &app, &workers), SURFACE);
        ui.tick(&step(&press(KeyCode::ArrowUp), &app, &workers), SURFACE);
        assert_eq!(ui.selected, 0);
        let _ = workers.shutdown();
    }

    #[test]
    fn wheel_over_the_sidebar_scrolls_and_clamps() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        let mut ui = long_panel();
        let l = layout(SURFACE);
        let mut c = InputCollector::default();
        c.cursor_moved(l.side.0 + 40.0, l.side.1 + 40.0);
        c.scroll(0.0, -3.0);
        let input = c.take_tick();
        ui.tick(&step(&input, &app, &workers), SURFACE);
        assert!(ui.scroll > 0.0, "scroll moved down: {}", ui.scroll);
        assert_eq!(ui.detail_target, 0.0, "detail untouched");
        c.scroll(0.0, -5000.0);
        let input = c.take_tick();
        ui.tick(&step(&input, &app, &workers), SURFACE);
        for _ in 0..240 {
            let input = c.take_tick();
            ui.tick(&step(&input, &app, &workers), SURFACE);
        }
        let (_, content) = ui.side_content(&l);
        let max = (content - l.side.3).max(0.0);
        assert!(max > 0.0);
        assert!(
            (ui.scroll - max).abs() < 1.0,
            "scroll {} vs max {max}",
            ui.scroll
        );
        let _ = workers.shutdown();
    }

    #[test]
    fn wheel_over_the_detail_scrolls_the_detail_only() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        let mut source = String::from("## 5 — Big\n2026-01-01\nSummary.\n\n### What's New?\n");
        for i in 0..40 {
            source.push_str(&format!("- Bullet number {i} with some text.\n"));
        }
        let mut doc = ChangelogDoc::from_source(Box::leak(source.into_boxed_str()));
        doc.load_initial().unwrap();
        let mut ui = ChangelogUi::from_doc(doc);
        let l = layout(SURFACE);
        let mut c = InputCollector::default();
        c.cursor_moved(l.detail.0 + 60.0, l.detail.1 + 60.0);
        c.scroll(0.0, -3.0);
        let input = c.take_tick();
        ui.tick(&step(&input, &app, &workers), SURFACE);
        assert!(ui.detail_scroll > 0.0);
        assert_eq!(ui.target, 0.0);
        // PageDown moves further, PageUp back.
        let before = ui.detail_target;
        ui.tick(&step(&press(KeyCode::PageDown), &app, &workers), SURFACE);
        assert!(ui.detail_target > before);
        for _ in 0..600 {
            ui.tick(&step(&press(KeyCode::PageDown), &app, &workers), SURFACE);
        }
        let max = ui.detail_content_h(&l) - l.detail.3;
        assert!(ui.detail_target <= max + 0.01);
        let _ = workers.shutdown();
    }

    #[test]
    fn clicking_a_card_selects_it() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        let mut ui = panel();
        let l = layout(SURFACE);
        let (cards, _) = ui.side_content(&l);
        let (top, h) = cards[2];
        let input = click_at(l.side.0 + 40.0, l.side.1 + top + h * 0.5);
        ui.tick(&step(&input, &app, &workers), SURFACE);
        assert_eq!(ui.selected, 2);
        assert_eq!(ui.view().hover, Some(2));
        let _ = workers.shutdown();
    }

    #[test]
    fn clicking_okay_or_x_closes() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        let l = layout(SURFACE);
        for r in [l.okay, l.close] {
            let input = click_at(r.0 + r.2 * 0.5, r.1 + r.3 * 0.5);
            let mut ui = panel();
            assert_eq!(
                ui.tick(&step(&input, &app, &workers), SURFACE),
                ChangelogOutcome::Close
            );
        }
        let _ = workers.shutdown();
    }

    #[test]
    fn panel_fits_every_supported_window() {
        for (w, h) in [(1280, 720), (1600, 900), (1920, 1080), (2560, 1440)] {
            let (x, y, pw, ph) = panel_rect(w, h);
            assert!(x >= 0.0 && y >= 0.0 && x + pw <= w as f32 && y + ph <= h as f32);
            let l = layout((w, h));
            assert!(l.side.3 > 200.0 && l.detail.2 > 400.0, "{w}x{h}");
        }
    }
}
