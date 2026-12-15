//! Time-based HUD effects, owned by the renderer: the money count-up with
//! floating +£ / −£, toast notifications and the quest bar easing.
//! It only watches the snapshot, so game logic does not know about it.

use voxel_quest::{QuestId, QuestView};

use crate::profile::format_money;
use crate::theme::{self, Icon};
use crate::ui_draw::UiDraw;

const FLOAT_SECONDS: f32 = 1.8;
const TOAST_SECONDS: f32 = 3.0;
const MAX_TOASTS: usize = 3;
const MAX_FLOATERS: usize = 4;

/// A finished quest ticks its box, is struck out, then fades (seconds).
pub const QUEST_TICK: f32 = 0.4;
pub const QUEST_STRIKE: f32 = 0.5;
pub const QUEST_HOLD: f32 = 0.45;
pub const QUEST_FADE: f32 = 0.45;
const QUEST_OUT: f32 = QUEST_TICK + QUEST_STRIKE + QUEST_HOLD + QUEST_FADE;
/// The next quest fades in.
const QUEST_IN: f32 = 0.35;

/// The quest on the HUD card, which lags the active one while it is being
/// ticked off.
#[derive(Debug, Clone)]
pub struct QuestCard {
    pub view: QuestView,
    /// Seconds since it was completed; `None` while still open.
    pub done: Option<f32>,
    /// Seconds since the card appeared.
    age: f32,
}

impl QuestCard {
    fn new(view: QuestView, age: f32) -> Self {
        Self {
            view,
            done: None,
            age,
        }
    }

    pub fn opacity(&self) -> f32 {
        let fade_in = (self.age / QUEST_IN).min(1.0);
        let fade_out = self
            .done
            .map_or(1.0, |t| ((QUEST_OUT - t) / QUEST_FADE).clamp(0.0, 1.0));
        fade_in * fade_out
    }
}

struct Floater {
    pence: i64,
    age: f32,
}

struct Toast {
    text: String,
    age: f32,
}

#[derive(Default)]
pub struct UiFx {
    money: Option<i64>,
    shown_pence: f64,
    floaters: Vec<Floater>,
    toasts: Vec<Toast>,
    /// Last machinery notice seen: text and seconds left.
    notice: Option<(String, f32)>,
    shop_status: String,
    quest: Option<QuestId>,
    quest_bar: f32,
    quest_card: Option<QuestCard>,
    time: f32,
}

/// Share of the remaining gap closed in `dt` seconds.
fn ease(dt: f32, rate: f32) -> f32 {
    1.0 - (-dt * rate).exp()
}

fn toast_icon(text: &str) -> Icon {
    if ["Not enough", "Unpaid", "Pay your", "Empty the", "Slow down"]
        .iter()
        .any(|s| text.contains(s))
    {
        Icon::Warning
    } else if text.contains('£') {
        Icon::Coin
    } else if text.contains("Done:") {
        Icon::Check
    } else if text.contains("Chapter") || text.contains("Expansion") {
        Icon::Flag
    } else {
        Icon::Info
    }
}

impl UiFx {
    /// Forgets everything (leaving play).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Advances by `dt` real seconds and picks up what changed.
    pub fn update(
        &mut self,
        dt: f32,
        money_pence: i64,
        notice: Option<&(String, f32)>,
        shop_status: &str,
        quest: &QuestView,
    ) {
        let dt = dt.clamp(0.0, 0.1);
        self.time += dt;

        match self.money {
            None => self.shown_pence = money_pence as f64,
            Some(before) if before != money_pence => {
                self.floaters.push(Floater {
                    pence: money_pence - before,
                    age: 0.0,
                });
                if self.floaters.len() > MAX_FLOATERS {
                    self.floaters.remove(0);
                }
            }
            Some(_) => {}
        }
        self.money = Some(money_pence);
        let gap = money_pence as f64 - self.shown_pence;
        if gap.abs() < 50.0 {
            self.shown_pence = money_pence as f64;
        } else {
            self.shown_pence += gap * f64::from(ease(dt, 6.0));
        }

        for f in &mut self.floaters {
            f.age += dt;
        }
        self.floaters.retain(|f| f.age < FLOAT_SECONDS);
        for t in &mut self.toasts {
            t.age += dt;
        }
        self.toasts.retain(|t| t.age < TOAST_SECONDS);

        if let Some((text, left)) = notice {
            let new = self
                .notice
                .as_ref()
                .is_none_or(|(last, before)| last != text || *left > before + 0.05);
            if new {
                self.toast(text);
            }
        }
        self.notice = notice.cloned();

        // Shop confirmations and refusals.
        if self.shop_status != shop_status {
            self.shop_status = shop_status.to_string();
            let outcome = [
                "Bought ",
                "Leased ",
                "Returned ",
                "Not enough",
                "Pay your",
                "Empty the",
                "You already",
            ];
            if outcome.iter().any(|s| shop_status.starts_with(s)) {
                self.toast(shop_status);
            }
        }

        if self.quest != Some(quest.id) {
            self.quest = Some(quest.id);
            self.quest_bar = 0.0;
        }
        self.quest_bar += (quest.progress.clamp(0.0, 1.0) - self.quest_bar) * ease(dt, 5.0);
    }

    /// Moves the HUD quest card on. `visible` is whether the card can be seen:
    /// the tick-off waits until the player can watch it.
    pub fn update_quest_card(&mut self, dt: f32, quest: &QuestView, visible: bool) {
        let dt = if visible { dt.clamp(0.0, 0.1) } else { 0.0 };
        let Some(card) = &mut self.quest_card else {
            self.quest_card = Some(QuestCard::new(quest.clone(), QUEST_IN));
            return;
        };
        card.age += dt;
        if let Some(t) = &mut card.done {
            *t += dt;
            if *t >= QUEST_OUT {
                *card = QuestCard::new(quest.clone(), 0.0);
            }
        } else if card.view.id == quest.id {
            card.view = quest.clone();
        } else if quest.id as usize > card.view.id as usize {
            card.done = Some(0.0);
            card.view.progress = 1.0;
            if !card.view.label.is_empty() {
                card.view.label = "Done".into();
            }
        } else {
            // Another save or a new game: no ceremony.
            *card = QuestCard::new(quest.clone(), QUEST_IN);
        }
    }

    pub fn quest_card(&self) -> Option<&QuestCard> {
        self.quest_card.as_ref()
    }

    fn toast(&mut self, text: &str) {
        self.toasts.retain(|t| t.text != text);
        self.toasts.push(Toast {
            text: text.to_string(),
            age: 0.0,
        });
        if self.toasts.len() > MAX_TOASTS {
            self.toasts.remove(0);
        }
    }

    /// Wallet value to show while it counts towards the real one.
    pub fn money_shown(&self) -> i64 {
        self.shown_pence.round() as i64
    }

    pub fn quest_bar(&self) -> f32 {
        self.quest_bar
    }

    pub fn time(&self) -> f32 {
        self.time
    }

    /// Wallet changes drifting up beside the money panel, or the newest one
    /// beside the balance of an open shop (`board`).
    pub fn draw_floaters(&self, ui: &mut UiDraw, screen: (u32, u32), board: Option<theme::Rect>) {
        let k = theme::scale(screen);
        let (left, base, count) = match board {
            Some((x, y, w, _)) => (x + w - 170.0, y + 82.0, 1),
            None => {
                let (x, y, w, h) = crate::hud::identity_rect(screen);
                (x + w + 10.0 * k, y + h * 0.5, MAX_FLOATERS)
            }
        };
        let size = 20.0 * k;
        for (i, f) in self.floaters.iter().rev().take(count).enumerate() {
            let t = f.age / FLOAT_SECONDS;
            let alpha = ((1.0 - t) * 3.0).min(1.0);
            let (sign, color) = if f.pence >= 0 {
                ("+", theme::GOOD)
            } else {
                ("−", theme::BAD)
            };
            let text = format!("{sign}{}", format_money(f.pence.saturating_abs()));
            let tw = ui.text_width(true, size, &text);
            let cy = base - t * 8.0 * k + i as f32 * 36.0 * k;
            ui.set_opacity(alpha);
            ui.rounded_rect(
                left,
                cy - 13.0 * k,
                tw + 20.0 * k,
                26.0 * k,
                13.0 * k,
                theme::WELL,
            );
            theme::text_left(ui, true, size, left + 10.0 * k, cy, &text, color);
            ui.set_opacity(1.0);
        }
    }

    /// Stacked notices under the compass. With a window open over play,
    /// only the newest, along the bottom edge.
    pub fn draw_toasts(&self, ui: &mut UiDraw, screen: (u32, u32), window_open: bool) {
        let k = theme::scale(screen);
        let size = 16.0 * k;
        let line = 21.0 * k;
        let icon = 24.0 * k;
        let pad = 12.0 * k;
        // Stay clear of the quest panel on narrow windows.
        let max_w = (screen.0 as f32 - 740.0 * k).clamp(260.0 * k, 560.0 * k);
        let mut y = 62.0 * k;
        let skip = if window_open {
            self.toasts.len().saturating_sub(1)
        } else {
            0
        };
        for t in self.toasts.iter().skip(skip) {
            let slide = (t.age / 0.22).min(1.0);
            let alpha = slide.min((TOAST_SECONDS - t.age) / 0.5);
            let rows = theme::wrap(ui, true, size, &t.text, max_w - icon - pad * 3.0);
            let text_w = rows
                .iter()
                .map(|r| ui.text_width(true, size, r))
                .fold(0.0, f32::max);
            let w = text_w + icon + pad * 3.0;
            let h = line * rows.len().max(1) as f32 + pad * 1.4;
            let x = (screen.0 as f32 - w) * 0.5;
            if window_open {
                y = screen.1 as f32 - h - 8.0 * k;
            }
            let at = y - (1.0 - slide) * 14.0 * k;
            ui.set_opacity(alpha);
            theme::card(ui, (x, at, w, h), k);
            theme::icon(
                ui,
                toast_icon(&t.text),
                [x + pad + icon * 0.5, at + h * 0.5],
                icon,
            );
            for (i, r) in rows.iter().enumerate() {
                let cy = at + pad * 0.7 + line * (i as f32 + 0.5);
                theme::text_left(ui, true, size, x + pad * 2.0 + icon, cy, r, theme::INK);
            }
            ui.set_opacity(1.0);
            y += h + 8.0 * k;
        }
    }
}
