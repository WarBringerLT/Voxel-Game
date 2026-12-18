//! Farms (companies), Farming-Simulator style.
//!
//! Every player belongs to at most one farm. A farm has a name (shown as the
//! `[Name] ` prefix of its members' name tags), money, owned fields, members
//! with ranks, an open-join flag and pending invites. The host applies every
//! [`Command`] (`FarmRegistry::apply`), checks permissions and broadcasts the
//! encoded registry; guests only send commands and show snapshots.
//!
//! Pure logic, no I/O. OWNER: worker W1. Contract: `AI/FARMS_MP_PLAN.md`. The public items below
//! are fixed; add more as needed.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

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
    #[error("Your farm already has that.")]
    AlreadyLeased,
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

/// Longest player name an invite may carry.
const PLAYER_NAME_MAX: usize = 32;
/// Longest equipment / lease key.
const KEY_MAX: usize = 64;
/// Largest single money amount a command may carry (£1 trillion).
const MAX_PENCE: i64 = 100_000_000_000_000;
/// Distinct map colours.
pub const FARM_COLOURS: u8 = 8;

/// Postcard helpers shared with the game (the game crate has no direct
/// postcard dependency).
pub mod wire {
    use super::{DeserializeOwned, Serialize};

    pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
        postcard::to_allocvec(value).unwrap_or_default()
    }

    pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
        postcard::from_bytes(bytes).ok()
    }
}

fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// Trims, collapses inner space runs and checks length and characters.
pub fn clean_farm_name(raw: &str) -> Result<String, FarmError> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let n = name.chars().count();
    let ok_char = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '\'' | '-' | '.' | '&');
    if !(FARM_NAME_MIN..=FARM_NAME_MAX).contains(&n) || !name.chars().all(ok_char) {
        return Err(FarmError::BadName);
    }
    Ok(name)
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
        let host = host.trim();
        let host: String = if host.is_empty() {
            "Farmer".into()
        } else {
            host.chars().take(FARM_NAME_MAX - 7).collect()
        };
        let fields: BTreeSet<u16> = permanent_fields.iter().copied().collect();
        let mut farms = BTreeMap::new();
        farms.insert(
            HOMESTEAD_FARM,
            Farm {
                id: HOMESTEAD_FARM,
                name: format!("{host}'s Farm"),
                money_pence: start_pence,
                open_join: false,
                members: vec![Member {
                    name: host,
                    rank: Rank::Leader,
                }],
                fields: fields.clone(),
                colour: 0,
            },
        );
        Self {
            farms,
            permanent_fields: fields,
            next_id: HOMESTEAD_FARM + 1,
            ..Self::default()
        }
    }

    /// Field areas (m²) for land prices; unknown fields can't be traded.
    pub fn set_field_areas(&mut self, areas: impl IntoIterator<Item = (u16, f32)>) {
        for (field, area) in areas {
            if area.is_finite() && area > 0.0 {
                self.field_area_m2.insert(field, area);
            }
        }
    }

    /// Validates and applies one command. Increments `rev` on success.
    pub fn apply(&mut self, actor: Actor<'_>, cmd: &Command) -> Result<Vec<FarmEvent>, FarmError> {
        let mut work = self.clone();
        let events = work.apply_inner(actor, cmd)?;
        work.rev = self.rev.wrapping_add(1);
        *self = work;
        Ok(events)
    }

    fn farm_id_of(&self, player: &str) -> Option<FarmId> {
        self.farms
            .values()
            .find(|f| f.members.iter().any(|m| same(&m.name, player)))
            .map(|f| f.id)
    }

    fn mine(&self, actor: Actor<'_>) -> Result<(FarmId, Rank), FarmError> {
        let id = self.farm_id_of(actor.name).ok_or(FarmError::NotInFarm)?;
        let rank = self.rank_of(actor.name).ok_or(FarmError::NotInFarm)?;
        Ok((id, rank))
    }

    fn name_free(&self, name: &str, except: Option<FarmId>) -> bool {
        !self
            .farms
            .values()
            .any(|f| Some(f.id) != except && same(&f.name, name))
    }

    fn free_colour(&self) -> u8 {
        (0..FARM_COLOURS)
            .find(|c| !self.farms.values().any(|f| f.colour == *c))
            .unwrap_or(((self.next_id.max(1) - 1) % u16::from(FARM_COLOURS)) as u8)
    }

    fn drop_invites_of(&mut self, player: &str, events: &mut Vec<FarmEvent>) {
        self.invites.retain(|i| {
            let drop = same(&i.player, player);
            if drop {
                events.push(FarmEvent::InviteClosed {
                    farm: i.farm,
                    player: i.player.clone(),
                });
            }
            !drop
        });
    }

    fn add_member(&mut self, farm: FarmId, player: &str, events: &mut Vec<FarmEvent>) {
        if let Some(f) = self.farms.get_mut(&farm) {
            f.members.push(Member {
                name: player.to_string(),
                rank: Rank::Member,
            });
        }
        self.drop_invites_of(player, events);
        events.push(FarmEvent::MemberJoined {
            farm,
            player: player.to_string(),
        });
    }

    /// Removes the farm: members farmless, fields free, leases and invites gone.
    fn remove_farm(&mut self, farm: FarmId, events: &mut Vec<FarmEvent>) {
        let Some(f) = self.farms.remove(&farm) else {
            return;
        };
        self.leases.retain(|l| l.farm != farm);
        self.invites.retain(|i| {
            let drop = i.farm == farm;
            if drop {
                events.push(FarmEvent::InviteClosed {
                    farm,
                    player: i.player.clone(),
                });
            }
            !drop
        });
        events.push(FarmEvent::FarmDisbanded {
            farm,
            members: f.members.into_iter().map(|m| m.name).collect(),
            fields: f.fields.into_iter().collect(),
        });
    }

    /// A leaving player's leases stay with the farm, held by its Leader.
    fn hand_over_leases(&mut self, farm: FarmId, leaving: &str) {
        let leader = self
            .farms
            .get(&farm)
            .and_then(|f| f.members.iter().find(|m| m.rank == Rank::Leader))
            .map(|m| m.name.clone());
        for l in &mut self.leases {
            if l.farm == farm
                && same(&l.lessee, leaving)
                && let Some(leader) = &leader
            {
                l.lessee = leader.clone();
            }
        }
    }

    fn money(&mut self, farm: FarmId) -> &mut i64 {
        &mut self.farms.get_mut(&farm).expect("farm exists").money_pence
    }

    fn apply_inner(
        &mut self,
        actor: Actor<'_>,
        cmd: &Command,
    ) -> Result<Vec<FarmEvent>, FarmError> {
        let mut ev = Vec::new();
        let check_amount = |p: i64| {
            if (0..=MAX_PENCE).contains(&p) {
                Ok(p)
            } else {
                Err(FarmError::BadAmount)
            }
        };
        let check_key = |k: &str| {
            if k.is_empty() || k.len() > KEY_MAX {
                Err(FarmError::BadAmount)
            } else {
                Ok(())
            }
        };
        match cmd {
            Command::CreateFarm { name } => {
                if self.farm_id_of(actor.name).is_some() {
                    return Err(FarmError::AlreadyInFarm);
                }
                if actor.name.trim().is_empty() {
                    return Err(FarmError::NotInFarm);
                }
                let name = clean_farm_name(name)?;
                if !self.name_free(&name, None) {
                    return Err(FarmError::NameTaken);
                }
                let id = self.next_id.max(HOMESTEAD_FARM + 1);
                self.next_id = id.checked_add(1).ok_or(FarmError::BadAmount)?;
                let colour = self.free_colour();
                self.farms.insert(
                    id,
                    Farm {
                        id,
                        name,
                        money_pence: NEW_FARM_START_PENCE,
                        open_join: false,
                        members: vec![Member {
                            name: actor.name.to_string(),
                            rank: Rank::Leader,
                        }],
                        fields: BTreeSet::new(),
                        colour,
                    },
                );
                self.drop_invites_of(actor.name, &mut ev);
                ev.push(FarmEvent::FarmCreated { farm: id });
            }
            Command::RenameFarm { name } => {
                let (farm, rank) = self.mine(actor)?;
                if rank != Rank::Leader {
                    return Err(FarmError::NoPermission);
                }
                let name = clean_farm_name(name)?;
                if !self.name_free(&name, Some(farm)) {
                    return Err(FarmError::NameTaken);
                }
                self.farms.get_mut(&farm).expect("farm").name = name;
                ev.push(FarmEvent::FarmRenamed { farm });
            }
            Command::SetOpenJoin(open) => {
                let (farm, rank) = self.mine(actor)?;
                if rank != Rank::Leader {
                    return Err(FarmError::NoPermission);
                }
                self.farms.get_mut(&farm).expect("farm").open_join = *open;
                ev.push(FarmEvent::SettingsChanged);
            }
            Command::JoinFarm(id) => {
                if self.farm_id_of(actor.name).is_some() {
                    return Err(FarmError::AlreadyInFarm);
                }
                let farm = self.farms.get(id).ok_or(FarmError::NoSuchFarm)?;
                if !farm.open_join {
                    return Err(FarmError::InviteOnly);
                }
                self.add_member(*id, actor.name, &mut ev);
            }
            Command::LeaveFarm => {
                let (farm, rank) = self.mine(actor)?;
                let n = self.farms[&farm].members.len();
                if rank == Rank::Leader && n > 1 {
                    return Err(FarmError::LeaderMustTransfer);
                }
                if rank == Rank::Leader {
                    if farm == HOMESTEAD_FARM {
                        return Err(FarmError::HomesteadCannotDisband);
                    }
                    self.remove_farm(farm, &mut ev);
                } else {
                    self.hand_over_leases(farm, actor.name);
                    self.farms
                        .get_mut(&farm)
                        .expect("farm")
                        .members
                        .retain(|m| !same(&m.name, actor.name));
                    ev.push(FarmEvent::MemberLeft {
                        farm,
                        player: actor.name.to_string(),
                        kicked: false,
                    });
                }
            }
            Command::Disband => {
                let (farm, rank) = self.mine(actor)?;
                if rank != Rank::Leader {
                    return Err(FarmError::NoPermission);
                }
                if farm == HOMESTEAD_FARM {
                    return Err(FarmError::HomesteadCannotDisband);
                }
                self.remove_farm(farm, &mut ev);
            }
            Command::Invite { player } => {
                let (farm, rank) = self.mine(actor)?;
                if !rank.can_invite() {
                    return Err(FarmError::NoPermission);
                }
                let player = player.trim();
                if player.is_empty() || player.chars().count() > PLAYER_NAME_MAX {
                    return Err(FarmError::NoSuchPlayer);
                }
                if self.farms[&farm]
                    .members
                    .iter()
                    .any(|m| same(&m.name, player))
                {
                    return Err(FarmError::AlreadyInFarm);
                }
                if self
                    .invites
                    .iter()
                    .any(|i| i.farm == farm && same(&i.player, player))
                {
                    return Err(FarmError::AlreadyInvited);
                }
                self.invites.push(Invite {
                    farm,
                    player: player.to_string(),
                    from: actor.name.to_string(),
                });
                ev.push(FarmEvent::InviteSent {
                    farm,
                    player: player.to_string(),
                });
            }
            Command::CancelInvite { player } => {
                let (farm, rank) = self.mine(actor)?;
                if !rank.can_invite() {
                    return Err(FarmError::NoPermission);
                }
                let at = self
                    .invites
                    .iter()
                    .position(|i| i.farm == farm && same(&i.player, player))
                    .ok_or(FarmError::NotInvited)?;
                let inv = self.invites.remove(at);
                ev.push(FarmEvent::InviteClosed {
                    farm,
                    player: inv.player,
                });
            }
            Command::AcceptInvite(id) => {
                if self.farm_id_of(actor.name).is_some() {
                    return Err(FarmError::AlreadyInFarm);
                }
                if !self
                    .invites
                    .iter()
                    .any(|i| i.farm == *id && same(&i.player, actor.name))
                {
                    return Err(FarmError::NotInvited);
                }
                if !self.farms.contains_key(id) {
                    return Err(FarmError::NoSuchFarm);
                }
                self.add_member(*id, actor.name, &mut ev);
            }
            Command::DeclineInvite(id) => {
                let at = self
                    .invites
                    .iter()
                    .position(|i| i.farm == *id && same(&i.player, actor.name))
                    .ok_or(FarmError::NotInvited)?;
                let inv = self.invites.remove(at);
                ev.push(FarmEvent::InviteClosed {
                    farm: *id,
                    player: inv.player,
                });
            }
            Command::SetRank { player, rank: to } => {
                let (farm, rank) = self.mine(actor)?;
                if rank != Rank::Leader {
                    return Err(FarmError::NoPermission);
                }
                if same(player, actor.name) {
                    return Err(FarmError::NotYourself);
                }
                if *to == Rank::Leader {
                    return Err(FarmError::NoPermission);
                }
                let m = self
                    .farms
                    .get_mut(&farm)
                    .expect("farm")
                    .members
                    .iter_mut()
                    .find(|m| same(&m.name, player))
                    .ok_or(FarmError::NoSuchPlayer)?;
                m.rank = *to;
                ev.push(FarmEvent::RankChanged {
                    farm,
                    player: m.name.clone(),
                    rank: *to,
                });
            }
            Command::Kick { player } => {
                let (farm, rank) = self.mine(actor)?;
                if same(player, actor.name) {
                    return Err(FarmError::NotYourself);
                }
                let target = self.farms[&farm]
                    .members
                    .iter()
                    .find(|m| same(&m.name, player))
                    .cloned()
                    .ok_or(FarmError::NoSuchPlayer)?;
                let allowed = match rank {
                    Rank::Leader => true,
                    Rank::Supervisor => target.rank == Rank::Member,
                    Rank::Member => false,
                };
                if !allowed {
                    return Err(FarmError::NoPermission);
                }
                self.hand_over_leases(farm, &target.name);
                self.farms
                    .get_mut(&farm)
                    .expect("farm")
                    .members
                    .retain(|m| !same(&m.name, &target.name));
                ev.push(FarmEvent::MemberLeft {
                    farm,
                    player: target.name,
                    kicked: true,
                });
            }
            Command::TransferLeader { player } => {
                let (farm, rank) = self.mine(actor)?;
                if rank != Rank::Leader {
                    return Err(FarmError::NoPermission);
                }
                if same(player, actor.name) {
                    return Err(FarmError::NotYourself);
                }
                let f = self.farms.get_mut(&farm).expect("farm");
                if !f.members.iter().any(|m| same(&m.name, player)) {
                    return Err(FarmError::NoSuchPlayer);
                }
                let mut new_leader = String::new();
                for m in &mut f.members {
                    if same(&m.name, player) {
                        m.rank = Rank::Leader;
                        new_leader = m.name.clone();
                    } else if same(&m.name, actor.name) {
                        m.rank = Rank::Supervisor;
                    }
                }
                ev.push(FarmEvent::RankChanged {
                    farm,
                    player: new_leader,
                    rank: Rank::Leader,
                });
                ev.push(FarmEvent::RankChanged {
                    farm,
                    player: actor.name.to_string(),
                    rank: Rank::Supervisor,
                });
            }
            Command::BuyLand(field) => {
                let (farm, rank) = self.mine(actor)?;
                if !rank.can_buy() {
                    return Err(FarmError::NoPermission);
                }
                let price = self
                    .land_price_pence(*field)
                    .ok_or(FarmError::NoSuchField)?;
                if self.field_owner(*field).is_some() {
                    return Err(FarmError::FieldOwned);
                }
                if *self.money(farm) < price {
                    return Err(FarmError::NotEnoughMoney);
                }
                *self.money(farm) -= price;
                self.farms
                    .get_mut(&farm)
                    .expect("farm")
                    .fields
                    .insert(*field);
                ev.push(FarmEvent::LandBought {
                    farm,
                    field: *field,
                });
                ev.push(FarmEvent::MoneyChanged { farm });
            }
            Command::SellLand(field) => {
                let (farm, rank) = self.mine(actor)?;
                if !rank.can_buy() {
                    return Err(FarmError::NoPermission);
                }
                if self.is_permanent(*field) {
                    return Err(FarmError::PermanentField);
                }
                let back = self.land_sell_pence(*field).ok_or(FarmError::NoSuchField)?;
                if self.field_owner(*field) != Some(farm) {
                    return Err(FarmError::FieldNotOwned);
                }
                let f = self.farms.get_mut(&farm).expect("farm");
                f.fields.remove(field);
                f.money_pence = f.money_pence.saturating_add(back);
                ev.push(FarmEvent::LandSold {
                    farm,
                    field: *field,
                });
                ev.push(FarmEvent::MoneyChanged { farm });
            }
            Command::Spend { pence, what } => {
                let (farm, _) = self.mine(actor)?;
                if *pence <= 0 || *pence > MAX_PENCE {
                    return Err(FarmError::BadAmount);
                }
                if *what != SpendKind::Rent && *self.money(farm) < *pence {
                    return Err(FarmError::NotEnoughMoney);
                }
                *self.money(farm) -= *pence;
                ev.push(FarmEvent::MoneyChanged { farm });
            }
            Command::Earn { pence, .. } => {
                let (farm, _) = self.mine(actor)?;
                if *pence <= 0 || *pence > MAX_PENCE {
                    return Err(FarmError::BadAmount);
                }
                let m = self.money(farm);
                *m = m.saturating_add(*pence);
                ev.push(FarmEvent::MoneyChanged { farm });
            }
            Command::BuyEquipment { key, pence } => {
                let (farm, rank) = self.mine(actor)?;
                if !rank.can_buy() {
                    return Err(FarmError::NoPermission);
                }
                check_key(key)?;
                let pence = check_amount(*pence)?;
                if *self.money(farm) < pence {
                    return Err(FarmError::NotEnoughMoney);
                }
                *self.money(farm) -= pence;
                ev.push(FarmEvent::EquipmentBought {
                    farm,
                    key: key.clone(),
                });
                ev.push(FarmEvent::MoneyChanged { farm });
            }
            Command::SellEquipment { key, pence } => {
                let (farm, rank) = self.mine(actor)?;
                if !rank.can_buy() {
                    return Err(FarmError::NoPermission);
                }
                check_key(key)?;
                let pence = check_amount(*pence)?;
                let m = self.money(farm);
                *m = m.saturating_add(pence);
                ev.push(FarmEvent::EquipmentSold {
                    farm,
                    key: key.clone(),
                });
                ev.push(FarmEvent::MoneyChanged { farm });
            }
            Command::StartLease { key, upfront_pence } => {
                let (farm, rank) = self.mine(actor)?;
                check_key(key)?;
                let pence = check_amount(*upfront_pence)?;
                let cap = rank.lease_cap();
                let held = self
                    .leases
                    .iter()
                    .filter(|l| l.farm == farm && same(&l.lessee, actor.name))
                    .count() as u32;
                if held >= cap {
                    return Err(FarmError::LeaseCap { cap });
                }
                if self.leases.iter().any(|l| l.farm == farm && l.key == *key) {
                    return Err(FarmError::AlreadyLeased);
                }
                if *self.money(farm) < pence {
                    return Err(FarmError::NotEnoughMoney);
                }
                *self.money(farm) -= pence;
                self.leases.push(LeaseTag {
                    farm,
                    lessee: actor.name.to_string(),
                    key: key.clone(),
                });
                ev.push(FarmEvent::LeaseStarted {
                    farm,
                    key: key.clone(),
                    lessee: actor.name.to_string(),
                });
                ev.push(FarmEvent::MoneyChanged { farm });
            }
            Command::EndLease { key } => {
                let (farm, rank) = self.mine(actor)?;
                let at = self
                    .leases
                    .iter()
                    .position(|l| l.farm == farm && l.key == *key)
                    .ok_or(FarmError::NoSuchLease)?;
                if !same(&self.leases[at].lessee, actor.name) && rank < Rank::Supervisor {
                    return Err(FarmError::NoPermission);
                }
                self.leases.remove(at);
                ev.push(FarmEvent::LeaseEnded {
                    farm,
                    key: key.clone(),
                });
            }
            Command::SetGuestDevMenu(on) => {
                if !actor.host {
                    return Err(FarmError::HostOnly);
                }
                self.settings.guest_dev_menu = *on;
                ev.push(FarmEvent::SettingsChanged);
            }
            Command::DevAddMoney { pence } => {
                if !actor.host {
                    return Err(FarmError::HostOnly);
                }
                let (farm, _) = self.mine(actor)?;
                if *pence <= 0 || *pence > MAX_PENCE {
                    return Err(FarmError::BadAmount);
                }
                let m = self.money(farm);
                *m = m.saturating_add(*pence);
                ev.push(FarmEvent::MoneyChanged { farm });
            }
        }
        Ok(ev)
    }

    /// Migration: records a lease that already exists in the game ledger
    /// (no money moves). Duplicates of a farm's key are ignored.
    pub fn adopt_lease(&mut self, farm: FarmId, lessee: &str, key: &str) {
        if self.farms.contains_key(&farm)
            && !self.leases.iter().any(|l| l.farm == farm && l.key == key)
        {
            self.leases.push(LeaseTag {
                farm,
                lessee: lessee.to_string(),
                key: key.to_string(),
            });
            self.rev = self.rev.wrapping_add(1);
        }
    }

    /// A player was renamed (the host changed their nickname between runs):
    /// membership, invites and leases follow. Ignored when `to` already
    /// belongs to someone or `from` is unknown.
    pub fn rename_member(&mut self, from: &str, to: &str) -> bool {
        let to = to.trim();
        if to.is_empty() || same(from, to) && from == to {
            return false;
        }
        if self.farm_id_of(from).is_none() || self.farm_id_of(to).is_some_and(|_| !same(from, to)) {
            return false;
        }
        for f in self.farms.values_mut() {
            for m in &mut f.members {
                if same(&m.name, from) {
                    m.name = to.to_string();
                }
            }
        }
        for l in &mut self.leases {
            if same(&l.lessee, from) {
                l.lessee = to.to_string();
            }
        }
        for i in &mut self.invites {
            if same(&i.from, from) {
                i.from = to.to_string();
            }
        }
        self.rev = self.rev.wrapping_add(1);
        true
    }

    /// The farm's Leader (money for system charges like rent is booked by them).
    pub fn leader_of(&self, farm: FarmId) -> Option<&str> {
        self.farms
            .get(&farm)?
            .members
            .iter()
            .find(|m| m.rank == Rank::Leader)
            .map(|m| m.name.as_str())
    }

    /// Changes on every successful apply (snapshots are sent when it moves).
    pub fn rev(&self) -> u32 {
        self.rev
    }

    pub fn farms(&self) -> Vec<&Farm> {
        self.farms.values().collect()
    }

    pub fn farm(&self, id: FarmId) -> Option<&Farm> {
        self.farms.get(&id)
    }

    pub fn farm_of(&self, player: &str) -> Option<&Farm> {
        self.farm_id_of(player).and_then(|id| self.farms.get(&id))
    }

    pub fn rank_of(&self, player: &str) -> Option<Rank> {
        self.farm_of(player)?
            .members
            .iter()
            .find(|m| same(&m.name, player))
            .map(|m| m.rank)
    }

    pub fn invites_for(&self, player: &str) -> Vec<&Invite> {
        self.invites
            .iter()
            .filter(|i| same(&i.player, player))
            .collect()
    }

    pub fn invites_from(&self, farm: FarmId) -> Vec<&Invite> {
        self.invites.iter().filter(|i| i.farm == farm).collect()
    }

    pub fn field_owner(&self, field: u16) -> Option<FarmId> {
        self.farms
            .values()
            .find(|f| f.fields.contains(&field))
            .map(|f| f.id)
    }

    pub fn is_permanent(&self, field: u16) -> bool {
        self.permanent_fields.contains(&field)
    }

    pub fn field_area_m2(&self, field: u16) -> Option<f32> {
        self.field_area_m2.get(&field).copied()
    }

    /// Buy price (`LAND_PENCE_PER_HA` × area, rounded to £100).
    pub fn land_price_pence(&self, field: u16) -> Option<i64> {
        let ha = f64::from(self.field_area_m2(field)?) / 10_000.0;
        let raw = (ha * LAND_PENCE_PER_HA as f64).round() as i64;
        Some(((raw + 5_000) / 10_000) * 10_000)
    }

    pub fn land_sell_pence(&self, field: u16) -> Option<i64> {
        Some(self.land_price_pence(field)? * LAND_SELL_PERMILLE / 1000)
    }

    /// FS rule: only members of the owning farm work a field.
    pub fn can_work_field(&self, player: &str, field: u16) -> bool {
        match (self.farm_id_of(player), self.field_owner(field)) {
            (Some(mine), Some(owner)) => mine == owner,
            _ => false,
        }
    }

    /// Drive / hitch / use equipment owned by `owner`.
    pub fn can_use_equipment(&self, player: &str, owner: FarmId) -> bool {
        owner != NO_FARM && self.farm_id_of(player) == Some(owner)
    }

    pub fn leases_of(&self, player: &str) -> Vec<&LeaseTag> {
        self.leases
            .iter()
            .filter(|l| same(&l.lessee, player))
            .collect()
    }

    pub fn leases_of_farm(&self, farm: FarmId) -> Vec<&LeaseTag> {
        self.leases.iter().filter(|l| l.farm == farm).collect()
    }

    /// `"[Farm Name] player"`, or the bare name without a farm.
    pub fn display_name(&self, player: &str) -> String {
        match self.farm_of(player) {
            Some(f) => format!("[{}] {player}", f.name),
            None => player.to_string(),
        }
    }

    /// Compact binary snapshot (postcard).
    pub fn encode(&self) -> Vec<u8> {
        wire::encode(self)
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        wire::decode(bytes)
    }
}

/// Command wire form (postcard).
pub fn encode_command(cmd: &Command) -> Vec<u8> {
    wire::encode(cmd)
}

pub fn decode_command(bytes: &[u8]) -> Option<Command> {
    wire::decode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "Host";

    fn act(name: &str) -> Actor<'_> {
        Actor {
            name,
            host: name == HOST,
        }
    }

    fn world() -> FarmRegistry {
        let mut r = FarmRegistry::new_world(HOST, 100_000, &[1, 2]);
        r.set_field_areas([(1, 10_000.0), (2, 20_000.0), (3, 25_000.0), (4, 4_321.0)]);
        r
    }

    /// Host leads farm 1 with Sup (Supervisor) and Mem (Member).
    fn team() -> FarmRegistry {
        let mut r = world();
        r.apply(act(HOST), &Command::SetOpenJoin(true)).unwrap();
        for p in ["Sup", "Mem"] {
            r.apply(act(p), &Command::JoinFarm(1)).unwrap();
        }
        r.apply(
            act(HOST),
            &Command::SetRank {
                player: "sup".into(),
                rank: Rank::Supervisor,
            },
        )
        .unwrap();
        r
    }

    fn ok(r: &mut FarmRegistry, who: &str, c: Command) -> Vec<FarmEvent> {
        r.apply(act(who), &c)
            .unwrap_or_else(|e| panic!("{c:?}: {e}"))
    }

    fn err(r: &mut FarmRegistry, who: &str, c: Command) -> FarmError {
        let before = r.clone();
        let e = r.apply(act(who), &c).unwrap_err();
        assert_eq!(*r, before, "failed command must not change anything");
        e
    }

    #[test]
    fn new_world_has_homestead() {
        let r = world();
        let f = r.farm(1).unwrap();
        assert_eq!(f.name, "Host's Farm");
        assert_eq!(f.colour, 0);
        assert_eq!(f.money_pence, 100_000);
        assert_eq!(r.rank_of("host"), Some(Rank::Leader));
        assert_eq!(r.field_owner(1), Some(1));
        assert!(r.is_permanent(2));
        assert!(!r.is_permanent(3));
        assert_eq!(r.display_name("Host"), "[Host's Farm] Host");
        assert_eq!(r.display_name("Nobody"), "Nobody");
    }

    #[test]
    fn long_host_names_fit() {
        let r = FarmRegistry::new_world("AVeryLongPlayerNameIndeedYes", 0, &[]);
        assert!(r.farm(1).unwrap().name.chars().count() <= FARM_NAME_MAX);
    }

    #[test]
    fn farm_names() {
        assert_eq!(
            clean_farm_name("  Green   Acres "),
            Ok("Green Acres".into())
        );
        assert_eq!(clean_farm_name("O'Neil & Co."), Ok("O'Neil & Co.".into()));
        assert_eq!(clean_farm_name("ab"), Err(FarmError::BadName));
        assert_eq!(clean_farm_name("   "), Err(FarmError::BadName));
        assert_eq!(clean_farm_name(&"x".repeat(25)), Err(FarmError::BadName));
        assert!(clean_farm_name(&"x".repeat(24)).is_ok());
        assert_eq!(clean_farm_name("Bad<name>"), Err(FarmError::BadName));
        assert_eq!(clean_farm_name("Line\nbreak"), Ok("Line break".into()));
        assert_eq!(clean_farm_name("[Tag] x"), Err(FarmError::BadName));
    }

    #[test]
    fn create_farm_rules() {
        let mut r = world();
        let ev = ok(
            &mut r,
            "Ann",
            Command::CreateFarm {
                name: "Green Acres".into(),
            },
        );
        assert_eq!(ev, vec![FarmEvent::FarmCreated { farm: 2 }]);
        let f = r.farm(2).unwrap();
        assert_eq!(f.money_pence, NEW_FARM_START_PENCE);
        assert_eq!(f.colour, 1);
        assert_eq!(r.rank_of("ann"), Some(Rank::Leader));
        assert_eq!(
            err(
                &mut r,
                "Ann",
                Command::CreateFarm {
                    name: "Other One".into()
                }
            ),
            FarmError::AlreadyInFarm
        );
        assert_eq!(
            err(
                &mut r,
                "Bob",
                Command::CreateFarm {
                    name: "green ACRES".into()
                }
            ),
            FarmError::NameTaken
        );
        assert_eq!(
            err(
                &mut r,
                "Bob",
                Command::CreateFarm {
                    name: "host's farm".into()
                }
            ),
            FarmError::NameTaken
        );
        assert_eq!(
            err(&mut r, "Bob", Command::CreateFarm { name: "x".into() }),
            FarmError::BadName
        );
        // Host is already in the homestead.
        assert_eq!(
            err(
                &mut r,
                HOST,
                Command::CreateFarm {
                    name: "Second".into()
                }
            ),
            FarmError::AlreadyInFarm
        );
    }

    #[test]
    fn colours_are_distinct_then_cycle() {
        let mut r = world();
        for i in 0..9 {
            let p = format!("P{i}");
            ok(
                &mut r,
                &p,
                Command::CreateFarm {
                    name: format!("Farm {i}x"),
                },
            );
        }
        let colours: Vec<u8> = r.farms().iter().map(|f| f.colour).collect();
        assert_eq!(colours.len(), 10);
        assert!(colours.iter().all(|&c| c < FARM_COLOURS));
        let first8: BTreeSet<_> = colours.iter().take(8).collect();
        assert_eq!(first8.len(), 8);
    }

    #[test]
    fn rename_rules() {
        let mut r = team();
        ok(
            &mut r,
            "Ann",
            Command::CreateFarm {
                name: "Green Acres".into(),
            },
        );
        assert_eq!(
            err(
                &mut r,
                "Sup",
                Command::RenameFarm {
                    name: "New Name".into()
                }
            ),
            FarmError::NoPermission
        );
        assert_eq!(
            err(
                &mut r,
                "Mem",
                Command::RenameFarm {
                    name: "New Name".into()
                }
            ),
            FarmError::NoPermission
        );
        assert_eq!(
            err(
                &mut r,
                HOST,
                Command::RenameFarm {
                    name: "green acres".into()
                }
            ),
            FarmError::NameTaken
        );
        assert_eq!(
            err(
                &mut r,
                "Zed",
                Command::RenameFarm {
                    name: "New Name".into()
                }
            ),
            FarmError::NotInFarm
        );
        // Changing only the case of your own name is fine.
        ok(
            &mut r,
            "Ann",
            Command::RenameFarm {
                name: "GREEN acres".into(),
            },
        );
        ok(
            &mut r,
            HOST,
            Command::RenameFarm {
                name: "Hillside".into(),
            },
        );
        assert_eq!(r.display_name("Mem"), "[Hillside] Mem");
    }

    #[test]
    fn open_join_and_invites_flow() {
        let mut r = world();
        assert_eq!(
            err(&mut r, "Ann", Command::JoinFarm(1)),
            FarmError::InviteOnly
        );
        assert_eq!(
            err(&mut r, "Ann", Command::JoinFarm(9)),
            FarmError::NoSuchFarm
        );
        assert_eq!(
            err(&mut r, "Ann", Command::AcceptInvite(1)),
            FarmError::NotInvited
        );
        ok(
            &mut r,
            HOST,
            Command::Invite {
                player: "Ann".into(),
            },
        );
        assert_eq!(
            err(
                &mut r,
                HOST,
                Command::Invite {
                    player: "ann".into()
                }
            ),
            FarmError::AlreadyInvited
        );
        assert_eq!(
            err(
                &mut r,
                HOST,
                Command::Invite {
                    player: "host".into()
                }
            ),
            FarmError::AlreadyInFarm
        );
        assert_eq!(r.invites_for("ANN").len(), 1);
        assert_eq!(r.invites_from(1).len(), 1);
        // Another farm also invites Ann.
        ok(
            &mut r,
            "Bob",
            Command::CreateFarm {
                name: "Bobs Barn".into(),
            },
        );
        ok(
            &mut r,
            "Bob",
            Command::Invite {
                player: "Ann".into(),
            },
        );
        assert_eq!(r.invites_for("Ann").len(), 2);
        // Accepting drops the other invite.
        let ev = ok(&mut r, "Ann", Command::AcceptInvite(1));
        assert!(ev.contains(&FarmEvent::MemberJoined {
            farm: 1,
            player: "Ann".into()
        }));
        assert!(r.invites_for("Ann").is_empty());
        assert_eq!(r.rank_of("Ann"), Some(Rank::Member));
        // Decline and cancel.
        ok(
            &mut r,
            HOST,
            Command::Invite {
                player: "Cy".into(),
            },
        );
        ok(
            &mut r,
            "Bob",
            Command::Invite {
                player: "Cy".into(),
            },
        );
        ok(&mut r, "Cy", Command::DeclineInvite(1));
        assert_eq!(r.invites_for("Cy").len(), 1);
        assert_eq!(
            err(&mut r, "Cy", Command::DeclineInvite(1)),
            FarmError::NotInvited
        );
        ok(
            &mut r,
            "Bob",
            Command::CancelInvite {
                player: "cy".into(),
            },
        );
        assert!(r.invites_for("Cy").is_empty());
        assert_eq!(
            err(
                &mut r,
                "Bob",
                Command::CancelInvite {
                    player: "Cy".into()
                }
            ),
            FarmError::NotInvited
        );
        // Open join works and clears invites.
        ok(&mut r, "Bob", Command::SetOpenJoin(true));
        ok(
            &mut r,
            HOST,
            Command::Invite {
                player: "Dee".into(),
            },
        );
        ok(&mut r, "Dee", Command::JoinFarm(2));
        assert!(r.invites_for("Dee").is_empty());
        assert_eq!(
            err(&mut r, "Dee", Command::JoinFarm(2)),
            FarmError::AlreadyInFarm
        );
        assert_eq!(
            err(&mut r, "Dee", Command::AcceptInvite(1)),
            FarmError::AlreadyInFarm
        );
    }

    #[test]
    fn member_cannot_invite() {
        let mut r = team();
        assert_eq!(
            err(
                &mut r,
                "Mem",
                Command::Invite {
                    player: "Ann".into()
                }
            ),
            FarmError::NoPermission
        );
        ok(
            &mut r,
            "Sup",
            Command::Invite {
                player: "Ann".into(),
            },
        );
        assert_eq!(
            err(
                &mut r,
                "Mem",
                Command::CancelInvite {
                    player: "Ann".into()
                }
            ),
            FarmError::NoPermission
        );
        ok(
            &mut r,
            "Sup",
            Command::CancelInvite {
                player: "Ann".into(),
            },
        );
        assert_eq!(
            err(
                &mut r,
                "Ann",
                Command::Invite {
                    player: "Bob".into()
                }
            ),
            FarmError::NotInFarm
        );
    }

    #[test]
    fn rank_changes_are_leader_only() {
        let mut r = team();
        let set = |p: &str, rank| Command::SetRank {
            player: p.into(),
            rank,
        };
        assert_eq!(
            err(&mut r, "Sup", set("Mem", Rank::Supervisor)),
            FarmError::NoPermission
        );
        assert_eq!(
            err(&mut r, "Mem", set("Sup", Rank::Member)),
            FarmError::NoPermission
        );
        assert_eq!(
            err(&mut r, HOST, set("Host", Rank::Member)),
            FarmError::NotYourself
        );
        assert_eq!(
            err(&mut r, HOST, set("Mem", Rank::Leader)),
            FarmError::NoPermission
        );
        assert_eq!(
            err(&mut r, HOST, set("Ghost", Rank::Member)),
            FarmError::NoSuchPlayer
        );
        ok(&mut r, HOST, set("Mem", Rank::Supervisor));
        assert_eq!(r.rank_of("Mem"), Some(Rank::Supervisor));
        ok(&mut r, HOST, set("Mem", Rank::Member));
        assert_eq!(r.rank_of("Mem"), Some(Rank::Member));
    }

    #[test]
    fn kick_matrix() {
        let mut r = team();
        let kick = |p: &str| Command::Kick { player: p.into() };
        assert_eq!(err(&mut r, "Mem", kick("Sup")), FarmError::NoPermission);
        assert_eq!(err(&mut r, "Sup", kick("Host")), FarmError::NoPermission);
        assert_eq!(err(&mut r, "Sup", kick("Sup")), FarmError::NotYourself);
        assert_eq!(err(&mut r, HOST, kick("Host")), FarmError::NotYourself);
        assert_eq!(err(&mut r, HOST, kick("Ghost")), FarmError::NoSuchPlayer);
        // Supervisor kicks a Member; the Member's lease stays with the farm.
        ok(
            &mut r,
            "Mem",
            Command::StartLease {
                key: "implement:seeder".into(),
                upfront_pence: 0,
            },
        );
        let ev = ok(&mut r, "Sup", kick("mem"));
        assert_eq!(
            ev,
            vec![FarmEvent::MemberLeft {
                farm: 1,
                player: "Mem".into(),
                kicked: true
            }]
        );
        assert!(r.farm_of("Mem").is_none());
        assert_eq!(r.leases_of("Mem").len(), 0);
        assert!(
            r.leases_of("Host")
                .iter()
                .any(|l| l.key == "implement:seeder")
        );
        // The Leader kicks a Supervisor.
        ok(&mut r, HOST, kick("Sup"));
        assert!(r.farm_of("Sup").is_none());
    }

    #[test]
    fn leaving_and_leader_transfer() {
        let mut r = team();
        assert_eq!(
            err(&mut r, HOST, Command::LeaveFarm),
            FarmError::LeaderMustTransfer
        );
        assert_eq!(
            err(
                &mut r,
                "Sup",
                Command::TransferLeader {
                    player: "Mem".into()
                }
            ),
            FarmError::NoPermission
        );
        assert_eq!(
            err(
                &mut r,
                HOST,
                Command::TransferLeader {
                    player: "Host".into()
                }
            ),
            FarmError::NotYourself
        );
        assert_eq!(
            err(
                &mut r,
                HOST,
                Command::TransferLeader {
                    player: "Ghost".into()
                }
            ),
            FarmError::NoSuchPlayer
        );
        ok(&mut r, "Mem", Command::LeaveFarm);
        assert!(r.farm_of("Mem").is_none());
        ok(
            &mut r,
            HOST,
            Command::TransferLeader {
                player: "sup".into(),
            },
        );
        assert_eq!(r.rank_of("Sup"), Some(Rank::Leader));
        assert_eq!(r.rank_of("Host"), Some(Rank::Supervisor));
        ok(&mut r, HOST, Command::LeaveFarm);
        // The homestead keeps its Leader: a sole Leader can't leave it.
        assert_eq!(
            err(&mut r, "Sup", Command::LeaveFarm),
            FarmError::HomesteadCannotDisband
        );
        assert_eq!(
            err(&mut r, "Sup", Command::Disband),
            FarmError::HomesteadCannotDisband
        );
        assert!(r.farm(1).is_some());
    }

    #[test]
    fn sole_leader_leaving_deletes_a_farm() {
        let mut r = world();
        ok(
            &mut r,
            "Ann",
            Command::CreateFarm {
                name: "Green Acres".into(),
            },
        );
        let ev = ok(&mut r, "Ann", Command::LeaveFarm);
        assert!(matches!(
            &ev[..],
            [FarmEvent::FarmDisbanded { farm: 2, .. }]
        ));
        assert!(r.farm(2).is_none());
        assert!(r.farm_of("Ann").is_none());
    }

    #[test]
    fn disband_cleans_up() {
        let mut r = world();
        ok(
            &mut r,
            "Ann",
            Command::CreateFarm {
                name: "Green Acres".into(),
            },
        );
        ok(&mut r, "Ann", Command::SetOpenJoin(true));
        ok(&mut r, "Bob", Command::JoinFarm(2));
        ok(
            &mut r,
            "Ann",
            Command::Invite {
                player: "Cy".into(),
            },
        );
        ok(
            &mut r,
            "Ann",
            Command::BuyEquipment {
                key: "k".into(),
                pence: 1,
            },
        );
        ok(
            &mut r,
            "Bob",
            Command::StartLease {
                key: "implement:plough".into(),
                upfront_pence: 10,
            },
        );
        // Give Ann land: tweak money then buy.
        ok(&mut r, HOST, Command::DevAddMoney { pence: 1 });
        r.farms.get_mut(&2).unwrap().money_pence = 10_000_000;
        ok(&mut r, "Ann", Command::BuyLand(3));
        assert_eq!(
            err(&mut r, "Bob", Command::Disband),
            FarmError::NoPermission
        );
        let ev = ok(&mut r, "Ann", Command::Disband);
        assert!(ev.contains(&FarmEvent::FarmDisbanded {
            farm: 2,
            members: vec!["Ann".into(), "Bob".into()],
            fields: vec![3],
        }));
        assert!(r.farm(2).is_none());
        assert!(r.farm_of("Ann").is_none() && r.farm_of("Bob").is_none());
        assert_eq!(r.field_owner(3), None);
        assert!(r.leases_of("Bob").is_empty());
        assert!(r.invites_for("Cy").is_empty());
        assert!(r.leases_of_farm(2).is_empty());
        assert_eq!(
            err(&mut r, HOST, Command::Disband),
            FarmError::HomesteadCannotDisband
        );
        // Names and ids are free / fresh again.
        ok(
            &mut r,
            "Ann",
            Command::CreateFarm {
                name: "Green Acres".into(),
            },
        );
        assert_eq!(r.farm_of("Ann").unwrap().id, 3);
    }

    #[test]
    fn money_commands() {
        let mut r = team();
        let spend = |pence, what| Command::Spend { pence, what };
        ok(&mut r, "Mem", spend(1_000, SpendKind::Seeds));
        assert_eq!(r.farm(1).unwrap().money_pence, 99_000);
        assert_eq!(
            err(&mut r, "Mem", spend(0, SpendKind::Fuel)),
            FarmError::BadAmount
        );
        assert_eq!(
            err(&mut r, "Mem", spend(-5, SpendKind::Fuel)),
            FarmError::BadAmount
        );
        assert_eq!(
            err(&mut r, "Mem", spend(99_001, SpendKind::Repair)),
            FarmError::NotEnoughMoney
        );
        assert_eq!(
            err(&mut r, "Zed", spend(1, SpendKind::Fuel)),
            FarmError::NotInFarm
        );
        // Rent may overdraw.
        ok(&mut r, "Host", spend(200_000, SpendKind::Rent));
        assert_eq!(r.farm(1).unwrap().money_pence, -101_000);
        assert_eq!(
            err(&mut r, "Mem", spend(1, SpendKind::Other)),
            FarmError::NotEnoughMoney
        );
        ok(
            &mut r,
            "Mem",
            Command::Earn {
                pence: 500_000,
                what: EarnKind::Produce,
            },
        );
        assert_eq!(r.farm(1).unwrap().money_pence, 399_000);
        assert_eq!(
            err(
                &mut r,
                "Mem",
                Command::Earn {
                    pence: 0,
                    what: EarnKind::Other
                }
            ),
            FarmError::BadAmount
        );
        // Overflow guards.
        assert_eq!(
            err(
                &mut r,
                "Mem",
                Command::Earn {
                    pence: i64::MAX,
                    what: EarnKind::Other
                }
            ),
            FarmError::BadAmount
        );
    }

    #[test]
    fn equipment_needs_rank_and_money() {
        let mut r = team();
        let buy = |k: &str, p| Command::BuyEquipment {
            key: k.into(),
            pence: p,
        };
        assert_eq!(
            err(&mut r, "Mem", buy("tractor:mid", 10)),
            FarmError::NoPermission
        );
        ok(&mut r, "Sup", buy("tractor:mid", 60_000));
        assert_eq!(r.farm(1).unwrap().money_pence, 40_000);
        assert_eq!(
            err(&mut r, "Sup", buy("tractor:mid", 40_001)),
            FarmError::NotEnoughMoney
        );
        assert_eq!(
            err(&mut r, "Sup", buy("tractor:mid", -1)),
            FarmError::BadAmount
        );
        assert_eq!(err(&mut r, "Sup", buy("", 1)), FarmError::BadAmount);
        let sell = |k: &str, p| Command::SellEquipment {
            key: k.into(),
            pence: p,
        };
        assert_eq!(
            err(&mut r, "Mem", sell("tractor:mid", 10)),
            FarmError::NoPermission
        );
        ok(&mut r, HOST, sell("tractor:mid", 50_000));
        assert_eq!(r.farm(1).unwrap().money_pence, 90_000);
    }

    #[test]
    fn lease_caps_per_rank() {
        let mut r = team();
        r.farms.get_mut(&1).unwrap().money_pence = 1_000_000_000;
        let lease = |i: u32| Command::StartLease {
            key: format!("k{i}"),
            upfront_pence: 1,
        };
        for i in 0..5 {
            ok(&mut r, "Mem", lease(i));
        }
        assert_eq!(err(&mut r, "Mem", lease(5)), FarmError::LeaseCap { cap: 5 });
        for i in 100..120 {
            ok(&mut r, "Sup", lease(i));
        }
        assert_eq!(
            err(&mut r, "Sup", lease(120)),
            FarmError::LeaseCap { cap: 20 }
        );
        // A key the farm already leases can't be leased twice.
        assert_eq!(err(&mut r, HOST, lease(0)), FarmError::AlreadyLeased);
        for i in 200..300 {
            ok(&mut r, HOST, lease(i));
        }
        assert_eq!(
            err(&mut r, HOST, lease(300)),
            FarmError::LeaseCap { cap: 100 }
        );
        assert_eq!(r.leases_of("mem").len(), 5);
        // Ending one frees a slot.
        ok(&mut r, "Mem", Command::EndLease { key: "k0".into() });
        ok(&mut r, "Mem", lease(5));
    }

    #[test]
    fn end_lease_permissions() {
        let mut r = team();
        ok(
            &mut r,
            "Mem",
            Command::StartLease {
                key: "a".into(),
                upfront_pence: 100,
            },
        );
        ok(
            &mut r,
            HOST,
            Command::StartLease {
                key: "b".into(),
                upfront_pence: 100,
            },
        );
        assert_eq!(r.farm(1).unwrap().money_pence, 99_800);
        assert_eq!(
            err(&mut r, "Mem", Command::EndLease { key: "b".into() }),
            FarmError::NoPermission
        );
        assert_eq!(
            err(&mut r, "Mem", Command::EndLease { key: "zz".into() }),
            FarmError::NoSuchLease
        );
        ok(&mut r, "Sup", Command::EndLease { key: "a".into() });
        ok(&mut r, "Sup", Command::EndLease { key: "b".into() });
        assert!(r.leases_of_farm(1).is_empty());
        assert_eq!(
            err(
                &mut r,
                "Mem",
                Command::StartLease {
                    key: "c".into(),
                    upfront_pence: 1_000_000
                }
            ),
            FarmError::NotEnoughMoney
        );
    }

    #[test]
    fn land_prices_and_trading() {
        let mut r = team();
        r.farms.get_mut(&1).unwrap().money_pence = 100_000_000;
        // 2.5 ha × £24,000 = £60,000.
        assert_eq!(r.land_price_pence(3), Some(6_000_000));
        assert_eq!(r.land_sell_pence(3), Some(5_400_000));
        // 0.4321 ha → 1_037_040 → rounded to £100 = 1_040_000? (1_037_040 → 1_040_000/100 pence)
        assert_eq!(r.land_price_pence(4), Some(1_040_000));
        assert_eq!(r.land_price_pence(99), None);
        assert_eq!(
            err(&mut r, "Mem", Command::BuyLand(3)),
            FarmError::NoPermission
        );
        assert_eq!(
            err(&mut r, "Sup", Command::BuyLand(99)),
            FarmError::NoSuchField
        );
        assert_eq!(
            err(&mut r, "Sup", Command::BuyLand(1)),
            FarmError::FieldOwned
        );
        ok(&mut r, "Sup", Command::BuyLand(3));
        assert_eq!(r.farm(1).unwrap().money_pence, 94_000_000);
        assert_eq!(r.field_owner(3), Some(1));
        assert_eq!(
            err(&mut r, "Sup", Command::BuyLand(3)),
            FarmError::FieldOwned
        );
        assert_eq!(
            err(&mut r, "Sup", Command::SellLand(1)),
            FarmError::PermanentField
        );
        assert_eq!(
            err(&mut r, "Mem", Command::SellLand(3)),
            FarmError::NoPermission
        );
        assert_eq!(
            err(&mut r, "Sup", Command::SellLand(99)),
            FarmError::NoSuchField
        );
        assert_eq!(
            err(&mut r, "Sup", Command::SellLand(4)),
            FarmError::FieldNotOwned
        );
        // Another farm can't sell it either.
        ok(
            &mut r,
            "Ann",
            Command::CreateFarm {
                name: "Green Acres".into(),
            },
        );
        assert_eq!(
            err(&mut r, "Ann", Command::SellLand(3)),
            FarmError::FieldNotOwned
        );
        assert_eq!(
            err(&mut r, "Ann", Command::BuyLand(3)),
            FarmError::FieldOwned
        );
        assert_eq!(
            err(&mut r, "Ann", Command::BuyLand(3)),
            FarmError::FieldOwned
        );
        assert_eq!(
            err(&mut r, "Ann", Command::BuyLand(4)),
            FarmError::NotEnoughMoney
        );
    }

    #[test]
    fn work_and_equipment_rights() {
        let mut r = team();
        ok(
            &mut r,
            "Ann",
            Command::CreateFarm {
                name: "Green Acres".into(),
            },
        );
        assert!(r.can_work_field("Mem", 1));
        assert!(!r.can_work_field("Ann", 1));
        assert!(!r.can_work_field("Zed", 1));
        assert!(!r.can_work_field("Mem", 3));
        assert!(r.can_use_equipment("mem", 1));
        assert!(!r.can_use_equipment("Ann", 1));
        assert!(r.can_use_equipment("Ann", 2));
        assert!(!r.can_use_equipment("Zed", 1));
        assert!(!r.can_use_equipment("Zed", NO_FARM));
    }

    #[test]
    fn host_only_commands() {
        let mut r = team();
        assert_eq!(
            err(&mut r, "Sup", Command::SetGuestDevMenu(true)),
            FarmError::HostOnly
        );
        assert_eq!(
            err(&mut r, "Sup", Command::DevAddMoney { pence: 5 }),
            FarmError::HostOnly
        );
        ok(&mut r, HOST, Command::SetGuestDevMenu(true));
        assert!(r.settings.guest_dev_menu);
        ok(&mut r, HOST, Command::DevAddMoney { pence: 5 });
        assert_eq!(r.farm(1).unwrap().money_pence, 100_005);
        assert_eq!(
            err(&mut r, HOST, Command::DevAddMoney { pence: 0 }),
            FarmError::BadAmount
        );
    }

    #[test]
    fn rename_member_moves_membership() {
        let mut r = team();
        ok(
            &mut r,
            "Mem",
            Command::StartLease {
                key: "a".into(),
                upfront_pence: 0,
            },
        );
        assert!(!r.rename_member("Ghost", "New"));
        assert!(!r.rename_member("Mem", "Sup"));
        assert!(r.rename_member("Mem", "Memo"));
        assert_eq!(r.rank_of("memo"), Some(Rank::Member));
        assert_eq!(r.leases_of("Memo").len(), 1);
        assert!(r.farm_of("Mem").is_none());
    }

    #[test]
    fn rev_moves_only_on_success() {
        let mut r = world();
        let v = r.rev();
        r.apply(act("Ann"), &Command::LeaveFarm).unwrap_err();
        assert_eq!(r.rev(), v);
        ok(
            &mut r,
            "Ann",
            Command::CreateFarm {
                name: "Green Acres".into(),
            },
        );
        assert_eq!(r.rev(), v + 1);
    }

    #[test]
    fn encode_round_trip() {
        let mut r = team();
        ok(
            &mut r,
            "Ann",
            Command::CreateFarm {
                name: "Green Acres".into(),
            },
        );
        ok(
            &mut r,
            HOST,
            Command::Invite {
                player: "Cy".into(),
            },
        );
        ok(
            &mut r,
            "Mem",
            Command::StartLease {
                key: "a".into(),
                upfront_pence: 1,
            },
        );
        let bytes = r.encode();
        assert_eq!(FarmRegistry::decode(&bytes), Some(r.clone()));
        assert_eq!(FarmRegistry::decode(&bytes[..bytes.len() / 2]), None);
        assert_eq!(FarmRegistry::decode(&[]), None);
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<FarmRegistry>(&json).unwrap(), r);
        for cmd in [
            Command::CreateFarm { name: "A b".into() },
            Command::Kick { player: "x".into() },
            Command::BuyEquipment {
                key: "k".into(),
                pence: 5,
            },
            Command::SetRank {
                player: "p".into(),
                rank: Rank::Supervisor,
            },
            Command::LeaveFarm,
        ] {
            assert_eq!(decode_command(&encode_command(&cmd)), Some(cmd));
        }
        assert_eq!(decode_command(&[255, 255]), None);
    }
}
