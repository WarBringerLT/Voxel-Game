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

use std::net::SocketAddrV4;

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
    HostOutdated { host_build: u32 },
    /// The host runs a newer build than this client.
    ClientOutdated { host_build: u32 },
    /// The host closed the connection (session ended, kicked, lost).
    Closed,
    Other(String),
}

impl JoinError {
    /// Player-facing text, e.g. "Host/Server is outdated!" or
    /// "Your client is outdated! Please update and try again!".
    pub fn message(&self) -> String {
        todo!("agent C: {self:?}")
    }
}

/// Events the network threads hand the sim (drained once per tick).
#[derive(Debug, Clone, PartialEq)]
pub enum NetEvent {
    /// Guest: handshake + version check passed.
    Connected { peer_id: PeerId },
    /// Guest: the host's world (seed, spawn, clock…).
    WorldInfo(WorldInfo),
    /// Guest: field state to apply after the world is generated.
    WorldStatus(WorldStatus),
    /// Guest: the attempt failed before play, or the session ended.
    Failed(JoinError),
    /// Both: someone joined (the host also gets this for each guest; a
    /// guest gets one per player already in the session, host included).
    PlayerJoined { id: PeerId, name: String, character: u8 },
    PlayerLeft { id: PeerId },
    SkinChanged { id: PeerId, character: u8 },
    /// Latest poses of other players (never includes our own).
    Poses(Vec<(PeerId, Pose)>),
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

/// A running multiplayer session (host or guest). Dropping it shuts the
/// session down (host: `SessionEnd` to every guest; guest: close).
pub struct NetHandle {
    _private: (),
}

impl NetHandle {
    /// Binds `0.0.0.0:port` and starts accepting guests. Err when the port
    /// is taken.
    pub fn host(config: HostConfig) -> std::io::Result<NetHandle> {
        todo!("agent C: {config:?}")
    }

    /// Starts a join attempt in the background; never blocks. Progress and
    /// failure arrive as [`NetEvent`]s.
    pub fn join(addr: SocketAddrV4, username: String, character: u8) -> NetHandle {
        todo!("agent C: {addr} {username} {character}")
    }

    pub fn role(&self) -> NetRole {
        todo!("agent C")
    }

    /// Drains pending events (non-blocking).
    pub fn poll(&self) -> Vec<NetEvent> {
        todo!("agent C")
    }

    /// Our own pose; rate-limited inside (20 Hz on the wire).
    pub fn send_pose(&self, pose: Pose) {
        todo!("agent C: {pose:?}")
    }

    /// Our own skin changed (guest picked one, or host).
    pub fn set_skin(&self, character: u8) {
        todo!("agent C: {character}")
    }

    /// Guest: the world is generated; sends `WorldReady` and asks for the
    /// field state (answered with [`NetEvent::WorldStatus`]).
    pub fn world_ready(&self, generated_radius: u32) {
        todo!("agent C: {generated_radius}")
    }

    /// Host: true when a guest is waiting for field state or the cached
    /// copy is older than ~10 s. The sim then calls
    /// [`Self::publish_world_status`].
    pub fn wants_world_status(&self) -> bool {
        todo!("agent C")
    }

    /// Host: the latest field state (encoded and cached on the net thread).
    pub fn publish_world_status(&self, status: WorldStatus) {
        todo!("agent C: {status:?}")
    }

    /// Host: refreshes the `WorldInfo` sent to later joiners (clock).
    pub fn update_world_info(&self, info: WorldInfo) {
        todo!("agent C: {info:?}")
    }

    /// Players connected besides us.
    pub fn peer_count(&self) -> usize {
        todo!("agent C")
    }

    /// Guest: the address joined. Host: `None`.
    pub fn remote_addr(&self) -> Option<SocketAddrV4> {
        todo!("agent C")
    }

    /// Host: the port being listened on.
    pub fn local_port(&self) -> Option<u16> {
        todo!("agent C")
    }
}
