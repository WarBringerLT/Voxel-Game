//! Farms (companies), Farming-Simulator style.
//!
//! Every player belongs to at most one farm. A farm has a name (shown as the
//! `[Name] ` prefix of its members' name tags), money, owned fields, members
//! with ranks, an open-join flag and pending invites. The host applies every
//! [`Command`] (`FarmRegistry::apply`), checks permissions and broadcasts the
//! encoded registry; guests only send commands and show snapshots.
//!
//! OWNER: worker W1. Contract: `AI/FARMS_MP_PLAN.md`. The public items below
//! are fixed; add more as needed.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// Farm id. `0` is never a farm.
pub type FarmId = u16;
pub const NO_FARM: FarmId = 0;
/// The farm created with the world: owns the permanent homestead fields,
/// its first Leader is the host. Can't be disbanded.
pub const HOMESTEAD_FARM: FarmId = 1;
/// Money a newly created farm starts with (£10,000).
pub const NEW_FARM_START_PENCE: i64 = 1_000_000;
/// Land price per hectare (£24,000).
pub const LAND_PENCE_PER_HA: i64 = 2_400_000;
/// Selling land returns this share (per mille) of its price.
pub const LAND_SELL_PERMILLE: i64 = 900;
/// Farm names: 3–24 chars of letters, digits, spaces, `'`, `-`, `.`, `&`;
/// unique case-insensitively; trimmed.
pub const FARM_NAME_MIN: usize = 3;
pub const FARM_NAME_MAX: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Rank {
    Member,
    Supervisor,
    Leader,
}

impl Rank {
    pub fn label(self) -> &'static str {
        match self {
            Rank::Member => "Member",
            Rank::Supervisor => "Supervisor",
            Rank::Leader => "Leader",
        }
    }

    /// Leases one player of this rank may hold at once (5 / 20 / 100).
    pub fn lease_cap(self) -> u32 {
        match self {
            Rank::Member => 5,
            Rank::Supervisor => 20,
            Rank::Leader => 100,
        }
    }

    /// Buy/sell vehicles, equipment and land with farm money.
    pub fn can_buy(self) -> bool {
        self >= Rank::Supervisor
    }

    /// Send invites.
    pub fn can_invite(self) -> bool {
        self >= Rank::Supervisor
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// As the player typed it (names compare case-insensitively).
    pub name: String,
    pub rank: Rank,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Farm {
    pub id: FarmId,
    pub name: String,
    pub money_pence: i64,
    /// Anyone may join (as Member) without an invite.
    pub open_join: bool,
    pub members: Vec<Member>,
    /// Owned field numbers (map numbering, `world_sync`).
    pub fields: BTreeSet<u16>,
    /// Map/minimap colour index (0..8), stable per farm.
    pub colour: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invite {
    pub farm: FarmId,
    pub player: String,
    pub from: String,
}

/// A lease a player holds for their farm (`key` is the game's item key,
/// e.g. `implement:plough`). Rent itself is billed by the game ledger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseTag {
    pub farm: FarmId,
    pub lessee: String,
    pub key: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Host checkbox: other players may use the F8 developer menu.
    pub guest_dev_menu: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpendKind {
    Seeds,
    Fertilizer,
    Fuel,
    Repair,
    Rent,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EarnKind {
    Produce,
    Other,
}

/// Everything a player can ask the host to do to the farms.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Command {
    CreateFarm {
        name: String,
    },
    /// Leader.
    RenameFarm {
        name: String,
    },
    /// Leader.
    SetOpenJoin(bool),
    /// Open farms only (else an invite is needed).
    JoinFarm(FarmId),
    /// Not the Leader while others remain (transfer first or disband).
    LeaveFarm,
    /// Leader; never the homestead farm.
    Disband,
    /// Supervisor+.
    Invite {
        player: String,
    },
    /// Supervisor+.
    CancelInvite {
        player: String,
    },
    AcceptInvite(FarmId),
    DeclineInvite(FarmId),
    /// Leader only (promote/demote Member <-> Supervisor).
    SetRank {
        player: String,
        rank: Rank,
    },
    /// Leader: anyone but self. Supervisor: Members only.
    Kick {
        player: String,
    },
    /// Leader → another member (old Leader becomes Supervisor).
    TransferLeader {
        player: String,
    },
    /// Supervisor+.
    BuyLand(u16),
    /// Supervisor+; never a permanent field.
    SellLand(u16),
    /// Any member: consumables and services.
    Spend {
        pence: i64,
        what: SpendKind,
    },
    /// Any member: sales.
    Earn {
        pence: i64,
        what: EarnKind,
    },
    /// Supervisor+: vehicles, attachments, headers bought outright.
    BuyEquipment {
        key: String,
        pence: i64,
    },
    /// Supervisor+.
    SellEquipment {
        key: String,
        pence: i64,
    },
    /// Any member under their rank's cap; `upfront_pence` is debited.
    StartLease {
        key: String,
        upfront_pence: i64,
    },
    /// The lessee or a Supervisor+.
    EndLease {
        key: String,
    },
    /// Host only.
    SetGuestDevMenu(bool),
    /// Host only (F8): adds money to the actor's farm.
    DevAddMoney {
        pence: i64,
    },
}

/// Who sends a command (the host applies its own commands as `host: true`).
#[derive(Debug, Clone, Copy)]
pub struct Actor<'a> {
    pub name: &'a str,
    pub host: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum FarmError {
    #[error("You are not in a farm.")]
    NotInFarm,
    #[error("You are already in a farm. Leave it first.")]
    AlreadyInFarm,
    #[error("Your rank can't do that.")]
    NoPermission,
    #[error("That farm no longer exists.")]
    NoSuchFarm,
    #[error("That player is not in your farm.")]
    NoSuchPlayer,
    #[error("A farm with that name already exists.")]
    NameTaken,
    #[error("Farm names are 3 to 24 letters, digits or spaces.")]
    BadName,
    #[error("Your farm doesn't have enough money.")]
    NotEnoughMoney,
    #[error("This farm is invite only.")]
    InviteOnly,
    #[error("You have no invite from that farm.")]
    NotInvited,
    #[error("That player already has an invite from your farm.")]
    AlreadyInvited,
    #[error("You have reached your lease limit ({cap}).")]
    LeaseCap { cap: u32 },
    #[error("That lease doesn't exist.")]
    NoSuchLease,
    #[error("Someone already owns that field.")]
    FieldOwned,
    #[error("Your farm doesn't own that field.")]
    FieldNotOwned,
    #[error("This field is part of the homestead and can't be sold.")]
    PermanentField,
    #[error("Unknown field.")]
    NoSuchField,
    #[error("Make someone else Leader first, or disband the farm.")]
    LeaderMustTransfer,
    #[error("The homestead farm can't be disbanded.")]
    HomesteadCannotDisband,
    #[error("You can't do that to yourself.")]
    NotYourself,
    #[error("Only the host can do that.")]
    HostOnly,
    #[error("Invalid amount.")]
    BadAmount,
}

/// What a successful command changed (the game reacts: spawn, toast…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FarmEvent {
    FarmCreated {
        farm: FarmId,
    },
    FarmRenamed {
        farm: FarmId,
    },
    FarmDisbanded {
        farm: FarmId,
        members: Vec<String>,
        fields: Vec<u16>,
    },
    MemberJoined {
        farm: FarmId,
        player: String,
    },
    MemberLeft {
        farm: FarmId,
        player: String,
        kicked: bool,
    },
    RankChanged {
        farm: FarmId,
        player: String,
        rank: Rank,
    },
    InviteSent {
        farm: FarmId,
        player: String,
    },
    InviteClosed {
        farm: FarmId,
        player: String,
    },
    LandBought {
        farm: FarmId,
        field: u16,
    },
    LandSold {
        farm: FarmId,
        field: u16,
    },
    MoneyChanged {
        farm: FarmId,
    },
    EquipmentBought {
        farm: FarmId,
        key: String,
    },
    EquipmentSold {
        farm: FarmId,
        key: String,
    },
    LeaseStarted {
        farm: FarmId,
        key: String,
        lessee: String,
    },
    LeaseEnded {
        farm: FarmId,
        key: String,
    },
    SettingsChanged,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FarmRegistry {
    farms: BTreeMap<FarmId, Farm>,
    invites: Vec<Invite>,
    leases: Vec<LeaseTag>,
    permanent_fields: BTreeSet<u16>,
    field_area_m2: BTreeMap<u16, f32>,
    pub settings: Settings,
    rev: u32,
    next_id: FarmId,
}

impl FarmRegistry {
    /// A new world: the homestead farm ("{host}'s Farm"), `host` as Leader,
    /// `start_pence`, owning `permanent_fields` for good.
    pub fn new_world(host: &str, start_pence: i64, permanent_fields: &[u16]) -> Self {
        todo!("W1 {host} {start_pence} {permanent_fields:?}")
    }

    /// Field areas (m²) for land prices; unknown fields can't be traded.
    pub fn set_field_areas(&mut self, areas: impl IntoIterator<Item = (u16, f32)>) {
        let _ = areas.into_iter().count();
        todo!("W1")
    }

    /// Validates and applies one command. Increments `rev` on success.
    pub fn apply(&mut self, actor: Actor<'_>, cmd: &Command) -> Result<Vec<FarmEvent>, FarmError> {
        todo!("W1 {actor:?} {cmd:?}")
    }

    /// Changes on every successful apply (snapshots are sent when it moves).
    pub fn rev(&self) -> u32 {
        todo!("W1")
    }

    pub fn farms(&self) -> Vec<&Farm> {
        todo!("W1")
    }

    pub fn farm(&self, id: FarmId) -> Option<&Farm> {
        todo!("W1 {id}")
    }

    pub fn farm_of(&self, player: &str) -> Option<&Farm> {
        todo!("W1 {player}")
    }

    pub fn rank_of(&self, player: &str) -> Option<Rank> {
        todo!("W1 {player}")
    }

    pub fn invites_for(&self, player: &str) -> Vec<&Invite> {
        todo!("W1 {player}")
    }

    pub fn invites_from(&self, farm: FarmId) -> Vec<&Invite> {
        todo!("W1 {farm}")
    }

    pub fn field_owner(&self, field: u16) -> Option<FarmId> {
        todo!("W1 {field}")
    }

    pub fn is_permanent(&self, field: u16) -> bool {
        todo!("W1 {field}")
    }

    pub fn field_area_m2(&self, field: u16) -> Option<f32> {
        todo!("W1 {field}")
    }

    /// Buy price (`LAND_PENCE_PER_HA` × area, rounded to £100).
    pub fn land_price_pence(&self, field: u16) -> Option<i64> {
        todo!("W1 {field}")
    }

    pub fn land_sell_pence(&self, field: u16) -> Option<i64> {
        todo!("W1 {field}")
    }

    /// FS rule: only members of the owning farm work a field.
    pub fn can_work_field(&self, player: &str, field: u16) -> bool {
        todo!("W1 {player} {field}")
    }

    /// Drive / hitch / use equipment owned by `owner`.
    pub fn can_use_equipment(&self, player: &str, owner: FarmId) -> bool {
        todo!("W1 {player} {owner}")
    }

    pub fn leases_of(&self, player: &str) -> Vec<&LeaseTag> {
        todo!("W1 {player}")
    }

    pub fn leases_of_farm(&self, farm: FarmId) -> Vec<&LeaseTag> {
        todo!("W1 {farm}")
    }

    /// `"[Farm Name] player"`, or the bare name without a farm.
    pub fn display_name(&self, player: &str) -> String {
        todo!("W1 {player}")
    }

    /// Compact binary snapshot (postcard).
    pub fn encode(&self) -> Vec<u8> {
        todo!("W1")
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        todo!("W1 {}", bytes.len())
    }
}

/// Command wire form (postcard).
pub fn encode_command(cmd: &Command) -> Vec<u8> {
    todo!("W1 {cmd:?}")
}

pub fn decode_command(bytes: &[u8]) -> Option<Command> {
    todo!("W1 {}", bytes.len())
}
