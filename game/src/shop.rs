//! Roadside shop buy screens: seeds and fertilizer, tractors, attachments.
//!
//! Walk up to a shop door and press F. The notice-board catalog matches the
//! menus. Choosing Buy asks for a confirm before the wallet is spent, so a
//! misclick does not purchase. Prices are placeholders until a balance pass.

use std::fs;

use serde::{Deserialize, Serialize};
use voxel_engine::app::StepContext;
use voxel_engine::input::{KeyCode, MouseButton};
use voxel_field::CropKind;
use voxel_vehicle::{ImplementKind, TractorKind};
use voxel_walkable_map::{ShopStand, shop_stand, shop_stands};

use crate::machinery::Machinery;
use crate::profile::{self, format_money};
use crate::settings::{BindAction, ControlBinds};
use crate::ui_draw::UiDraw;

/// How close the player must stand to a shop door (cubes, ≈ 7 m).
pub const SHOP_REACH: f32 = 280.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopKind {
    Seeds,
    Tractors,
    Attachments,
}

impl ShopKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Seeds => "seeds",
            Self::Tractors => "tractors",
            Self::Attachments => "attachments",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        match id {
            "seeds" | "shop-seeds" => Some(Self::Seeds),
            "tractors" | "shop-tractors" => Some(Self::Tractors),
            "attachments" | "shop-attachments" => Some(Self::Attachments),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Seeds => "Seeds and fertilizer",
            Self::Tractors => "Tractor shop",
            Self::Attachments => "Attachment shop",
        }
    }

    pub fn prompt(self) -> &'static str {
        match self {
            Self::Seeds => "Press F to buy seeds and fertilizer",
            Self::Tractors => "Press F to buy a tractor",
            Self::Attachments => "Press F to buy an attachment",
        }
    }

    pub fn stand(self) -> ShopStand {
        shop_stand(self.id()).expect("shop stands cover every shop")
    }

    pub fn items(self) -> &'static [ShopItem] {
        match self {
            Self::Seeds => SEED_ITEMS,
            Self::Tractors => TRACTOR_ITEMS,
            Self::Attachments => ATTACH_ITEMS,
        }
    }
}

/// One catalog row. Prices are pence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShopItem {
    pub name: &'static str,
    pub detail: &'static str,
    pub price_pence: i64,
    pub grant: Grant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grant {
    Seed(CropKind),
    Fertilizer,
    Tractor(TractorKind),
    Attachment(ImplementKind),
}

const SEED_ITEMS: &[ShopItem] = &[
    ShopItem {
        name: "Wheat seed",
        detail: "One bag for the seed drill",
        price_pence: 4_500,
        grant: Grant::Seed(CropKind::Wheat),
    },
    ShopItem {
        name: "Carrot seed",
        detail: "One bag for the seed drill",
        price_pence: 5_500,
        grant: Grant::Seed(CropKind::Carrot),
    },
    ShopItem {
        name: "Potato seed",
        detail: "One bag for the seed drill",
        price_pence: 5_000,
        grant: Grant::Seed(CropKind::Potato),
    },
    ShopItem {
        name: "Grass seed",
        detail: "One bag for hay grass",
        price_pence: 4_000,
        grant: Grant::Seed(CropKind::Hay),
    },
    ShopItem {
        name: "Sugarcane seed",
        detail: "One bag for the seed drill",
        price_pence: 6_000,
        grant: Grant::Seed(CropKind::Sugarcane),
    },
    ShopItem {
        name: "Sunflower seed",
        detail: "One bag for the seed drill",
        price_pence: 5_800,
        grant: Grant::Seed(CropKind::Sunflower),
    },
    ShopItem {
        name: "Fertilizer bag",
        detail: "Granules for one sprayer pass",
        price_pence: 3_500,
        grant: Grant::Fertilizer,
    },
];

const TRACTOR_ITEMS: &[ShopItem] = &[
    ShopItem {
        name: "Mid tractor",
        detail: "The farm's current tractor look",
        price_pence: 1_200_000,
        grant: Grant::Tractor(TractorKind::Mid),
    },
    ShopItem {
        name: "Utility tractor",
        detail: "Compact yard tractor, same paint",
        price_pence: 850_000,
        grant: Grant::Tractor(TractorKind::Utility),
    },
    ShopItem {
        name: "Mower tractor",
        detail: "Front three-point for the grass mower",
        price_pence: 920_000,
        grant: Grant::Tractor(TractorKind::Mower),
    },
    ShopItem {
        name: "Field tractor",
        detail: "Longer field tractor, same family",
        price_pence: 2_200_000,
        grant: Grant::Tractor(TractorKind::Field),
    },
];

const ATTACH_ITEMS: &[ShopItem] = &[
    ShopItem {
        name: "Plough",
        detail: "6-furrow, 4.0 m",
        price_pence: 180_000,
        grant: Grant::Attachment(ImplementKind::Plough),
    },
    ShopItem {
        name: "Seed drill",
        detail: "4.0 m trailed drill",
        price_pence: 240_000,
        grant: Grant::Attachment(ImplementKind::Seeder),
    },
    ShopItem {
        name: "Fertilizer sprayer",
        detail: "8.0 m boom",
        price_pence: 210_000,
        grant: Grant::Attachment(ImplementKind::Sprayer),
    },
    ShopItem {
        name: "Front mower",
        detail: "2.2 m front hitch",
        price_pence: 160_000,
        grant: Grant::Attachment(ImplementKind::FrontMower),
    },
    ShopItem {
        name: "Grass collector",
        detail: "800 L hopper",
        price_pence: 220_000,
        grant: Grant::Attachment(ImplementKind::GrassCollector),
    },
    ShopItem {
        name: "Grass trailer",
        detail: "3 500 L",
        price_pence: 190_000,
        grant: Grant::Attachment(ImplementKind::GrassTrailer),
    },
];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Inventory {
    #[serde(default)]
    pub seeds: [u32; 6],
    #[serde(default)]
    pub fertilizer_bags: u32,
    #[serde(default)]
    pub tractors: Vec<String>,
    #[serde(default)]
    pub attachments: Vec<String>,
}

impl Inventory {
    pub fn load() -> Self {
        let path = profile::save_dir().join("inventory.json");
        let mut inv: Inventory = fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        if !inv.tractors.iter().any(|id| id == TractorKind::Mid.id()) {
            inv.tractors.push(TractorKind::Mid.id().into());
        }
        inv
    }

    pub fn save(&self) {
        let path = profile::save_dir().join("inventory.json");
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(body) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, body);
        }
    }

    pub fn owned_count(&self, item: &ShopItem) -> u32 {
        match item.grant {
            Grant::Seed(crop) => self.seeds[seed_slot(crop)],
            Grant::Fertilizer => self.fertilizer_bags,
            Grant::Tractor(kind) => {
                self.tractors.iter().filter(|id| *id == kind.id()).count() as u32
            }
            Grant::Attachment(kind) => self
                .attachments
                .iter()
                .filter(|id| id.as_str() == implement_id(kind))
                .count() as u32,
        }
    }

    fn grant(&mut self, item: &ShopItem) {
        match item.grant {
            Grant::Seed(crop) => self.seeds[seed_slot(crop)] += 1,
            Grant::Fertilizer => self.fertilizer_bags += 1,
            Grant::Tractor(kind) => self.tractors.push(kind.id().into()),
            Grant::Attachment(kind) => self.attachments.push(implement_id(kind).into()),
        }
    }
}

fn seed_slot(crop: CropKind) -> usize {
    CropKind::SEEDS.iter().position(|&c| c == crop).unwrap_or(0)
}

fn implement_id(kind: ImplementKind) -> &'static str {
    match kind {
        ImplementKind::Plough => "plough",
        ImplementKind::Seeder => "seeder",
        ImplementKind::Sprayer => "sprayer",
        ImplementKind::FrontMower => "front_mower",
        ImplementKind::GrassCollector => "grass_collector",
        ImplementKind::GrassTrailer => "grass_trailer",
    }
}

/// Forced shop screen for `--ui-screen shop-seeds` captures.
pub static SHOP_SHOT: std::sync::OnceLock<ShopKind> = std::sync::OnceLock::new();

/// PPM path for a shop buy-screen capture. Requested only after play has started.
pub static SHOP_CAPTURE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

#[derive(Debug, Clone)]
pub struct ShopUi {
    pub open: Option<ShopKind>,
    pub selected: usize,
    pub hover: Option<usize>,
    pub pressed: bool,
    /// Catalog index waiting for Confirm. A misclick stops here.
    pub confirm: Option<usize>,
    pub status: String,
    pub inventory: Inventory,
    pub surface: (u32, u32),
}

impl Default for ShopUi {
    fn default() -> Self {
        Self {
            open: None,
            selected: 0,
            hover: None,
            pressed: false,
            confirm: None,
            status: String::new(),
            inventory: Inventory::load(),
            surface: (1920, 1080),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopTick {
    None,
    Closed,
    Bought,
}

impl ShopUi {
    pub fn nearby(feet: [f32; 3]) -> Option<ShopKind> {
        let mut best: Option<(f32, ShopKind)> = None;
        for stand in shop_stands() {
            let dx = feet[0] - stand.feet[0];
            let dz = feet[2] - stand.feet[2];
            let d = (dx * dx + dz * dz).sqrt();
            if d <= SHOP_REACH {
                let kind = ShopKind::parse(stand.id)?;
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, kind));
                }
            }
        }
        best.map(|b| b.1)
    }

    pub fn open_shop(&mut self, kind: ShopKind) {
        self.open = Some(kind);
        self.selected = 0;
        self.hover = None;
        self.confirm = None;
        self.status = "Choose an item, then confirm the purchase".into();
        log::info!("opened {}", kind.title());
    }

    pub fn close(&mut self) {
        self.open = None;
        self.confirm = None;
        self.hover = None;
    }

    /// Spends the wallet for `index` after confirm. Returns the new balance.
    pub fn confirm_purchase(&mut self, money_pence: i64) -> (i64, Option<Grant>) {
        let Some(kind) = self.open else {
            return (money_pence, None);
        };
        let Some(index) = self.confirm else {
            self.status = "Select an item first".into();
            return (money_pence, None);
        };
        let item = kind.items()[index];
        if money_pence < item.price_pence {
            self.status = format!(
                "Not enough money for {} ({})",
                item.name,
                format_money(item.price_pence)
            );
            self.confirm = None;
            return (money_pence, None);
        }
        let Some(next) = profile::try_spend(item.price_pence) else {
            self.status = "Could not spend that amount".into();
            self.confirm = None;
            return (money_pence, None);
        };
        self.inventory.grant(&item);
        self.inventory.save();
        self.status = format!(
            "Bought {} for {}",
            item.name,
            format_money(item.price_pence)
        );
        self.confirm = None;
        log::info!("{}", self.status);
        (next, Some(item.grant))
    }

    pub fn tick(
        &mut self,
        step: &StepContext<'_>,
        binds: &ControlBinds,
        money_pence: i64,
        machinery: &mut Machinery,
    ) -> (ShopTick, i64) {
        if self.open.is_none() {
            return (ShopTick::None, money_pence);
        }
        self.pressed = step.input.mouse_button_down(MouseButton::Left);
        let items = self.open.unwrap().items();
        let n = items.len();
        if step.input.key_pressed(binds.key(BindAction::MenuUp))
            || step.input.key_pressed(binds.key(BindAction::MenuUpAlt))
        {
            self.selected = (self.selected + n - 1) % n;
        }
        if step.input.key_pressed(binds.key(BindAction::MenuDown))
            || step.input.key_pressed(binds.key(BindAction::MenuDownAlt))
        {
            self.selected = (self.selected + 1) % n;
        }
        self.hover = step
            .input
            .cursor_position()
            .and_then(|(x, y)| hit_item(self.surface, n, x, y));
        if let Some(i) = self.hover {
            self.selected = i;
        }
        let esc = step.input.key_pressed(binds.key(BindAction::Pause))
            || step.input.key_pressed(KeyCode::Escape);
        if esc {
            if self.confirm.is_some() {
                self.confirm = None;
                self.status = "Purchase cancelled".into();
                return (ShopTick::None, money_pence);
            }
            self.close();
            return (ShopTick::Closed, money_pence);
        }
        let activate = step.input.key_pressed(binds.key(BindAction::Confirm))
            || (self.hover.is_some() && step.input.mouse_button_pressed(MouseButton::Left));
        if self.confirm.is_some() {
            if let Some((x, y)) = step.input.cursor_position() {
                if step.input.mouse_button_pressed(MouseButton::Left) {
                    match hit_confirm(self.surface, x, y) {
                        Some(true) => {
                            let (next, grant) = self.confirm_purchase(money_pence);
                            if let Some(g) = grant {
                                apply_grant(machinery, g);
                                return (ShopTick::Bought, next);
                            }
                            return (ShopTick::None, next);
                        }
                        Some(false) => {
                            self.confirm = None;
                            self.status = "Purchase cancelled".into();
                        }
                        None => {}
                    }
                }
            }
            if step.input.key_pressed(binds.key(BindAction::Confirm)) {
                let (next, grant) = self.confirm_purchase(money_pence);
                if let Some(g) = grant {
                    apply_grant(machinery, g);
                    return (ShopTick::Bought, next);
                }
                return (ShopTick::None, next);
            }
            return (ShopTick::None, money_pence);
        }
        if activate {
            let item = items[self.selected.min(n - 1)];
            self.confirm = Some(self.selected);
            self.status = format!("Buy {} for {}?", item.name, format_money(item.price_pence));
        }
        (ShopTick::None, money_pence)
    }
}

fn apply_grant(machinery: &mut Machinery, grant: Grant) {
    match grant {
        Grant::Seed(_) | Grant::Fertilizer => {}
        Grant::Tractor(kind) => machinery.park_bought_tractor(kind),
        Grant::Attachment(kind) => machinery.park_bought_implement(kind),
    }
}

pub fn board_box(screen: (u32, u32)) -> (f32, f32, f32, f32) {
    let w = (screen.0 as f32 * 0.46).clamp(520.0, 760.0);
    let h = (screen.1 as f32 * 0.78).clamp(460.0, 760.0);
    let x = (screen.0 as f32 - w) * 0.5;
    let y = (screen.1 as f32 - h) * 0.5;
    (x, y, w, h)
}

fn item_row_y(board_y: f32, i: usize) -> f32 {
    board_y + 118.0 + i as f32 * 36.0
}

fn hit_item(screen: (u32, u32), n: usize, x: f32, y: f32) -> Option<usize> {
    let (bx, by, bw, bh) = board_box(screen);
    if x < bx + 28.0 || x > bx + bw - 28.0 {
        return None;
    }
    let _ = bh;
    for i in 0..n {
        let iy = item_row_y(by, i);
        if y >= iy - 6.0 && y <= iy + 28.0 {
            return Some(i);
        }
    }
    None
}

type Rect = (f32, f32, f32, f32);

fn confirm_buttons(screen: (u32, u32)) -> (Rect, Rect) {
    let (x, y, w, h) = board_box(screen);
    let bw = 150.0;
    let bh = 36.0;
    let by = y + h - 78.0;
    let buy = (x + w * 0.5 - bw - 12.0, by, bw, bh);
    let cancel = (x + w * 0.5 + 12.0, by, bw, bh);
    (buy, cancel)
}

fn hit_confirm(screen: (u32, u32), x: f32, y: f32) -> Option<bool> {
    let (buy, cancel) = confirm_buttons(screen);
    let inside = |r: Rect| x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3;
    if inside(buy) {
        Some(true)
    } else if inside(cancel) {
        Some(false)
    } else {
        None
    }
}

fn item_color(selected: bool, hover: bool, pressed: bool) -> [f32; 4] {
    if pressed && (selected || hover) {
        [0.72, 0.48, 0.18, 1.0]
    } else if hover || selected {
        [0.99, 0.88, 0.42, 1.0]
    } else {
        [0.96, 0.90, 0.74, 1.0]
    }
}

/// Seed calendar strip colours (FS-style "calendar" row per seed).
const STRIP_SOW: [f32; 4] = [0.36, 0.74, 0.30, 1.0];
const STRIP_LATE: [f32; 4] = [0.62, 0.80, 0.46, 0.85];
const STRIP_HARVEST: [f32; 4] = [0.95, 0.72, 0.20, 1.0];
const STRIP_EMPTY: [f32; 4] = [0.30, 0.20, 0.12, 0.55];
const STRIP_NOW: [f32; 4] = [0.99, 0.95, 0.80, 1.0];

/// One month cell of the strip: (sow colour, harvest colour).
pub fn strip_cell(crop: CropKind, month: u8) -> ([f32; 4], [f32; 4]) {
    let cal = voxel_field::calendar(crop);
    let sow = if cal.is_best_sow(month) {
        STRIP_SOW
    } else if cal.is_late_sow(month) {
        STRIP_LATE
    } else {
        STRIP_EMPTY
    };
    let harvest = if cal.is_harvest(month) {
        STRIP_HARVEST
    } else {
        STRIP_EMPTY
    };
    (sow, harvest)
}

/// Whether `crop` may be sown in `month` (best or late window).
pub fn can_sow(crop: CropKind, month: u8) -> bool {
    voxel_field::calendar(crop).sow_factor(month).is_some()
}

/// 12-month strip: top half sowing (green, pale = late with lower yield),
/// bottom half harvest (gold); the current month is framed.
#[allow(clippy::too_many_arguments)]
fn draw_strip(ui: &mut UiDraw, x: f32, y: f32, cell: f32, h: f32, crop: CropKind, now: u8) {
    for m in 1..=12u8 {
        let cx = x + (m - 1) as f32 * cell;
        let (sow, harvest) = strip_cell(crop, m);
        if m == now {
            ui.rect(cx - 1.0, y - 2.0, cell, h + 4.0, STRIP_NOW);
        }
        ui.rect(cx, y, cell - 2.0, h * 0.5 - 1.0, sow);
        ui.rect(cx, y + h * 0.5, cell - 2.0, h * 0.5, harvest);
    }
}

pub fn draw_shop(ui: &mut UiDraw, screen: (u32, u32), shop: &ShopUi, money_pence: i64, month: u8) {
    let Some(kind) = shop.open else {
        return;
    };
    ui.rect(
        0.0,
        0.0,
        screen.0 as f32,
        screen.1 as f32,
        [0.04, 0.03, 0.02, 0.30],
    );
    let (x, y, w, h) = board_box(screen);
    ui.notice_board(x, y, w, h);
    ui.text(
        true,
        28.0,
        x + 32.0,
        y + 32.0,
        kind.title(),
        [0.99, 0.90, 0.55, 1.0],
    );
    let wallet = format!("Balance  {}", format_money(money_pence));
    ui.text(
        false,
        16.0,
        x + 32.0,
        y + 70.0,
        &wallet,
        [0.99, 0.78, 0.28, 1.0],
    );
    let items = kind.items();
    for (i, item) in items.iter().enumerate() {
        let hover = shop.hover == Some(i) || shop.selected == i;
        let color = item_color(shop.selected == i, shop.hover == Some(i), shop.pressed);
        let iy = item_row_y(y, i);
        if hover {
            ui.rect(x + 28.0, iy - 6.0, w - 56.0, 32.0, [0.22, 0.12, 0.06, 0.45]);
        }
        ui.text(hover, 18.0, x + 36.0, iy, item.name, color);
        let price = format_money(item.price_pence);
        let pw = ui.text_width(false, 16.0, &price);
        ui.text(
            false,
            16.0,
            x + w - 36.0 - pw,
            iy + 1.0,
            &price,
            [0.99, 0.78, 0.28, 1.0],
        );
        let owned = shop.inventory.owned_count(item);
        if let Grant::Seed(crop) = item.grant {
            // Month strip + "sow now" between the name and the price.
            let left = x + 196.0;
            let room = (w - 196.0 - 36.0 - pw - 86.0).max(96.0);
            let cell = (room / 12.0).clamp(8.0, 16.0);
            draw_strip(ui, left, iy + 2.0, cell, 16.0, crop, month);
            let (tag, tag_color) = if can_sow(crop, month) {
                ("Sow now", STRIP_SOW)
            } else {
                ("Not now", [0.70, 0.60, 0.48, 1.0])
            };
            ui.text(
                false,
                13.0,
                left + cell * 12.0 + 8.0,
                iy + 3.0,
                tag,
                tag_color,
            );
            if owned > 0 {
                let tag = format!("x{owned}");
                let tw = ui.text_width(false, 13.0, &tag);
                ui.text(
                    false,
                    13.0,
                    x + 188.0 - tw,
                    iy + 3.0,
                    &tag,
                    [0.86, 0.74, 0.52, 1.0],
                );
            }
            continue;
        }
        if owned > 0 {
            let tag = format!("Owned {owned}");
            ui.text(
                false,
                13.0,
                x + 220.0,
                iy + 3.0,
                &tag,
                [0.86, 0.74, 0.52, 1.0],
            );
        }
    }
    if kind == ShopKind::Seeds {
        let ly = item_row_y(y, items.len()) + 2.0;
        let legend = format!(
            "Calendar Jan–Dec: green = sow (pale: late, lower yield), gold = harvest. Now: {}",
            voxel_time::month_short_name(month)
        );
        ui.text(false, 13.0, x + 36.0, ly, &legend, [0.86, 0.74, 0.52, 1.0]);
    }
    let status = if shop.status.is_empty() {
        "Enter or click to buy · Escape closes"
    } else {
        shop.status.as_str()
    };
    ui.text(
        false,
        15.0,
        x + 32.0,
        y + h - 108.0,
        status,
        [0.86, 0.74, 0.52, 1.0],
    );
    if shop.confirm.is_some() {
        let (buy, cancel) = confirm_buttons(screen);
        ui.rect(buy.0, buy.1, buy.2, buy.3, [0.22, 0.12, 0.06, 0.70]);
        ui.rect(
            cancel.0,
            cancel.1,
            cancel.2,
            cancel.3,
            [0.22, 0.12, 0.06, 0.55],
        );
        let buy_l = "Confirm";
        let can_l = "Cancel";
        let btw = ui.text_width(true, 18.0, buy_l);
        let ctw = ui.text_width(true, 18.0, can_l);
        ui.text(
            true,
            18.0,
            buy.0 + (buy.2 - btw) * 0.5,
            buy.1 + 8.0,
            buy_l,
            [0.99, 0.88, 0.42, 1.0],
        );
        ui.text(
            true,
            18.0,
            cancel.0 + (cancel.2 - ctw) * 0.5,
            cancel.1 + 8.0,
            can_l,
            [0.96, 0.90, 0.74, 1.0],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogs_cover_the_three_shops() {
        assert_eq!(ShopKind::Seeds.items().len(), 7);
        assert_eq!(ShopKind::Tractors.items().len(), 4);
        assert_eq!(ShopKind::Attachments.items().len(), 6);
        for kind in [ShopKind::Seeds, ShopKind::Tractors, ShopKind::Attachments] {
            assert!(!kind.title().is_empty());
            for item in kind.items() {
                assert!(item.price_pence > 0, "{}", item.name);
                assert!(item.name.is_ascii());
            }
        }
    }

    #[test]
    fn buy_needs_confirm_and_spends_the_wallet() {
        profile::with_temp_saves(|| {
            profile::save_money_pence(50_000);
            let mut shop = ShopUi {
                inventory: Inventory::default(),
                ..ShopUi::default()
            };
            shop.open_shop(ShopKind::Seeds);
            shop.selected = 0;
            // Selecting is not a purchase.
            assert_eq!(profile::money_pence(), 50_000);
            shop.confirm = Some(0);
            let (next, grant) = shop.confirm_purchase(profile::money_pence());
            assert_eq!(grant, Some(Grant::Seed(CropKind::Wheat)));
            assert_eq!(next, 50_000 - 4_500);
            assert_eq!(profile::money_pence(), next);
            assert_eq!(format_money(next), "£455.00");
            assert_eq!(shop.inventory.seeds[0], 1);
        });
    }

    #[test]
    fn poor_wallet_cannot_buy_a_tractor() {
        profile::with_temp_saves(|| {
            profile::save_money_pence(100);
            let mut shop = ShopUi {
                inventory: Inventory::default(),
                ..ShopUi::default()
            };
            shop.open_shop(ShopKind::Tractors);
            shop.confirm = Some(1);
            let (next, grant) = shop.confirm_purchase(100);
            assert!(grant.is_none());
            assert_eq!(next, 100);
            assert_eq!(profile::money_pence(), 100);
            assert!(shop.status.contains("Not enough money"));
        });
    }

    #[test]
    fn seed_strip_marks_sowing_and_harvest_months() {
        // Wheat: sow Sep/Oct/Mar, late Nov/Apr, harvest Jul/Aug.
        assert_eq!(strip_cell(CropKind::Wheat, 9).0, STRIP_SOW);
        assert_eq!(strip_cell(CropKind::Wheat, 11).0, STRIP_LATE);
        assert_eq!(strip_cell(CropKind::Wheat, 6).0, STRIP_EMPTY);
        assert_eq!(strip_cell(CropKind::Wheat, 7).1, STRIP_HARVEST);
        assert!(!can_sow(CropKind::Wheat, 6), "no wheat on the 1 Jun start");
        assert!(
            can_sow(CropKind::Sunflower, 6),
            "late sunflowers are allowed"
        );
        // Every seed in the catalog can be sown in some month.
        for item in SEED_ITEMS {
            if let Grant::Seed(crop) = item.grant {
                assert!((1..=12).any(|m| can_sow(crop, m)), "{}", item.name);
            }
        }
    }

    #[test]
    fn shop_stands_are_in_reach_of_their_doors() {
        for kind in [ShopKind::Seeds, ShopKind::Tractors, ShopKind::Attachments] {
            let stand = kind.stand();
            assert_eq!(ShopUi::nearby(stand.feet), Some(kind));
        }
        assert_eq!(ShopUi::nearby([0.0, 24.0, 0.0]), None);
    }
}
