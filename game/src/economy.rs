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
#![allow(dead_code)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use voxel_farms::{FarmId, FarmRegistry, Rank, SpendKind};

/// Request id (wraps), echoed in replies.
pub type RequestId = u16;

/// One farm's game-side assets.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FarmAssets {
    pub inventory: crate::shop::Inventory,
    pub leases: voxel_economy::LeaseLedger,
}

/// Everything replicated to guests (and saved as `farms.json` by the host).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EconomyState {
    pub registry: FarmRegistry,
    pub assets: BTreeMap<FarmId, FarmAssets>,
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

pub struct Economy {
    _private: (),
}

impl Economy {
    /// Single player / host: loads `farms.json` from the active save slot,
    /// or builds a new world (homestead farm led by `me`, starting wallet,
    /// `permanent_fields`), migrating an old `wallet.json`,
    /// `inventory.json` and the story lease ledger into the homestead farm.
    pub fn load_or_new(me: &str, permanent_fields: &[u16], field_areas: &[(u16, f32)]) -> Self {
        todo!("W1 {me} {permanent_fields:?} {}", field_areas.len())
    }

    /// Guest: empty until the first snapshot.
    pub fn new_guest(me: &str) -> Self {
        todo!("W1 {me}")
    }

    pub fn authority(&self) -> Authority {
        todo!("W1")
    }

    /// Host/SP: writes `farms.json` (skips when saving is disabled).
    pub fn save(&self) {
        todo!("W1")
    }

    /// This player's name (as on the network).
    pub fn me(&self) -> &str {
        todo!("W1")
    }

    pub fn state(&self) -> &EconomyState {
        todo!("W1")
    }

    pub fn registry(&self) -> &FarmRegistry {
        todo!("W1")
    }

    pub fn my_farm(&self) -> Option<FarmId> {
        todo!("W1")
    }

    pub fn my_rank(&self) -> Option<Rank> {
        todo!("W1")
    }

    /// My farm's money (0 without a farm).
    pub fn balance_pence(&self) -> i64 {
        todo!("W1")
    }

    /// My farm's assets (None without a farm).
    pub fn my_assets(&self) -> Option<&FarmAssets> {
        todo!("W1")
    }

    pub fn assets(&self, farm: FarmId) -> Option<&FarmAssets> {
        todo!("W1 {farm}")
    }

    /// Applies (authority) or queues (guest). The result arrives through
    /// [`Self::take_results`] with this id.
    pub fn request(&mut self, cmd: EconCommand) -> RequestId {
        todo!("W1 {cmd:?}")
    }

    /// Guest: commands to send to the host, encoded.
    pub fn take_outbox(&mut self) -> Vec<(RequestId, Vec<u8>)> {
        todo!("W1")
    }

    /// Host: a guest's command. Returns the reply to send back.
    pub fn handle_remote(&mut self, from: &str, body: &[u8]) -> EconResult {
        todo!("W1 {from} {}", body.len())
    }

    /// Guest: the host's reply to one of our requests.
    pub fn handle_reply(&mut self, id: RequestId, result: EconResult) {
        todo!("W1 {id} {result:?}")
    }

    /// Finished requests (UI shows the text).
    pub fn take_results(&mut self) -> Vec<(RequestId, EconResult)> {
        todo!("W1")
    }

    /// Host/SP: world effects of applied commands (own and guests').
    pub fn take_effects(&mut self) -> Vec<EconEffect> {
        todo!("W1")
    }

    /// Host: the encoded state when it changed since the last call.
    pub fn take_snapshot_if_changed(&mut self) -> Option<Vec<u8>> {
        todo!("W1")
    }

    /// Host: the encoded state now (for a new guest).
    pub fn snapshot(&self) -> Vec<u8> {
        todo!("W1")
    }

    /// Guest: replaces the state.
    pub fn apply_snapshot(&mut self, body: &[u8]) -> bool {
        todo!("W1 {}", body.len())
    }

    /// Host/SP: lease rent once per game day.
    pub fn daily_tick(&mut self, day: u64) {
        todo!("W1 {day}")
    }

    /// Pending requests (UI "Working…").
    pub fn pending(&self) -> usize {
        todo!("W1")
    }
}
