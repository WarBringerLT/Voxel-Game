//! Multiplayer world glue: farms, economy, quests, vehicles, field work,
//! clock and weather, developer-menu permissions, name tags and markers.
//!
//! A child module of `session` (like `dev_menu`) so it reaches
//! `WalkablePlay`. Everything with a rule is a small pure function with a
//! unit test; the `impl WalkablePlay` block at the end only moves data
//! between those functions and the session's pieces.
//!
//! Roles: single player and the host own the economy, quest log, clock,
//! weather, vehicle roster and the seat table; a guest sends requests and
//! replaces its copies with the host's snapshots. Contract and message
//! routing: `AI/FARMS_MP_PLAN.md`, `net::GameMsg`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use voxel_bricks::VOXEL_SIZE_M;
use voxel_farms::{Command, FarmEvent, FarmId, FarmRegistry, HOMESTEAD_FARM, NO_FARM, Rank, wire};
use voxel_net::game_msg::{FieldOp, TrainState};
use voxel_time::GameClock;
use voxel_walkable_map::{FrontierLayout, PlotLayout, in_core};
use voxel_weather::Weather;

use super::dev_menu::{DevAccess, DevAction};
use super::{NetSession, PeerId, WalkablePlay};
use crate::economy::{EconCommand, EconEffect};
use crate::farms_ui::{
    FarmCard, FarmsOutcome, FarmsView, InviteView, MemberView, MyFarmView, OnlinePlayer,
};
use crate::map_ui::{LandInfo, PlayerMarker};
use crate::nametags::NameTag;
use crate::net::{GameMsg, NetRole};
use crate::theme;
use crate::vehicle_net::{self, SeatEvent, VehicleId, VehicleInfo, WorkRights};

/// Seconds between the host's clock / weather / roster broadcasts.
const CLOCK_EVERY_S: f32 = 2.0;
const WEATHER_EVERY_S: f32 = 5.0;
const ROSTER_EVERY_S: f32 = 10.0;
/// Train packets while driving (20 Hz).
const TRAIN_EVERY_S: f32 = 0.05;
/// Quest log change check (host).
const QUEST_EVERY_S: f32 = 0.25;
/// A player who sent no pose for this long is shown as "last seen".
pub const STALE_AFTER_S: f32 = 5.0;
/// Name-tag height over the feet of a walking player / NPC (m).
const TAG_HEAD_M: f32 = 2.05;
/// Name-tag height over a driven vehicle's position (m).
const TAG_DRIVER_M: f32 = 3.9;
/// Tags stop this far inside the build radius (m), never below the floor.
const TAG_INSET_M: f32 = 64.0;
const TAG_MIN_M: f32 = 24.0;

// --- name tags and markers ---------------------------------------------------------

/// Tag range in cubes: the view distance's build radius minus 64 m (two
/// open-world chunks), at least 24 m.
pub fn name_tag_range_cubes(load_m: f32) -> f32 {
    (load_m - TAG_INSET_M).max(TAG_MIN_M) / VOXEL_SIZE_M
}

/// One remote player as the tags and markers see them.
#[derive(Debug, Clone, PartialEq)]
pub struct PeerView {
    pub name: String,
    pub pos: [f32; 3],
    pub yaw: f32,
    pub driving: bool,
    /// Seconds since their last pose.
    pub age_s: f32,
}

/// Tags over remote players (walkers at head height, drivers above their
/// vehicle) and over NPCs (`(name, feet)`), texts from the registry.
pub fn name_tags(
    peers: &[PeerView],
    npcs: &[(String, [f32; 3])],
    reg: &FarmRegistry,
) -> Vec<NameTag> {
    let mut out = Vec::with_capacity(peers.len() + npcs.len());
    for p in peers {
        let up = if p.driving { TAG_DRIVER_M } else { TAG_HEAD_M } / VOXEL_SIZE_M;
        out.push(NameTag {
            head: [p.pos[0], p.pos[1] + up, p.pos[2]],
            text: reg.display_name(&p.name),
        });
    }
    for (name, feet) in npcs {
        out.push(NameTag {
            head: [feet[0], feet[1] + TAG_HEAD_M / VOXEL_SIZE_M, feet[2]],
            text: name.clone(),
        });
    }
    out
}

/// Grey of players without a farm.
const VISITOR_GREY: theme::Color = theme::rgb(150, 156, 156, 1.0);

/// Map / minimap / compass markers of remote players in their farm colour.
pub fn player_markers(peers: &[PeerView], reg: &FarmRegistry) -> Vec<PlayerMarker> {
    peers
        .iter()
        .map(|p| PlayerMarker {
            pos: p.pos,
            yaw: p.yaw,
            name: p.name.clone(),
            colour: reg
                .farm_of(&p.name)
                .map_or(VISITOR_GREY, |f| theme::farm_colour(f.colour)),
            stale: p.age_s > STALE_AFTER_S,
        })
        .collect()
}

// --- farms panel view ----------------------------------------------------------------

fn same_name(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

/// Everything the Farms panel shows, from the registry. `online` lists
/// every connected player (me included).
pub fn build_farms_view(
    me: &str,
    is_host: bool,
    reg: &FarmRegistry,
    online: &[String],
    pending: bool,
) -> FarmsView {
    let is_online = |name: &str| online.iter().any(|o| same_name(o, name));
    let area_ha = |fields: &std::collections::BTreeSet<u16>| -> f32 {
        fields
            .iter()
            .filter_map(|f| reg.field_area_m2(*f))
            .sum::<f32>()
            / 10_000.0
    };
    let my_farm = reg.farm_of(me).map(|f| MyFarmView {
        id: f.id,
        name: f.name.clone(),
        colour: f.colour,
        money_pence: f.money_pence,
        fields: f.fields.len() as u32,
        area_ha: area_ha(&f.fields),
        open_join: f.open_join,
        homestead: f.id == HOMESTEAD_FARM,
        members: f
            .members
            .iter()
            .map(|m| MemberView {
                name: m.name.clone(),
                rank: m.rank,
                online: is_online(&m.name),
                leases: reg.leases_of(&m.name).len() as u32,
            })
            .collect(),
        outgoing: reg
            .invites_from(f.id)
            .iter()
            .map(|i| i.player.clone())
            .collect(),
    });
    let farms = reg
        .farms()
        .iter()
        .map(|f| FarmCard {
            id: f.id,
            name: f.name.clone(),
            colour: f.colour,
            members: f.members.len() as u32,
            fields: f.fields.len() as u32,
            open_join: f.open_join,
            homestead: f.id == HOMESTEAD_FARM,
        })
        .collect();
    let invites = reg
        .invites_for(me)
        .iter()
        .filter_map(|i| {
            let farm = reg.farm(i.farm)?;
            Some(InviteView {
                farm: farm.id,
                farm_name: farm.name.clone(),
                colour: farm.colour,
                from: i.from.clone(),
            })
        })
        .collect();
    let online = online
        .iter()
        .map(|name| OnlinePlayer {
            name: name.clone(),
            farm: reg.farm_of(name).map(|f| f.name.clone()),
        })
        .collect();
    FarmsView {
        me: me.to_string(),
        is_host,
        my_farm,
        farms,
        invites,
        online,
        pending,
    }
}

// --- land card -------------------------------------------------------------------------

/// The land card of `field` for `me` (`None` while its area is unknown).
pub fn build_land_info(reg: &FarmRegistry, me: &str, field: u16) -> Option<LandInfo> {
    let area_m2 = reg.field_area_m2(field)?;
    let price = reg.land_price_pence(field).unwrap_or(0);
    let sell = reg.land_sell_pence(field).unwrap_or(0);
    let permanent = reg.is_permanent(field);
    let owner_farm = reg.field_owner(field).and_then(|id| reg.farm(id));
    let mine_farm = reg.farm_of(me);
    let rank = reg.rank_of(me);
    let mine = matches!((owner_farm, mine_farm), (Some(o), Some(m)) if o.id == m.id);
    let rank_ok = rank.is_some_and(Rank::can_buy);
    let (can_buy, can_sell, reason) = if permanent {
        (
            false,
            false,
            Some("Homestead land is never for sale.".to_string()),
        )
    } else if let Some(owner) = owner_farm {
        if mine && rank_ok {
            (false, true, None)
        } else if mine {
            (
                false,
                false,
                Some("Only a Supervisor or the Leader can sell land.".into()),
            )
        } else {
            (false, false, Some(format!("Owned by {}.", owner.name)))
        }
    } else if mine_farm.is_none() {
        (
            false,
            false,
            Some("Join or create a farm to buy land.".into()),
        )
    } else if !rank_ok {
        (
            false,
            false,
            Some("Only a Supervisor or the Leader can buy land.".into()),
        )
    } else if price <= 0 {
        (false, false, Some("This field can't be traded.".into()))
    } else if mine_farm.is_some_and(|f| f.money_pence < price) {
        (
            false,
            false,
            Some(format!(
                "Your farm needs {}.",
                crate::farms_ui::money(price)
            )),
        )
    } else {
        (true, false, None)
    };
    Some(LandInfo {
        field,
        area_ha: area_m2 / 10_000.0,
        owner: owner_farm.map(|f| f.name.clone()),
        owner_colour: owner_farm.map_or(VISITOR_GREY, |f| theme::farm_colour(f.colour)),
        mine,
        permanent,
        price_pence: price,
        sell_pence: sell,
        can_buy,
        can_sell,
        reason,
    })
}

/// Area (m²) of every field, for land prices: the farm's plots (raster
/// pixels) and the open world's fields, numbered as `world_sync` does. The
/// open-world areas come from the seed-deterministic layout, not from the
/// terrain, so they exist before any chunk is built.
pub fn field_areas(plots: &PlotLayout, frontier: &FrontierLayout) -> Vec<(u16, f32)> {
    let m2 = VOXEL_SIZE_M * VOXEL_SIZE_M;
    let mut out: Vec<(u16, f32)> = plots.plots.iter().map(|p| (p.number, p.area_m2)).collect();
    out.extend(frontier.fields().iter().map(|f| {
        let [x0, z0, x1, z1] = f.rect;
        (
            f.number,
            (x1 - x0).max(0) as f32 * (z1 - z0).max(0) as f32 * m2,
        )
    }));
    out
}

/// Map numbers of the starter fields (the homestead's permanent land),
/// found by the plot under each starter rectangle's centre.
pub fn permanent_fields(plots: &PlotLayout) -> Vec<u16> {
    let mut out: Vec<u16> = voxel_walkable_map::starter_field_rects()
        .iter()
        .filter_map(|&(_, [x0, z0, x1, z1])| {
            plots
                .plot_at(((x0 + x1) / 2) as f32, ((z0 + z1) / 2) as f32)
                .map(|p| p.number)
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

// --- work rights -------------------------------------------------------------------------

/// Map number of the field under cube `(x, z)`: farm plots first, then
/// open-world fields (`world_sync` numbering).
pub fn field_number(plots: &PlotLayout, frontier: &FrontierLayout, x: i32, z: i32) -> Option<u16> {
    if in_core(x, z) {
        plots.plot_at(x as f32, z as f32).map(|p| p.number)
    } else {
        frontier.field_at(x, z).map(|f| f.number)
    }
}

/// Rights of `player`: land that is not a field is allowed, a field only
/// when the player's farm owns it.
pub fn rights_from(
    lookup: impl Fn(i32, i32) -> Option<u16> + Send + 'static,
    reg: &FarmRegistry,
    player: &str,
) -> WorkRights {
    let mine: HashSet<u16> = reg
        .farm_of(player)
        .map(|f| f.fields.iter().copied().collect())
        .unwrap_or_default();
    let has_farm = reg.farm_of(player).is_some();
    let owners: HashMap<u16, String> = reg
        .farms()
        .iter()
        .flat_map(|f| f.fields.iter().map(|n| (*n, f.name.clone())))
        .collect();
    WorkRights {
        allowed: Box::new(move |x, z| {
            let Some(n) = lookup(x, z) else {
                return Ok(());
            };
            if mine.contains(&n) {
                return Ok(());
            }
            Err(if !has_farm {
                "Join or create a farm to work the land.".to_string()
            } else if let Some(owner) = owners.get(&n) {
                format!("This field belongs to {owner}.")
            } else {
                format!("Nobody owns field {n} yet. Buy it on the map (M).")
            })
        }),
    }
}

// --- vehicle seats ---------------------------------------------------------------------------

/// Who sits in which vehicle (host-arbitrated; guests keep a copy).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeatTable {
    seats: Vec<(VehicleId, PeerId)>,
}

impl SeatTable {
    pub fn holder(&self, vehicle: VehicleId) -> Option<PeerId> {
        self.seats.iter().find(|s| s.0 == vehicle).map(|s| s.1)
    }

    pub fn seat_of(&self, peer: PeerId) -> Option<VehicleId> {
        self.seats.iter().find(|s| s.1 == peer).map(|s| s.0)
    }

    /// Takes the seat. `Err(holder)` when somebody else sits there; `Ok`
    /// says whether the table changed (a player holds one seat: the old
    /// one is dropped).
    pub fn occupy(&mut self, vehicle: VehicleId, peer: PeerId) -> Result<bool, PeerId> {
        match self.holder(vehicle) {
            Some(h) if h == peer => Ok(false),
            Some(h) => Err(h),
            None => {
                self.seats.retain(|s| s.1 != peer);
                self.seats.push((vehicle, peer));
                Ok(true)
            }
        }
    }

    pub fn vacate(&mut self, vehicle: VehicleId, peer: PeerId) -> bool {
        let before = self.seats.len();
        self.seats.retain(|s| !(s.0 == vehicle && s.1 == peer));
        self.seats.len() != before
    }

    pub fn drop_peer(&mut self, peer: PeerId) -> bool {
        let before = self.seats.len();
        self.seats.retain(|s| s.1 != peer);
        self.seats.len() != before
    }

    /// Guest: the host's table (duplicates dropped).
    pub fn replace(&mut self, seats: &[(VehicleId, PeerId)]) {
        self.seats.clear();
        for &(v, p) in seats.iter().take(256) {
            if self.holder(v).is_none() && self.seat_of(p).is_none() {
                self.seats.push((v, p));
            }
        }
    }

    /// Sorted copy for the wire.
    pub fn list(&self) -> Vec<(VehicleId, PeerId)> {
        let mut v = self.seats.clone();
        v.sort_unstable();
        v
    }

    pub fn peers(&self) -> HashSet<PeerId> {
        self.seats.iter().map(|s| s.1).collect()
    }
}

/// Host: may `farm_of_player` take the seat of a vehicle owned by `owner`
/// (`None` = no such vehicle)?
pub fn occupy_check(owner: Option<FarmId>, farm_of_player: Option<FarmId>) -> Result<(), String> {
    match (owner, farm_of_player) {
        (None, _) => Err("That vehicle is gone.".into()),
        (Some(_), None) => Err("Join or create a farm to drive.".into()),
        (Some(o), Some(f)) if o != f => Err("That vehicle belongs to another farm.".into()),
        _ => Ok(()),
    }
}

/// What the local seat changes mean for the table (host) or the wire
/// (guest).
#[derive(Debug, Default, PartialEq)]
pub struct SeatPlan {
    /// Guest: messages for the host.
    pub send: Vec<GameMsg>,
    /// Host: the table changed (broadcast it).
    pub changed: bool,
    /// Host: entries that lost a race (the local player gets out).
    pub refused: Vec<(VehicleId, PeerId)>,
}

pub fn plan_seat_events(
    role: NetRole,
    events: &[SeatEvent],
    seats: &mut SeatTable,
    me: PeerId,
) -> SeatPlan {
    let mut plan = SeatPlan::default();
    for ev in events {
        match (role, *ev) {
            (NetRole::Host, SeatEvent::Entered(v)) => match seats.occupy(v, me) {
                Ok(changed) => plan.changed |= changed,
                Err(holder) => plan.refused.push((v, holder)),
            },
            (NetRole::Host, SeatEvent::Left(v)) => plan.changed |= seats.vacate(v, me),
            (NetRole::Guest, SeatEvent::Entered(v)) => {
                plan.send.push(GameMsg::Occupy { vehicle: v });
            }
            (NetRole::Guest, SeatEvent::Left(v)) => plan.send.push(GameMsg::Vacate { vehicle: v }),
        }
    }
    plan
}

/// Host: seats whose vehicle is gone or whose sitter left the owning farm.
pub fn invalid_seats(
    seats: &SeatTable,
    owner_of: impl Fn(VehicleId) -> Option<FarmId>,
    farm_of_peer: impl Fn(PeerId) -> Option<FarmId>,
) -> Vec<(VehicleId, PeerId)> {
    seats
        .list()
        .into_iter()
        .filter(|&(v, p)| occupy_check(owner_of(v), farm_of_peer(p)).is_err())
        .collect()
}

/// Vehicles the local player must not enter, with the notice.
pub fn blocked_vehicles(
    vehicles: &[VehicleInfo],
    my_farm: Option<FarmId>,
    my_peer: PeerId,
    seats: &SeatTable,
    farm_name: impl Fn(FarmId) -> String,
    peer_name: impl Fn(PeerId) -> String,
) -> Vec<(VehicleId, String)> {
    vehicles
        .iter()
        .filter_map(|v| {
            let reason = if my_farm.is_none() || my_farm == Some(NO_FARM) {
                "Join or create a farm to drive".to_string()
            } else if Some(v.owner) != my_farm {
                format!("Owned by [{}]", farm_name(v.owner))
            } else {
                match seats.holder(v.id) {
                    Some(p) if p != my_peer => format!("{} is driving this", peer_name(p)),
                    _ => return None,
                }
            };
            Some((v.id, reason))
        })
        .collect()
}

/// Keys of the one-per-world items that exist now (the harvester and each
/// header model): the shop refuses a second one.
pub fn unique_item_keys(vehicles: &[VehicleInfo]) -> Vec<String> {
    let mut keys: Vec<String> = vehicles
        .iter()
        .filter(|v| v.key == "harvester" || v.key.starts_with("header:"))
        .map(|v| v.key.clone())
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

/// Cheap fingerprint of the roster's structure (ids, kinds, owners): the
/// host re-broadcasts when it changes (poses go out with the 10 s refresh).
pub fn roster_signature(vehicles: &[VehicleInfo]) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    let mut eat = |b: u8| {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    };
    for v in vehicles {
        v.id.to_le_bytes().into_iter().for_each(&mut eat);
        v.key.bytes().for_each(&mut eat);
        v.owner.to_le_bytes().into_iter().for_each(&mut eat);
        eat(0xFF);
    }
    h
}

// --- developer menu permissions -----------------------------------------------------------------

/// Where a guest's developer-menu action runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevRoute {
    /// On the guest's own machine (drafts, teleport, view toggles).
    Local,
    /// Sent to the host, which applies it when allowed.
    Remote,
    /// Never from a guest.
    Never,
}

pub fn dev_route(action: &DevAction) -> DevRoute {
    use DevAction::*;
    match action {
        TimeStep { .. }
        | DateStep { .. }
        | DraftFromClock
        | Teleport(_)
        | CoordStep { .. }
        | CoordFromPlayer
        | TeleportCoord
        | ToggleOverlay
        | ToggleLodTint
        | ToggleParticles
        | ToggleResidue
        | ResidueKind(_)
        | ResidueAmount(_)
        | ResidueRadius(_) => DevRoute::Local,
        AddHours(_)
        | AddDays(_)
        | AddMonths(_)
        | SkipToHour(_)
        | ApplyTimeOf { .. }
        | ApplyDateOf { .. }
        | TimeScale(_)
        | TogglePause
        | SpawnTractor(_)
        | SpawnImplement(_)
        | SpawnCombine
        | SpawnHeader(_)
        | RecoverTractor
        | BringImplement(_)
        | SetCondition(_)
        | DespawnSpawned
        | AddMoney(_)
        | PaintResidue
        | ClearResidue
        | Weather(_) => DevRoute::Remote,
        // Needs the guest's draft (converted first) or is host-only.
        ApplyTime | ApplyDate | AllowGuestDev(_) => DevRoute::Never,
    }
}

/// R1.7 / D4: production forces the host's guest-dev checkbox off at the
/// source — the host never grants and the guest never accepts dev access.
/// Pure (takes the flag as input) so the gate is unit-testable; the
/// wrapper reads the global flag at the call sites.
pub fn guest_dev_gate(checkbox: bool, production: bool) -> bool {
    checkbox && !production
}

/// [`guest_dev_gate`] with the process-wide build mode.
pub fn effective_guest_dev(checkbox: bool) -> bool {
    guest_dev_gate(checkbox, crate::build_mode::is_production())
}

/// Menu mode for this client.
pub fn dev_access(role: Option<NetRole>, guest_dev_menu: bool) -> DevAccess {
    match (role, guest_dev_menu) {
        (None, _) => DevAccess::Full,
        (Some(NetRole::Host), allow) => DevAccess::Host {
            allow_guests: allow,
        },
        (Some(NetRole::Guest), true) => DevAccess::GuestAllowed,
        (Some(NetRole::Guest), false) => DevAccess::GuestLocked,
    }
}

/// Guest: turns "Apply" into its self-contained wire form.
pub fn guest_wire_action(action: DevAction, draft: &super::dev_menu::TimeDraft) -> DevAction {
    match action {
        DevAction::ApplyTime => DevAction::ApplyTimeOf {
            hour: draft.hour,
            minute: draft.minute,
        },
        DevAction::ApplyDate => DevAction::ApplyDateOf {
            year: draft.year,
            month: draft.month,
            day: draft.day,
        },
        other => other,
    }
}

pub const DEV_REFUSED: &str = "The host has not allowed other players to use the developer menu.";

/// Host: a guest's action is applied only when the checkbox is on and the
/// action is one that makes sense on the host.
pub fn host_accepts_dev(guest_dev_menu: bool, action: &DevAction) -> Result<(), &'static str> {
    if !guest_dev_menu {
        return Err(DEV_REFUSED);
    }
    match dev_route(action) {
        DevRoute::Remote => Ok(()),
        DevRoute::Local => Err("That action only works on your own machine."),
        DevRoute::Never => Err("Only the host can do that."),
    }
}

/// Does this action move the clock (so guests need a fresh `Clock`)?
pub fn changes_clock(action: &DevAction) -> bool {
    use DevAction::*;
    matches!(
        action,
        AddHours(_)
            | AddDays(_)
            | AddMonths(_)
            | SkipToHour(_)
            | ApplyTime
            | ApplyDate
            | ApplyTimeOf { .. }
            | ApplyDateOf { .. }
            | TimeScale(_)
            | TogglePause
    )
}

pub fn changes_weather(action: &DevAction) -> bool {
    matches!(action, DevAction::Weather(_)) || changes_clock(action)
}

// --- clock and weather on the wire ---------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct ClockMsg {
    clock: GameClock,
    scale: f64,
    paused: bool,
}

pub fn encode_clock(clock: &GameClock) -> Vec<u8> {
    wire::encode(&ClockMsg {
        clock: *clock,
        scale: clock.time_scale(),
        paused: clock.is_paused(),
    })
}

/// The host's clock, speed and pause included.
pub fn decode_clock(bytes: &[u8]) -> Option<GameClock> {
    let msg: ClockMsg = wire::decode(bytes)?;
    let mut clock = msg.clock.sanitized();
    if msg.scale.is_finite() {
        clock.set_time_scale(msg.scale.clamp(0.0, voxel_time::MAX_TIME_SCALE));
    }
    clock.set_paused(msg.paused);
    Some(clock)
}

pub fn encode_weather(weather: &Weather) -> Vec<u8> {
    wire::encode(&(weather, weather.is_locked()))
}

pub fn decode_weather(bytes: &[u8]) -> Option<Weather> {
    let (weather, locked): (Weather, bool) = wire::decode(bytes)?;
    let mut weather = weather.sanitized();
    weather.set_locked(locked);
    Some(weather)
}

// --- farm event notices ----------------------------------------------------------------------------

/// A line for one player after a farm event (`None` = nothing to say).
pub fn event_notice(event: &FarmEvent, reg: &FarmRegistry) -> Option<(String, String)> {
    let farm_name = |id: FarmId| {
        reg.farm(id)
            .map_or_else(|| "a farm".to_string(), |f| f.name.clone())
    };
    match event {
        FarmEvent::InviteSent { farm, player } => Some((
            player.clone(),
            format!("{} invited you. Open Farms (K).", farm_name(*farm)),
        )),
        FarmEvent::MemberLeft {
            farm,
            player,
            kicked: true,
        } => Some((
            player.clone(),
            format!("You were removed from {}.", farm_name(*farm)),
        )),
        FarmEvent::RankChanged { farm, player, rank } => Some((
            player.clone(),
            format!("You are now {} of {}.", rank.label(), farm_name(*farm)),
        )),
        _ => None,
    }
}

// --- message dispatch ----------------------------------------------------------------------------------

/// What the session does with incoming gameplay messages. `dispatch`
/// decides which calls a role may receive; the implementation does the work.
pub trait MsgSink {
    // Host only.
    fn econ_request(&mut self, from: PeerId, id: u16, body: Vec<u8>);
    fn quest_event(&mut self, from: PeerId, body: Vec<u8>);
    fn dev_command(&mut self, from: PeerId, body: Vec<u8>);
    fn occupy(&mut self, from: PeerId, vehicle: u32);
    fn vacate(&mut self, from: PeerId, vehicle: u32);
    // Guest only.
    fn econ_reply(&mut self, id: u16, ok: bool, text: String);
    fn econ_state(&mut self, body: Vec<u8>);
    fn quest_state(&mut self, body: Vec<u8>);
    fn clock(&mut self, body: Vec<u8>);
    fn weather(&mut self, body: Vec<u8>);
    fn dev_reply(&mut self, ok: bool, text: String);
    fn roster(&mut self, body: Vec<u8>);
    fn occupancy(&mut self, seats: Vec<(u32, PeerId)>);
    fn forced_out(&mut self, vehicle: u32);
    fn notice(&mut self, text: String);
    // Both (the sink knows its role).
    fn train(&mut self, from: PeerId, train: TrainState);
    fn field_ops(&mut self, from: PeerId, ops: Vec<FieldOp>);
}

/// Routes one message by role; messages that do not belong to the role
/// (a guest sending `EconState`, a host receiving `Clock`) are dropped.
pub fn dispatch(role: NetRole, from: PeerId, msg: GameMsg, sink: &mut dyn MsgSink) {
    let host = role == NetRole::Host;
    match msg {
        GameMsg::EconRequest { id, body } if host => sink.econ_request(from, id, body),
        GameMsg::QuestEvent { body } if host => sink.quest_event(from, body),
        GameMsg::DevCommand { body } if host => sink.dev_command(from, body),
        GameMsg::Occupy { vehicle } if host => sink.occupy(from, vehicle),
        GameMsg::Vacate { vehicle } if host => sink.vacate(from, vehicle),
        GameMsg::EconReply { id, ok, text } if !host => sink.econ_reply(id, ok, text),
        GameMsg::EconState { body } if !host => sink.econ_state(body),
        GameMsg::QuestState { body } if !host => sink.quest_state(body),
        GameMsg::Clock { body } if !host => sink.clock(body),
        GameMsg::Weather { body } if !host => sink.weather(body),
        GameMsg::DevReply { ok, text } if !host => sink.dev_reply(ok, text),
        GameMsg::VehicleRoster { body } if !host => sink.roster(body),
        GameMsg::Occupancy { seats } if !host => sink.occupancy(seats),
        GameMsg::Vacate { vehicle } if !host => sink.forced_out(vehicle),
        GameMsg::Notice { text } if !host => sink.notice(text),
        GameMsg::Train(t) => sink.train(from, t),
        GameMsg::FieldOps(ops) => sink.field_ops(from, ops),
        _ => {}
    }
}

// --- per-session state -------------------------------------------------------------------------------------

/// Network state of the world sync, kept in the `NetSession`.
#[derive(Default)]
pub struct WorldNet {
    pub seats: SeatTable,
    clock_t: f32,
    weather_t: f32,
    roster_t: f32,
    train_t: f32,
    quest_t: f32,
    roster_sig: u64,
    quest_last: Vec<u8>,
    /// Registry revision the seats and work rights were last checked at.
    rev_seen: Option<u32>,
    pub clock_now: bool,
    pub weather_now: bool,
    roster_now: bool,
    /// Peers whose trains this client shows.
    remote_drivers: HashSet<PeerId>,
    /// Host: guest actions waiting for the session to apply them.
    pub dev_pending: Vec<(PeerId, DevAction)>,
    /// Guest: the host's answer to the last developer-menu action.
    pub dev_reply: Option<String>,
    /// Guest: a visitor's first join opened the Farms panel already.
    pub auto_opened: bool,
    /// Guest: the first economy snapshot arrived.
    pub econ_synced: bool,
    /// Last time the local seat was reported (guest re-sends nothing).
    was_driving: bool,
}

impl WorldNet {
    /// Guest dropped a remote driver's train when their seat is gone.
    fn drop_stale_drivers(&mut self, m: &mut crate::machinery::Machinery) {
        let live = self.seats.peers();
        let gone: Vec<PeerId> = self
            .remote_drivers
            .iter()
            .copied()
            .filter(|p| !live.contains(p))
            .collect();
        for p in gone {
            vehicle_net::clear_remote(m, p);
            self.remote_drivers.remove(&p);
        }
    }
}

// --- the session glue -------------------------------------------------------------------------------------------

/// The host-side or guest-side receiver of gameplay messages.
struct PlaySink<'a> {
    role: NetRole,
    net: &'a mut NetSession,
    names: HashMap<PeerId, String>,
    economy: &'a mut crate::economy::Economy,
    story: &'a mut crate::story::Story,
    machinery: &'a mut crate::machinery::Machinery,
    fields: &'a mut voxel_field::FieldMap,
    clock: &'a mut GameClock,
    weather: &'a mut Weather,
    map_data: &'a Arc<crate::map_ui::MapData>,
    layout: &'a Arc<FrontierLayout>,
}

impl PlaySink<'_> {
    fn name(&self, peer: PeerId) -> Option<&str> {
        self.names.get(&peer).map(String::as_str)
    }

    fn broadcast_seats(&self) {
        self.net.handle.send(GameMsg::Occupancy {
            seats: self.net.world.seats.list(),
        });
    }

    fn lookup(&self) -> impl Fn(i32, i32) -> Option<u16> + Send + 'static + use<> {
        let (map, layout) = (Arc::clone(self.map_data), Arc::clone(self.layout));
        move |x, z| field_number(&map.plots, &layout, x, z)
    }
}

impl MsgSink for PlaySink<'_> {
    fn econ_request(&mut self, from: PeerId, id: u16, body: Vec<u8>) {
        let Some(name) = self.name(from).map(str::to_string) else {
            return;
        };
        let result = self.economy.handle_remote(&name, &body);
        let (ok, text) = match result {
            Ok(text) => (true, text),
            Err(text) => (false, text),
        };
        self.net
            .handle
            .send_to(from, GameMsg::EconReply { id, ok, text });
    }

    fn quest_event(&mut self, _from: PeerId, body: Vec<u8>) {
        self.story.apply_remote_event(&body);
    }

    fn dev_command(&mut self, from: PeerId, body: Vec<u8>) {
        // R1.7 / D4: production force-off — guests are never accepted.
        let allow = effective_guest_dev(self.economy.registry().settings.guest_dev_menu);
        let verdict = match super::dev_menu::decode_action(&body) {
            None => Err("The host did not understand that action."),
            Some(action) => host_accepts_dev(allow, &action).map(|()| action),
        };
        match verdict {
            Ok(action) => {
                if self.net.world.dev_pending.len() < 16 {
                    self.net.world.dev_pending.push((from, action));
                }
            }
            Err(text) => self.net.handle.send_to(
                from,
                GameMsg::DevReply {
                    ok: false,
                    text: text.into(),
                },
            ),
        }
    }

    fn occupy(&mut self, from: PeerId, vehicle: u32) {
        let Some(name) = self.name(from).map(str::to_string) else {
            return;
        };
        let reg = self.economy.registry();
        let known = vehicle_net::owner(self.machinery, vehicle);
        let verdict = occupy_check(known, reg.farm_of(&name).map(|f| f.id));
        let verdict = verdict.and_then(|()| {
            self.net
                .world
                .seats
                .occupy(vehicle, from)
                .map_err(|holder| {
                    format!(
                        "{} is driving this.",
                        self.name(holder).unwrap_or("Someone")
                    )
                })
        });
        match verdict {
            Ok(changed) => {
                if changed {
                    self.broadcast_seats();
                }
            }
            Err(text) => {
                self.net.handle.send_to(from, GameMsg::Notice { text });
                self.net.handle.send_to(from, GameMsg::Vacate { vehicle });
            }
        }
    }

    fn vacate(&mut self, from: PeerId, vehicle: u32) {
        if self.net.world.seats.vacate(vehicle, from) {
            vehicle_net::clear_remote(self.machinery, from);
            self.net.world.remote_drivers.remove(&from);
            self.broadcast_seats();
        }
    }

    fn econ_reply(&mut self, id: u16, ok: bool, text: String) {
        self.economy
            .handle_reply(id, if ok { Ok(text) } else { Err(text) });
    }

    fn econ_state(&mut self, body: Vec<u8>) {
        if self.economy.apply_snapshot(&body) {
            self.net.world.econ_synced = true;
        }
    }

    fn quest_state(&mut self, body: Vec<u8>) {
        self.story.apply_quest_snapshot(&body);
    }

    fn clock(&mut self, body: Vec<u8>) {
        if let Some(c) = decode_clock(&body) {
            *self.clock = c;
        }
    }

    fn weather(&mut self, body: Vec<u8>) {
        if let Some(w) = decode_weather(&body) {
            *self.weather = w;
        }
    }

    fn dev_reply(&mut self, _ok: bool, text: String) {
        self.net.world.dev_reply = Some(text);
    }

    fn roster(&mut self, body: Vec<u8>) {
        vehicle_net::apply_roster(self.machinery, &body);
    }

    fn occupancy(&mut self, seats: Vec<(u32, PeerId)>) {
        self.net.world.seats.replace(&seats);
        self.net.world.drop_stale_drivers(self.machinery);
    }

    fn forced_out(&mut self, vehicle: u32) {
        if vehicle_net::driven(self.machinery) == Some(vehicle) {
            vehicle_net::force_exit(self.machinery, "You can't drive that");
        }
    }

    fn notice(&mut self, text: String) {
        self.machinery.notice(text);
    }

    fn train(&mut self, from: PeerId, train: TrainState) {
        if self.role == NetRole::Host && self.net.world.seats.holder(train.vehicle) != Some(from) {
            return;
        }
        vehicle_net::apply_train(self.machinery, from, &train);
        self.net.world.remote_drivers.insert(from);
    }

    fn field_ops(&mut self, from: PeerId, ops: Vec<FieldOp>) {
        if self.role == NetRole::Guest {
            vehicle_net::replay_field_ops(self.fields, &ops);
            return;
        }
        let Some(name) = self.name(from).map(str::to_string) else {
            return;
        };
        let rights = rights_from(self.lookup(), self.economy.registry(), &name);
        let accepted = vehicle_net::replay_field_ops_accepted(self.fields, &ops, &rights);
        if accepted.len() < ops.len() {
            log::debug!("{name}: {} field ops refused", ops.len() - accepted.len());
        }
        if !accepted.is_empty() {
            self.net
                .handle
                .relay(from, from, GameMsg::FieldOps(accepted));
        }
    }
}

impl WalkablePlay {
    /// Single player: `None`; otherwise the role.
    pub(super) fn net_role(&self) -> Option<NetRole> {
        self.net.as_ref().map(|n| n.handle.role())
    }

    /// Everyone online (me first), for the Farms panel.
    fn online_names(&self) -> Vec<String> {
        let mut out = vec![self.economy.me().to_string()];
        if let Some(net) = &self.net {
            let mut peers: Vec<&str> = net.peers.values().map(|p| p.name.as_str()).collect();
            peers.sort_unstable();
            out.extend(peers.into_iter().map(str::to_string));
        }
        out
    }

    pub(super) fn farms_view(&self) -> FarmsView {
        build_farms_view(
            self.economy.me(),
            self.net_role() != Some(NetRole::Guest),
            self.economy.registry(),
            &self.online_names(),
            self.farms_pending.is_some(),
        )
    }

    /// Remote players for tags and markers.
    fn peer_views(&self) -> Vec<PeerView> {
        let Some(net) = &self.net else {
            return Vec::new();
        };
        let mut ids: Vec<&PeerId> = net.peers.keys().collect();
        ids.sort_unstable();
        ids.into_iter()
            .filter_map(|id| net.peers.get(id))
            .filter(|p| p.has_pose && !p.name.is_empty())
            .map(|p| PeerView {
                name: p.name.clone(),
                pos: p.shown,
                yaw: p.yaw,
                driving: p.driving,
                age_s: p.pose_age,
            })
            .collect()
    }

    /// Name tags (players and Grandpa) and map markers for this frame.
    pub(super) fn tags_and_markers(&self) -> (Vec<NameTag>, Vec<PlayerMarker>) {
        let peers = self.peer_views();
        let reg = self.economy.registry();
        let npcs = [("Grandpa".to_string(), self.grandpa.feet)];
        (name_tags(&peers, &npcs, reg), player_markers(&peers, reg))
    }

    /// The land card for the selected field of the open map.
    pub(super) fn land_info(&self) -> Option<LandInfo> {
        if !self.map_view.open || self.map_view.selected == 0 {
            return None;
        }
        build_land_info(
            self.economy.registry(),
            self.economy.me(),
            self.map_view.selected,
        )
    }

    /// Farms panel outcome → a request to the authority.
    pub(super) fn farms_command(&mut self, cmd: Command) {
        if self.farms_pending.is_some() {
            return;
        }
        let id = self.economy.request(EconCommand::Farm(cmd));
        self.farms_pending = Some(id);
    }

    /// Land card click → a request (the answer shows as a notice).
    pub(super) fn land_command(&mut self, cmd: Command) {
        if self.land_pending.is_some() {
            return;
        }
        let id = self.economy.request(EconCommand::Farm(cmd));
        self.land_pending = Some(id);
    }

    /// Collects the answers of the panel's and the map's requests.
    pub(super) fn collect_farm_results(&mut self) {
        if let Some(id) = self.farms_pending
            && let Some(result) = self.economy.take_result(id)
        {
            self.farms_pending = None;
            let (text, ok) = match result {
                Ok(t) => (t, true),
                Err(t) => (t, false),
            };
            self.farms_ui.set_status(text, ok);
        }
        if let Some(id) = self.land_pending
            && let Some(result) = self.economy.take_result(id)
        {
            self.land_pending = None;
            let text = match result {
                Ok(t) | Err(t) => t,
            };
            self.machinery.notice(text);
        }
    }

    /// Everything the multiplayer world needs each tick, in one place:
    /// access modes, work rights, blocked vehicles, seats, trains, field
    /// work, economy / quest / vehicle / clock / weather traffic.
    pub(super) fn world_tick(&mut self, dt: f32) {
        let role = self.net_role();
        // R1.7 / D4: production force-off — host never grants, guest never
        // accepts (the checkbox stays as saved; only the gate flips).
        let guest_dev = effective_guest_dev(self.economy.registry().settings.guest_dev_menu);
        self.dev.set_access(dev_access(role, guest_dev));
        self.refresh_rights();
        let keys = unique_item_keys(&vehicle_net::vehicles(&self.machinery));
        self.economy.set_unavailable(keys);
        self.refresh_blocked();
        self.handle_effects();
        self.collect_farm_results();
        let Some(role) = role else {
            return;
        };
        self.seat_tick(role);
        self.traffic_out(role, dt);
        self.visitor_welcome();
    }

    /// A visitor's first join opens the Farms panel (once).
    fn visitor_welcome(&mut self) {
        let Some(net) = self.net.as_mut() else {
            return;
        };
        if net.world.auto_opened
            || !net.world.econ_synced
            || self.story.modal
            || self.economy.my_farm().is_some()
        {
            return;
        }
        net.world.auto_opened = true;
        self.farms_open_request = true;
    }

    /// Work rights follow the registry (rebuilt when it changes).
    fn refresh_rights(&mut self) {
        let rev = self.economy.registry().rev();
        let key = (rev, self.economy.me().to_string());
        if self.rights_key.as_ref() == Some(&key) {
            return;
        }
        let lookup = {
            let (map, layout) = (Arc::clone(&self.map_data), Arc::clone(&self.layout));
            move |x, z| field_number(&map.plots, &layout, x, z)
        };
        let rights = rights_from(lookup, self.economy.registry(), self.economy.me());
        vehicle_net::set_work_rights(&mut self.machinery, Some(rights));
        self.rights_key = Some(key);
    }

    /// Other players' seats, other farms' vehicles and visitors.
    fn refresh_blocked(&mut self) {
        let reg = self.economy.registry();
        let me = self.economy.me().to_string();
        let seats = self
            .net
            .as_ref()
            .map(|n| n.world.seats.clone())
            .unwrap_or_default();
        let names: HashMap<PeerId, String> = self
            .net
            .as_ref()
            .map(|n| n.peers.iter().map(|(i, p)| (*i, p.name.clone())).collect())
            .unwrap_or_default();
        let my_peer = self.net.as_ref().map_or(0, |n| n.handle.my_id());
        let vehicles = vehicle_net::vehicles(&self.machinery);
        let blocked = blocked_vehicles(
            &vehicles,
            reg.farm_of(&me).map(|f| f.id),
            my_peer,
            &seats,
            |id| {
                reg.farm(id)
                    .map_or_else(|| "another farm".into(), |f| f.name.clone())
            },
            |p| {
                names
                    .get(&p)
                    .cloned()
                    .unwrap_or_else(|| "Another player".into())
            },
        );
        vehicle_net::set_blocked(&mut self.machinery, blocked);
    }

    /// World side of applied commands (host / single player).
    fn handle_effects(&mut self) {
        let effects = self.economy.take_effects();
        if effects.is_empty() {
            return;
        }
        let mut notices: Vec<(String, String)> = Vec::new();
        for effect in effects {
            if crate::shop::apply_homestead_effect(&effect, &mut self.machinery, &self.world) {
                continue;
            }
            match &effect {
                EconEffect::Granted {
                    farm, grant, by, ..
                } => {
                    if vehicle_net::spawn_for_farm(&mut self.machinery, *grant, *farm).is_some() {
                        self.roster_changed();
                    } else if matches!(
                        grant,
                        crate::shop::Grant::Tractor(_)
                            | crate::shop::Grant::Attachment(_)
                            | crate::shop::Grant::Harvester
                            | crate::shop::Grant::Header(_)
                    ) {
                        notices.push((
                            by.clone(),
                            "The world already has one of those; yours could not be placed.".into(),
                        ));
                    }
                }
                EconEffect::Revoked { farm, grant } => {
                    let key = crate::economy::grant_key(*grant);
                    let found = vehicle_net::vehicles(&self.machinery)
                        .into_iter()
                        .rev()
                        .find(|v| v.owner == *farm && v.key == key);
                    if let Some(v) = found
                        && vehicle_net::remove_vehicle(&mut self.machinery, v.id)
                    {
                        self.roster_changed();
                    }
                }
                EconEffect::Farm(event) => {
                    if let FarmEvent::FarmDisbanded { farm, .. } = event {
                        self.release_farm_vehicles(*farm);
                    }
                    if let Some(n) = event_notice(event, self.economy.registry()) {
                        notices.push(n);
                    }
                }
                EconEffect::BagsTaken { .. } => {}
            }
        }
        for (player, text) in notices {
            self.notify_player(&player, text);
        }
    }

    /// A disbanded farm's vehicles go away (or to the homestead when
    /// somebody still sits in them).
    fn release_farm_vehicles(&mut self, farm: FarmId) {
        let mine: Vec<VehicleId> = vehicle_net::vehicles(&self.machinery)
            .into_iter()
            .filter(|v| v.owner == farm)
            .map(|v| v.id)
            .collect();
        for id in mine {
            if !vehicle_net::remove_vehicle(&mut self.machinery, id) {
                vehicle_net::set_owner(&mut self.machinery, id, HOMESTEAD_FARM);
            }
        }
        self.roster_changed();
    }

    fn roster_changed(&mut self) {
        if let Some(net) = self.net.as_mut() {
            net.world.roster_now = true;
        }
    }

    /// Shows `text` to `player` (the host's own screen or a guest's).
    pub(super) fn notify_player(&mut self, player: &str, text: String) {
        if same_name(player, self.economy.me()) {
            self.machinery.notice(text);
            return;
        }
        if let Some(net) = &self.net
            && let Some((&id, _)) = net.peers.iter().find(|(_, p)| same_name(&p.name, player))
        {
            net.handle.send_to(id, GameMsg::Notice { text });
        }
    }

    /// Local seat changes → the table (host) or the wire (guest); the
    /// host also drops seats whose sitter lost the right to them.
    fn seat_tick(&mut self, role: NetRole) {
        let events = vehicle_net::take_seat_events(&mut self.machinery);
        let Some(net) = self.net.as_mut() else {
            return;
        };
        let me = net.handle.my_id();
        let plan = plan_seat_events(role, &events, &mut net.world.seats, me);
        for msg in plan.send {
            net.handle.send(msg);
        }
        let mut changed = plan.changed;
        for (vehicle, holder) in plan.refused {
            let who = net
                .peers
                .get(&holder)
                .map_or("Someone", |p| p.name.as_str())
                .to_string();
            if vehicle_net::driven(&self.machinery) == Some(vehicle) {
                vehicle_net::force_exit(&mut self.machinery, &format!("{who} is driving this"));
            }
        }
        if role == NetRole::Host {
            let rev = self.economy.registry().rev();
            if net.world.rev_seen != Some(rev) {
                net.world.rev_seen = Some(rev);
                let reg = self.economy.registry();
                let names: HashMap<PeerId, String> = net
                    .peers
                    .iter()
                    .map(|(i, p)| (*i, p.name.clone()))
                    .collect();
                let machinery = &self.machinery;
                let bad = invalid_seats(
                    &net.world.seats,
                    |v| vehicle_net::owner(machinery, v),
                    |p| {
                        let name = if p == 0 {
                            reg_me(&self.economy)
                        } else {
                            names.get(&p)?.as_str()
                        };
                        reg.farm_of(name).map(|f| f.id)
                    },
                );
                for (vehicle, peer) in bad {
                    net.world.seats.vacate(vehicle, peer);
                    changed = true;
                    if peer == 0 {
                        if vehicle_net::driven(&self.machinery) == Some(vehicle) {
                            vehicle_net::force_exit(&mut self.machinery, "You can't drive that");
                        }
                    } else {
                        net.handle.send_to(peer, GameMsg::Vacate { vehicle });
                        vehicle_net::clear_remote(&mut self.machinery, peer);
                        net.world.remote_drivers.remove(&peer);
                    }
                }
            }
            if changed {
                net.handle.send(GameMsg::Occupancy {
                    seats: net.world.seats.list(),
                });
            }
        }
    }

    /// Outgoing traffic of this tick.
    fn traffic_out(&mut self, role: NetRole, dt: f32) {
        let host = role == NetRole::Host;
        // Economy.
        if !host {
            for (id, body) in self.economy.take_outbox() {
                if let Some(net) = &self.net {
                    net.handle.send(GameMsg::EconRequest { id, body });
                }
            }
            for body in self.story.take_guest_events() {
                if let Some(net) = &self.net {
                    net.handle.send(GameMsg::QuestEvent { body });
                }
            }
        }
        let Some(net) = self.net.as_mut() else {
            return;
        };
        let w = &mut net.world;
        w.clock_t += dt;
        w.weather_t += dt;
        w.roster_t += dt;
        w.train_t += dt;
        w.quest_t += dt;
        // Driving: train at 20 Hz, field work every tick.
        if w.train_t >= TRAIN_EVERY_S {
            w.train_t = 0.0;
            if let Some(train) = vehicle_net::capture_train(&self.machinery) {
                net.handle.send(GameMsg::Train(train));
                net.world.was_driving = true;
            } else {
                net.world.was_driving = false;
            }
        }
        let ops = vehicle_net::take_field_ops(&mut self.machinery);
        if !ops.is_empty() {
            net.handle.send(GameMsg::FieldOps(ops));
        }
        if !host {
            return;
        }
        let w = &mut net.world;
        if let Some(body) = self.economy.take_snapshot_if_changed() {
            net.handle.send(GameMsg::EconState { body });
        }
        if w.quest_t >= QUEST_EVERY_S {
            w.quest_t = 0.0;
            let body = self.story.quest_snapshot();
            if body != w.quest_last {
                net.handle.send(GameMsg::QuestState { body: body.clone() });
                w.quest_last = body;
            }
        }
        if w.clock_now || w.clock_t >= CLOCK_EVERY_S {
            w.clock_now = false;
            w.clock_t = 0.0;
            net.handle.send(GameMsg::Clock {
                body: encode_clock(&self.clock),
            });
        }
        if w.weather_now || w.weather_t >= WEATHER_EVERY_S {
            w.weather_now = false;
            w.weather_t = 0.0;
            net.handle.send(GameMsg::Weather {
                body: encode_weather(&self.weather),
            });
        }
        let vehicles = vehicle_net::vehicles(&self.machinery);
        let sig = roster_signature(&vehicles);
        if w.roster_now || sig != w.roster_sig || w.roster_t >= ROSTER_EVERY_S {
            w.roster_now = false;
            w.roster_sig = sig;
            w.roster_t = 0.0;
            net.handle.send(GameMsg::VehicleRoster {
                body: vehicle_net::roster(&self.machinery),
            });
        }
    }

    /// Everything a new guest needs right away (it queues them until its
    /// world exists).
    fn welcome_guest(&mut self, id: PeerId) {
        let Some(net) = self.net.as_ref() else {
            return;
        };
        let h = &net.handle;
        h.send_to(
            id,
            GameMsg::EconState {
                body: self.economy.snapshot(),
            },
        );
        h.send_to(
            id,
            GameMsg::QuestState {
                body: self.story.quest_snapshot(),
            },
        );
        h.send_to(
            id,
            GameMsg::Clock {
                body: encode_clock(&self.clock),
            },
        );
        h.send_to(
            id,
            GameMsg::Weather {
                body: encode_weather(&self.weather),
            },
        );
        h.send_to(
            id,
            GameMsg::VehicleRoster {
                body: vehicle_net::roster(&self.machinery),
            },
        );
        h.send_to(
            id,
            GameMsg::Occupancy {
                seats: net.world.seats.list(),
            },
        );
    }

    /// Inbound traffic: joins, leaves and gameplay messages.
    pub(super) fn world_inbound(
        &mut self,
        role: NetRole,
        msgs: Vec<(PeerId, GameMsg)>,
        joined: &[PeerId],
        left: &[PeerId],
    ) {
        if role == NetRole::Host {
            for &id in joined {
                self.welcome_guest(id);
            }
            if let Some(net) = self.net.as_mut() {
                let mut changed = false;
                for &id in left {
                    changed |= net.world.seats.drop_peer(id);
                    vehicle_net::clear_remote(&mut self.machinery, id);
                    net.world.remote_drivers.remove(&id);
                }
                if changed {
                    net.handle.send(GameMsg::Occupancy {
                        seats: net.world.seats.list(),
                    });
                }
            }
        }
        if msgs.is_empty() {
            return;
        }
        let Some(net) = self.net.as_mut() else {
            return;
        };
        let names: HashMap<PeerId, String> = net
            .peers
            .iter()
            .map(|(i, p)| (*i, p.name.clone()))
            .collect();
        let mut sink = PlaySink {
            role,
            net,
            names,
            economy: &mut self.economy,
            story: &mut self.story,
            machinery: &mut self.machinery,
            fields: &mut self.fields,
            clock: &mut self.clock,
            weather: &mut self.weather,
            map_data: &self.map_data,
            layout: &self.layout,
        };
        for (from, msg) in msgs {
            dispatch(role, from, msg, &mut sink);
        }
        if let Some(text) = self.net.as_mut().and_then(|n| n.world.dev_reply.take()) {
            self.dev.status = text;
        }
    }

    /// Host: applies the guest actions the checkbox allowed, at the
    /// guest's last pose, and answers each.
    pub(super) fn apply_guest_dev(&mut self, env: &super::dev_menu::DevEnv<'_>) {
        let pending = match self.net.as_mut() {
            Some(net) => std::mem::take(&mut net.world.dev_pending),
            None => return,
        };
        for (peer, action) in pending {
            let Some((name, pose)) = self.net.as_ref().and_then(|n| {
                n.peers
                    .get(&peer)
                    .map(|p| (p.name.clone(), (p.target.feet, p.target.yaw)))
            }) else {
                continue;
            };
            // Re-check: the host may have switched the box off meanwhile;
            // production forces it off too (R1.7 / D4).
            let allow = effective_guest_dev(self.economy.registry().settings.guest_dev_menu);
            let reply = match host_accepts_dev(allow, &action) {
                Err(text) => (false, text.to_string()),
                Ok(()) => {
                    if let Some(net) = self.net.as_mut() {
                        net.world.clock_now |= changes_clock(&action);
                        net.world.weather_now |= changes_weather(&action);
                    }
                    let before: HashSet<VehicleId> = vehicle_net::vehicles(&self.machinery)
                        .iter()
                        .map(|v| v.id)
                        .collect();
                    self.dev_actor = Some(pose);
                    self.dev_actor_name = Some(name.clone());
                    let text = super::dev_menu::apply(self, action, env);
                    self.dev_actor = None;
                    self.dev_actor_name = None;
                    self.adopt_new_vehicles(&before, &name);
                    (true, text)
                }
            };
            if let Some(net) = self.net.as_ref() {
                net.handle.send_to(
                    peer,
                    GameMsg::DevReply {
                        ok: reply.0,
                        text: reply.1,
                    },
                );
            }
        }
    }

    /// Vehicles a dev action just created belong to that player's farm.
    pub(super) fn adopt_new_vehicles(&mut self, before: &HashSet<VehicleId>, player: &str) {
        let farm = self
            .economy
            .registry()
            .farm_of(player)
            .map_or(HOMESTEAD_FARM, |f| f.id);
        let mut any = false;
        for v in vehicle_net::vehicles(&self.machinery) {
            if !before.contains(&v.id) {
                vehicle_net::set_owner(&mut self.machinery, v.id, farm);
                any = true;
            }
        }
        if any {
            self.roster_changed();
        }
    }

    /// The host's own F8 action (single player too): the checkbox and
    /// money go through the economy, the rest through the dev menu.
    pub(super) fn host_dev_action(
        &mut self,
        action: DevAction,
        env: &super::dev_menu::DevEnv<'_>,
    ) -> String {
        if let DevAction::AllowGuestDev(on) = action {
            // R1.7 / D4: production never toggles nor grants guest dev
            // access (SetGuestDevMenu force-off).
            if crate::build_mode::is_production() {
                return "The developer menu is disabled in production mode.".to_owned();
            }
            let id = self
                .economy
                .request(EconCommand::Farm(Command::SetGuestDevMenu(on)));
            return match self.economy.take_result(id) {
                Some(Err(e)) => e,
                _ if on => "Other players may use this menu".into(),
                _ => "Other players can no longer use this menu".into(),
            };
        }
        if let Some(net) = self.net.as_mut() {
            if changes_clock(&action) {
                net.world.clock_now = true;
            }
            if changes_weather(&action) {
                net.world.weather_now = true;
            }
        }
        let before: HashSet<VehicleId> = vehicle_net::vehicles(&self.machinery)
            .iter()
            .map(|v| v.id)
            .collect();
        let text = super::dev_menu::apply(self, action, env);
        let me = self.economy.me().to_string();
        self.adopt_new_vehicles(&before, &me);
        text
    }

    /// Guest: runs a menu action locally or sends it to the host.
    pub(super) fn guest_dev_action(
        &mut self,
        action: DevAction,
        env: &super::dev_menu::DevEnv<'_>,
    ) -> String {
        match dev_route(&action) {
            DevRoute::Local => super::dev_menu::apply(self, action, env),
            DevRoute::Never | DevRoute::Remote => {
                let wire = guest_wire_action(action, &self.dev.draft);
                if dev_route(&wire) != DevRoute::Remote {
                    return "Only the host can do that.".into();
                }
                match (super::dev_menu::encode_action(&wire), self.net.as_ref()) {
                    (Some(body), Some(net)) => {
                        net.handle.send(GameMsg::DevCommand { body });
                        "Sent to the host...".into()
                    }
                    _ => "Not connected.".into(),
                }
            }
        }
    }

    /// Applies a Farms panel outcome.
    pub(super) fn farms_outcome(&mut self, out: FarmsOutcome) {
        if let FarmsOutcome::Command(cmd) = out {
            self.farms_command(cmd);
        }
    }
}

fn reg_me(economy: &crate::economy::Economy) -> &str {
    economy.me()
}

#[cfg(test)]
#[path = "world_net/tests.rs"]
mod tests;
