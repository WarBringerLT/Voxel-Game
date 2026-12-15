//! Money rules from `docs/gameplay/STORY_AND_PROGRESSION.md` §6 and §13.
//!
//! Pure logic: nothing here touches the wallet or the save. Callers pass the
//! balance in and apply the returned amounts. All money is pence.
//!
//! The one-time first-delivery bonus is a quest reward and is not paid here.

use serde::{Deserialize, Serialize};

// --- selling ----------------------------------------------------------------

pub const GRASS_PENCE_PER_L: i64 = 30;
pub const WHEAT_PENCE_PER_L: i64 = 80;
pub const SUNFLOWER_PENCE_PER_L: i64 = 140;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Produce {
    Grass,
    Wheat,
    Sunflower,
}

impl Produce {
    pub const fn price_pence_per_l(self) -> i64 {
        match self {
            Self::Grass => GRASS_PENCE_PER_L,
            Self::Wheat => WHEAT_PENCE_PER_L,
            Self::Sunflower => SUNFLOWER_PENCE_PER_L,
        }
    }
}

/// Payout for one delivery, rounded down to whole pence. Call it once with
/// the whole unload, not per tick. Negative or non-finite litres pay nothing.
pub fn sale_payout_pence(produce: Produce, litres: f32) -> i64 {
    if !litres.is_finite() || litres <= 0.0 {
        return 0;
    }
    (f64::from(litres) * produce.price_pence_per_l() as f64).floor() as i64
}

// --- equipment ----------------------------------------------------------------

/// Lease upfront, percent of the buy price.
pub const LEASE_UPFRONT_PERCENT: i64 = 20;
/// Lease rent per game day, tenths of a percent of the buy price (15 = 1.5 %).
pub const LEASE_DAILY_PERMILLE: i64 = 15;
/// Upgrades are removed when a leased item goes back.
pub const STRIP_UPGRADES_ON_RETURN: bool = true;

pub const FRONT_MOWER_BUY_PENCE: i64 = 160_000;
pub const PLOUGH_BUY_PENCE: i64 = 180_000;
pub const GRASS_TRAILER_BUY_PENCE: i64 = 190_000;
pub const SPRAYER_BUY_PENCE: i64 = 210_000;
pub const GRASS_COLLECTOR_BUY_PENCE: i64 = 220_000;
pub const SEED_DRILL_BUY_PENCE: i64 = 240_000;
pub const HARVESTER_BUY_PENCE: i64 = 1_200_000;
/// Starter harvester grain tank.
pub const HARVESTER_TANK_L: f32 = 5_000.0;
// Tractor prices mirror the `voxel-vehicle` catalog.
pub const CLASSIC_BUY_PENCE: i64 = 780_000;
pub const MID_BUY_PENCE: i64 = 1_200_000;
pub const MID_COMPACT_BUY_PENCE: i64 = 950_000;
pub const MID_PRO_BUY_PENCE: i64 = 1_850_000;
pub const TITAN_BUY_PENCE: i64 = 3_400_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Equipment {
    FrontMower,
    Plough,
    GrassTrailer,
    Sprayer,
    GrassCollector,
    SeedDrill,
    Harvester,
    Classic,
    Mid,
    MidCompact,
    MidPro,
    Titan,
    /// A combine header (not in [`Self::ALL`]).
    Header(HeaderLease),
}

/// A header on the ledger. The header table lives in `voxel-vehicle`, so the
/// ledger keeps the id and price. Equal when the ids are.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct HeaderLease {
    pub id: ItemId,
    pub buy_pence: i64,
}

impl PartialEq for HeaderLease {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for HeaderLease {}

/// A short catalog id, saved as a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemId([u8; Self::LEN]);

impl ItemId {
    pub const LEN: usize = 24;

    /// `None` when `id` is longer than [`Self::LEN`] bytes.
    pub fn new(id: &str) -> Option<Self> {
        let mut out = [0; Self::LEN];
        out.get_mut(..id.len())?.copy_from_slice(id.as_bytes());
        Some(Self(out))
    }

    pub fn as_str(&self) -> &str {
        let end = self.0.iter().position(|&b| b == 0).unwrap_or(Self::LEN);
        std::str::from_utf8(&self.0[..end]).unwrap_or_default()
    }
}

impl Serialize for ItemId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ItemId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let id = String::deserialize(deserializer)?;
        Self::new(&id).ok_or_else(|| serde::de::Error::custom("item id too long"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaseTerms {
    pub upfront_pence: i64,
    pub daily_pence: i64,
}

impl Equipment {
    pub const ALL: [Self; 12] = [
        Self::FrontMower,
        Self::Plough,
        Self::GrassTrailer,
        Self::Sprayer,
        Self::GrassCollector,
        Self::SeedDrill,
        Self::Harvester,
        Self::Classic,
        Self::Mid,
        Self::MidCompact,
        Self::MidPro,
        Self::Titan,
    ];

    pub const fn buy_pence(self) -> i64 {
        match self {
            Self::FrontMower => FRONT_MOWER_BUY_PENCE,
            Self::Plough => PLOUGH_BUY_PENCE,
            Self::GrassTrailer => GRASS_TRAILER_BUY_PENCE,
            Self::Sprayer => SPRAYER_BUY_PENCE,
            Self::GrassCollector => GRASS_COLLECTOR_BUY_PENCE,
            Self::SeedDrill => SEED_DRILL_BUY_PENCE,
            Self::Harvester => HARVESTER_BUY_PENCE,
            Self::Classic => CLASSIC_BUY_PENCE,
            Self::Mid => MID_BUY_PENCE,
            Self::MidCompact => MID_COMPACT_BUY_PENCE,
            Self::MidPro => MID_PRO_BUY_PENCE,
            Self::Titan => TITAN_BUY_PENCE,
            Self::Header(header) => header.buy_pence,
        }
    }

    /// `None` for tractors, which are buy-only.
    pub const fn lease_terms(self) -> Option<LeaseTerms> {
        match self {
            Self::Classic | Self::Mid | Self::MidCompact | Self::MidPro | Self::Titan => None,
            _ => Some(LeaseTerms {
                upfront_pence: self.buy_pence() * LEASE_UPFRONT_PERCENT / 100,
                daily_pence: self.buy_pence() * LEASE_DAILY_PERMILLE / 1000,
            }),
        }
    }
}

// --- leasing ----------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lease {
    pub item: Equipment,
    pub start_day: u64,
    /// Last game day whose rent has been added to the bill.
    pub billed_through_day: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaseError {
    NotLeasable,
    AlreadyLeased,
    /// Unpaid rent blocks new leases.
    Arrears,
    InsufficientFunds,
}

/// Result of a rent run: debit `paid_pence`; `owed_pence` is still unpaid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Charge {
    pub paid_pence: i64,
    pub owed_pence: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Returned {
    pub item: Equipment,
    pub charge: Charge,
    pub strip_upgrades: bool,
}

/// Active leases and unpaid rent; lives in the save.
///
/// Days are a monotonic game-day number. The upfront covers the start day;
/// one day's rent falls due each time the number advances after that. A day
/// is never billed twice, and an earlier day number bills nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LeaseLedger {
    leases: Vec<Lease>,
    owed_pence: i64,
}

impl LeaseLedger {
    pub fn leases(&self) -> &[Lease] {
        &self.leases
    }

    pub fn is_leased(&self, item: Equipment) -> bool {
        self.leases.iter().any(|l| l.item == item)
    }

    pub fn owed_pence(&self) -> i64 {
        self.owed_pence
    }

    /// Rent for one game day across all active leases.
    pub fn daily_pence(&self) -> i64 {
        self.leases
            .iter()
            .filter_map(|l| l.item.lease_terms())
            .map(|t| t.daily_pence)
            .sum()
    }

    /// Starts a lease and returns the upfront to debit.
    pub fn start(
        &mut self,
        item: Equipment,
        today: u64,
        wallet_pence: i64,
    ) -> Result<i64, LeaseError> {
        let terms = item.lease_terms().ok_or(LeaseError::NotLeasable)?;
        if self.is_leased(item) {
            return Err(LeaseError::AlreadyLeased);
        }
        if self.owed_pence > 0 {
            return Err(LeaseError::Arrears);
        }
        if wallet_pence < terms.upfront_pence {
            return Err(LeaseError::InsufficientFunds);
        }
        self.leases.push(Lease {
            item,
            start_day: today,
            billed_through_day: today,
        });
        Ok(terms.upfront_pence)
    }

    /// Bills every unbilled day up to `today` (time skips included), then
    /// pays as much of the bill as the wallet covers. Safe to call often.
    pub fn charge(&mut self, today: u64, wallet_pence: i64) -> Charge {
        for lease in &mut self.leases {
            let days = today.saturating_sub(lease.billed_through_day);
            if days == 0 {
                continue;
            }
            lease.billed_through_day = today;
            let daily = lease.item.lease_terms().map_or(0, |t| t.daily_pence);
            let days = i64::try_from(days).unwrap_or(i64::MAX);
            self.owed_pence = self.owed_pence.saturating_add(daily.saturating_mul(days));
        }
        let paid_pence = self.owed_pence.min(wallet_pence.max(0));
        self.owed_pence -= paid_pence;
        Charge {
            paid_pence,
            owed_pence: self.owed_pence,
        }
    }

    /// Returns an item, billing up to `today` first. Always allowed; unpaid
    /// rent stays on the ledger. `None` (nothing billed) if not leased.
    pub fn give_back(
        &mut self,
        item: Equipment,
        today: u64,
        wallet_pence: i64,
    ) -> Option<Returned> {
        if !self.is_leased(item) {
            return None;
        }
        let charge = self.charge(today, wallet_pence);
        self.leases.retain(|l| l.item != item);
        Some(Returned {
            item,
            charge,
            strip_upgrades: STRIP_UPGRADES_ON_RETURN,
        })
    }
}

// --- seed and fertilizer ----------------------------------------------------

pub const WHEAT_SEED_PENCE: i64 = 4_500;
pub const CARROT_SEED_PENCE: i64 = 5_500;
pub const POTATO_SEED_PENCE: i64 = 5_000;
pub const GRASS_SEED_PENCE: i64 = 4_000;
pub const SUGARCANE_SEED_PENCE: i64 = 6_000;
pub const SUNFLOWER_SEED_PENCE: i64 = 5_800;
pub const FERTILIZER_PENCE: i64 = 3_500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bag {
    WheatSeed,
    CarrotSeed,
    PotatoSeed,
    GrassSeed,
    SugarcaneSeed,
    SunflowerSeed,
    Fertilizer,
}

impl Bag {
    pub const fn price_pence(self) -> i64 {
        match self {
            Self::WheatSeed => WHEAT_SEED_PENCE,
            Self::CarrotSeed => CARROT_SEED_PENCE,
            Self::PotatoSeed => POTATO_SEED_PENCE,
            Self::GrassSeed => GRASS_SEED_PENCE,
            Self::SugarcaneSeed => SUGARCANE_SEED_PENCE,
            Self::SunflowerSeed => SUNFLOWER_SEED_PENCE,
            Self::Fertilizer => FERTILIZER_PENCE,
        }
    }
}

// --- fuel ---------------------------------------------------------------------

pub const FUEL_PENCE_PER_L: i64 = 150;
/// Mirrors `voxel_vehicle::FUEL_GAME_SCALE`: the sim drains
/// `lph * FUEL_GAME_SCALE` litres per real hour.
pub const VEHICLE_FUEL_GAME_SCALE: f32 = 6.0;
/// Real minutes a full stock tank lasts at full load.
pub const STARTER_TANK_MINUTES: f32 = 30.0;
pub const GOOD_TANK_MINUTES: f32 = 40.0;

/// `DriveSpec::fuel_full_lph` that empties `capacity_l` in `minutes`.
pub fn full_load_lph(capacity_l: f32, minutes: f32) -> f32 {
    capacity_l * 60.0 / (minutes * VEHICLE_FUEL_GAME_SCALE)
}

/// Fuel balance for one tractor, built on its stock (unupgraded) spec.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TractorFuel {
    /// `voxel-vehicle` tractor id.
    pub id: &'static str,
    pub tank_l: f32,
    /// Catalog burn before the rebalance; only their ratio is kept.
    pub old_idle_lph: f32,
    pub old_full_lph: f32,
    pub tank_minutes: f32,
}

impl TractorFuel {
    /// New `fuel_full_lph`.
    pub fn full_lph(&self) -> f32 {
        full_load_lph(self.tank_l, self.tank_minutes)
    }

    /// New `fuel_idle_lph`.
    pub fn idle_lph(&self) -> f32 {
        self.full_lph() * self.old_idle_lph / self.old_full_lph
    }
}

const fn tractor(
    id: &'static str,
    tank_l: f32,
    old_idle_lph: f32,
    old_full_lph: f32,
    tank_minutes: f32,
) -> TractorFuel {
    TractorFuel {
        id,
        tank_l,
        old_idle_lph,
        old_full_lph,
        tank_minutes,
    }
}

pub const TRACTOR_FUEL: [TractorFuel; 5] = [
    tractor("mid", 160.0, 2.5, 22.0, STARTER_TANK_MINUTES),
    tractor("mid_compact", 110.0, 2.2, 15.0, STARTER_TANK_MINUTES),
    tractor("classic", 85.0, 2.2, 11.0, STARTER_TANK_MINUTES),
    tractor("mid_pro", 260.0, 2.2, 30.0, GOOD_TANK_MINUTES),
    tractor("titan_4wd", 520.0, 2.2, 48.0, GOOD_TANK_MINUTES),
];

pub fn tractor_fuel(id: &str) -> Option<&'static TractorFuel> {
    TRACTOR_FUEL.iter().find(|t| t.id == id)
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Refuel {
    pub litres: f32,
    pub cost_pence: i64,
}

/// Fills as much of `wanted_l` as the wallet covers. The cost rounds up to
/// whole pence and never exceeds `wallet_pence`.
pub fn refuel(wanted_l: f32, wallet_pence: i64) -> Refuel {
    if !wanted_l.is_finite() || wanted_l <= 0.0 || wallet_pence <= 0 {
        return Refuel::default();
    }
    let affordable_l = wallet_pence as f64 / FUEL_PENCE_PER_L as f64;
    let litres = f64::from(wanted_l).min(affordable_l);
    Refuel {
        litres: litres as f32,
        cost_pence: ((litres * FUEL_PENCE_PER_L as f64).ceil() as i64).min(wallet_pence),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sales_pay_per_litre() {
        assert_eq!(sale_payout_pence(Produce::Grass, 2_000.0), 60_000);
        assert_eq!(sale_payout_pence(Produce::Wheat, 1_800.0), 144_000);
        assert_eq!(sale_payout_pence(Produce::Grass, 0.05), 1);
        assert_eq!(sale_payout_pence(Produce::Wheat, -5.0), 0);
        assert_eq!(sale_payout_pence(Produce::Wheat, f32::NAN), 0);
    }

    #[test]
    fn lease_terms_match_table() {
        let terms = |e: Equipment| e.lease_terms().map(|t| (t.upfront_pence, t.daily_pence));
        assert_eq!(terms(Equipment::FrontMower), Some((32_000, 2_400)));
        assert_eq!(terms(Equipment::Sprayer), Some((42_000, 3_150)));
        assert_eq!(terms(Equipment::Harvester), Some((240_000, 18_000)));
        assert_eq!(terms(Equipment::Mid), None);
    }

    #[test]
    fn rent_is_billed_once_per_day() {
        let mut ledger = LeaseLedger::default();
        assert_eq!(ledger.start(Equipment::Plough, 10, 100_000), Ok(36_000));
        assert_eq!(ledger.charge(10, 100_000).paid_pence, 0);
        assert_eq!(ledger.charge(11, 100_000).paid_pence, 2_700);
        assert_eq!(ledger.charge(11, 100_000).paid_pence, 0);
        assert_eq!(ledger.charge(9, 100_000).paid_pence, 0);

        let json = serde_json::to_string(&ledger).unwrap();
        let mut loaded: LeaseLedger = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded, ledger);
        assert_eq!(loaded.charge(11, 100_000).paid_pence, 0);
        assert_eq!(loaded.charge(14, 100_000).paid_pence, 8_100);
    }

    #[test]
    fn unpaid_rent_is_kept_and_blocks_new_leases() {
        let mut ledger = LeaseLedger::default();
        ledger.start(Equipment::Plough, 0, 36_000).unwrap();
        let back = ledger.give_back(Equipment::Plough, 2, 1_000).unwrap();
        assert_eq!(back.charge.paid_pence, 1_000);
        assert_eq!(back.charge.owed_pence, 4_400);
        assert!(back.strip_upgrades);
        assert!(!ledger.is_leased(Equipment::Plough));
        assert_eq!(
            ledger.start(Equipment::SeedDrill, 2, 100_000),
            Err(LeaseError::Arrears)
        );
        assert_eq!(ledger.charge(50, 10_000).paid_pence, 4_400);
        assert!(ledger.start(Equipment::SeedDrill, 50, 100_000).is_ok());
    }

    #[test]
    fn lease_start_rejections() {
        let mut ledger = LeaseLedger::default();
        assert_eq!(
            ledger.start(Equipment::Titan, 0, i64::MAX),
            Err(LeaseError::NotLeasable)
        );
        assert_eq!(
            ledger.start(Equipment::Plough, 0, 35_999),
            Err(LeaseError::InsufficientFunds)
        );
        ledger.start(Equipment::Plough, 0, 36_000).unwrap();
        assert_eq!(
            ledger.start(Equipment::Plough, 0, 36_000),
            Err(LeaseError::AlreadyLeased)
        );
        assert_eq!(ledger.give_back(Equipment::SeedDrill, 5, 0), None);
        assert_eq!(ledger.owed_pence(), 0);
    }

    #[test]
    fn full_tank_lasts_target_minutes() {
        for t in TRACTOR_FUEL {
            let litres_per_min = t.full_lph() * VEHICLE_FUEL_GAME_SCALE / 60.0;
            assert!((t.tank_l / litres_per_min - t.tank_minutes).abs() < 1e-3);
            assert!(t.idle_lph() < t.full_lph());
        }
        let mid = tractor_fuel("mid").unwrap();
        assert!((mid.full_lph() - 53.333).abs() < 0.01);
    }

    #[test]
    fn refuel_is_limited_by_wallet() {
        let full = refuel(100.0, 100_000);
        assert_eq!((full.litres, full.cost_pence), (100.0, 15_000));
        let part = refuel(100.0, 300);
        assert_eq!((part.litres, part.cost_pence), (2.0, 300));
        assert_eq!(refuel(100.0, 0), Refuel::default());
    }
}
