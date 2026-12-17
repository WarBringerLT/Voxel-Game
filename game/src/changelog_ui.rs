//! The in-game changelog panel: a scrollable list of releases whose rows
//! expand to show the summary and bullet groups.
//!
//! The panel is owned by [`crate::menu::MenuSim`] (simulation thread) and
//! drawn from a [`ChangelogView`] clone carried in the menu snapshot, so the
//! renderer never touches the sim state. Row heights depend on wrapped text,
//! and both the tick (hit tests, scroll clamping) and the draw need the same
//! numbers, so text is measured here with the same embedded fonts the
//! renderer uses ([`fontdue`], pure CPU, no GPU context needed).

use std::sync::OnceLock;

use voxel_engine::app::StepContext;
use voxel_engine::input::{KeyCode, MouseButton};

use crate::changelog::{ChangelogDoc, Release};
use crate::theme::{self, Icon, Rect, State};
use crate::ui_draw::UiDraw;

const SANS_BYTES: &[u8] = include_bytes!("../../assets/fonts/LiberationSans-Regular.ttf");
const SANS_BOLD_BYTES: &[u8] = include_bytes!("../../assets/fonts/LiberationSans-Bold.ttf");

/// Outcome of one changelog tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangelogOutcome {
    None,
    Close,
}

/// Panel header height.
const HEADER_H: f32 = 60.0;
/// Collapsed release row height.
const ROW_H: f32 = 34.0;
/// Body text size.
const BODY: f32 = 15.0;
/// Wrapped line height.
const LINE_H: f32 = 20.0;
/// Bullet / summary indent inside a row.
const INDENT: f32 = 20.0;
/// List side padding inside the panel.
const SIDE: f32 = 18.0;
/// Space reserved at the panel bottom for the Okay button.
const FOOTER: f32 = 66.0;
/// Height of the "Loading more…" hint.
const HINT_H: f32 = 26.0;
/// Padding between a release header and its body text.
const HEADER_GAP: f32 = 10.0;
/// Content padding at the top / bottom of the list viewport, so row
/// borders and glows are never clipped by the viewport edge.
const PAD_TOP: f32 = 10.0;
const PAD_BOTTOM: f32 = 12.0;
/// Corner radius of the per-entry border.
const ROW_RADIUS: f32 = 6.0;
/// Thin border around every entry except the latest one.
const ROW_BORDER: theme::Color = theme::rgb(138, 162, 172, 0.55);
/// The latest entry's border sits this far inside the row so its glow
/// stays within the clipped viewport.
const GLOW_INSET: f32 = 6.0;
/// Scroll easing rate (per second): higher is snappier.
const SCROLL_EASE: f32 = 12.0;

/// The changelog panel rectangle for a window.
pub fn panel_rect(width: u32, height: u32) -> Rect {
    let w = (width as f32 * 0.62).clamp(560.0, 900.0);
    let h = (height as f32 * 0.88).clamp(460.0, 880.0);
    ((width as f32 - w) * 0.5, (height as f32 - h) * 0.5, w, h)
}

/// The scrollable list viewport inside the panel.
fn list_rect(surface: (u32, u32)) -> Rect {
    let (width, height) = surface;
    let (x, y, w, h) = panel_rect(width, height);
    (
        x + SIDE,
        y + HEADER_H + 8.0,
        w - SIDE * 2.0,
        h - HEADER_H - 8.0 - FOOTER,
    )
}

/// The X close button in the header.
fn close_rect(surface: (u32, u32)) -> Rect {
    let (width, height) = surface;
    let (x, y, w, _) = panel_rect(width, height);
    (x + w - 46.0, y + 14.0, 32.0, 32.0)
}

/// The Okay button at the panel bottom.
fn okay_rect(surface: (u32, u32)) -> Rect {
    let (width, height) = surface;
    let (x, y, w, h) = panel_rect(width, height);
    (x + w * 0.5 - 90.0, y + h - 46.0, 180.0, 34.0)
}

fn in_rect(r: Rect, x: f32, y: f32) -> bool {
    x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3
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

/// Height of one release row: the header plus the wrapped body when expanded.
fn row_height(release: &Release, expanded: bool, tw: f32) -> f32 {
    let mut h = ROW_H + HEADER_GAP;
    if !expanded {
        return h;
    }
    if !release.summary.is_empty() {
        h += wrap(false, BODY, &release.summary, tw).len() as f32 * LINE_H + 6.0;
    }
    for (_, bullets) in &release.categories {
        h += LINE_H;
        for bullet in bullets {
            h += wrap(false, BODY, &format!("• {bullet}"), tw - INDENT).len() as f32 * LINE_H;
        }
        h += 6.0;
    }
    h
}

/// Render state cloned into the menu snapshot each frame.
#[derive(Debug, Clone)]
pub struct ChangelogView {
    pub releases: Vec<Release>,
    pub scroll: f32,
    pub selected: usize,
    pub expanded: Vec<bool>,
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
    scroll: f32,
    /// Where the wheel wants the scroll to end up; `scroll` eases toward
    /// it so the list glides instead of jumping.
    target: f32,
    selected: usize,
    /// Per loaded release; the newest release starts expanded. Only one
    /// entry is expanded at a time (accordion).
    expanded: Vec<bool>,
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
        Self::from_doc(doc)
    }

    /// A panel over an already parsed document (tests use inline fixtures).
    pub fn from_doc(doc: ChangelogDoc) -> Self {
        let mut expanded = vec![false; doc.loaded()];
        if let Some(first) = expanded.first_mut() {
            *first = true;
        }
        Self {
            doc,
            scroll: 0.0,
            target: 0.0,
            selected: 0,
            expanded,
            hover: None,
            pressed: false,
            cursor: None,
        }
    }

    /// (Re)open the panel: back to the top with the newest release selected.
    pub fn open(&mut self) {
        self.scroll = 0.0;
        self.target = 0.0;
        self.selected = 0;
        self.hover = None;
        if self.doc.loaded() == 0 && self.doc.error().is_none() {
            let _ = self.doc.load_initial();
            self.expanded = vec![true];
        }
    }

    /// Expand row `i` and collapse every other row (accordion), or collapse
    /// row `i` when it is already the open one.
    fn toggle(&mut self, i: usize) {
        let open = !self.expanded.get(i).copied().unwrap_or(false);
        for (j, entry) in self.expanded.iter_mut().enumerate() {
            *entry = open && j == i;
        }
    }

    pub fn view(&self) -> ChangelogView {
        ChangelogView {
            releases: self.doc.releases().to_vec(),
            scroll: self.scroll,
            selected: self.selected,
            expanded: self.expanded.clone(),
            hover: self.hover,
            pressed: self.pressed,
            cursor: self.cursor,
            has_more: self.doc.has_more(),
            total: self.doc.total(),
            error: self.doc.error().map(|e| e.to_string()),
        }
    }

    /// Text width available to wrapped body text.
    fn text_w(&self, surface: (u32, u32)) -> f32 {
        list_rect(surface).2 - INDENT - 10.0
    }

    /// `(top, height)` of every loaded row, relative to the content top.
    fn row_layout(&self, surface: (u32, u32)) -> Vec<(f32, f32)> {
        let tw = self.text_w(surface);
        let mut out = Vec::with_capacity(self.doc.loaded());
        let mut y = PAD_TOP;
        for (i, release) in self.doc.releases().iter().enumerate() {
            let expanded = self.expanded.get(i).copied().unwrap_or(false);
            let h = row_height(release, expanded, tw);
            out.push((y, h));
            y += h;
        }
        out
    }

    fn content_height(&self, surface: (u32, u32)) -> f32 {
        let rows = self.row_layout(surface);
        let mut h = rows.last().map_or(0.0, |(top, height)| top + height);
        if self.doc.has_more() {
            h += HINT_H;
        }
        h + PAD_BOTTOM
    }

    fn clamp_scroll(&mut self, surface: (u32, u32)) {
        let view_h = list_rect(surface).3;
        let max = (self.content_height(surface) - view_h).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
        self.target = self.target.clamp(0.0, max);
    }

    fn ensure_selected_visible(&mut self, surface: (u32, u32)) {
        let view_h = list_rect(surface).3;
        let Some(&(top, h)) = self.row_layout(surface).get(self.selected) else {
            return;
        };
        if top - self.scroll < 0.0 {
            self.scroll = top;
        } else if top - self.scroll + h > view_h {
            self.scroll = top + h - view_h;
        }
        self.target = self.scroll;
    }

    /// One simulation tick. Returns [`ChangelogOutcome::Close`] when the
    /// player dismissed the panel (Escape, the X button or Okay).
    pub fn tick(&mut self, step: &StepContext<'_>, surface: (u32, u32)) -> ChangelogOutcome {
        self.pressed = step.input.mouse_button_down(MouseButton::Left);
        self.cursor = step.input.cursor_position();

        // Lazy-load the next page when the player nears the end.
        if self.doc.has_more() {
            let view_h = list_rect(surface).3;
            if self.scroll + view_h >= self.content_height(surface) - 48.0
                && self.doc.load_more().is_ok()
            {
                self.expanded.resize(self.doc.loaded(), false);
            }
        }

        // Wheel scroll feeds the target (same sign convention as the
        // settings lists); the view eases toward it below.
        let (_, dy) = step.input.scroll_delta();
        if dy != 0.0 {
            self.target -= dy * 18.0;
        }

        // Keyboard: move, expand, close.
        let n = self.doc.loaded();
        let mut moved = false;
        if n > 0 {
            if step.input.key_pressed(KeyCode::ArrowUp) {
                self.selected = self.selected.saturating_sub(1);
                moved = true;
            }
            if step.input.key_pressed(KeyCode::ArrowDown) {
                self.selected = (self.selected + 1).min(n - 1);
                moved = true;
            }
            if step.input.key_pressed(KeyCode::Enter) || step.input.key_pressed(KeyCode::Space) {
                self.toggle(self.selected);
            }
        }
        if step.input.key_pressed(KeyCode::Escape) {
            return ChangelogOutcome::Close;
        }

        // Only chase the selection when it moved; wheel scrolling must not
        // snap back to the selected row.
        if moved {
            self.ensure_selected_visible(surface);
        }

        // Smooth scrolling: ease toward the wheel target.
        let ease = 1.0 - (-step.dt * SCROLL_EASE).exp();
        self.scroll += (self.target - self.scroll) * ease;
        if (self.target - self.scroll).abs() < 0.05 {
            self.scroll = self.target;
        }
        self.clamp_scroll(surface);

        // Mouse: close buttons, then row headers.
        let click = step.input.mouse_button_pressed(MouseButton::Left);
        if let Some((cx, cy)) = self.cursor {
            if click && in_rect(close_rect(surface), cx, cy) {
                return ChangelogOutcome::Close;
            }
            if click && in_rect(okay_rect(surface), cx, cy) {
                return ChangelogOutcome::Close;
            }
            self.hover = None;
            let list = list_rect(surface);
            if in_rect(list, cx, cy) {
                let ly = cy - list.1 + self.scroll - PAD_TOP;
                for (i, (top, h)) in self.row_layout(surface).into_iter().enumerate() {
                    if ly >= top && ly < top + h {
                        self.hover = Some(i);
                        // Only the header toggles; the body is read-only.
                        if click && ly < top + ROW_H && i < self.expanded.len() {
                            self.selected = i;
                            self.toggle(i);
                        }
                        break;
                    }
                }
            }
        }
        ChangelogOutcome::None
    }
}

/// Draws the panel from a snapshot view.
pub fn draw_changelog(ui: &mut UiDraw, width: u32, height: u32, view: &ChangelogView) {
    let (px, py, pw, ph) = panel_rect(width, height);
    theme::panel(ui, (px, py, pw, ph), 1.0);
    theme::accent(ui, (px, py, pw, ph), 1.0, theme::GOLD);
    theme::header(
        ui,
        (px, py, pw, ph),
        1.0,
        HEADER_H,
        Icon::Scroll,
        "Changelog",
    );

    // X close button: two strokes in the header's top-right corner.
    let close = close_rect((width, height));
    let cc = [close.0 + close.2 * 0.5, close.1 + close.3 * 0.5];
    let close_hover = view.cursor.is_some_and(|(x, y)| in_rect(close, x, y));
    let close_color = if close_hover {
        theme::INK
    } else {
        theme::MUTED
    };
    ui.line(
        [cc[0] - 7.0, cc[1] - 7.0],
        [cc[0] + 7.0, cc[1] + 7.0],
        2.5,
        close_color,
    );
    ui.line(
        [cc[0] - 7.0, cc[1] + 7.0],
        [cc[0] + 7.0, cc[1] - 7.0],
        2.5,
        close_color,
    );

    let (lx, ly, lw, lh) = list_rect((width, height));
    let tw = lw - INDENT - 10.0;

    if view.releases.is_empty() {
        let (msg, color) = match &view.error {
            Some(error) => (format!("Changelog failed to load: {error}"), theme::BAD),
            None => ("No releases yet.".to_string(), theme::MUTED),
        };
        theme::text_center(ui, false, 16.0, [lx + lw * 0.5, ly + lh * 0.5], &msg, color);
    } else {
        // Everything in the list is clipped to the viewport, so scrolling
        // can never paint text over the header, the Okay button or outside
        // the panel.
        ui.begin_clip((lx, ly, lw, lh));
        let mut y = ly - view.scroll + PAD_TOP;
        for (i, release) in view.releases.iter().enumerate() {
            let expanded = view.expanded.get(i).copied().unwrap_or(false);
            let h = row_height(release, expanded, tw);
            // Skip rows fully outside the viewport.
            if y + h >= ly && y <= ly + lh {
                draw_release_row(ui, release, expanded, i, view, (lx, y, lw, h), tw);
            }
            y += h;
        }
        let content_bottom = y;
        if let Some(error) = &view.error {
            if content_bottom < ly + lh {
                theme::text_center(
                    ui,
                    false,
                    14.0,
                    [lx + lw * 0.5, content_bottom + 14.0],
                    &format!("Changelog stopped at line error: {error}"),
                    theme::BAD,
                );
            }
        } else if view.has_more && content_bottom < ly + lh {
            theme::text_center(
                ui,
                false,
                14.0,
                [lx + lw * 0.5, content_bottom + 14.0],
                &format!(
                    "Loading more… ({} of {} releases)",
                    view.releases.len(),
                    view.total
                ),
                theme::MUTED,
            );
        }
        ui.clear_clip();
    }

    // Okay button, bottom centre.
    let okay = okay_rect((width, height));
    let okay_hover = view.cursor.is_some_and(|(x, y)| in_rect(okay, x, y));
    let state = State {
        selected: false,
        hover: okay_hover,
        pressed: view.pressed && okay_hover,
    };
    theme::button(ui, okay, 1.0, None, "Okay", 18.0, state);
}

fn draw_release_row(
    ui: &mut UiDraw,
    release: &Release,
    expanded: bool,
    index: usize,
    view: &ChangelogView,
    (x, y, w, h): (f32, f32, f32, f32),
    tw: f32,
) {
    let state = State {
        selected: view.selected == index,
        hover: view.hover == Some(index),
        pressed: view.pressed && view.hover == Some(index),
    };
    theme::row(ui, (x, y, w, ROW_H), 1.0, state);

    // Entry border around the whole row (header, plus body when expanded):
    // the latest release gets a lime glow so it stands out, every other
    // entry a thin line so the rows do not blend into the panel.
    if index == 0 {
        let i = GLOW_INSET;
        let r = (x + i, y + i, w - i * 2.0, h - i * 2.0);
        for (g, a) in [(6.0, 0.10), (4.0, 0.20), (2.0, 0.32)] {
            theme::rounded_border(
                ui,
                (r.0 - g, r.1 - g, r.2 + g * 2.0, r.3 + g * 2.0),
                ROW_RADIUS + g,
                2.0 + g,
                theme::fade(theme::LIME, a),
            );
        }
        theme::rounded_border(ui, r, ROW_RADIUS, 2.0, theme::LIME);
    } else {
        let i = 2.0;
        theme::rounded_border(
            ui,
            (x + i, y + i, w - i * 2.0, h - i * 2.0),
            ROW_RADIUS,
            1.0,
            ROW_BORDER,
        );
    }

    let cy = y + ROW_H * 0.5;

    // Chevron: right when collapsed, down when expanded.
    let chevron_x = x + 14.0;
    if expanded {
        ui.tri(
            [chevron_x - 6.0, cy - 3.0],
            [chevron_x + 6.0, cy - 3.0],
            [chevron_x, cy + 5.0],
            theme::GOLD,
        );
    } else {
        ui.tri(
            [chevron_x - 3.0, cy - 6.0],
            [chevron_x - 3.0, cy + 6.0],
            [chevron_x + 5.0, cy],
            theme::GOLD,
        );
    }

    let label = format!("ALPHA V1.0.{}", release.build);
    let label_x = chevron_x + 16.0;
    theme::text_left(ui, true, 17.0, label_x, cy, &label, theme::GOLD);
    let label_w = text_width(true, 17.0, &label);
    let date_w = text_width(false, 14.0, &release.date);
    let title_room = x + w - 12.0 - date_w - 12.0 - label_x - label_w;
    let title = theme::fit(ui, false, BODY, &release.title, title_room.max(40.0));
    theme::text_left(
        ui,
        false,
        BODY,
        label_x + label_w + 14.0,
        cy,
        &title,
        theme::INK,
    );
    theme::text_right(
        ui,
        false,
        14.0,
        x + w - 12.0,
        cy,
        &release.date,
        theme::MUTED,
    );

    if !expanded {
        return;
    }
    let mut ty = y + ROW_H + HEADER_GAP;
    if !release.summary.is_empty() {
        for line in wrap(false, BODY, &release.summary, tw) {
            theme::text_left(ui, false, BODY, x + INDENT, ty, &line, theme::INK);
            ty += LINE_H;
        }
        ty += 6.0;
    }
    for (category, bullets) in &release.categories {
        theme::text_left(
            ui,
            true,
            BODY,
            x + INDENT,
            ty,
            category.label(),
            category.color(),
        );
        ty += LINE_H;
        for bullet in bullets {
            for line in wrap(false, BODY, &format!("• {bullet}"), tw - INDENT) {
                theme::text_left(ui, false, BODY, x + INDENT, ty, &line, theme::INK);
                ty += LINE_H;
            }
        }
        ty += 6.0;
    }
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

    #[test]
    fn the_newest_release_starts_expanded() {
        let ui = panel();
        let view = ui.view();
        assert_eq!(view.releases.len(), 3);
        assert_eq!(view.expanded, vec![true, false, false]);
        assert_eq!(view.selected, 0);
        assert!(!view.has_more);
    }

    #[test]
    fn escape_closes() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        let mut collector = InputCollector::default();
        collector.key(KeyCode::Escape, true);
        collector.key(KeyCode::Escape, false);
        let input = collector.take_tick();
        let mut ui = panel();
        assert_eq!(
            ui.tick(&step(&input, &app, &workers), SURFACE),
            ChangelogOutcome::Close
        );
        let _ = workers.shutdown();
    }

    #[test]
    fn arrow_keys_move_and_enter_toggles() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        let mut collector = InputCollector::default();
        collector.key(KeyCode::ArrowDown, true);
        collector.key(KeyCode::ArrowDown, false);
        let input = collector.take_tick();
        let mut ui = panel();
        ui.tick(&step(&input, &app, &workers), SURFACE);
        assert_eq!(ui.selected, 1);

        collector.key(KeyCode::Enter, true);
        collector.key(KeyCode::Enter, false);
        let input = collector.take_tick();
        ui.tick(&step(&input, &app, &workers), SURFACE);
        let view = ui.view();
        assert!(view.expanded[1]);
        assert!(
            !view.expanded[0],
            "accordion: expanding row 1 collapses row 0"
        );
        let _ = workers.shutdown();
    }

    #[test]
    fn wheel_scrolls_and_clamps() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        // 20 collapsed rows overflow the list viewport, so scrolling has room.
        let mut source = String::new();
        for build in (1..=20).rev() {
            source.push_str(&format!(
                "## {build} — Release {build}\n2026-01-01\nSummary {build}.\n\n### What's New?\n- Bullet.\n\n"
            ));
        }
        let mut doc = ChangelogDoc::from_source(Box::leak(source.into_boxed_str()));
        doc.load_initial().unwrap();
        let mut ui = ChangelogUi::from_doc(doc);
        let mut collector = InputCollector::default();
        collector.scroll(0.0, -3.0);
        let input = collector.take_tick();
        ui.tick(&step(&input, &app, &workers), SURFACE);
        assert!(ui.scroll > 0.0, "scroll moved down: {}", ui.scroll);
        // A huge scroll clamps to the content height.
        collector.scroll(0.0, -1000.0);
        let input = collector.take_tick();
        ui.tick(&step(&input, &app, &workers), SURFACE);
        // The eased scroll converges on the clamped target.
        for _ in 0..240 {
            let input = collector.take_tick();
            ui.tick(&step(&input, &app, &workers), SURFACE);
        }
        let view_h = list_rect(SURFACE).3;
        let content = ui.content_height(SURFACE);
        let max = (content - view_h).max(0.0);
        assert!(ui.scroll <= max + 0.01);
        assert!(
            (ui.scroll - max).abs() < 1.0,
            "scroll {} vs max {max}",
            ui.scroll
        );
        let _ = workers.shutdown();
    }

    #[test]
    fn expanding_a_row_collapses_the_others() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        // Row 0 starts expanded; clicking row 2's header must collapse it.
        let list = list_rect(SURFACE);
        let rows = panel().row_layout(SURFACE);
        let (top, _) = rows[2];
        let mut collector = InputCollector::default();
        collector.cursor_moved(list.0 + 40.0, list.1 + top + 10.0);
        collector.mouse_button(MouseButton::Left, true);
        collector.mouse_button(MouseButton::Left, false);
        let input = collector.take_tick();
        let mut ui = panel();
        ui.tick(&step(&input, &app, &workers), SURFACE);
        let view = ui.view();
        assert_eq!(view.expanded, vec![false, false, true]);
        let _ = workers.shutdown();
    }

    #[test]
    fn clicking_okay_or_x_closes() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();

        let okay = okay_rect(SURFACE);
        let mut collector = InputCollector::default();
        collector.cursor_moved(okay.0 + okay.2 * 0.5, okay.1 + okay.3 * 0.5);
        collector.mouse_button(MouseButton::Left, true);
        collector.mouse_button(MouseButton::Left, false);
        let input = collector.take_tick();
        let mut ui = panel();
        assert_eq!(
            ui.tick(&step(&input, &app, &workers), SURFACE),
            ChangelogOutcome::Close
        );

        let close = close_rect(SURFACE);
        let mut collector = InputCollector::default();
        collector.cursor_moved(close.0 + close.2 * 0.5, close.1 + close.3 * 0.5);
        collector.mouse_button(MouseButton::Left, true);
        collector.mouse_button(MouseButton::Left, false);
        let input = collector.take_tick();
        let mut ui2 = panel();
        assert_eq!(
            ui2.tick(&step(&input, &app, &workers), SURFACE),
            ChangelogOutcome::Close
        );
        let _ = workers.shutdown();
    }

    #[test]
    fn clicking_a_row_header_toggles_it() {
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        // Row 1's header: list top + its offset + a few pixels.
        let list = list_rect(SURFACE);
        let rows = panel().row_layout(SURFACE);
        let (top, _) = rows[1];
        let mut collector = InputCollector::default();
        collector.cursor_moved(list.0 + 40.0, list.1 + top + 10.0);
        collector.mouse_button(MouseButton::Left, true);
        collector.mouse_button(MouseButton::Left, false);
        let input = collector.take_tick();
        let mut ui = panel();
        ui.tick(&step(&input, &app, &workers), SURFACE);
        let view = ui.view();
        assert_eq!(view.hover, Some(1));
        assert!(view.expanded[1]);
        let _ = workers.shutdown();
    }
}
