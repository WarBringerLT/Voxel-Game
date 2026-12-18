//! The economy as the game sees it: the farm registry (`voxel_farms`) plus
//! each farm's game assets (shop inventory, lease ledger), behind one
//! facade that works the same in single player, on the host and on guests.
//!
//! * Single player and host: [`Economy::request`] applies at once (the
//!   host is the authority) and records [`EconEffect`]s for the world.
//! * Guest: `request` queues the command in the outbox; the session sends
//!   it to the host and feeds the reply back ([`Economy::handle_reply`]);
//!   state arrives as snapshots ([`Economy::apply_snapshot`]).
//!
//! Prices always come from the authority's own catalogs (guests send item
//! references, never prices), except fuel/repair spends computed locally.
//!
//! OWNER: worker W1. Contract: `AI/FARMS_MP_PLAN.md`. Public items fixed.

use std::collections::BTreeMap;
use std::fs;

use serde::{Deserialize, Serialize};
use voxel_economy::{Bag, LeaseLedger, Produce};
use voxel_farms::{
    Actor, Command, EarnKind, FarmEvent, FarmId, FarmRegistry, HOMESTEAD_FARM, Rank, SpendKind,
    wire,
};

use crate::profile::{self, format_money};
use crate::shop::{self, Grant, Inventory};

/// Request id (wraps), echoed in replies.
pub type RequestId = u16;

/// One farm's game-side assets.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FarmAssets {
    pub inventory: Inventory,
    pub leases: LeaseLedger,
}

/// Everything replicated to guests (and saved as `farms.json` by the host).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EconomyState {
    pub registry: FarmRegistry,
    pub assets: BTreeMap<FarmId, FarmAssets>,
    /// Name of the host the world was last saved under (a changed nickname
    /// moves the homestead seat to the new name).
    #[serde(default)]
    pub host: String,
}

/// Game-level requests. Shop items are referenced by tab + index into the
/// shop catalog (`shop::ShopTab`), priced by the authority.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EconCommand {
    Farm(voxel_farms::Command),
    ShopBuy {
        tab: u8,
        index: u16,
    },
    ShopLease {
        tab: u8,
        index: u16,
    },
    ShopReturn {
        tab: u8,
        index: u16,
    },
    /// Sale at the silo / shop; `produce` is `voxel_economy::Produce as u8`.
    SellProduce {
        produce: u8,
        litres: f32,
    },
    /// Takes bags from the farm inventory (drill / sprayer refill);
    /// `bag` is `voxel_economy::Bag as u8`.
    UseBags {
        bag: u8,
        count: u32,
    },
    /// Fuel, repairs: amount computed by the requester.
    Spend {
        pence: i64,
        what: SpendKind,
    },
}

/// Results kept for requests nobody collected.
const MAX_RESULTS: usize = 64;
/// Largest sale accepted in one request (litres).
const MAX_SALE_L: f32 = 1_000_000.0;
/// File of the economy in the active slot.
const FILE: &str = "farms.json";

/// Result text for the UI (`Ok` = success message, `Err` = reason).
pub type EconResult = Result<String, String>;

/// What the world must do after the authority applied a command (host /
/// single player only; never sent over the network).
#[derive(Debug, Clone, PartialEq)]
pub enum EconEffect {
    /// Equipment bought or leased: spawn / unlock it for `farm`.
    Granted {
        farm: FarmId,
        grant: crate::shop::Grant,
        leased: bool,
        by: String,
    },
    /// Lease returned / equipment sold: remove or lock it.
    Revoked {
        farm: FarmId,
        grant: crate::shop::Grant,
    },
    /// Bags taken for a refill (the requester fills its implement).
    BagsTaken { farm: FarmId, bag: u8, count: u32 },
    /// Any farm event (toasts, map colours, disband cleanup).
    Farm(voxel_farms::FarmEvent),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authority {
    /// Single player or host.
    Local,
    Guest,
}

/// Stable item key of a shop grant (lease tags, equipment ledger, saves).
pub fn grant_key(g: Grant) -> String {
    match g {
        Grant::Seed(crop) => format!("seed:{}", crop as u8),
        Grant::Fertilizer => "fertilizer".into(),
        Grant::Tractor(kind) => format!("tractor:{}", kind.id()),
        Grant::Attachment(kind) => format!("implement:{}", shop::implement_id(kind)),
        Grant::Harvester => "harvester".into(),
        Grant::Header(id) => format!("header:{id}"),
    }
}

#[allow(dead_code)] // used by tests / screenshots
/// Inverse of [`grant_key`].
pub fn grant_from_key(key: &str) -> Option<Grant> {
    let (kind, rest) = key.split_once(':').map_or((key, ""), |(a, b)| (a, b));
    match kind {
        "fertilizer" => Some(Grant::Fertilizer),
        "harvester" => Some(Grant::Harvester),
        "seed" => {
            let crop = voxel_field::CropKind::from_u8(rest.parse().ok()?)?;
            voxel_field::CropKind::SEEDS
                .contains(&crop)
                .then_some(Grant::Seed(crop))
        }
        "tractor" => voxel_vehicle::TractorKind::ALL
            .iter()
            .find(|k| k.id() == rest)
            .map(|&k| Grant::Tractor(k)),
        "implement" => voxel_vehicle::ImplementKind::ALL
            .into_iter()
            .find(|&k| shop::implement_id(k) == rest)
            .map(Grant::Attachment),
        "header" => voxel_vehicle::HEADERS
            .iter()
            .find(|h| h.id == rest)
            .map(|h| Grant::Header(h.id)),
        _ => None,
    }
}

fn produce_from_u8(v: u8) -> Option<Produce> {
    [Produce::Grass, Produce::Wheat, Produce::Sunflower]
        .into_iter()
        .find(|&p| p as u8 == v)
}

fn bag_from_u8(v: u8) -> Option<Bag> {
    [
        Bag::WheatSeed,
        Bag::CarrotSeed,
        Bag::PotatoSeed,
        Bag::GrassSeed,
        Bag::SugarcaneSeed,
        Bag::SunflowerSeed,
        Bag::Fertilizer,
    ]
    .into_iter()
    .find(|&b| b as u8 == v)
}

fn produce_name(p: Produce) -> &'static str {
    match p {
        Produce::Grass => "grass",
        Produce::Wheat => "wheat",
        Produce::Sunflower => "sunflower seed",
    }
}

/// Refusal for a second harvester / header model.
pub const UNAVAILABLE_TEXT: &str = "Only one of these can exist in this world for now.";
const NO_FARM_TEXT: &str = "Join or create a farm first.";

pub struct Economy {
    me: String,
    authority: Authority,
    state: EconomyState,
    next_id: RequestId,
    /// Guest: requests sent and not answered yet.
    waiting: Vec<RequestId>,
    outbox: Vec<(RequestId, Vec<u8>)>,
    results: Vec<(RequestId, EconResult)>,
    effects: Vec<EconEffect>,
    /// State changed since the last snapshot was taken.
    dirty: bool,
    /// Current game day (lease starts and rent).
    today: u64,
    billed_day: Option<u64>,
    /// Item keys of things that exist only once in the world (harvester,
    /// header models) and already exist: nobody new may buy or lease them.
    unavailable: Vec<String>,
}

impl Economy {
    /// Single player / host: loads `farms.json` from the active save slot,
    /// or builds a new world (homestead farm led by `me`, starting wallet,
    /// `permanent_fields`), migrating an old `wallet.json`,
    /// `inventory.json` and the story lease ledger into the homestead farm.
    pub fn load_or_new(me: &str, permanent_fields: &[u16], field_areas: &[(u16, f32)]) -> Self {
        let loaded = fs::read_to_string(profile::save_dir().join(FILE))
            .ok()
            .and_then(|t| serde_json::from_str::<EconomyState>(&t).ok())
            .filter(|s| s.registry.farm(HOMESTEAD_FARM).is_some());
        let mut state = loaded.unwrap_or_else(|| migrate(me, permanent_fields));
        state.registry.set_field_areas(field_areas.iter().copied());
        let mut eco = Self::with_state(me, Authority::Local, state);
        eco.adopt_host_name();
        eco.reconcile();
        eco.dirty = true;
        eco.save();
        eco
    }

    /// Guest: empty until the first snapshot.
    pub fn new_guest(me: &str) -> Self {
        Self::with_state(me, Authority::Guest, EconomyState::default())
    }

    fn with_state(me: &str, authority: Authority, state: EconomyState) -> Self {
        Self {
            me: me.to_string(),
            authority,
            state,
            next_id: 0,
            waiting: Vec::new(),
            outbox: Vec::new(),
            results: Vec::new(),
            effects: Vec::new(),
            dirty: false,
            today: 0,
            billed_day: None,
            unavailable: Vec::new(),
        }
    }

    /// A host who changed their nickname keeps the homestead seat.
    fn adopt_host_name(&mut self) {
        let old = std::mem::replace(&mut self.state.host, self.me.clone());
        if old.is_empty() || old == self.me || self.state.registry.farm_of(&self.me).is_some() {
            return;
        }
        if self.state.registry.rename_member(&old, &self.me) {
            let stale = format!("{old}'s Farm");
            let named_so = self
                .state
                .registry
                .farm(HOMESTEAD_FARM)
                .is_some_and(|f| f.name == stale);
            if named_so {
                let name = format!("{}'s Farm", self.me);
                let me = self.me.clone();
                let _ = self.state.registry.apply(
                    Actor {
                        name: &me,
                        host: true,
                    },
                    &Command::RenameFarm { name },
                );
            }
        }
    }

    /// Every farm has an assets entry and no entry outlives its farm.
    fn reconcile(&mut self) {
        let ids: Vec<FarmId> = self.state.registry.farms().iter().map(|f| f.id).collect();
        self.state.assets.retain(|id, _| ids.contains(id));
        for id in ids {
            self.state.assets.entry(id).or_default();
        }
    }

    pub fn authority(&self) -> Authority {
        self.authority
    }

    /// Host/SP: writes `farms.json` (skips when saving is disabled).
    pub fn save(&self) {
        if self.authority != Authority::Local || crate::clock::saving_disabled() {
            return;
        }
        let path = profile::save_dir().join(FILE);
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        match serde_json::to_string_pretty(&self.state) {
            Ok(body) => {
                if let Err(error) = fs::write(&path, body) {
                    log::warn!("could not save farms: {error}");
                }
            }
            Err(error) => log::warn!("could not serialise farms: {error}"),
        }
    }

    /// This player's name (as on the network).
    pub fn me(&self) -> &str {
        &self.me
    }

    #[allow(dead_code)] // used by tests / screenshots
    pub fn state(&self) -> &EconomyState {
        &self.state
    }

    pub fn registry(&self) -> &FarmRegistry {
        &self.state.registry
    }

    pub fn my_farm(&self) -> Option<FarmId> {
        self.state.registry.farm_of(&self.me).map(|f| f.id)
    }

    pub fn my_rank(&self) -> Option<Rank> {
        self.state.registry.rank_of(&self.me)
    }

    /// My farm's money (0 without a farm).
    pub fn balance_pence(&self) -> i64 {
        self.state
            .registry
            .farm_of(&self.me)
            .map_or(0, |f| f.money_pence)
    }

    /// My farm's assets (None without a farm).
    pub fn my_assets(&self) -> Option<&FarmAssets> {
        self.assets(self.my_farm()?)
    }

    pub fn assets(&self, farm: FarmId) -> Option<&FarmAssets> {
        self.state.assets.get(&farm)
    }

    /// Sets the game day used for lease starts (call every tick; cheap).
    pub fn set_today(&mut self, day: u64) {
        self.today = day;
    }

    /// Applies (authority) or queues (guest). The result arrives through
    /// [`Self::take_result`] / [`Self::take_results`] with this id.
    pub fn request(&mut self, cmd: EconCommand) -> RequestId {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        match self.authority {
            Authority::Local => {
                let me = self.me.clone();
                let result = self.exec(&me, true, &cmd);
                self.push_result(id, result);
            }
            Authority::Guest => {
                self.waiting.push(id);
                self.outbox.push((id, wire::encode(&cmd)));
            }
        }
        id
    }

    /// Guest: commands to send to the host, encoded.
    pub fn take_outbox(&mut self) -> Vec<(RequestId, Vec<u8>)> {
        std::mem::take(&mut self.outbox)
    }

    /// Host: a guest's command. Returns the reply to send back.
    pub fn handle_remote(&mut self, from: &str, body: &[u8]) -> EconResult {
        if self.authority != Authority::Local {
            return Err("Only the host can do that.".into());
        }
        let Some(cmd) = wire::decode::<EconCommand>(body) else {
            return Err("The host did not understand that request.".into());
        };
        self.exec(from, false, &cmd)
    }

    /// Guest: the host's reply to one of our requests.
    pub fn handle_reply(&mut self, id: RequestId, result: EconResult) {
        if let Some(at) = self.waiting.iter().position(|&w| w == id) {
            self.waiting.remove(at);
            self.push_result(id, result);
        }
    }

    fn push_result(&mut self, id: RequestId, result: EconResult) {
        self.results.push((id, result));
        let extra = self.results.len().saturating_sub(MAX_RESULTS);
        self.results.drain(..extra);
    }

    #[allow(dead_code)] // used by tests / screenshots
    /// Finished requests (UI shows the text).
    pub fn take_results(&mut self) -> Vec<(RequestId, EconResult)> {
        std::mem::take(&mut self.results)
    }

    /// The result of one request, if it has finished. Screens that sent the
    /// request use this so they never swallow each other's results.
    pub fn take_result(&mut self, id: RequestId) -> Option<EconResult> {
        let at = self.results.iter().position(|(r, _)| *r == id)?;
        Some(self.results.remove(at).1)
    }

    /// Host/SP: world effects of applied commands (own and guests').
    pub fn take_effects(&mut self) -> Vec<EconEffect> {
        std::mem::take(&mut self.effects)
    }

    /// Host: the encoded state when it changed since the last call.
    pub fn take_snapshot_if_changed(&mut self) -> Option<Vec<u8>> {
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        Some(self.snapshot())
    }

    /// Host: the encoded state now (for a new guest).
    pub fn snapshot(&self) -> Vec<u8> {
        wire::encode(&self.state)
    }

    /// Guest: replaces the state.
    pub fn apply_snapshot(&mut self, body: &[u8]) -> bool {
        match wire::decode::<EconomyState>(body) {
            Some(state) if self.authority == Authority::Guest => {
                self.state = state;
                true
            }
            _ => false,
        }
    }

    /// Host/SP: lease rent once per game day (safe to call every tick).
    pub fn daily_tick(&mut self, day: u64) {
        self.today = day;
        if self.authority != Authority::Local || self.billed_day == Some(day) {
            return;
        }
        self.billed_day = Some(day);
        let ids: Vec<FarmId> = self.state.registry.farms().iter().map(|f| f.id).collect();
        let mut any = false;
        for id in ids {
            let money = self.state.registry.farm(id).map_or(0, |f| f.money_pence);
            let Some(assets) = self.state.assets.get_mut(&id) else {
                continue;
            };
            let before = assets.leases.clone();
            let charge = assets.leases.charge(day, money);
            any |= assets.leases != before;
            if charge.paid_pence > 0 {
                any = true;
                self.system_spend(id, charge.paid_pence, SpendKind::Rent);
            }
        }
        if any {
            self.changed();
        }
    }

    /// Host: F8 "add money" for `who` (a guest the host allowed to use the
    /// developer menu); the money goes to that player's farm.
    pub fn dev_add_money_for(&mut self, who: &str, pence: i64) -> EconResult {
        if self.authority != Authority::Local {
            return Err("Only the host can do that.".into());
        }
        self.exec(
            who,
            true,
            &EconCommand::Farm(Command::DevAddMoney { pence }),
        )
    }

    /// Sets the one-per-world items that already exist (the session reads
    /// them from the machinery every tick).
    pub fn set_unavailable(&mut self, keys: Vec<String>) {
        self.unavailable = keys;
    }

    /// The unavailable keys my farm doesn't already own or lease (what the
    /// shop greys out).
    pub fn unavailable_for_me(&self) -> Vec<String> {
        let farm = self.my_farm();
        self.unavailable
            .iter()
            .filter(|k| farm.is_none_or(|f| !self.has_item(f, k)))
            .cloned()
            .collect()
    }

    fn has_item(&self, farm: FarmId, key: &str) -> bool {
        let Some(grant) = grant_from_key(key) else {
            return false;
        };
        self.state.assets.get(&farm).is_some_and(|a| {
            a.inventory.owns_grant(grant)
                || shop::equipment_for(grant).is_some_and(|e| a.leases.is_leased(e))
        })
    }

    /// Refuses a one-per-world item that exists and isn't my farm's.
    fn check_available(&self, farm: FarmId, key: &str) -> Result<(), String> {
        if self.unavailable.iter().any(|k| k == key) && !self.has_item(farm, key) {
            return Err(UNAVAILABLE_TEXT.into());
        }
        Ok(())
    }

    /// Pending requests (UI "Working…").
    #[allow(dead_code)] // used by tests / screenshots
    pub fn pending(&self) -> usize {
        self.waiting.len()
    }

    // --- authority -------------------------------------------------------

    fn changed(&mut self) {
        self.dirty = true;
        self.save();
    }

    fn farm_command(&mut self, who: &str, host: bool, cmd: &Command) -> Result<(), String> {
        let events = self
            .state
            .registry
            .apply(Actor { name: who, host }, cmd)
            .map_err(|e| e.to_string())?;
        self.after_events(events);
        Ok(())
    }

    fn after_events(&mut self, events: Vec<FarmEvent>) {
        for e in &events {
            match e {
                FarmEvent::FarmCreated { farm } => {
                    self.state.assets.entry(*farm).or_default();
                }
                FarmEvent::FarmDisbanded { farm, .. } => {
                    self.state.assets.remove(farm);
                }
                _ => {}
            }
        }
        self.effects
            .extend(events.into_iter().map(EconEffect::Farm));
    }

    /// Books a system charge (rent) on `farm` as its Leader.
    fn system_spend(&mut self, farm: FarmId, pence: i64, what: SpendKind) {
        let Some(leader) = self.state.registry.leader_of(farm).map(str::to_string) else {
            return;
        };
        let _ = self.farm_command(&leader, false, &Command::Spend { pence, what });
    }

    fn exec(&mut self, who: &str, host: bool, cmd: &EconCommand) -> EconResult {
        let result = self.exec_inner(who, host, cmd);
        if result.is_ok() {
            self.changed();
        }
        result
    }

    fn exec_inner(&mut self, who: &str, host: bool, cmd: &EconCommand) -> EconResult {
        match cmd {
            EconCommand::Farm(c) => {
                self.farm_command(who, host, c)?;
                Ok(self.describe(who, c))
            }
            EconCommand::ShopBuy { tab, index } => self.shop_buy(who, *tab, *index),
            EconCommand::ShopLease { tab, index } => self.shop_lease(who, *tab, *index),
            EconCommand::ShopReturn { tab, index } => self.shop_return(who, *tab, *index),
            EconCommand::SellProduce { produce, litres } => {
                let farm = self.farm_of(who)?;
                let produce = produce_from_u8(*produce).ok_or("Unknown produce.")?;
                if !litres.is_finite() || *litres > MAX_SALE_L {
                    return Err("Invalid amount.".into());
                }
                let pay = voxel_economy::sale_payout_pence(produce, *litres);
                if pay <= 0 {
                    return Err("Nothing to sell.".into());
                }
                self.farm_command(
                    who,
                    host,
                    &Command::Earn {
                        pence: pay,
                        what: EarnKind::Produce,
                    },
                )?;
                let _ = farm;
                Ok(format!(
                    "Sold {litres:.0} L of {} for {}",
                    produce_name(produce),
                    format_money(pay)
                ))
            }
            EconCommand::UseBags { bag, count } => {
                let farm = self.farm_of(who)?;
                let bag = bag_from_u8(*bag).ok_or("Unknown bag.")?;
                let assets = self.state.assets.entry(farm).or_default();
                if *count == 0 || !assets.inventory.take_bags_of(bag, *count) {
                    return Err("Your farm does not have those bags.".into());
                }
                self.effects.push(EconEffect::BagsTaken {
                    farm,
                    bag: bag as u8,
                    count: *count,
                });
                Ok(format!("Took {count} bags"))
            }
            EconCommand::Spend { pence, what } => {
                self.farm_of(who)?;
                self.farm_command(
                    who,
                    host,
                    &Command::Spend {
                        pence: *pence,
                        what: *what,
                    },
                )?;
                Ok(format!("Paid {}", format_money(*pence)))
            }
        }
    }

    fn farm_of(&self, who: &str) -> Result<FarmId, String> {
        self.state
            .registry
            .farm_of(who)
            .map(|f| f.id)
            .ok_or_else(|| NO_FARM_TEXT.to_string())
    }

    fn rank_in(&self, who: &str) -> Result<(FarmId, Rank), String> {
        let farm = self.farm_of(who)?;
        let rank = self.state.registry.rank_of(who).ok_or(NO_FARM_TEXT)?;
        Ok((farm, rank))
    }

    fn money_of(&self, farm: FarmId) -> i64 {
        self.state.registry.farm(farm).map_or(0, |f| f.money_pence)
    }

    fn describe(&self, who: &str, cmd: &Command) -> String {
        let farm_name = || {
            self.state
                .registry
                .farm_of(who)
                .map_or_else(String::new, |f| f.name.clone())
        };
        match cmd {
            Command::CreateFarm { .. } => format!("Founded {}", farm_name()),
            Command::RenameFarm { .. } => format!("Your farm is now {}", farm_name()),
            Command::SetOpenJoin(true) => "Anyone can join your farm".into(),
            Command::SetOpenJoin(false) => "Your farm is invite only".into(),
            Command::JoinFarm(_) | Command::AcceptInvite(_) => {
                format!("Joined {}", farm_name())
            }
            Command::LeaveFarm => "You left the farm".into(),
            Command::Disband => "The farm was disbanded".into(),
            Command::Invite { player } => format!("Invited {player}"),
            Command::CancelInvite { player } => format!("Cancelled the invite for {player}"),
            Command::DeclineInvite(_) => "Invite declined".into(),
            Command::SetRank { player, rank } => format!("{player} is now {}", rank.label()),
            Command::Kick { player } => format!("{player} was removed"),
            Command::TransferLeader { player } => format!("{player} is now the Leader"),
            Command::BuyLand(f) => format!("Bought field {f}"),
            Command::SellLand(f) => format!("Sold field {f}"),
            Command::Spend { pence, .. } => format!("Paid {}", format_money(*pence)),
            Command::Earn { pence, .. } => format!("Received {}", format_money(*pence)),
            Command::BuyEquipment { .. } => "Bought".into(),
            Command::SellEquipment { .. } => "Sold".into(),
            Command::StartLease { .. } => "Leased".into(),
            Command::EndLease { .. } => "Lease ended".into(),
            Command::SetGuestDevMenu(true) => "Other players may use the developer menu".into(),
            Command::SetGuestDevMenu(false) => "The developer menu is host only".into(),
            Command::DevAddMoney { pence } => format!("Added {}", format_money(*pence)),
        }
    }

    fn shop_item(tab: u8, index: u16) -> Result<shop::ShopItem, String> {
        shop::catalog_item(tab, index).ok_or_else(|| "That item is not for sale.".to_string())
    }

    fn shop_buy(&mut self, who: &str, tab: u8, index: u16) -> EconResult {
        let (farm, rank) = self.rank_in(who)?;
        let item = Self::shop_item(tab, index)?;
        let key = grant_key(item.grant);
        self.check_available(farm, &key)?;
        let price = item.price_pence;
        let today = self.today;
        let equipment = shop::equipment_for(item.grant);
        let consumable = matches!(item.grant, Grant::Seed(_) | Grant::Fertilizer);
        if consumable {
            let what = if item.grant == Grant::Fertilizer {
                SpendKind::Fertilizer
            } else {
                SpendKind::Seeds
            };
            self.farm_command(who, false, &Command::Spend { pence: price, what })?;
            self.assets_mut(farm).inventory.give(item.grant);
            return Ok(format!("Bought {} for {}", item.name, format_money(price)));
        }
        if !rank.can_buy() {
            return Err(if equipment.is_some() {
                "Your rank can't buy — lease instead.".into()
            } else {
                "Your rank can't buy — ask a Supervisor or the Leader.".into()
            });
        }
        let assets = self.assets_mut(farm);
        if assets.inventory.owns_grant(item.grant) {
            return Err(format!("Your farm already owns the {}", item.name));
        }
        // Buying a leased machine ends the lease (rent is settled first).
        let money = self.money_of(farm);
        let mut settled = self.assets_mut(farm).leases.clone();
        let mut rent = 0;
        let mut was_leased = false;
        if let Some(eq) = equipment
            && settled.is_leased(eq)
        {
            was_leased = true;
            rent = settled
                .give_back(eq, today, money)
                .map_or(0, |b| b.charge.paid_pence);
        }
        if money - rent < price {
            return Err(format!("Not enough money for {}", item.name));
        }
        self.farm_command(
            who,
            false,
            &Command::BuyEquipment {
                key: key.clone(),
                pence: price,
            },
        )?;
        if was_leased {
            if self
                .state
                .registry
                .leases_of_farm(farm)
                .iter()
                .any(|l| l.key == key)
            {
                self.farm_command(who, false, &Command::EndLease { key: key.clone() })?;
            }
            if rent > 0 {
                self.system_spend(farm, rent, SpendKind::Rent);
            }
            self.assets_mut(farm).leases = settled;
        }
        self.assets_mut(farm).inventory.give(item.grant);
        self.effects.push(EconEffect::Granted {
            farm,
            grant: item.grant,
            leased: false,
            by: who.to_string(),
        });
        Ok(format!("Bought {} for {}", item.name, format_money(price)))
    }

    fn shop_lease(&mut self, who: &str, tab: u8, index: u16) -> EconResult {
        let (farm, _) = self.rank_in(who)?;
        let item = Self::shop_item(tab, index)?;
        let equipment = shop::equipment_for(item.grant).ok_or("That cannot be leased")?;
        let key = grant_key(item.grant);
        self.check_available(farm, &key)?;
        let money = self.money_of(farm);
        let today = self.today;
        let assets = self.assets_mut(farm);
        if assets.inventory.owns_grant(item.grant) {
            return Err(format!("Your farm already owns the {}", item.name));
        }
        let mut ledger = assets.leases.clone();
        let upfront = match ledger.start(equipment, today, money) {
            Ok(u) => u,
            Err(voxel_economy::LeaseError::Arrears) => {
                return Err("Pay your unpaid rent first".into());
            }
            Err(voxel_economy::LeaseError::InsufficientFunds) => {
                return Err(format!("Not enough money to lease the {}", item.name));
            }
            Err(voxel_economy::LeaseError::AlreadyLeased) => {
                return Err(format!("Your farm already leases the {}", item.name));
            }
            Err(voxel_economy::LeaseError::NotLeasable) => {
                return Err("That cannot be leased".into());
            }
        };
        self.farm_command(
            who,
            false,
            &Command::StartLease {
                key,
                upfront_pence: upfront,
            },
        )?;
        self.assets_mut(farm).leases = ledger;
        self.effects.push(EconEffect::Granted {
            farm,
            grant: item.grant,
            leased: true,
            by: who.to_string(),
        });
        let place = match item.grant {
            Grant::Harvester => "waiting at the south end of field 1",
            Grant::Header(_) => "waiting in field 1",
            _ => "in the machinery park",
        };
        Ok(format!("Leased {}: it is {place}", item.name))
    }

    fn shop_return(&mut self, who: &str, tab: u8, index: u16) -> EconResult {
        let (farm, rank) = self.rank_in(who)?;
        let item = Self::shop_item(tab, index)?;
        let equipment = shop::equipment_for(item.grant).ok_or("That cannot be returned")?;
        let key = grant_key(item.grant);
        let money = self.money_of(farm);
        let today = self.today;
        if !self.assets_mut(farm).leases.is_leased(equipment) {
            return Err(format!("Your farm does not lease the {}", item.name));
        }
        // Only the lessee or a Supervisor+ may return (legacy leases have
        // no tag and anyone may return them).
        let tag = self
            .state
            .registry
            .leases_of_farm(farm)
            .into_iter()
            .find(|l| l.key == key)
            .map(|l| l.lessee.clone());
        if let Some(lessee) = &tag
            && !lessee.eq_ignore_ascii_case(who)
            && rank < Rank::Supervisor
        {
            return Err("Only the lessee or a Supervisor can return that.".into());
        }
        let mut ledger = self.assets_mut(farm).leases.clone();
        let Some(back) = ledger.give_back(equipment, today, money) else {
            return Err("That is not leased".into());
        };
        if tag.is_some() {
            self.farm_command(who, false, &Command::EndLease { key })?;
        }
        if back.charge.paid_pence > 0 {
            self.system_spend(farm, back.charge.paid_pence, SpendKind::Rent);
        }
        self.assets_mut(farm).leases = ledger;
        self.effects.push(EconEffect::Revoked {
            farm,
            grant: item.grant,
        });
        Ok(format!("Returned {}", item.name))
    }

    fn assets_mut(&mut self, farm: FarmId) -> &mut FarmAssets {
        self.state.assets.entry(farm).or_default()
    }
}

/// A world without `farms.json`: homestead from the old wallet, inventory
/// and lease ledger.
fn migrate(me: &str, permanent_fields: &[u16]) -> EconomyState {
    let progress = fs::read_to_string(profile::save_dir().join("progress.json")).ok();
    let leases = progress
        .as_deref()
        .and_then(|t| serde_json::from_str::<OldProgress>(t).ok())
        .map(|p| p.leases)
        .unwrap_or_default();
    let mut money = profile::saved_wallet().unwrap_or(0);
    if progress.is_none() && money < profile::STARTING_WALLET_PENCE {
        money = profile::STARTING_WALLET_PENCE;
    }
    let mut registry = FarmRegistry::new_world(me, money, permanent_fields);
    for lease in leases.leases() {
        if let Some(grant) = shop::grant_of_equipment(lease.item) {
            registry.adopt_lease(HOMESTEAD_FARM, me, &grant_key(grant));
        }
    }
    let mut assets = BTreeMap::new();
    assets.insert(
        HOMESTEAD_FARM,
        FarmAssets {
            inventory: Inventory::load(),
            leases,
        },
    );
    EconomyState {
        registry,
        assets,
        host: me.to_string(),
    }
}

/// The part of the old `progress.json` the migration reads.
#[derive(Deserialize, Default)]
struct OldProgress {
    #[serde(default)]
    leases: LeaseLedger,
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_farms::Command as C;

    const AREAS: [(u16, f32); 3] = [(1, 10_000.0), (2, 20_000.0), (3, 25_000.0)];

    fn host() -> Economy {
        profile::save_money_pence(200_000);
        // A story is under way: the wallet is not topped up to the start.
        fs::write(profile::save_dir().join("progress.json"), "{}").unwrap();
        Economy::load_or_new("Host", &[1, 2], &AREAS)
    }

    fn farm(eco: &mut Economy, c: C) -> EconResult {
        let id = eco.request(EconCommand::Farm(c));
        eco.take_result(id).expect("authority answers at once")
    }

    fn remote(eco: &mut Economy, from: &str, cmd: EconCommand) -> EconResult {
        eco.handle_remote(from, &wire::encode(&cmd))
    }

    fn buy(tab: u8, index: u16) -> EconCommand {
        EconCommand::ShopBuy { tab, index }
    }

    /// Index of `grant` in its shop.
    fn find(grant: Grant) -> (u8, u16) {
        for kind in [
            shop::ShopKind::Seeds,
            shop::ShopKind::Tractors,
            shop::ShopKind::Attachments,
        ] {
            if let Some(i) = kind.items().iter().position(|it| it.grant == grant) {
                return (kind.tab(), i as u16);
            }
        }
        panic!("{grant:?} is not for sale");
    }

    fn plough() -> (u8, u16) {
        find(Grant::Attachment(voxel_vehicle::ImplementKind::Plough))
    }

    fn join_member(eco: &mut Economy, name: &str) {
        farm(eco, C::SetOpenJoin(true)).unwrap();
        remote(eco, name, EconCommand::Farm(C::JoinFarm(HOMESTEAD_FARM))).unwrap();
    }

    #[test]
    fn grant_keys_round_trip() {
        for kind in [
            shop::ShopKind::Seeds,
            shop::ShopKind::Tractors,
            shop::ShopKind::Attachments,
        ] {
            for item in kind.items() {
                let key = grant_key(item.grant);
                assert_eq!(grant_from_key(&key), Some(item.grant), "{key}");
            }
        }
        assert_eq!(grant_from_key("tractor:nope"), None);
        assert_eq!(grant_from_key("seed:99"), None);
        assert_eq!(grant_from_key(""), None);
    }

    #[test]
    fn fresh_world_starts_with_the_wallet() {
        profile::with_temp_saves(|| {
            let eco = Economy::load_or_new("Host", &[1, 2], &AREAS);
            assert_eq!(eco.authority(), Authority::Local);
            assert_eq!(eco.balance_pence(), profile::STARTING_WALLET_PENCE);
            assert_eq!(eco.my_farm(), Some(HOMESTEAD_FARM));
            assert_eq!(eco.my_rank(), Some(Rank::Leader));
            let inv = &eco.my_assets().unwrap().inventory;
            assert!(inv.tractors.iter().any(|t| t == "mid"));
        });
    }

    #[test]
    fn host_buys_seeds_and_equipment() {
        profile::with_temp_saves(|| {
            let mut eco = host();
            let (tab, i) = find(Grant::Seed(voxel_field::CropKind::Wheat));
            let id = eco.request(buy(tab, i));
            assert_eq!(
                eco.take_result(id).unwrap().unwrap(),
                "Bought Wheat seed for £45.00"
            );
            assert_eq!(eco.balance_pence(), 195_500);
            assert_eq!(eco.my_assets().unwrap().inventory.seeds[0], 1);
            let (tab, i) = plough();
            let id = eco.request(buy(tab, i));
            assert!(eco.take_result(id).unwrap().is_ok());
            assert_eq!(eco.balance_pence(), 195_500 - 180_000);
            assert!(
                eco.my_assets()
                    .unwrap()
                    .inventory
                    .owns(voxel_vehicle::ImplementKind::Plough)
            );
            // Twice is refused and costs nothing.
            let id = eco.request(buy(tab, i));
            assert!(
                eco.take_result(id)
                    .unwrap()
                    .unwrap_err()
                    .contains("already")
            );
            assert_eq!(eco.balance_pence(), 15_500);
            let effects = eco.take_effects();
            assert!(effects.iter().any(|e| matches!(
                e,
                EconEffect::Granted { farm: 1, leased: false, by, .. } if by == "Host"
            )));
            // Not enough money.
            let (tab, i) = find(Grant::Tractor(voxel_vehicle::TractorKind::Titan));
            let id = eco.request(buy(tab, i));
            assert!(
                eco.take_result(id)
                    .unwrap()
                    .unwrap_err()
                    .contains("Not enough money")
            );
            assert_eq!(eco.take_result(id), None);
        });
    }

    #[test]
    fn ranks_gate_buying_but_not_leasing() {
        profile::with_temp_saves(|| {
            let mut eco = host();
            join_member(&mut eco, "Ann");
            let (tab, i) = plough();
            let err = remote(&mut eco, "Ann", buy(tab, i)).unwrap_err();
            assert_eq!(err, "Your rank can't buy — lease instead.");
            let (ttab, ti) = find(Grant::Tractor(voxel_vehicle::TractorKind::Classic));
            assert!(remote(&mut eco, "Ann", buy(ttab, ti)).is_err());
            // Members lease and spend on consumables.
            let (stab, si) = find(Grant::Fertilizer);
            remote(&mut eco, "Ann", buy(stab, si)).unwrap();
            remote(&mut eco, "Ann", EconCommand::ShopLease { tab, index: i }).unwrap();
            let money = eco.balance_pence();
            assert_eq!(money, 200_000 - 3_500 - 36_000);
            // Another member can't return Ann's lease; the Leader can.
            remote(&mut eco, "Bob", EconCommand::Farm(C::JoinFarm(1))).unwrap();
            let err = remote(&mut eco, "Bob", EconCommand::ShopReturn { tab, index: i });
            assert!(err.unwrap_err().contains("lessee"));
            remote(&mut eco, "Ann", EconCommand::ShopReturn { tab, index: i }).unwrap();
            eco.state
                .registry
                .apply(
                    Actor {
                        name: "Host",
                        host: true,
                    },
                    &C::DevAddMoney { pence: 1_000_000 },
                )
                .unwrap();
            // Promote Ann: now she may buy.
            farm(
                &mut eco,
                C::SetRank {
                    player: "Ann".into(),
                    rank: Rank::Supervisor,
                },
            )
            .unwrap();
            remote(&mut eco, "Ann", buy(tab, i)).unwrap();
        });
    }

    #[test]
    fn member_lease_cap_is_five() {
        profile::with_temp_saves(|| {
            let mut eco = host();
            eco.state
                .registry
                .apply(
                    Actor {
                        name: "Host",
                        host: true,
                    },
                    &C::DevAddMoney { pence: 100_000_000 },
                )
                .unwrap();
            join_member(&mut eco, "Ann");
            let mut ok = 0;
            let mut last = Ok(String::new());
            for kind in [shop::ShopKind::Attachments] {
                for (i, item) in kind.items().iter().enumerate() {
                    if shop::equipment_for(item.grant).is_none() {
                        continue;
                    }
                    // Arrears never occur here, so the cap is what stops us.
                    last = remote(
                        &mut eco,
                        "Ann",
                        EconCommand::ShopLease {
                            tab: kind.tab(),
                            index: i as u16,
                        },
                    );
                    if last.is_ok() {
                        ok += 1;
                    }
                }
            }
            // Front mower is already owned (starter): 5 leases then the cap.
            assert_eq!(ok, 5, "{last:?}");
            assert!(last.unwrap_err().contains("lease limit (5)"));
        });
    }

    #[test]
    fn lease_return_and_rent() {
        profile::with_temp_saves(|| {
            let mut eco = host();
            eco.set_today(0);
            let (tab, i) = plough();
            let id = eco.request(EconCommand::ShopLease { tab, index: i });
            assert!(
                eco.take_result(id)
                    .unwrap()
                    .unwrap()
                    .starts_with("Leased Plough")
            );
            assert_eq!(eco.balance_pence(), 200_000 - 36_000);
            assert_eq!(eco.registry().leases_of("host").len(), 1);
            let effects = eco.take_effects();
            assert!(
                effects
                    .iter()
                    .any(|e| matches!(e, EconEffect::Granted { leased: true, .. }))
            );
            // A day later rent of £27 is billed once.
            eco.daily_tick(1);
            assert_eq!(eco.balance_pence(), 164_000 - 2_700);
            eco.daily_tick(1);
            assert_eq!(eco.balance_pence(), 164_000 - 2_700);
            eco.state
                .registry
                .apply(
                    Actor {
                        name: "Host",
                        host: true,
                    },
                    &C::DevAddMoney { pence: 1_000_000 },
                )
                .unwrap();
            let base = eco.balance_pence();
            // Buying the leased plough ends the lease and bills the day.
            eco.set_today(2);
            let id = eco.request(buy(tab, i));
            assert!(eco.take_result(id).unwrap().is_ok());
            assert!(eco.registry().leases_of("host").is_empty());
            assert!(
                !eco.my_assets()
                    .unwrap()
                    .leases
                    .is_leased(voxel_economy::Equipment::Plough)
            );
            assert_eq!(eco.balance_pence(), base - 2_700 - 180_000);
            // Return path.
            let (tab, i) = find(Grant::Attachment(voxel_vehicle::ImplementKind::Seeder));
            eco.request(EconCommand::ShopLease { tab, index: i });
            eco.take_results();
            let id = eco.request(EconCommand::ShopReturn { tab, index: i });
            assert_eq!(eco.take_result(id).unwrap().unwrap(), "Returned Seed drill");
            assert!(
                eco.take_effects()
                    .iter()
                    .any(|e| matches!(e, EconEffect::Revoked { .. }))
            );
            let id = eco.request(EconCommand::ShopReturn { tab, index: i });
            assert!(eco.take_result(id).unwrap().is_err());
        });
    }

    #[test]
    fn selling_bags_and_spending() {
        profile::with_temp_saves(|| {
            let mut eco = host();
            let id = eco.request(EconCommand::SellProduce {
                produce: Produce::Wheat as u8,
                litres: 100.0,
            });
            assert_eq!(
                eco.take_result(id).unwrap().unwrap(),
                "Sold 100 L of wheat for £80.00"
            );
            assert_eq!(eco.balance_pence(), 208_000);
            for bad in [0.0, -1.0, f32::NAN, 1e9] {
                let id = eco.request(EconCommand::SellProduce {
                    produce: Produce::Grass as u8,
                    litres: bad,
                });
                assert!(eco.take_result(id).unwrap().is_err());
            }
            let id = eco.request(EconCommand::SellProduce {
                produce: 99,
                litres: 5.0,
            });
            assert!(eco.take_result(id).unwrap().is_err());
            let (tab, i) = find(Grant::Fertilizer);
            eco.request(buy(tab, i));
            eco.request(buy(tab, i));
            eco.take_results();
            let take = |eco: &mut Economy, count| {
                let id = eco.request(EconCommand::UseBags {
                    bag: Bag::Fertilizer as u8,
                    count,
                });
                eco.take_result(id).unwrap()
            };
            assert!(take(&mut eco, 3).is_err());
            assert!(take(&mut eco, 2).is_ok());
            assert_eq!(eco.my_assets().unwrap().inventory.fertilizer_bags, 0);
            assert!(take(&mut eco, 1).is_err());
            let id = eco.request(EconCommand::Spend {
                pence: 1_000,
                what: SpendKind::Fuel,
            });
            assert!(eco.take_result(id).unwrap().is_ok());
            assert_eq!(eco.balance_pence(), 208_000 - 7_000 - 1_000);
            let id = eco.request(EconCommand::Spend {
                pence: 10_000_000,
                what: SpendKind::Fuel,
            });
            assert!(eco.take_result(id).unwrap().is_err());
        });
    }

    #[test]
    fn visitors_get_a_clear_message() {
        profile::with_temp_saves(|| {
            let mut eco = host();
            let (tab, i) = plough();
            for cmd in [
                buy(tab, i),
                EconCommand::ShopLease { tab, index: i },
                EconCommand::ShopReturn { tab, index: i },
                EconCommand::Spend {
                    pence: 5,
                    what: SpendKind::Fuel,
                },
                EconCommand::SellProduce {
                    produce: 0,
                    litres: 10.0,
                },
                EconCommand::UseBags { bag: 0, count: 1 },
            ] {
                assert_eq!(
                    remote(&mut eco, "Zed", cmd).unwrap_err(),
                    "Join or create a farm first."
                );
            }
            // Visitors can still found a farm and are then members.
            remote(
                &mut eco,
                "Zed",
                EconCommand::Farm(C::CreateFarm {
                    name: "Zeds Acres".into(),
                }),
            )
            .unwrap();
            assert_eq!(
                eco.registry().farm_of("zed").unwrap().money_pence,
                1_000_000
            );
            assert!(eco.assets(2).is_some());
            // Garbage and host-only commands from guests are refused.
            assert!(eco.handle_remote("Zed", &[250, 1, 2]).is_err());
            assert!(
                remote(
                    &mut eco,
                    "Zed",
                    EconCommand::Farm(C::DevAddMoney { pence: 5 })
                )
                .is_err()
            );
        });
    }

    #[test]
    fn disbanding_drops_assets_and_reports_it() {
        profile::with_temp_saves(|| {
            let mut eco = host();
            remote(
                &mut eco,
                "Zed",
                EconCommand::Farm(C::CreateFarm {
                    name: "Zeds Acres".into(),
                }),
            )
            .unwrap();
            let (tab, i) = find(Grant::Fertilizer);
            remote(&mut eco, "Zed", buy(tab, i)).unwrap();
            eco.take_effects();
            remote(&mut eco, "Zed", EconCommand::Farm(C::Disband)).unwrap();
            assert!(eco.assets(2).is_none());
            assert!(eco.take_effects().iter().any(|e| matches!(
                e,
                EconEffect::Farm(FarmEvent::FarmDisbanded { farm: 2, .. })
            )));
            assert!(eco.assets(1).is_some());
        });
    }

    #[test]
    fn guest_queue_reply_and_snapshots() {
        profile::with_temp_saves(|| {
            let mut host = host();
            join_member(&mut host, "Ann");
            let first = host.take_snapshot_if_changed().expect("changed");
            assert_eq!(host.take_snapshot_if_changed(), None);
            let mut guest = Economy::new_guest("Ann");
            assert_eq!(guest.authority(), Authority::Guest);
            assert_eq!(guest.balance_pence(), 0);
            assert_eq!(guest.my_farm(), None);
            assert!(guest.apply_snapshot(&first));
            assert!(!guest.apply_snapshot(&[9, 9, 9]));
            assert_eq!(guest.my_farm(), Some(1));
            assert_eq!(guest.my_rank(), Some(Rank::Member));
            assert_eq!(guest.balance_pence(), 200_000);
            assert!(guest.my_assets().is_some());
            // Request: queued, answered later.
            let (stab, si) = find(Grant::Fertilizer);
            let id = guest.request(buy(stab, si));
            assert_eq!(guest.pending(), 1);
            assert_eq!(guest.take_result(id), None);
            let out = guest.take_outbox();
            assert_eq!(out.len(), 1);
            assert!(guest.take_outbox().is_empty());
            assert_eq!(out[0].0, id);
            let reply = host.handle_remote("Ann", &out[0].1);
            assert!(reply.is_ok());
            guest.handle_reply(id, reply);
            guest.handle_reply(id, Err("late duplicate".into()));
            assert_eq!(guest.pending(), 0);
            assert!(guest.take_result(id).unwrap().is_ok());
            // The host's state moved; the guest follows with the snapshot.
            let snap = host.take_snapshot_if_changed().unwrap();
            guest.apply_snapshot(&snap);
            assert_eq!(guest.balance_pence(), 196_500);
            assert_eq!(guest.my_assets().unwrap().inventory.fertilizer_bags, 1);
            // A guest never hands out effects.
            assert!(guest.take_effects().is_empty());
            assert!(guest.handle_remote("x", &out[0].1).is_err());
        });
    }

    #[test]
    fn request_ids_wrap() {
        profile::with_temp_saves(|| {
            let mut eco = host();
            eco.next_id = RequestId::MAX;
            let a = eco.request(EconCommand::Spend {
                pence: 1,
                what: SpendKind::Other,
            });
            let b = eco.request(EconCommand::Spend {
                pence: 1,
                what: SpendKind::Other,
            });
            assert_eq!((a, b), (RequestId::MAX, 0));
            assert!(eco.take_result(a).is_some() && eco.take_result(b).is_some());
        });
    }

    #[test]
    fn migrates_wallet_inventory_and_leases() {
        profile::with_temp_saves(|| {
            profile::save_money_pence(77_000);
            let inv = Inventory {
                seeds: [3, 0, 0, 0, 0, 0],
                fertilizer_bags: 2,
                ..Inventory::default()
            };
            let dir = profile::save_dir();
            fs::write(
                dir.join("inventory.json"),
                serde_json::to_string(&inv).unwrap(),
            )
            .unwrap();
            let mut ledger = LeaseLedger::default();
            ledger
                .start(voxel_economy::Equipment::Plough, 5, 1_000_000)
                .unwrap();
            let progress = format!("{{\"leases\":{}}}", serde_json::to_string(&ledger).unwrap());
            fs::write(dir.join("progress.json"), progress).unwrap();

            let eco = Economy::load_or_new("Host", &[1, 2], &AREAS);
            assert_eq!(eco.balance_pence(), 77_000);
            let a = eco.my_assets().unwrap();
            assert_eq!(a.inventory.seeds[0], 3);
            assert_eq!(a.inventory.fertilizer_bags, 2);
            assert!(a.leases.is_leased(voxel_economy::Equipment::Plough));
            assert_eq!(eco.registry().leases_of("Host")[0].key, "implement:plough");
            assert_eq!(eco.registry().field_owner(2), Some(1));
            assert!(eco.registry().is_permanent(1));
            assert_eq!(eco.registry().land_price_pence(3), Some(6_000_000));
            assert!(dir.join("farms.json").exists());
        });
    }

    #[test]
    fn farms_json_round_trips_and_wins_over_old_files() {
        profile::with_temp_saves(|| {
            let mut eco = host();
            join_member(&mut eco, "Ann");
            let (tab, i) = find(Grant::Fertilizer);
            remote(&mut eco, "Ann", buy(tab, i)).unwrap();
            profile::save_money_pence(5);
            let again = Economy::load_or_new("Host", &[1, 2], &AREAS);
            assert_eq!(again.balance_pence(), 196_500);
            assert_eq!(again.registry().rank_of("ann"), Some(Rank::Member));
            assert_eq!(again.my_assets().unwrap().inventory.fertilizer_bags, 1);
            assert_eq!(again.snapshot(), eco.snapshot());
        });
    }

    #[test]
    fn renamed_host_keeps_the_homestead() {
        profile::with_temp_saves(|| {
            drop(host());
            let eco = Economy::load_or_new("Hannah", &[1, 2], &AREAS);
            assert_eq!(eco.my_farm(), Some(HOMESTEAD_FARM));
            assert_eq!(eco.my_rank(), Some(Rank::Leader));
            assert_eq!(eco.registry().farm(1).unwrap().name, "Hannah's Farm");
            assert_eq!(eco.balance_pence(), 200_000);
        });
    }

    #[test]
    fn snapshots_are_compact_and_decode() {
        profile::with_temp_saves(|| {
            let eco = host();
            let snap = eco.snapshot();
            assert!(snap.len() < 4_000, "{} bytes", snap.len());
            let state = wire::decode::<EconomyState>(&snap).unwrap();
            assert_eq!(state.registry.rev(), eco.registry().rev());
        });
    }

    #[test]
    fn one_per_world_items_are_refused_before_money_moves() {
        profile::with_temp_saves(|| {
            let mut eco = host();
            remote(
                &mut eco,
                "Ann",
                EconCommand::Farm(C::CreateFarm {
                    name: "Ann Farm".into(),
                }),
            )
            .unwrap();
            eco.dev_add_money_for("Ann", 500_000_000).unwrap();
            eco.set_unavailable(vec!["harvester".into()]);
            let (tab, index) = find(Grant::Harvester);
            let money = |e: &Economy| e.registry().farm_of("Ann").unwrap().money_pence;
            let before = money(&eco);
            let r = remote(&mut eco, "Ann", buy(tab, index));
            assert_eq!(r, Err(UNAVAILABLE_TEXT.to_string()));
            let r = remote(&mut eco, "Ann", EconCommand::ShopLease { tab, index });
            assert_eq!(r, Err(UNAVAILABLE_TEXT.to_string()));
            assert_eq!(money(&eco), before, "no money moved");
            // Once the world has none, the same purchase goes through.
            eco.set_unavailable(Vec::new());
            assert!(remote(&mut eco, "Ann", buy(tab, index)).is_ok());
            assert!(money(&eco) < before);
        });
    }
}
