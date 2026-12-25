//! In-game multiplayer session: the embedded host listener and the join
//! client, each on its own threads, talking to the sim thread through
//! channels. Wire format: VXMP frames (`voxel_net`), gameplay opcodes in
//! `voxel_net::game_msg` (`docs/multiplayer/PACKET_DESIGN.md`).
//!
//! OWNER: agent C (except `public_ip.rs`: agent A).
//! Contract: `AI/MENUS_MP_PLAN.md`. Signatures here are fixed; the sim
//! (agent D) and the menus (agent B) code against them.
#![allow(dead_code)]

pub mod client;
pub mod host;
pub mod public_ip;
mod wire;

use std::net::SocketAddrV4;
use std::sync::Arc;

pub use voxel_net::{WorldInfo, WorldStatus};

/// Peer id on the wire (host is always 0 in an embedded-host session).
pub type PeerId = u8;

/// A player's pose as the sim sees it. The wire form is quantised
/// (`voxel_net::game_msg`); the sim never sees bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// Feet position in cubes.
    pub feet: [f32; 3],
    /// Body yaw, radians.
    pub yaw: f32,
    /// True while driving a vehicle (body hidden on other screens).
    pub driving: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetRole {
    Host,
    Guest,
}

/// Why a join attempt ended (shown in the menu's error popup).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinError {
    /// Nothing listening / connection refused.
    Refused,
    Timeout,
    /// Host / server full.
    Full,
    /// Name already used by another player on that host.
    NameTaken,
    /// Name fails the 4–16 `A-Za-z0-9` rule.
    BadName,
    /// The host runs an older build than this client.
    HostOutdated {
        host_build: u32,
    },
    /// The host runs a newer build than this client.
    ClientOutdated {
        host_build: u32,
    },
    /// The host closed the connection (session ended, kicked, lost).
    Closed,
    Other(String),
}

impl JoinError {
    /// Player-facing text, e.g. "Host/Server is outdated!" or
    /// "Your client is outdated! Please update and try again!".
    pub fn message(&self) -> String {
        match self {
            Self::Refused => "Could not connect: nothing is listening at that address.".into(),
            Self::Timeout => "The connection timed out. Check the address and try again.".into(),
            Self::Full => "This game is full.".into(),
            Self::NameTaken => "Another player on that game already uses your name.".into(),
            Self::BadName => "Your player name is not allowed (4-16 letters or digits).".into(),
            Self::HostOutdated { .. } => "Host/Server is outdated!".into(),
            Self::ClientOutdated { .. } => {
                "Your client is outdated! Please update and try again!".into()
            }
            Self::Closed => "The host closed the connection.".into(),
            Self::Other(msg) => msg.clone(),
        }
    }
}

/// Events the network threads hand the sim (drained once per tick).
#[derive(Debug, Clone, PartialEq)]
pub enum NetEvent {
    /// Guest: handshake + version check passed.
    Connected {
        peer_id: PeerId,
    },
    /// Guest: the host's world (seed, spawn, clock…).
    WorldInfo(WorldInfo),
    /// Guest: field state to apply after the world is generated.
    WorldStatus(WorldStatus),
    /// Guest: the attempt failed before play, or the session ended.
    Failed(JoinError),
    /// Both: someone joined (the host also gets this for each guest; a
    /// guest gets one per player already in the session, host included).
    PlayerJoined {
        id: PeerId,
        name: String,
        character: u8,
    },
    PlayerLeft {
        id: PeerId,
    },
    SkinChanged {
        id: PeerId,
        character: u8,
    },
    /// Latest poses of other players (never includes our own).
    Poses(Vec<(PeerId, Pose)>),
    /// A gameplay message (`from` = sender; guests see relayed driver
    /// messages with the driver's id, host messages with id 0).
    Msg {
        from: PeerId,
        msg: GameMsg,
    },
}

/// Gameplay messages beyond poses (`AI/FARMS_MP_PLAN.md`, "Messages").
/// Opaque `body` fields are encoded by the owning module (postcard).
/// Routing on the host: requests (G→H) are delivered to the host's sim
/// only; `Train` from a guest is delivered to the host's sim and relayed
/// to every other guest with the sender's id. `FieldOps` from a guest are
/// delivered to the host's sim only: it checks each op against that
/// guest's rights, replays the accepted ones and sends only those on with
/// `NetHandle::relay` (to every guest but the sender). `Occupy` /
/// `Vacate` go to the host sim only (the host answers with `Occupancy`).
/// Host `send` reaches every guest (`Train` / `FieldOps` as sender 0).
/// Wire: `voxel_net::game_msg`, `docs/multiplayer/PACKET_DESIGN.md`.
#[derive(Debug, Clone, PartialEq)]
pub enum GameMsg {
    /// G→H: `economy::EconCommand`.
    EconRequest { id: u16, body: Vec<u8> },
    /// H→G: reply to `EconRequest`.
    EconReply { id: u16, ok: bool, text: String },
    /// H→G: `economy::EconomyState` snapshot.
    EconState { body: Vec<u8> },
    /// G→H: a `voxel_quest::QuestEvent` the guest caused.
    QuestEvent { body: Vec<u8> },
    /// H→G: the shared `voxel_quest::QuestLog`.
    QuestState { body: Vec<u8> },
    /// H→G: `voxel_time::GameClock` (every ~2 s and on change).
    Clock { body: Vec<u8> },
    /// H→G: `voxel_weather::Weather` (every ~5 s and on change).
    Weather { body: Vec<u8> },
    /// G→H: a developer-menu action (`dev_menu::DevAction` subset).
    DevCommand { body: Vec<u8> },
    /// H→G: answer to `DevCommand` (refused when not allowed).
    DevReply { ok: bool, text: String },
    /// H→G: every vehicle (ids, kinds, owners, poses, loads).
    VehicleRoster { body: Vec<u8> },
    /// G→H: wants to drive `vehicle`.
    Occupy { vehicle: u32 },
    /// G→H: left `vehicle`. H→G (reverse use): the host refused or ended
    /// the guest's seat on `vehicle`; a guest still driving it gets out.
    Vacate { vehicle: u32 },
    /// H→G: who sits where `(vehicle, peer)`.
    Occupancy { seats: Vec<(u32, PeerId)> },
    /// Driver → host → others, 20 Hz while driving.
    Train(voxel_net::game_msg::TrainState),
    /// Driver → host → others: field work done this tick.
    FieldOps(Vec<voxel_net::game_msg::FieldOp>),
    /// H→G: a short toast.
    Notice { text: String },
}

/// Settings for the embedded host.
#[derive(Debug, Clone)]
pub struct HostConfig {
    /// TCP port to listen on (`voxel_net::DEFAULT_PORT`).
    pub port: u16,
    pub username: String,
    pub character: u8,
    pub world_info: WorldInfo,
}

enum Inner {
    Host(host::HostNet),
    Guest(client::GuestNet),
}

/// A running multiplayer session (host or guest). Dropping it shuts the
/// session down (host: `SessionEnd` to every guest; guest: close).
pub struct NetHandle {
    inner: Inner,
    /// Tests: events seen but not yet matched by a `wait`.
    #[cfg(test)]
    backlog: std::sync::Mutex<Vec<NetEvent>>,
}

impl NetHandle {
    /// Binds `0.0.0.0:port` and starts accepting guests. Err when the port
    /// is taken.
    pub fn host(config: HostConfig) -> std::io::Result<NetHandle> {
        Self::host_with_build(config, crate::version::BUILD)
    }

    pub(crate) fn host_with_build(config: HostConfig, build: u32) -> std::io::Result<NetHandle> {
        Ok(NetHandle {
            inner: Inner::Host(host::HostNet::start(config, build)?),
            #[cfg(test)]
            backlog: Default::default(),
        })
    }

    /// Starts a join attempt in the background; never blocks. Progress and
    /// failure arrive as [`NetEvent`]s.
    pub fn join(addr: SocketAddrV4, username: String, character: u8) -> NetHandle {
        Self::join_with_build(addr, username, character, crate::version::BUILD)
    }

    pub(crate) fn join_with_build(
        addr: SocketAddrV4,
        username: String,
        character: u8,
        build: u32,
    ) -> NetHandle {
        NetHandle {
            inner: Inner::Guest(client::GuestNet::join(addr, username, character, build)),
            #[cfg(test)]
            backlog: Default::default(),
        }
    }

    pub fn role(&self) -> NetRole {
        match self.inner {
            Inner::Host(_) => NetRole::Host,
            Inner::Guest(_) => NetRole::Guest,
        }
    }

    /// Drains pending events (non-blocking).
    pub fn poll(&self) -> Vec<NetEvent> {
        match &self.inner {
            Inner::Host(h) => h.poll(),
            Inner::Guest(g) => g.poll(),
        }
    }

    /// Our own pose; rate-limited inside (20 Hz on the wire).
    pub fn send_pose(&self, pose: Pose) {
        match &self.inner {
            Inner::Host(h) => h.send_pose(pose),
            Inner::Guest(g) => g.send_pose(pose),
        }
    }

    /// Our own skin changed (guest picked one, or host).
    pub fn set_skin(&self, character: u8) {
        match &self.inner {
            Inner::Host(h) => h.set_skin(character),
            Inner::Guest(g) => g.set_skin(character),
        }
    }

    /// Guest: the world is generated; sends `WorldReady` and asks for the
    /// field state (answered with [`NetEvent::WorldStatus`]).
    pub fn world_ready(&self, generated_radius: u32) {
        if let Inner::Guest(g) = &self.inner {
            g.world_ready(generated_radius);
        }
    }

    /// Host: true when a guest is waiting for field state or the cached
    /// copy is older than ~10 s. The sim then calls
    /// [`Self::publish_world_status`].
    pub fn wants_world_status(&self) -> bool {
        match &self.inner {
            Inner::Host(h) => h.wants_world_status(),
            Inner::Guest(_) => false,
        }
    }

    /// Host: the latest field state (encoded and cached on the net thread).
    pub fn publish_world_status(&self, status: WorldStatus) {
        if let Inner::Host(h) = &self.inner {
            h.publish_world_status(status);
        }
    }

    /// Host: refreshes the `WorldInfo` sent to later joiners (clock).
    pub fn update_world_info(&self, info: WorldInfo) {
        if let Inner::Host(h) = &self.inner {
            h.update_world_info(info);
        }
    }

    /// Host: installs the chunk-sync snapshot joiners download from
    /// (WP-6); `None` restores the no-snapshot behaviour (WorldReady /
    /// ChunkRequest / MapImageRequest become no-ops). Guests: no-op.
    pub fn set_chunk_snapshot(&self, snapshot: Option<Arc<crate::world_sync::ChunkSnapshot>>) {
        if let Inner::Host(h) = &self.inner {
            h.set_chunk_snapshot(snapshot);
        }
    }

    /// Host: installs the world map image served on `MapImageRequest`
    /// (WP-6); `None` restores the no-image behaviour. Guests: no-op.
    pub fn set_map_image(&self, image: Option<Arc<Vec<u8>>>) {
        if let Inner::Host(h) = &self.inner {
            h.set_map_image(image);
        }
    }

    /// Guest: to the host. Host: to every guest.
    pub fn send(&self, msg: GameMsg) {
        match &self.inner {
            Inner::Host(h) => h.send_msg(None, &msg),
            Inner::Guest(g) => g.send_msg(&msg),
        }
    }

    /// Host: relays a guest's message to every guest but `except`, tagged
    /// with `sender` (the sim relays the `FieldOps` it accepted).
    pub fn relay(&self, sender: PeerId, except: PeerId, msg: GameMsg) {
        if let Inner::Host(h) = &self.inner {
            h.send_relay(None, sender, Some(except), &msg);
        }
    }

    /// Host: to one guest (no-op on a guest).
    pub fn send_to(&self, peer: PeerId, msg: GameMsg) {
        if let Inner::Host(h) = &self.inner {
            h.send_msg(Some(peer), &msg);
        }
    }

    /// Our own peer id (host 0).
    pub fn my_id(&self) -> PeerId {
        match &self.inner {
            Inner::Host(_) => 0,
            Inner::Guest(g) => g.my_id(),
        }
    }

    /// Display names by peer id (host included), as joined.
    pub fn names(&self) -> Vec<(PeerId, String)> {
        match &self.inner {
            Inner::Host(h) => h.names(),
            Inner::Guest(g) => g.names(),
        }
    }

    /// Players connected besides us.
    pub fn peer_count(&self) -> usize {
        match &self.inner {
            Inner::Host(h) => h.peer_count(),
            Inner::Guest(_) => 0,
        }
    }

    /// Guest: the address joined. Host: `None`.
    pub fn remote_addr(&self) -> Option<SocketAddrV4> {
        match &self.inner {
            Inner::Host(_) => None,
            Inner::Guest(g) => Some(g.remote_addr()),
        }
    }

    /// Host: the port being listened on.
    pub fn local_port(&self) -> Option<u16> {
        match &self.inner {
            Inner::Host(h) => Some(h.local_port()),
            Inner::Guest(_) => None,
        }
    }
}

#[cfg(test)]
mod tests;
