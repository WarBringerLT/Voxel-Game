//! Load Save panel: scrollable list of save slots with a placeholder
//! picture, created / played-for / last-played lines, Load / Delete /
//! Go Back buttons and a delete confirmation overlay.
//!
//! All logic lives in [`LoadSavesUi::tick`] (plain input in, outcome out)
//! so it is unit-tested without a window. The whole struct is cloned into
//! the menu snapshot and drawn by [`LoadSavesUi::draw`].

use voxel_engine::input::{InputState, KeyCode, MouseButton};

use crate::saves::{self, SaveError, SlotId, SlotInfo};
use crate::theme::{self, Icon, Rect, State, Tone};
use crate::ui_draw::UiDraw;

/// Two clicks on the same row within this many seconds load it.
pub const DOUBLE_CLICK_SECS: f32 = 0.4;
/// The list is re-read from disk this often.
pub const RESCAN_SECS: f32 = 1.0;
pub const NOT_FOUND_MSG: &str = "This world could not be found in the save folder!";
pub const CONFIRM_TEXT: &str =
    "Are you sure you want to delete this world? This can not be undone!";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    None,
    Row(usize),
    Load,
    Delete,
    Back,
    Confirm,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadSavesOutcome {
    None,
    /// Go Back / Esc.
    Back,
    /// The last save is gone: return to the previous menu.
    Closed,
    /// Load this slot (it was verified to exist just now).
    Load {
        slot: SlotId,
        host: bool,
    },
    /// Show this message in an error popup (the list was refreshed).
    Error(&'static str),
    /// Same, with a dynamic message.
    ErrorText(String),
}

#[derive(Debug, Clone)]
enum Backend {
    Disk,
    /// Fake slots for screenshots and tests (no disk access).
    Fake(Vec<SlotInfo>),
}

#[derive(Debug, Clone)]
struct ConfirmDelete {
    slot: SlotId,
    /// Keyboard focus: `true` = Cancel (the safe default).
    on_cancel: bool,
}

#[derive(Debug, Clone)]
pub struct LoadSavesUi {
    pub host: bool,
    backend: Backend,
    slots: Vec<SlotInfo>,
    selected: Option<SlotId>,
    scroll: f32,
    target: f32,
    hover: Hit,
    pressed: bool,
    confirm: Option<ConfirmDelete>,
    last_click: Option<(SlotId, f32)>,
    clock: f32,
    rescan_in: f32,
    now: u64,
}

struct Layout {
    k: f32,
    panel: Rect,
    list: Rect,
    row_h: f32,
    gap: f32,
    load: Rect,
    delete: Rect,
    back: Rect,
}

const HEADER_H: f32 = 64.0;

fn layout(surface: (u32, u32)) -> Layout {
    let k = theme::menu_k(surface);
    let w = (720.0 * k).min(surface.0 as f32 - 24.0);
    let h = (surface.1 as f32 - 90.0 * k).clamp(380.0, 860.0 * k);
    let x = (surface.0 as f32 - w) * 0.5;
    let y = (surface.1 as f32 - h) * 0.5;
    let pad = 20.0 * k;
    let foot = 78.0 * k;
    let list = (
        x + pad,
        y + HEADER_H * k + 12.0 * k,
        w - pad * 2.0,
        h - HEADER_H * k - 12.0 * k - foot,
    );
    let bh = 46.0 * k;
    let gap = 12.0 * k;
    let bw = (w - pad * 2.0 - gap * 2.0) / 3.0;
    let by = y + h - bh - 20.0 * k;
    Layout {
        k,
        panel: (x, y, w, h),
        list,
        row_h: 108.0 * k,
        gap: 10.0 * k,
        load: (x + pad, by, bw, bh),
        delete: (x + pad + bw + gap, by, bw, bh),
        back: (x + pad + (bw + gap) * 2.0, by, bw, bh),
    }
}

fn modal_layout(surface: (u32, u32)) -> (Rect, Rect, Rect) {
    let k = theme::menu_k(surface);
    let w = (540.0 * k).min(surface.0 as f32 - 24.0);
    let h = 272.0 * k;
    let x = (surface.0 as f32 - w) * 0.5;
    let y = (surface.1 as f32 - h) * 0.5;
    let bh = 46.0 * k;
    let gap = 16.0 * k;
    let bw = (w - 48.0 * k - gap) * 0.5;
    let by = y + h - bh - 24.0 * k;
    (
        (x, y, w, h),
        (x + 24.0 * k, by, bw, bh),
        (x + 24.0 * k + bw + gap, by, bw, bh),
    )
}

impl LoadSavesUi {
    /// Opens the panel on the real save folder.
    pub fn open(host: bool) -> Self {
        let mut ui = Self::blank(host, Backend::Disk);
        ui.refresh();
        ui
    }

    /// Panel over fake slots (screenshots, tests); never touches disk.
    pub fn with_fake_slots(host: bool, slots: Vec<SlotInfo>, now: u64) -> Self {
        let mut ui = Self::blank(host, Backend::Fake(slots));
        ui.now = now;
        ui.refresh();
        ui
    }

    fn blank(host: bool, backend: Backend) -> Self {
        Self {
            host,
            backend,
            slots: Vec::new(),
            selected: None,
            scroll: 0.0,
            target: 0.0,
            hover: Hit::None,
            pressed: false,
            confirm: None,
            last_click: None,
            clock: 0.0,
            rescan_in: RESCAN_SECS,
            now: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    #[cfg(test)]
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    #[cfg(test)]
    pub fn selected(&self) -> Option<SlotId> {
        self.selected
    }

    #[cfg(test)]
    pub fn confirm_open(&self) -> bool {
        self.confirm.is_some()
    }

    /// Selects a slot by id (screenshots / tests).
    pub fn select(&mut self, id: Option<SlotId>) {
        self.selected = id.filter(|id| self.slots.iter().any(|s| s.id == *id));
    }

    /// Opens the delete confirmation for the selected slot.
    pub fn ask_delete(&mut self) {
        if let Some(slot) = self.selected {
            self.confirm = Some(ConfirmDelete {
                slot,
                on_cancel: true,
            });
        }
    }

    fn list_disk(&self) -> Vec<SlotInfo> {
        match &self.backend {
            Backend::Disk => saves::list_slots(),
            Backend::Fake(v) => v.clone(),
        }
    }

    fn exists(&self, id: SlotId) -> bool {
        match &self.backend {
            Backend::Disk => saves::slot_exists(id),
            Backend::Fake(v) => v.iter().any(|s| s.id == id),
        }
    }

    fn delete_backend(&mut self, id: SlotId) -> Result<(), SaveError> {
        match &mut self.backend {
            Backend::Disk => saves::delete_slot(id),
            Backend::Fake(v) => {
                let before = v.len();
                v.retain(|s| s.id != id);
                if v.len() == before {
                    Err(SaveError::NotFound)
                } else {
                    Ok(())
                }
            }
        }
    }

    /// Fake backends only: a slot "deleted by hand" behind the menu's back.
    #[cfg(test)]
    pub fn vanish_for_test(&mut self, id: SlotId) {
        if let Backend::Fake(v) = &mut self.backend {
            v.retain(|s| s.id != id);
        }
    }

    /// Re-reads the slot list; keeps the selection by id.
    pub fn refresh(&mut self) {
        let list = self.list_disk();
        if matches!(self.backend, Backend::Disk) {
            self.now = saves::now_unix();
        }
        self.slots = list;
        if let Some(sel) = self.selected
            && !self.slots.iter().any(|s| s.id == sel)
        {
            self.selected = None;
        }
        if let Some(c) = &self.confirm
            && !self.slots.iter().any(|s| s.id == c.slot)
        {
            self.confirm = None;
        }
    }

    fn content_h(&self, l: &Layout) -> f32 {
        self.slots.len() as f32 * (l.row_h + l.gap) + l.gap
    }

    fn max_scroll(&self, l: &Layout) -> f32 {
        (self.content_h(l) - l.list.3).max(0.0)
    }

    fn row_rect(&self, l: &Layout, i: usize) -> Rect {
        (
            l.list.0,
            l.list.1 + l.gap + i as f32 * (l.row_h + l.gap) - self.scroll,
            l.list.2 - 12.0 * l.k,
            l.row_h,
        )
    }

    fn ensure_visible(&mut self, l: &Layout, i: usize) {
        let top = l.gap + i as f32 * (l.row_h + l.gap);
        if top < self.scroll {
            self.scroll = (top - l.gap).max(0.0);
        } else if top + l.row_h > self.scroll + l.list.3 {
            self.scroll = top + l.row_h + l.gap - l.list.3;
        }
        self.target = self.scroll;
    }

    fn hit(&self, surface: (u32, u32), x: f32, y: f32) -> Hit {
        if self.confirm.is_some() {
            let (_, confirm, cancel) = modal_layout(surface);
            return if theme::in_rect(confirm, x, y) {
                Hit::Confirm
            } else if theme::in_rect(cancel, x, y) {
                Hit::Cancel
            } else {
                Hit::None
            };
        }
        let l = layout(surface);
        if theme::in_rect(l.load, x, y) {
            return Hit::Load;
        }
        if theme::in_rect(l.delete, x, y) {
            return Hit::Delete;
        }
        if theme::in_rect(l.back, x, y) {
            return Hit::Back;
        }
        if theme::in_rect(l.list, x, y) {
            for i in 0..self.slots.len() {
                if theme::in_rect(self.row_rect(&l, i), x, y) {
                    return Hit::Row(i);
                }
            }
        }
        Hit::None
    }

    fn try_load(&mut self, id: SlotId) -> LoadSavesOutcome {
        if !self.exists(id) {
            self.refresh();
            return LoadSavesOutcome::Error(NOT_FOUND_MSG);
        }
        LoadSavesOutcome::Load {
            slot: id,
            host: self.host,
        }
    }

    fn do_delete(&mut self, id: SlotId) -> LoadSavesOutcome {
        self.confirm = None;
        let result = self.delete_backend(id);
        self.refresh();
        if self.selected == Some(id) {
            self.selected = None;
        }
        match result {
            // Already gone counts as deleted.
            Ok(()) | Err(SaveError::NotFound) => {
                if self.slots.is_empty() {
                    LoadSavesOutcome::Closed
                } else {
                    LoadSavesOutcome::None
                }
            }
            Err(e) => LoadSavesOutcome::ErrorText(e.message()),
        }
    }

    pub fn tick(&mut self, input: &InputState, dt: f32, surface: (u32, u32)) -> LoadSavesOutcome {
        self.clock += dt;
        self.pressed = input.mouse_button_down(MouseButton::Left);
        self.rescan_in -= dt;
        if self.rescan_in <= 0.0 {
            self.rescan_in = RESCAN_SECS;
            self.refresh();
        }
        if self.slots.is_empty() {
            return LoadSavesOutcome::Closed;
        }
        let l = layout(surface);
        let cursor = input.cursor_position();
        self.hover = cursor.map_or(Hit::None, |(x, y)| self.hit(surface, x, y));
        let click = input.mouse_button_pressed(MouseButton::Left);
        let enter = input.key_pressed(KeyCode::Enter) || input.key_pressed(KeyCode::NumpadEnter);
        let esc = input.key_pressed(KeyCode::Escape);

        // Delete confirmation modal swallows everything.
        if let Some(c) = &mut self.confirm {
            if input.key_pressed(KeyCode::ArrowLeft) || input.key_pressed(KeyCode::ArrowRight) {
                c.on_cancel = !c.on_cancel;
            }
            let slot = c.slot;
            let on_cancel = c.on_cancel;
            if esc || (click && self.hover == Hit::Cancel) {
                self.confirm = None;
            } else if click && self.hover == Hit::Confirm {
                return self.do_delete(slot);
            } else if enter {
                if on_cancel {
                    self.confirm = None;
                } else {
                    return self.do_delete(slot);
                }
            }
            return LoadSavesOutcome::None;
        }

        if esc {
            return LoadSavesOutcome::Back;
        }

        // Wheel + easing.
        let (_, dy) = input.scroll_delta();
        if dy != 0.0 {
            self.target -= dy * 30.0 * l.k;
        }
        self.target = self.target.clamp(0.0, self.max_scroll(&l));
        self.scroll = theme::approach(
            self.scroll,
            self.target,
            (self.target - self.scroll).abs() * 14.0 + 40.0,
            dt,
        );
        self.scroll = self.scroll.clamp(0.0, self.max_scroll(&l));

        // Keyboard.
        let idx = self
            .selected
            .and_then(|id| self.slots.iter().position(|s| s.id == id));
        let n = self.slots.len();
        let up = input.key_pressed(KeyCode::ArrowUp);
        let down = input.key_pressed(KeyCode::ArrowDown);
        if up || down {
            let to = match (idx, up) {
                (None, _) => 0,
                (Some(i), true) => i.saturating_sub(1),
                (Some(i), false) => (i + 1).min(n - 1),
            };
            self.selected = Some(self.slots[to].id);
            self.ensure_visible(&l, to);
        }
        if input.key_pressed(KeyCode::Delete) && self.selected.is_some() {
            self.ask_delete();
            return LoadSavesOutcome::None;
        }
        if enter && let Some(id) = self.selected {
            return self.try_load(id);
        }

        // Mouse.
        if click {
            match self.hover {
                Hit::Row(i) => {
                    let id = self.slots[i].id;
                    self.selected = Some(id);
                    let double = self.last_click.is_some_and(|(prev, at)| {
                        prev == id && self.clock - at <= DOUBLE_CLICK_SECS
                    });
                    if double {
                        self.last_click = None;
                        return self.try_load(id);
                    }
                    self.last_click = Some((id, self.clock));
                }
                Hit::Load => {
                    if let Some(id) = self.selected {
                        return self.try_load(id);
                    }
                }
                Hit::Delete => self.ask_delete(),
                Hit::Back => return LoadSavesOutcome::Back,
                _ => {}
            }
        }
        LoadSavesOutcome::None
    }

    /// Draws the panel. `dim` is true while another modal covers it: rows
    /// are then drawn without the scissor (only whole rows) so the modal
    /// stays on top.
    pub fn draw(&self, ui: &mut UiDraw, width: u32, height: u32, dim: bool) {
        let surface = (width, height);
        let l = layout(surface);
        let k = l.k;
        let (x, y, w, h) = l.panel;
        theme::glass(ui, l.panel, k);
        theme::header(
            ui,
            l.panel,
            k,
            HEADER_H * k,
            Icon::Disk,
            if self.host {
                "Load Save · Host"
            } else {
                "Load Save"
            },
        );
        let count = format!(
            "{} {}",
            self.slots.len(),
            if self.slots.len() == 1 {
                "world"
            } else {
                "worlds"
            }
        );
        theme::text_right(
            ui,
            true,
            15.0 * k,
            x + w - 24.0 * k,
            y + HEADER_H * k * 0.5 + 2.0,
            &count,
            theme::MUTED,
        );

        let modal = self.confirm.is_some() || dim;
        let (lx, ly, lw, lh) = l.list;
        if !modal {
            ui.begin_clip(l.list);
        }
        for (i, slot) in self.slots.iter().enumerate() {
            let r = self.row_rect(&l, i);
            let inside = r.1 >= ly && r.1 + r.3 <= ly + lh;
            let visible = r.1 + r.3 > ly && r.1 < ly + lh;
            if (modal && !inside) || !visible {
                continue;
            }
            let state = State {
                selected: self.selected == Some(slot.id),
                hover: self.hover == Hit::Row(i),
                pressed: self.pressed,
            };
            draw_row(ui, r, k, slot, state, self.now);
        }
        if !modal {
            ui.clear_clip();
        }
        // Scrollbar.
        let max = self.max_scroll(&l);
        if max > 0.0 {
            let track = (lx + lw - 6.0 * k, ly + 4.0, 4.0 * k, lh - 8.0);
            ui.rounded_rect(track.0, track.1, track.2, track.3, 2.0 * k, theme::WELL);
            let frac = lh / self.content_h(&l);
            let th = (track.3 * frac).max(24.0 * k);
            let ty = track.1 + (track.3 - th) * (self.scroll / max);
            ui.rounded_rect(
                track.0,
                ty,
                track.2,
                th,
                2.0 * k,
                theme::fade(theme::GOLD, 0.8),
            );
        }
        // Footer.
        let has_sel = self.selected.is_some();
        let st = |hit: Hit| State {
            selected: false,
            hover: self.hover == hit && !modal,
            pressed: self.pressed,
        };
        theme::button_tone(
            ui,
            l.load,
            k,
            Some(Icon::Play),
            "Load",
            20.0 * k,
            st(Hit::Load),
            has_sel,
            Tone::Primary,
        );
        theme::button_tone(
            ui,
            l.delete,
            k,
            Some(Icon::Warning),
            "Delete",
            20.0 * k,
            st(Hit::Delete),
            has_sel,
            Tone::Neutral,
        );
        theme::button_tone(
            ui,
            l.back,
            k,
            Some(Icon::Home),
            "Go Back",
            20.0 * k,
            st(Hit::Back),
            true,
            Tone::Neutral,
        );
        if !has_sel {
            theme::text_center(
                ui,
                false,
                14.0 * k,
                [x + w * 0.5, y + h - 20.0 * k - 46.0 * k - 14.0 * k],
                "Select a world · double-click to load it",
                theme::MUTED,
            );
        }
        if let Some(c) = &self.confirm {
            self.draw_confirm(ui, surface, c);
        }
    }

    fn draw_confirm(&self, ui: &mut UiDraw, surface: (u32, u32), c: &ConfirmDelete) {
        let k = theme::menu_k(surface);
        theme::scrim(ui, surface, 0.62);
        let (panel, confirm, cancel) = modal_layout(surface);
        let (x, y, w, _) = panel;
        theme::panel(ui, panel, k);
        theme::accent(ui, panel, k, theme::BAD);
        let cx = x + w * 0.5;
        theme::icon(ui, Icon::Warning, [cx, y + 52.0 * k], 52.0 * k);
        let lines = theme::wrap(ui, true, 21.0 * k, CONFIRM_TEXT, w - 64.0 * k);
        for (i, line) in lines.iter().enumerate() {
            theme::text_center(
                ui,
                true,
                21.0 * k,
                [cx, y + 106.0 * k + i as f32 * 27.0 * k],
                line,
                theme::INK,
            );
        }
        theme::text_center(
            ui,
            false,
            15.0 * k,
            [cx, y + 106.0 * k + lines.len() as f32 * 27.0 * k + 8.0 * k],
            &format!("Save slot {}", c.slot),
            theme::MUTED,
        );
        let st = |hit: Hit, focus: bool| State {
            selected: focus,
            hover: self.hover == hit,
            pressed: self.pressed,
        };
        theme::button_tone(
            ui,
            confirm,
            k,
            None,
            "Confirm",
            20.0 * k,
            st(Hit::Confirm, !c.on_cancel),
            true,
            Tone::Danger,
        );
        theme::button_tone(
            ui,
            cancel,
            k,
            None,
            "Cancel",
            20.0 * k,
            st(Hit::Cancel, c.on_cancel),
            true,
            Tone::Success,
        );
    }
}

fn draw_row(ui: &mut UiDraw, r: Rect, k: f32, slot: &SlotInfo, state: State, now: u64) {
    let (x, y, w, h) = r;
    let radius = 10.0 * k;
    let border = if state.selected {
        theme::GOLD
    } else if state.hover {
        theme::rgb(150, 190, 180, 0.9)
    } else {
        theme::rgb(120, 140, 140, 0.35)
    };
    ui.rounded_rect(x, y + 3.0, w, h, radius, [0.0, 0.0, 0.0, 0.28]);
    ui.rounded_rect(x, y, w, h, radius, border);
    let (top, bottom) = if state.selected {
        (theme::rgb(70, 74, 52, 0.97), theme::rgb(36, 40, 30, 0.97))
    } else if state.hover {
        (theme::rgb(50, 66, 68, 0.97), theme::rgb(28, 38, 42, 0.97))
    } else {
        (theme::rgb(32, 42, 46, 0.96), theme::rgb(20, 28, 32, 0.96))
    };
    ui.rounded_gradient(
        (x + 1.5, y + 1.5, w - 3.0, h - 3.0),
        radius - 1.5,
        top,
        bottom,
    );
    if state.selected {
        ui.rounded_rect(x + 3.0, y + h * 0.2, 4.0 * k, h * 0.6, 2.0, theme::GOLD);
    }
    let ph_h = h - 20.0 * k;
    let ph_w = ph_h * 16.0 / 9.0;
    theme::photo_placeholder(
        ui,
        (x + 14.0 * k, y + 10.0 * k, ph_w, ph_h),
        k,
        state.selected,
    );
    let tx = x + 14.0 * k + ph_w + 18.0 * k;
    theme::text_left(
        ui,
        true,
        22.0 * k,
        tx,
        y + 23.0 * k,
        &format!("Save slot {}", slot.id),
        if state.selected {
            theme::GOLD
        } else {
            theme::INK
        },
    );
    let lines = [
        ("Created", saves::format_date(slot.created_unix)),
        ("Played for", saves::format_duration(slot.playtime_seconds)),
        ("Last played", saves::format_ago(now, slot.last_played_unix)),
    ];
    let size = 15.0 * k;
    let label_w = lines
        .iter()
        .map(|(l, _)| ui.text_width(false, size, l))
        .fold(0.0, f32::max)
        + 10.0 * k;
    for (i, (label, value)) in lines.iter().enumerate() {
        let cy = y + 49.0 * k + i as f32 * 20.0 * k;
        theme::text_left(ui, false, size, tx, cy, label, theme::MUTED);
        theme::text_left(ui, true, size, tx + label_w, cy, value, theme::INK);
    }
    if state.selected {
        theme::icon(ui, Icon::Check, [x + w - 28.0 * k, y + 28.0 * k], 24.0 * k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_engine::input::InputCollector;

    const SURFACE: (u32, u32) = (1600, 900);

    fn fake(ids: &[u32]) -> Vec<SlotInfo> {
        ids.iter()
            .map(|&id| SlotInfo {
                id,
                created_unix: 1_000,
                last_played_unix: 5_000 - id as u64,
                playtime_seconds: 600,
                character: 0,
                seed: Some(7),
            })
            .collect()
    }

    fn ui(ids: &[u32]) -> LoadSavesUi {
        LoadSavesUi::with_fake_slots(false, fake(ids), 10_000)
    }

    fn click_at(at: (f32, f32)) -> InputState {
        let mut c = InputCollector::default();
        c.cursor_moved(at.0, at.1);
        c.mouse_button(MouseButton::Left, true);
        c.take_tick()
    }

    fn key(k: KeyCode) -> InputState {
        let mut c = InputCollector::default();
        c.key(k, true);
        c.take_tick()
    }

    fn row_center(u: &LoadSavesUi, i: usize) -> (f32, f32) {
        let l = layout(SURFACE);
        let r = u.row_rect(&l, i);
        (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5)
    }

    #[test]
    fn single_click_selects_double_click_loads() {
        let mut u = ui(&[1, 2, 3]);
        let at = row_center(&u, 1);
        assert_eq!(
            u.tick(&click_at(at), 0.016, SURFACE),
            LoadSavesOutcome::None
        );
        assert_eq!(u.selected(), Some(2));
        let out = u.tick(&click_at(at), 0.2, SURFACE);
        assert_eq!(
            out,
            LoadSavesOutcome::Load {
                slot: 2,
                host: false
            }
        );
    }

    #[test]
    fn slow_second_click_only_selects() {
        let mut u = ui(&[1, 2]);
        let at = row_center(&u, 0);
        u.tick(&click_at(at), 0.016, SURFACE);
        let out = u.tick(&click_at(at), DOUBLE_CLICK_SECS + 0.1, SURFACE);
        assert_eq!(out, LoadSavesOutcome::None);
        assert_eq!(u.selected(), Some(1));
    }

    #[test]
    fn clicks_on_different_rows_are_not_a_double_click() {
        let mut u = ui(&[1, 2]);
        u.tick(&click_at(row_center(&u, 0)), 0.016, SURFACE);
        let out = u.tick(&click_at(row_center(&u, 1)), 0.1, SURFACE);
        assert_eq!(out, LoadSavesOutcome::None);
        assert_eq!(u.selected(), Some(2));
    }

    #[test]
    fn enter_loads_selected_and_host_flag_is_carried() {
        let mut u = LoadSavesUi::with_fake_slots(true, fake(&[4, 5]), 10_000);
        assert_eq!(
            u.tick(&key(KeyCode::Enter), 0.016, SURFACE),
            LoadSavesOutcome::None
        );
        u.tick(&key(KeyCode::ArrowDown), 0.016, SURFACE);
        assert_eq!(u.selected(), Some(4));
        assert_eq!(
            u.tick(&key(KeyCode::Enter), 0.016, SURFACE),
            LoadSavesOutcome::Load {
                slot: 4,
                host: true
            }
        );
    }

    #[test]
    fn vanished_slot_gives_not_found_and_refreshes() {
        let mut u = ui(&[1, 2]);
        u.select(Some(2));
        u.vanish_for_test(2);
        let out = u.tick(&key(KeyCode::Enter), 0.016, SURFACE);
        assert_eq!(out, LoadSavesOutcome::Error(NOT_FOUND_MSG));
        assert_eq!(u.slot_count(), 1);
        assert_eq!(u.selected(), None);
    }

    #[test]
    fn rescan_drops_manually_deleted_slots_and_keeps_selection() {
        let mut u = ui(&[1, 2, 3]);
        u.select(Some(3));
        u.vanish_for_test(1);
        u.tick(
            &InputCollector::default().take_tick(),
            RESCAN_SECS + 0.1,
            SURFACE,
        );
        assert_eq!(u.slot_count(), 2);
        assert_eq!(u.selected(), Some(3));
    }

    #[test]
    fn delete_needs_confirmation_and_cancel_keeps_it() {
        let mut u = ui(&[1, 2]);
        u.select(Some(1));
        u.tick(&key(KeyCode::Delete), 0.016, SURFACE);
        assert!(u.confirm_open());
        // Enter on the default (Cancel) focus keeps the world.
        u.tick(&key(KeyCode::Enter), 0.016, SURFACE);
        assert!(!u.confirm_open());
        assert_eq!(u.slot_count(), 2);
        // Esc also cancels instead of leaving the panel.
        u.ask_delete();
        assert_eq!(
            u.tick(&key(KeyCode::Escape), 0.016, SURFACE),
            LoadSavesOutcome::None
        );
        assert_eq!(u.slot_count(), 2);
    }

    #[test]
    fn confirm_deletes_and_last_delete_closes_the_panel() {
        let mut u = ui(&[1, 2]);
        for (id, expect) in [(1, LoadSavesOutcome::None), (2, LoadSavesOutcome::Closed)] {
            u.select(Some(id));
            u.ask_delete();
            let (_, confirm, _) = modal_layout(SURFACE);
            let at = (confirm.0 + 4.0, confirm.1 + 4.0);
            u.tick(&InputCollector::default().take_tick(), 0.0, SURFACE);
            assert_eq!(u.tick(&click_at(at), 0.016, SURFACE), expect);
        }
        assert!(u.is_empty());
    }

    #[test]
    fn empty_list_closes_and_escape_goes_back() {
        let mut u = ui(&[]);
        assert_eq!(
            u.tick(&InputCollector::default().take_tick(), 0.016, SURFACE),
            LoadSavesOutcome::Closed
        );
        let mut u = ui(&[1]);
        assert_eq!(
            u.tick(&key(KeyCode::Escape), 0.016, SURFACE),
            LoadSavesOutcome::Back
        );
    }

    #[test]
    fn buttons_need_a_selection() {
        let mut u = ui(&[1]);
        let l = layout(SURFACE);
        let at = (l.load.0 + 5.0, l.load.1 + 5.0);
        assert_eq!(
            u.tick(&click_at(at), 0.016, SURFACE),
            LoadSavesOutcome::None
        );
        u.select(Some(1));
        assert_eq!(
            u.tick(&click_at(at), 0.016, SURFACE),
            LoadSavesOutcome::Load {
                slot: 1,
                host: false
            }
        );
        let back = (l.back.0 + 5.0, l.back.1 + 5.0);
        assert_eq!(
            u.tick(&click_at(back), 0.016, SURFACE),
            LoadSavesOutcome::Back
        );
    }
}
