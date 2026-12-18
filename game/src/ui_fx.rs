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

// --- screenshot demos (`--ui-screen farms-*`, `map-land`, `dev-locked`, `nametags`) ---------

/// Which synthetic screen to paint over the menu scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoScreen {
    FarmsVisitor,
    FarmsMine,
    FarmsInvites,
    FarmsConfirm,
    MapLand,
    DevLocked,
    Nametags,
}

/// Set once at launch by `--ui-screen`; read by [`UiDraw::encode`].
pub static DEMO: std::sync::OnceLock<DemoScreen> = std::sync::OnceLock::new();

/// Paints `screen` with demo data (called once per frame from the UI
/// renderer, on top of whatever the menu drew).
pub fn draw_demo(ui: &mut UiDraw, demo: DemoScreen, size: (u32, u32)) {
    use crate::farms_ui::{self, ConfirmKind, FarmsUi, Tab};
    let (w, h) = size;
    match demo {
        DemoScreen::FarmsVisitor => {
            let mut f = FarmsUi::new();
            f.open();
            f.type_for_shot("Sunny Hollow");
            farms_ui::draw_farms(ui, w, h, &f, &farms_ui::demo_visitor(), 0.2);
        }
        DemoScreen::FarmsMine => {
            let mut f = FarmsUi::new();
            f.open();
            f.set_status("Tobias is now a Supervisor.", true);
            farms_ui::draw_farms(ui, w, h, &f, &farms_ui::demo_leader(), 0.2);
        }
        DemoScreen::FarmsInvites => {
            let mut f = FarmsUi::new();
            f.open();
            f.set_tab(Tab::Invites);
            farms_ui::draw_farms(ui, w, h, &f, &farms_ui::demo_visitor(), 0.2);
        }
        DemoScreen::FarmsConfirm => {
            let mut f = FarmsUi::new();
            f.open();
            f.ask_for_shot(ConfirmKind::Kick("Dag".into()));
            farms_ui::draw_farms(ui, w, h, &f, &farms_ui::demo_leader(), 0.2);
        }
        DemoScreen::MapLand => draw_map_demo(ui, size),
        DemoScreen::DevLocked => {
            use crate::session::dev_menu::{self, DevAccess, DevMenu, TimeDraft};
            let clock = voxel_time::GameClock::default();
            let mut m = DevMenu {
                open: true,
                surface: size,
                header: "Day 3 · Spring · speed ×1 · host clock".into(),
                status: "Ready. Actions apply at once and are not undone.".into(),
                ..DevMenu::default()
            };
            m.set_access(DevAccess::GuestLocked);
            m.set_rows(dev_menu::time_rows(&clock, &TimeDraft::default()));
            dev_menu::draw_dev_menu(ui, size, &m);
        }
        DemoScreen::Nametags => draw_nametag_demo(ui, size),
    }
}

fn draw_map_demo(ui: &mut UiDraw, size: (u32, u32)) {
    use crate::map_ui::{self, LandInfo, MapTransform, MapView, PlayerMarker};
    let (sw, sh) = (size.0 as f32, size.1 as f32);
    let side = map_ui::SIDE_PANEL_W;
    // Stand-in for the map image.
    ui.rect(0.0, 0.0, sw - side, sh, theme::rgb(30, 52, 34, 1.0));
    let fields = [
        (0.08, 0.12, 0.26, 0.30, theme::rgb(112, 146, 66, 1.0)),
        (0.38, 0.10, 0.22, 0.26, theme::rgb(166, 140, 70, 1.0)),
        (0.62, 0.30, 0.28, 0.30, theme::rgb(92, 130, 70, 1.0)),
        (0.12, 0.52, 0.30, 0.34, theme::rgb(138, 118, 66, 1.0)),
        (0.50, 0.66, 0.24, 0.22, theme::rgb(104, 140, 76, 1.0)),
    ];
    for (i, (x, y, fw, fh, c)) in fields.into_iter().enumerate() {
        let r = (x * (sw - side), y * sh, fw * (sw - side), fh * sh);
        ui.rect(r.0, r.1, r.2, r.3, c);
        let sel = i == 2;
        theme::rounded_border(
            ui,
            r,
            2.0,
            if sel { 3.0 } else { 1.5 },
            if sel {
                theme::WHITE
            } else {
                theme::rgb(235, 178, 0, 0.9)
            },
        );
        theme::text_center(
            ui,
            true,
            24.0,
            [r.0 + r.2 * 0.5, r.1 + r.3 * 0.5],
            &format!("{}", i + 3),
            theme::rgb(255, 238, 158, 1.0),
        );
    }
    // Other players (world cubes, centre = world origin).
    let t = MapTransform {
        rect: [0.0, 0.0, sw - side, sh],
        centre: map_ui::world_to_map(0.0, 0.0),
        scale: 0.5,
        rot: 0.0,
    };
    let markers = [
        PlayerMarker {
            pos: [-900.0, 64.0, 700.0],
            yaw: 0.6,
            name: "[Hollowbrook Farm] Marta".into(),
            colour: theme::farm_colour(0),
            stale: false,
        },
        PlayerMarker {
            pos: [1100.0, 64.0, -300.0],
            yaw: 2.4,
            name: "[Riverbend Growers] Linnea".into(),
            colour: theme::farm_colour(1),
            stale: false,
        },
        PlayerMarker {
            pos: [200.0, 64.0, -1400.0],
            yaw: 4.0,
            name: "Dag".into(),
            colour: theme::farm_colour(2),
            stale: true,
        },
    ];
    map_ui::draw_player_markers(ui, &t, &markers, false);
    // Side panel.
    let px = sw - side;
    ui.rounded_gradient(
        (px, 0.0, side, sh),
        0.0,
        theme::rgb(42, 55, 60, 1.0),
        theme::rgb(20, 27, 32, 1.0),
    );
    ui.rect(px, 0.0, 3.0, sh, theme::GOLD);
    theme::icon(ui, theme::Icon::Map, [px + 40.0, 45.0], 34.0);
    ui.text(true, 30.0, px + 66.0, 28.0, "WORLD MAP", theme::GOLD);
    ui.text(
        false,
        16.0,
        px + 24.0,
        74.0,
        "42 fields · 118.40 ha of land",
        theme::INK,
    );
    let info = LandInfo {
        field: 5,
        area_ha: 3.42,
        owner: None,
        owner_colour: theme::WHITE,
        mine: false,
        permanent: false,
        price_pence: 8_208_000,
        sell_pence: 0,
        can_buy: true,
        can_sell: false,
        reason: None,
    };
    let mut view = MapView::default();
    view.selected = 5;
    map_ui::draw_land_card(ui, size, Some(&info), &view);
    // Minimap (bottom right of the map area) and compass.
    let mut mt = map_ui::minimap_transform(size, [0.0, 64.0, 0.0], 0.0);
    mt.rect[0] = 30.0;
    let rc = mt.rect_centre();
    let r = mt.rect[2] * 0.5;
    ui.arc(
        rc,
        0.0,
        r,
        0.0,
        std::f32::consts::TAU,
        64,
        theme::rgb(40, 66, 44, 1.0),
    );
    ui.arc(
        rc,
        r - 4.0,
        r,
        0.0,
        std::f32::consts::TAU,
        64,
        theme::rgb(190, 158, 92, 1.0),
    );
    let mini = [
        PlayerMarker {
            pos: [60.0, 64.0, 90.0],
            yaw: 1.0,
            name: "Marta".into(),
            colour: theme::farm_colour(0),
            stale: false,
        },
        PlayerMarker {
            pos: [-1200.0, 64.0, -900.0],
            yaw: 3.0,
            name: "Dag".into(),
            colour: theme::farm_colour(2),
            stale: true,
        },
    ];
    let mt = MapTransform { scale: 0.35, ..mt };
    map_ui::draw_player_markers(ui, &mt, &mini, true);
    theme::text_center(
        ui,
        true,
        14.0,
        [rc[0], mt.rect[1] - 14.0],
        "Plot 5 · 3.42 ha",
        theme::GOLD,
    );
    crate::hud::draw_compass(ui, size, 0.35, &[]);
    crate::hud::draw_compass_players(ui, size, 0.35, [0.0, 64.0, 0.0], &mini_compass());
}

fn mini_compass() -> Vec<crate::map_ui::PlayerMarker> {
    use crate::map_ui::PlayerMarker;
    vec![
        PlayerMarker {
            pos: [900.0, 64.0, 2600.0],
            yaw: 0.0,
            name: "Marta".into(),
            colour: theme::farm_colour(0),
            stale: false,
        },
        PlayerMarker {
            pos: [-2500.0, 64.0, 1400.0],
            yaw: 0.0,
            name: "Linnea".into(),
            colour: theme::farm_colour(1),
            stale: false,
        },
        PlayerMarker {
            pos: [4000.0, 64.0, -2000.0],
            yaw: 0.0,
            name: "Dag".into(),
            colour: theme::farm_colour(2),
            stale: true,
        },
    ]
}

fn draw_nametag_demo(ui: &mut UiDraw, size: (u32, u32)) {
    use crate::nametags::{NameTag, draw_name_tags};
    use voxel_march::CameraSnapshot;
    let (sw, sh) = (size.0 as f32, size.1 as f32);
    // Synthetic scene: dusk sky and a field below the horizon.
    ui.rounded_gradient(
        (0.0, 0.0, sw, sh * 0.52),
        0.0,
        theme::rgb(70, 110, 170, 1.0),
        theme::rgb(240, 190, 130, 1.0),
    );
    ui.rounded_gradient(
        (0.0, sh * 0.52, sw, sh * 0.48),
        0.0,
        theme::rgb(96, 130, 60, 1.0),
        theme::rgb(38, 62, 30, 1.0),
    );
    let cam = CameraSnapshot::new([0.0, 64.0, 0.0], 0.0, 0.0);
    let fov = 70.0f32;
    let m = 1.0 / voxel_bricks::VOXEL_SIZE_M;
    let people: [(f32, f32, &str); 6] = [
        (-6.0, 14.0, "[Hollowbrook Farm] Marta"),
        (3.0, 9.0, "Tobias"),
        (11.0, 30.0, "[Riverbend Growers] Linnea"),
        (-14.0, 55.0, "Old Tom"),
        (20.0, 110.0, "[Sunny Acres] Fenna"),
        (-3.0, 240.0, "Dag"),
    ];
    let mut tags = Vec::new();
    for (x, z, name) in people {
        let head = [x * m, 64.0 + 1.85 * m, z * m];
        let feet = [x * m, 64.0 - 1.6 * m + 0.0, z * m];
        let a = crate::nametags::project(&cam, fov.to_radians(), size, head, 0.0);
        let b = crate::nametags::project(&cam, fov.to_radians(), size, feet, 0.0);
        if let (Some(a), Some(b)) = (a, b) {
            let bw = (b.y - a.y) * 0.32;
            ui.rounded_rect(
                a.x - bw * 0.5,
                a.y,
                bw,
                b.y - a.y,
                bw * 0.3,
                [0.12, 0.10, 0.10, 0.9],
            );
        }
        tags.push(NameTag {
            head: [x * m, 64.0 + 2.0 * m, z * m],
            text: name.into(),
        });
    }
    draw_name_tags(ui, size, &cam, fov, &tags, 300.0 * m);
}
