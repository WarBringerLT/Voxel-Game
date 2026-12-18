//! Roadside shop buy screens: seeds and fertilizer, tractors, attachments.
//!
//! Walk up to a shop door and press F. The notice-board catalog matches the
//! menus. Choosing Buy asks for a confirm before the wallet is spent, so a
//! misclick does not purchase. Prices are placeholders until a balance pass.

use std::fs;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use voxel_economy::{Equipment, HeaderLease, ItemId, LeaseLedger};
use voxel_engine::app::StepContext;
use voxel_engine::input::{KeyCode, MouseButton};
use voxel_farms::{HOMESTEAD_FARM, Rank};
use voxel_field::CropKind;
use voxel_vehicle::{
    HEADERS, HeaderSpec, ImplementKind, STARTER_COMBINE, STARTER_HEADER_ID, TractorKind,
    header_spec,
};
use voxel_walkable_map::{ShopStand, shop_stand, shop_stands};

use crate::economy::{EconCommand, EconEffect, Economy, RequestId};
use crate::machinery::Machinery;
use crate::profile::{self, format_money};
use crate::settings::{BindAction, ControlBinds};
use crate::theme::{self, Icon, State};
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
            Self::Tractors => TRACTOR_ITEMS.as_slice(),
            Self::Attachments => ATTACH_ITEMS.as_slice(),
        }
    }

    /// Wire id of the shop (`EconCommand::ShopBuy { tab, .. }`).
    pub fn tab(self) -> u8 {
        match self {
            Self::Seeds => 0,
            Self::Tractors => 1,
            Self::Attachments => 2,
        }
    }

    pub fn from_tab(tab: u8) -> Option<Self> {
        match tab {
            0 => Some(Self::Seeds),
            1 => Some(Self::Tractors),
            2 => Some(Self::Attachments),
            _ => None,
        }
    }
}

/// Catalog row by tab and index: how the authority prices a request.
pub fn catalog_item(tab: u8, index: u16) -> Option<ShopItem> {
    ShopKind::from_tab(tab)?
        .items()
        .get(usize::from(index))
        .copied()
}

/// The ledger entry of a leasable grant (`None` for seeds and tractors).
pub fn equipment_for(grant: Grant) -> Option<Equipment> {
    match grant {
        Grant::Attachment(kind) => Some(equipment_of(kind)),
        Grant::Harvester => Some(Equipment::Harvester),
        Grant::Header(id) => Some(header_equipment(header_spec(id)?)),
        _ => None,
    }
}

/// The grant of a ledger entry (inverse of [`equipment_for`]).
pub fn grant_of_equipment(equipment: Equipment) -> Option<Grant> {
    match equipment {
        Equipment::Harvester => Some(Grant::Harvester),
        Equipment::Header(h) => {
            let spec = HEADERS.iter().find(|s| s.id == h.id.as_str())?;
            Some(Grant::Header(spec.id))
        }
        Equipment::FrontMower => Some(Grant::Attachment(ImplementKind::FrontMower)),
        Equipment::Plough => Some(Grant::Attachment(ImplementKind::Plough)),
        Equipment::GrassTrailer => Some(Grant::Attachment(ImplementKind::GrassTrailer)),
        Equipment::Sprayer => Some(Grant::Attachment(ImplementKind::Sprayer)),
        Equipment::GrassCollector => Some(Grant::Attachment(ImplementKind::GrassCollector)),
        Equipment::SeedDrill => Some(Grant::Attachment(ImplementKind::Seeder)),
        _ => None,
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
    Harvester,
    /// A combine header by its `voxel_vehicle::HEADERS` id.
    Header(&'static str),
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

/// Tractor stand stock, straight from the vehicle catalog: a new
/// `TractorKind` shows up here with its own name, blurb and price.
static TRACTOR_ITEMS: LazyLock<Vec<ShopItem>> = LazyLock::new(|| {
    TractorKind::ALL
        .iter()
        .map(|&kind| {
            let def = voxel_vehicle::tractor_def(kind);
            ShopItem {
                name: def.name,
                detail: def.blurb,
                price_pence: def.price_pence,
                grant: Grant::Tractor(kind),
            }
        })
        .collect()
});

/// The attachment shop: tractor implements, the combine, then every header
/// the combine does not come with, straight from the header table.
static ATTACH_ITEMS: LazyLock<Vec<ShopItem>> = LazyLock::new(|| {
    let headers = HEADERS
        .iter()
        .filter(|h| h.id != STARTER_HEADER_ID)
        .map(|h| ShopItem {
            name: h.name,
            detail: "Combine header",
            price_pence: h.price_pence,
            grant: Grant::Header(h.id),
        });
    IMPLEMENT_ITEMS.iter().copied().chain(headers).collect()
});

const IMPLEMENT_ITEMS: &[ShopItem] = &[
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
        name: "Trailer",
        detail: "20 000 L",
        price_pence: 190_000,
        grant: Grant::Attachment(ImplementKind::GrassTrailer),
    },
    ShopItem {
        name: "Harvester",
        detail: "Combine with the 5 m grain header, delivered to field 1",
        price_pence: voxel_economy::HARVESTER_BUY_PENCE,
        grant: Grant::Harvester,
    },
];

/// [`Inventory::attachments`] id of an owned harvester.
const HARVESTER_ID: &str = "harvester";

/// The ledger entry of a header.
pub fn header_equipment(spec: &HeaderSpec) -> Equipment {
    Equipment::Header(HeaderLease {
        id: ItemId::new(spec.id).expect("header ids are short"),
        buy_pence: spec.price_pence,
    })
}

/// Headers bought or leased on their own.
pub fn farm_headers(inventory: &Inventory, leases: &LeaseLedger) -> Vec<&'static HeaderSpec> {
    HEADERS
        .iter()
        .filter(|h| h.id != STARTER_HEADER_ID)
        .filter(|h| inventory.owns_header(h.id) || leases.is_leased(header_equipment(h)))
        .collect()
}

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
        // Grandpa hands over the mower head with the tractor.
        if !inv.owns(ImplementKind::FrontMower) {
            inv.attachments
                .push(implement_id(ImplementKind::FrontMower).into());
        }
        inv
    }

    pub fn owns(&self, kind: ImplementKind) -> bool {
        self.attachments.iter().any(|id| id == implement_id(kind))
    }

    pub fn owns_harvester(&self) -> bool {
        self.attachments.iter().any(|id| id == HARVESTER_ID)
    }

    pub fn owns_header(&self, id: &str) -> bool {
        self.attachments.iter().any(|owned| owned == id)
    }

    pub fn wheat_seed_bags(&self) -> u32 {
        self.seeds[seed_slot(CropKind::Wheat)]
    }

    pub fn grass_seed_bags(&self) -> u32 {
        self.seeds[seed_slot(CropKind::Hay)]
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
            Grant::Harvester => u32::from(self.owns_harvester()),
            Grant::Header(id) => u32::from(self.owns_header(id)),
        }
    }

    pub fn owns_grant(&self, grant: Grant) -> bool {
        match grant {
            Grant::Seed(_) | Grant::Fertilizer | Grant::Tractor(_) => false,
            Grant::Attachment(kind) => self.owns(kind),
            Grant::Harvester => self.owns_harvester(),
            Grant::Header(id) => self.owns_header(id),
        }
    }

    /// Adds one unit of `grant`.
    pub fn give(&mut self, grant: Grant) {
        match grant {
            Grant::Seed(crop) => self.seeds[seed_slot(crop)] += 1,
            Grant::Fertilizer => self.fertilizer_bags += 1,
            Grant::Tractor(kind) => self.tractors.push(kind.id().into()),
            Grant::Attachment(kind) => self.attachments.push(implement_id(kind).into()),
            Grant::Harvester => self.attachments.push(HARVESTER_ID.into()),
            Grant::Header(id) => self.attachments.push(id.into()),
        }
    }

    /// Takes `count` seed or fertilizer bags; `false` (nothing taken) when
    /// there are not enough.
    pub fn take_bags_of(&mut self, bag: voxel_economy::Bag, count: u32) -> bool {
        use voxel_economy::Bag;
        let slot = match bag {
            Bag::Fertilizer => &mut self.fertilizer_bags,
            Bag::WheatSeed => &mut self.seeds[seed_slot(CropKind::Wheat)],
            Bag::CarrotSeed => &mut self.seeds[seed_slot(CropKind::Carrot)],
            Bag::PotatoSeed => &mut self.seeds[seed_slot(CropKind::Potato)],
            Bag::GrassSeed => &mut self.seeds[seed_slot(CropKind::Hay)],
            Bag::SugarcaneSeed => &mut self.seeds[seed_slot(CropKind::Sugarcane)],
            Bag::SunflowerSeed => &mut self.seeds[seed_slot(CropKind::Sunflower)],
        };
        if *slot < count {
            return false;
        }
        *slot -= count;
        true
    }
}

fn seed_slot(crop: CropKind) -> usize {
    CropKind::SEEDS.iter().position(|&c| c == crop).unwrap_or(0)
}

pub fn equipment_of(kind: ImplementKind) -> Equipment {
    match kind {
        ImplementKind::Plough => Equipment::Plough,
        ImplementKind::Seeder => Equipment::SeedDrill,
        ImplementKind::Sprayer => Equipment::Sprayer,
        ImplementKind::FrontMower => Equipment::FrontMower,
        ImplementKind::GrassCollector => Equipment::GrassCollector,
        ImplementKind::GrassTrailer => Equipment::GrassTrailer,
    }
}

/// A button of the confirm row. The first one is what Enter does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Buy,
    Lease,
    Return,
    Cancel,
}

impl Choice {
    fn label(self) -> &'static str {
        match self {
            Self::Buy => "Buy",
            Self::Lease => "Lease",
            Self::Return => "Return",
            Self::Cancel => "Cancel",
        }
    }
}

pub fn implement_id(kind: ImplementKind) -> &'static str {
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

/// A request sent to the economy whose answer has not come back yet.
#[derive(Debug, Clone, Copy)]
struct Waiting {
    id: RequestId,
    /// What a success counts as.
    done: ShopTick,
    /// Ticks until the shop gives up waiting for the host.
    left: u32,
}

/// Ticks a guest waits for the host's answer (≈ 10 s).
const WAIT_TICKS: u32 = 600;

#[derive(Debug, Clone)]
pub struct ShopUi {
    pub open: Option<ShopKind>,
    pub selected: usize,
    pub hover: Option<usize>,
    pub pressed: bool,
    /// Catalog index waiting for Confirm. A misclick stops here.
    pub confirm: Option<usize>,
    /// Buttons shown while confirming.
    pub choices: Vec<Choice>,
    pub status: String,
    /// View of my farm's inventory, refreshed every tick from the economy.
    pub inventory: Inventory,
    /// View of my farm's lease ledger.
    pub leases: LeaseLedger,
    /// My rank (`None`: no farm yet).
    pub rank: Option<Rank>,
    /// Item keys my farm can't get because the world already has one.
    pub unavailable: Vec<String>,
    pub surface: (u32, u32),
    waiting: Option<Waiting>,
}

impl Default for ShopUi {
    fn default() -> Self {
        Self {
            open: None,
            selected: 0,
            hover: None,
            pressed: false,
            confirm: None,
            choices: Vec::new(),
            status: String::new(),
            inventory: Inventory::default(),
            leases: LeaseLedger::default(),
            rank: None,
            unavailable: Vec::new(),
            surface: (1920, 1080),
            waiting: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopTick {
    None,
    Closed,
    Bought,
    /// A lease started or ended.
    Leased,
}

/// Text of the locked Buy button.
const BUY_LOCKED: &str = "Buy (locked)";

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
        self.waiting = None;
        self.status = "Choose an item, then confirm the purchase".into();
        log::info!("opened {}", kind.title());
    }

    pub fn close(&mut self) {
        self.open = None;
        self.confirm = None;
        self.hover = None;
        self.waiting = None;
    }

    #[allow(dead_code)] // the session greys the screen while waiting
    /// Whether an answer from the economy is awaited ("Working…").
    pub fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// Copies my farm's inventory, leases and rank for drawing and choices.
    pub fn sync(&mut self, economy: &Economy) {
        self.rank = economy.my_rank();
        self.unavailable = economy.unavailable_for_me();
        match economy.my_assets() {
            Some(a) => {
                self.inventory.clone_from(&a.inventory);
                self.leases.clone_from(&a.leases);
            }
            None => {
                self.inventory = Inventory::default();
                self.leases = LeaseLedger::default();
            }
        }
    }

    /// The world already has the only one of this item (not mine).
    pub fn is_unavailable(&self, grant: Grant) -> bool {
        self.unavailable.contains(&crate::economy::grant_key(grant))
    }

    fn can_buy(&self) -> bool {
        self.rank.is_some_and(Rank::can_buy)
    }

    /// Label of a confirm button (Buy is locked for ranks that can't buy).
    pub fn choice_label(&self, choice: Choice) -> &'static str {
        if choice == Choice::Buy && !self.can_buy() && self.is_equipment_row() {
            BUY_LOCKED
        } else {
            choice.label()
        }
    }

    fn is_equipment_row(&self) -> bool {
        self.open
            .zip(self.confirm)
            .and_then(|(kind, i)| kind.items().get(i))
            .is_some_and(|item| !matches!(item.grant, Grant::Seed(_) | Grant::Fertilizer))
    }

    /// Lease-or-buy items: the ledger entry and whether it is already owned.
    fn leasable(&self, grant: Grant) -> Option<(Equipment, bool)> {
        Some((equipment_for(grant)?, self.inventory.owns_grant(grant)))
    }

    /// Opens the confirm row for the selected item.
    fn ask(&mut self, index: usize) {
        let Some(kind) = self.open else {
            return;
        };
        if self.rank.is_none() {
            self.status = "Join or create a farm first.".into();
            return;
        }
        let item = kind.items()[index];
        if self.is_unavailable(item.grant) {
            self.status = crate::economy::UNAVAILABLE_TEXT.into();
            return;
        }
        let price = format_money(item.price_pence);
        let consumable = matches!(item.grant, Grant::Seed(_) | Grant::Fertilizer);
        let Some((equipment, owned)) = self.leasable(item.grant) else {
            if !consumable && !self.can_buy() {
                self.status = "Your rank can't buy — ask a Supervisor or the Leader.".into();
                return;
            }
            self.confirm = Some(index);
            self.choices = vec![Choice::Buy, Choice::Cancel];
            self.status = format!("Buy {} for {price}?", item.name);
            return;
        };
        if owned {
            self.status = format!("Your farm already owns the {}", item.name);
            return;
        }
        let Some(terms) = equipment.lease_terms() else {
            return;
        };
        let daily = format_money(terms.daily_pence);
        self.confirm = Some(index);
        if self.leases.is_leased(equipment) {
            self.choices = vec![Choice::Return, Choice::Buy, Choice::Cancel];
            self.status = format!("{}: return ({daily}/day) or buy for {price}?", item.name);
        } else {
            self.choices = vec![Choice::Lease, Choice::Buy, Choice::Cancel];
            self.status = format!(
                "Lease {} + {daily}/day, or buy for {price}?",
                format_money(terms.upfront_pence)
            );
        }
        if let Grant::Header(id) = item.grant
            && let Some(spec) = header_spec(id)
        {
            let engine = STARTER_COMBINE.engine_kw;
            let fit = if spec.required_kw > engine {
                ", too big"
            } else {
                ""
            };
            self.status = format!(
                "{} Needs {:.0} of {engine:.0} kW{fit}",
                self.status, spec.required_kw
            );
        }
    }

    /// Sends the command and shows "Working…" until the result arrives.
    fn send(&mut self, economy: &mut Economy, cmd: EconCommand, done: ShopTick) -> ShopTick {
        let id = economy.request(cmd);
        self.confirm = None;
        self.waiting = Some(Waiting {
            id,
            done,
            left: WAIT_TICKS,
        });
        self.status = "Working…".into();
        self.poll(economy)
    }

    /// Takes the awaited result, if it has arrived.
    fn poll(&mut self, economy: &mut Economy) -> ShopTick {
        let Some(w) = &mut self.waiting else {
            return ShopTick::None;
        };
        match economy.take_result(w.id) {
            Some(Ok(text)) => {
                let done = w.done;
                self.waiting = None;
                self.status = text;
                log::info!("{}", self.status);
                done
            }
            Some(Err(text)) => {
                self.waiting = None;
                self.status = text;
                ShopTick::None
            }
            None => {
                w.left = w.left.saturating_sub(1);
                if w.left == 0 {
                    self.waiting = None;
                    self.status = "The host did not answer".into();
                }
                ShopTick::None
            }
        }
    }

    /// Carries out a confirm button.
    fn choose(
        &mut self,
        choice: Choice,
        economy: &mut Economy,
        machinery: &mut Machinery,
    ) -> ShopTick {
        let (Some(kind), Some(index)) = (self.open, self.confirm) else {
            return ShopTick::None;
        };
        let item = kind.items()[index];
        let (tab, idx) = (kind.tab(), index as u16);
        let equipment = self.leasable(item.grant).map(|(equipment, _)| equipment);
        match choice {
            Choice::Cancel => {
                self.confirm = None;
                self.status = "Purchase cancelled".into();
                ShopTick::None
            }
            Choice::Lease if equipment.is_some() => self.send(
                economy,
                EconCommand::ShopLease { tab, index: idx },
                ShopTick::Leased,
            ),
            Choice::Return if equipment.is_some() => {
                self.confirm = None;
                let loaded = match item.grant {
                    Grant::Attachment(implement) => machinery.is_loaded(implement),
                    Grant::Harvester => machinery.harvester_loaded(),
                    _ => false,
                };
                if loaded {
                    self.status = format!("Empty the {} before returning it", item.name);
                    return ShopTick::None;
                }
                self.send(
                    economy,
                    EconCommand::ShopReturn { tab, index: idx },
                    ShopTick::Leased,
                )
            }
            Choice::Buy => {
                if !self.can_buy() && self.is_equipment_row() {
                    self.status = "Your rank can't buy — lease instead.".into();
                    return ShopTick::None;
                }
                self.send(
                    economy,
                    EconCommand::ShopBuy { tab, index: idx },
                    ShopTick::Bought,
                )
            }
            _ => ShopTick::None,
        }
    }

    pub fn tick(
        &mut self,
        step: &StepContext<'_>,
        binds: &ControlBinds,
        economy: &mut Economy,
        machinery: &mut Machinery,
    ) -> ShopTick {
        if self.open.is_none() {
            return ShopTick::None;
        }
        self.sync(economy);
        let polled = self.poll(economy);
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
                return polled;
            }
            self.close();
            return ShopTick::Closed;
        }
        if self.waiting.is_some() {
            return polled;
        }
        if self.confirm.is_some() {
            let clicked = step
                .input
                .cursor_position()
                .filter(|_| step.input.mouse_button_pressed(MouseButton::Left))
                .and_then(|(x, y)| hit_confirm(self.surface, self.choices.len(), x, y))
                .or_else(|| {
                    step.input
                        .key_pressed(binds.key(BindAction::Confirm))
                        .then_some(0)
                });
            if let Some(&choice) = clicked.and_then(|i| self.choices.get(i)) {
                return self.choose(choice, economy, machinery);
            }
            return polled;
        }
        let activate = step.input.key_pressed(binds.key(BindAction::Confirm))
            || (self.hover.is_some() && step.input.mouse_button_pressed(MouseButton::Left));
        if activate {
            self.ask(self.selected.min(n - 1));
        }
        polled
    }
}

/// Homestead side of an economy effect: parks a bought tractor and returns
/// a returned implement to the machinery park. Leases, owned attachments,
/// the harvester and headers need nothing: the farm's inventory and ledger
/// unlock them (`Machinery::sync_harvester`, `locked`). Effects of other
/// farms are the vehicle sync's job (`vehicle_net::spawn_for_farm`).
/// Returns whether the effect belonged to the homestead.
pub fn apply_homestead_effect(
    effect: &EconEffect,
    machinery: &mut Machinery,
    world: &voxel_bricks::BrickMap,
) -> bool {
    match effect {
        EconEffect::Granted {
            farm: HOMESTEAD_FARM,
            grant,
            ..
        } => {
            if let Grant::Tractor(kind) = grant {
                machinery.park_bought_tractor(*kind);
                machinery.settle_bought(world);
            }
            true
        }
        EconEffect::Revoked {
            farm: HOMESTEAD_FARM,
            grant,
        } => {
            if let Grant::Attachment(implement) = grant {
                machinery.return_to_park(*implement);
            }
            true
        }
        _ => false,
    }
}

pub fn board_box(screen: (u32, u32)) -> (f32, f32, f32, f32) {
    let w = (screen.0 as f32 * 0.46).clamp(520.0, 760.0);
    let h = (screen.1 as f32 * 0.78).clamp(460.0, 760.0);
    let x = (screen.0 as f32 - w) * 0.5;
    let y = (screen.1 as f32 - h) * 0.5;
    (x, y, w, h)
}

/// Row spacing, tightened when a long catalog would reach the buttons.
fn item_pitch(screen: (u32, u32), n: usize) -> f32 {
    let (_, _, _, h) = board_box(screen);
    ((h - 118.0 - 96.0) / n.max(1) as f32).min(36.0)
}

fn item_row_y(board_y: f32, pitch: f32, i: usize) -> f32 {
    board_y + 118.0 + i as f32 * pitch
}

fn hit_item(screen: (u32, u32), n: usize, x: f32, y: f32) -> Option<usize> {
    let (bx, by, bw, _) = board_box(screen);
    let pitch = item_pitch(screen, n);
    if x < bx + 28.0 || x > bx + bw - 28.0 {
        return None;
    }
    for i in 0..n {
        let iy = item_row_y(by, pitch, i);
        if y >= iy - 6.0 && y < iy - 6.0 + pitch.min(34.0) {
            return Some(i);
        }
    }
    None
}

type Rect = (f32, f32, f32, f32);

fn confirm_buttons(screen: (u32, u32), n: usize) -> Vec<Rect> {
    let (x, y, w, h) = board_box(screen);
    let bw = 150.0;
    let gap = 16.0;
    let total = n as f32 * (bw + gap) - gap;
    (0..n)
        .map(|i| {
            let bx = x + (w - total) * 0.5 + i as f32 * (bw + gap);
            (bx, y + h - 78.0, bw, 36.0)
        })
        .collect()
}

fn hit_confirm(screen: (u32, u32), n: usize, x: f32, y: f32) -> Option<usize> {
    confirm_buttons(screen, n)
        .iter()
        .position(|r| x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3)
}

fn item_icon(grant: Grant) -> Icon {
    match grant {
        Grant::Seed(CropKind::Wheat | CropKind::Hay) => Icon::Wheat,
        Grant::Seed(_) => Icon::SeedBag,
        Grant::Fertilizer => Icon::FertilizerBag,
        Grant::Tractor(_) => Icon::Tractor,
        Grant::Attachment(ImplementKind::GrassTrailer | ImplementKind::GrassCollector) => {
            Icon::Cart
        }
        Grant::Attachment(_) | Grant::Header(_) => Icon::Implement,
        Grant::Harvester => Icon::Harvester,
    }
}

/// Seed calendar strip colours (FS-style "calendar" row per seed).
const STRIP_SOW: [f32; 4] = [0.36, 0.74, 0.30, 1.0];
const STRIP_LATE: [f32; 4] = [0.62, 0.80, 0.46, 0.85];
const STRIP_HARVEST: [f32; 4] = [0.95, 0.72, 0.20, 1.0];
const STRIP_EMPTY: [f32; 4] = theme::rgb(12, 17, 20, 1.0);
const STRIP_NOW: [f32; 4] = theme::INK;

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
    theme::scrim(ui, screen, 0.35);
    let board = board_box(screen);
    let (x, y, w, h) = board;
    theme::panel(ui, board, 1.0);
    let mark = match kind {
        ShopKind::Seeds => Icon::SeedBag,
        ShopKind::Tractors => Icon::Tractor,
        ShopKind::Attachments => Icon::Implement,
    };
    theme::header(ui, board, 1.0, 58.0, mark, kind.title());
    theme::icon(ui, Icon::Coin, [x + 42.0, y + 82.0], 24.0);
    let wallet = format!("Balance  {}", format_money(money_pence));
    theme::text_left(ui, true, 17.0, x + 62.0, y + 82.0, &wallet, theme::GOLD);
    let items = kind.items();
    let pitch = item_pitch(screen, items.len());
    for (i, item) in items.iter().enumerate() {
        let state = State {
            selected: shop.selected == i,
            hover: shop.hover == Some(i),
            pressed: shop.pressed,
        };
        let iy = item_row_y(y, pitch, i);
        let cy = iy + 11.0;
        theme::row(
            ui,
            (x + 28.0, iy - 5.0, w - 56.0, (pitch - 3.0).min(33.0)),
            1.0,
            state,
        );
        theme::icon(ui, item_icon(item.grant), [x + 48.0, cy], 24.0);
        let name_x = x + 66.0;
        let taken = shop.is_unavailable(item.grant);
        let ink = if taken { theme::MUTED } else { state.ink() };
        theme::text_left(ui, state.active(), 17.0, name_x, cy, item.name, ink);
        if taken {
            let after = name_x + ui.text_width(true, 17.0, item.name) + 12.0;
            theme::text_left(
                ui,
                false,
                13.0,
                after,
                cy,
                "Only one in the world",
                theme::MUTED,
            );
        }
        let price = format_money(item.price_pence);
        let pw = ui.text_width(false, 16.0, &price);
        let price_color = if money_pence >= item.price_pence {
            theme::GOLD
        } else {
            theme::MUTED
        };
        theme::text_right(ui, false, 16.0, x + w - 36.0, cy, &price, price_color);
        let owned = shop.inventory.owned_count(item);
        if let Grant::Seed(crop) = item.grant {
            // Month strip + "sow now" between the name and the price.
            let left = x + 224.0;
            let room = (w - 224.0 - 36.0 - pw - 70.0).max(96.0);
            let cell = (room / 12.0).clamp(8.0, 16.0);
            draw_strip(ui, left, iy + 3.0, cell, 16.0, crop, month);
            let (tag, tag_color) = if can_sow(crop, month) {
                ("Sow now", STRIP_SOW)
            } else {
                ("Not now", theme::MUTED)
            };
            theme::text_left(
                ui,
                false,
                13.0,
                left + cell * 12.0 + 8.0,
                cy,
                tag,
                tag_color,
            );
            if owned > 0 {
                let tag = format!("x{owned}");
                theme::text_right(ui, false, 13.0, left - 6.0, cy, &tag, theme::INFO);
            }
            continue;
        }
        if owned > 0 {
            let tag = format!("Owned {owned}");
            let after = name_x + ui.text_width(true, 17.0, item.name) + 12.0;
            theme::text_left(ui, false, 13.0, after, cy, &tag, theme::INFO);
        }
    }
    if kind == ShopKind::Seeds {
        let ly = item_row_y(y, pitch, items.len()) + 9.0;
        let legend = format!(
            "Jan–Dec: green sow (pale: late, less yield), gold harvest. Now: {}",
            voxel_time::month_short_name(month)
        );
        let legend = theme::fit(ui, false, 13.0, &legend, w - 56.0);
        theme::text_left(ui, false, 13.0, x + 36.0, ly, &legend, theme::MUTED);
    }
    let status = if shop.status.is_empty() {
        "Enter or click to buy · Escape closes"
    } else {
        shop.status.as_str()
    };
    if shop.confirm.is_some() {
        draw_confirm(ui, screen, shop, status);
    } else {
        let status = theme::fit(ui, false, 15.0, status, w - 64.0);
        theme::text_left(
            ui,
            false,
            15.0,
            x + 32.0,
            y + h - 34.0,
            &status,
            theme::MUTED,
        );
    }
}

/// Confirm dialog over the shop. Its buttons sit where [`hit_confirm`] looks.
fn draw_confirm(ui: &mut UiDraw, screen: (u32, u32), shop: &ShopUi, question: &str) {
    let (x, y, w, h) = board_box(screen);
    theme::scrim(ui, screen, 0.45);
    let dw = (w - 16.0).min(540.0);
    let dialog = (x + (w - dw) * 0.5, y + h - 204.0, dw, 190.0);
    theme::panel(ui, dialog, 1.0);
    theme::header(ui, dialog, 1.0, 46.0, Icon::Coin, "Please confirm");
    let rows = theme::wrap(ui, false, 17.0, question, dw - 40.0);
    for (i, row) in rows.iter().take(2).enumerate() {
        let cy = dialog.1 + 70.0 + i as f32 * 23.0;
        theme::text_center(ui, false, 17.0, [x + w * 0.5, cy], row, theme::INK);
    }
    let buttons = confirm_buttons(screen, shop.choices.len());
    for (i, (choice, r)) in shop.choices.iter().zip(buttons).enumerate() {
        // The first button is what Enter does.
        let state = State {
            selected: i == 0,
            hover: false,
            pressed: false,
        };
        theme::button(ui, r, 1.0, None, shop.choice_label(*choice), 18.0, state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogs_cover_the_three_shops() {
        assert_eq!(ShopKind::Seeds.items().len(), 7);
        assert_eq!(ShopKind::Tractors.items().len(), TractorKind::ALL.len());
        assert_eq!(
            ShopKind::Attachments.items().len(),
            IMPLEMENT_ITEMS.len() + HEADERS.len() - 1
        );
        for kind in [ShopKind::Seeds, ShopKind::Tractors, ShopKind::Attachments] {
            assert!(!kind.title().is_empty());
            for item in kind.items() {
                assert!(item.price_pence > 0, "{}", item.name);
                assert!(item.name.is_ascii());
            }
        }
    }

    fn world<T>(f: impl FnOnce(&mut Economy) -> T) -> T {
        profile::with_temp_saves(|| {
            profile::save_money_pence(50_000);
            std::fs::write(profile::save_dir().join("progress.json"), "{}").unwrap();
            let mut eco = Economy::load_or_new("Host", &[1, 2], &[(1, 10_000.0)]);
            f(&mut eco)
        })
    }

    #[test]
    fn buying_goes_through_the_economy() {
        world(|eco| {
            let mut shop = ShopUi::default();
            shop.open_shop(ShopKind::Seeds);
            shop.sync(eco);
            // Selecting and asking is not a purchase.
            shop.ask(0);
            assert_eq!(shop.confirm, Some(0));
            assert_eq!(eco.balance_pence(), 50_000);
            let tick = shop.send(
                eco,
                EconCommand::ShopBuy {
                    tab: ShopKind::Seeds.tab(),
                    index: 0,
                },
                ShopTick::Bought,
            );
            assert_eq!(tick, ShopTick::Bought);
            assert_eq!(eco.balance_pence(), 50_000 - 4_500);
            assert!(shop.status.contains("Bought Wheat seed"), "{}", shop.status);
            assert!(!shop.is_waiting());
            shop.sync(eco);
            assert_eq!(shop.inventory.seeds[0], 1);
            assert_eq!(format_money(eco.balance_pence()), "£455.00");
        });
    }

    #[test]
    fn poor_farm_cannot_buy_a_tractor() {
        profile::with_temp_saves(|| {
            profile::save_money_pence(100);
            std::fs::write(profile::save_dir().join("progress.json"), "{}").unwrap();
            let mut eco = Economy::load_or_new("Host", &[1, 2], &[]);
            let mut shop = ShopUi::default();
            shop.open_shop(ShopKind::Tractors);
            let tick = shop.send(
                &mut eco,
                EconCommand::ShopBuy {
                    tab: ShopKind::Tractors.tab(),
                    index: 1,
                },
                ShopTick::Bought,
            );
            assert_eq!(tick, ShopTick::None);
            assert_eq!(eco.balance_pence(), 100);
            assert!(shop.status.contains("Not enough money"), "{}", shop.status);
        });
    }

    #[test]
    fn guest_shop_shows_working_until_the_reply() {
        profile::with_temp_saves(|| {
            profile::save_money_pence(50_000);
            std::fs::write(profile::save_dir().join("progress.json"), "{}").unwrap();
            let mut host = Economy::load_or_new("Host", &[1, 2], &[]);
            let mut guest = Economy::new_guest("Host");
            guest.apply_snapshot(&host.snapshot());
            let mut shop = ShopUi::default();
            shop.open_shop(ShopKind::Seeds);
            let tick = shop.send(
                &mut guest,
                EconCommand::ShopBuy { tab: 0, index: 6 },
                ShopTick::Bought,
            );
            assert_eq!(tick, ShopTick::None);
            assert!(shop.is_waiting());
            assert_eq!(shop.status, "Working…");
            for (id, body) in guest.take_outbox() {
                let reply = host.handle_remote("Host", &body);
                guest.handle_reply(id, reply);
            }
            assert_eq!(shop.poll(&mut guest), ShopTick::Bought);
            assert!(!shop.is_waiting());
            assert!(shop.status.contains("Fertilizer bag"));
        });
    }

    #[test]
    fn member_buy_button_is_locked_for_equipment() {
        profile::with_temp_saves(|| {
            let mut shop = ShopUi::default();
            shop.open_shop(ShopKind::Attachments);
            shop.rank = Some(Rank::Member);
            shop.ask(0);
            assert_eq!(shop.choices[0], Choice::Lease);
            assert_eq!(shop.choice_label(Choice::Buy), BUY_LOCKED);
            shop.rank = Some(Rank::Supervisor);
            assert_eq!(shop.choice_label(Choice::Buy), "Buy");
            shop.rank = None;
            shop.confirm = None;
            shop.ask(0);
            assert_eq!(shop.status, "Join or create a farm first.");
        });
    }

    #[test]
    fn catalog_lookup_matches_tabs() {
        for kind in [ShopKind::Seeds, ShopKind::Tractors, ShopKind::Attachments] {
            assert_eq!(ShopKind::from_tab(kind.tab()), Some(kind));
            for (i, item) in kind.items().iter().enumerate() {
                assert_eq!(catalog_item(kind.tab(), i as u16), Some(*item));
            }
            assert_eq!(catalog_item(kind.tab(), kind.items().len() as u16), None);
        }
        assert_eq!(catalog_item(9, 0), None);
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
