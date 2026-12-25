//! Embedded host: TCP listener, per-guest threads, relay of poses/skins,
//! world info / world status serving. OWNER: agent C.

use std::collections::{BTreeMap, HashSet};
use std::hash::{BuildHasher, Hasher};
use std::io::Write;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use voxel_net::game_msg::{self as gm, WirePose};
use voxel_net::{
    ChunkData, ChunkRequest, Opcode, ReadFrameError, RejectReason, SyncStatus, WorldInfo,
    WorldReady, WorldStatus, decode_chunk_request, decode_hello, decode_sync_status,
    decode_world_ready, encode_chunk_data, encode_chunk_table, encode_hello_ack,
    encode_hello_reject, encode_sync_status, encode_world_info, encode_world_status, read_frame,
};

use crate::world_sync::ChunkSnapshot;

use super::wire::{
    Dir, GameAssembler, Out, decode_game, encode_game, pose_to_wire, spawn_writer, wire_to_pose,
};
use super::{GameMsg, HostConfig, NetEvent, PeerId, Pose};

/// Players including the host.
const MAX_PLAYERS: usize = 4;
const HELLO_DEADLINE: Duration = Duration::from_secs(10);
const STATUS_MAX_AGE: Duration = Duration::from_secs(10);
const POSE_TICK: Duration = Duration::from_millis(50);
const MAX_PENDING_CONNS: usize = 16;
/// Gameplay frames one guest may send per second before it is dropped.
const MAX_FRAMES_PER_SEC: u32 = 1_000;

struct Guest {
    name: String,
    character: u8,
    /// Passed Hello + version check and got the world.
    joined: bool,
    out: Sender<Out>,
    pose: Option<WirePose>,
    sent_version: u64,
    stream: TcpStream,
    writer: Option<JoinHandle<()>>,
}

struct State {
    host_char: u8,
    host_pose: Option<WirePose>,
    world_info: WorldInfo,
    guests: BTreeMap<PeerId, Guest>,
    pose_version: u64,
    guest_pose_version: u64,
    polled_guest_version: u64,
    status: Option<(Arc<Vec<u8>>, Instant)>,
    status_pending: Vec<PeerId>,
    /// WP-6: the chunk-sync snapshot joiners download from. `None` keeps
    /// today's behaviour: `WorldReady` / `ChunkRequest` / `MapImageRequest`
    /// are no-ops and the guest stays connected.
    snapshot: Option<Arc<ChunkSnapshot>>,
    /// WP-6: world map image bytes served on `MapImageRequest`
    /// (`None` = joiners keep their cached copy).
    map_image: Option<Arc<Vec<u8>>>,
    publishing: bool,
    conns: Vec<(u64, TcpStream)>,
    next_conn: u64,
}

struct Shared {
    state: Mutex<State>,
    shutdown: AtomicBool,
    tx: Sender<NetEvent>,
    build: u32,
    host_name: String,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub struct HostNet {
    shared: Arc<Shared>,
    rx: Mutex<Receiver<NetEvent>>,
    port: u16,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

fn sanitize_name(raw: &str) -> String {
    let n: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(gm::PLAYER_NAME_MAX)
        .collect();
    if n.is_empty() { "Host".to_owned() } else { n }
}

fn random_session_id() -> u64 {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64),
    );
    h.finish() | 1
}

impl HostNet {
    pub(super) fn start(config: HostConfig, build: u32) -> std::io::Result<HostNet> {
        let listener = TcpListener::bind(("0.0.0.0", config.port))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let (tx, rx) = channel();
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                host_char: config.character,
                host_pose: None,
                world_info: config.world_info,
                guests: BTreeMap::new(),
                pose_version: 0,
                guest_pose_version: 0,
                polled_guest_version: 0,
                status: None,
                status_pending: Vec::new(),
                snapshot: None,
                map_image: None,
                publishing: false,
                conns: Vec::new(),
                next_conn: 0,
            }),
            shutdown: AtomicBool::new(false),
            tx,
            build,
            host_name: sanitize_name(&config.username),
        });
        let accept = {
            let shared = shared.clone();
            std::thread::spawn(move || accept_loop(listener, shared))
        };
        let ticker = {
            let shared = shared.clone();
            std::thread::spawn(move || pose_ticker(shared))
        };
        Ok(HostNet {
            shared,
            rx: Mutex::new(rx),
            port,
            threads: Mutex::new(vec![accept, ticker]),
        })
    }

    pub fn local_port(&self) -> u16 {
        self.port
    }

    pub fn poll(&self) -> Vec<NetEvent> {
        let mut events: Vec<NetEvent> = match self.rx.lock() {
            Ok(rx) => rx.try_iter().collect(),
            Err(_) => Vec::new(),
        };
        let mut st = self.shared.lock();
        if st.guest_pose_version != st.polled_guest_version {
            st.polled_guest_version = st.guest_pose_version;
            let poses: Vec<(PeerId, Pose)> = st
                .guests
                .iter()
                .filter(|(_, g)| g.joined)
                .filter_map(|(id, g)| g.pose.map(|p| (*id, wire_to_pose(p))))
                .collect();
            if !poses.is_empty() {
                events.push(NetEvent::Poses(poses));
            }
        }
        events
    }

    pub fn send_pose(&self, pose: Pose) {
        let mut st = self.shared.lock();
        st.host_pose = Some(pose_to_wire(&pose));
        st.pose_version += 1;
    }

    pub fn set_skin(&self, character: u8) {
        let mut st = self.shared.lock();
        st.host_char = character;
        broadcast(
            &st,
            None,
            Opcode::SkinChange,
            gm::encode_skin_changed(0, character),
        );
    }

    pub fn wants_world_status(&self) -> bool {
        let st = self.shared.lock();
        if st.publishing {
            return false;
        }
        if !st.status_pending.is_empty() {
            return true;
        }
        st.guests.values().any(|g| g.joined)
            && st
                .status
                .as_ref()
                .is_none_or(|(_, at)| at.elapsed() > STATUS_MAX_AGE)
    }

    pub fn publish_world_status(&self, status: WorldStatus) {
        {
            let mut st = self.shared.lock();
            if st.publishing {
                return;
            }
            st.publishing = true;
        }
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let encoded = encode_world_status(&status);
            let mut st = shared.lock();
            st.publishing = false;
            let Ok(body) = encoded else { return };
            let body = Arc::new(body);
            st.status = Some((body.clone(), Instant::now()));
            for id in std::mem::take(&mut st.status_pending) {
                if let Some(g) = st.guests.get(&id) {
                    let _ = g.out.send(Out::Chunked {
                        op: Opcode::WorldStatus as u16,
                        body: body.clone(),
                    });
                }
            }
        });
    }

    /// Queues `msg` for every joined guest (`to = None`) or one. `Train` /
    /// `FieldOps` carry the host's id 0 as the sender.
    pub fn send_msg(&self, to: Option<PeerId>, msg: &GameMsg) {
        self.send_relay(to, 0, None, msg);
    }

    /// Like `send_msg`, but tagged with `sender` (a relayed guest message)
    /// and skipping guest `except`.
    pub fn send_relay(
        &self,
        to: Option<PeerId>,
        sender: PeerId,
        except: Option<PeerId>,
        msg: &GameMsg,
    ) {
        let outs = encode_game(msg, Some(sender));
        let st = self.shared.lock();
        for (id, g) in &st.guests {
            if g.joined && to.is_none_or(|t| t == *id) && except != Some(*id) {
                for o in &outs {
                    let _ = g.out.send(o.clone());
                }
            }
        }
    }

    /// Host name first, then every joined guest.
    pub fn names(&self) -> Vec<(PeerId, String)> {
        let st = self.shared.lock();
        let mut v = vec![(0, self.shared.host_name.clone())];
        v.extend(
            st.guests
                .iter()
                .filter(|(_, g)| g.joined)
                .map(|(id, g)| (*id, g.name.clone())),
        );
        v
    }

    pub fn update_world_info(&self, info: WorldInfo) {
        self.shared.lock().world_info = info;
    }

    /// WP-6: installs (or clears, with `None`) the chunk-sync snapshot
    /// joiners download from.
    pub fn set_chunk_snapshot(&self, snapshot: Option<Arc<ChunkSnapshot>>) {
        self.shared.lock().snapshot = snapshot;
    }

    /// WP-6: installs (or clears, with `None`) the world map image served
    /// on `MapImageRequest`.
    pub fn set_map_image(&self, map_image: Option<Arc<Vec<u8>>>) {
        self.shared.lock().map_image = map_image;
    }

    pub fn peer_count(&self) -> usize {
        self.shared
            .lock()
            .guests
            .values()
            .filter(|g| g.joined)
            .count()
    }
}

impl Drop for HostNet {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        let (writers, streams) = {
            let mut st = self.shared.lock();
            let mut writers = Vec::new();
            let mut streams: Vec<TcpStream> = st.conns.drain(..).map(|(_, s)| s).collect();
            for (_, mut g) in std::mem::take(&mut st.guests) {
                if g.joined {
                    let _ = g.out.send(Out::msg(
                        Opcode::SessionEnd,
                        gm::encode_session_end(gm::END_SHUTDOWN),
                    ));
                }
                let _ = g.out.send(Out::Close);
                if let Some(w) = g.writer.take() {
                    writers.push(w);
                }
                streams.push(g.stream);
            }
            (writers, streams)
        };
        // Writers flush SessionEnd and close their sockets.
        for w in writers {
            let _ = w.join();
        }
        for s in streams {
            let _ = s.shutdown(Shutdown::Both);
        }
        if let Ok(mut threads) = self.threads.lock() {
            for t in threads.drain(..) {
                let _ = t.join();
            }
        }
    }
}

fn broadcast(st: &State, except: Option<PeerId>, op: Opcode, body: Vec<u8>) {
    for (id, g) in &st.guests {
        if g.joined && Some(*id) != except {
            let _ = g.out.send(Out::msg(op, body.clone()));
        }
    }
}

fn accept_loop(listener: TcpListener, shared: Arc<Shared>) {
    while !shared.shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_nodelay(true);
                let shared = shared.clone();
                std::thread::spawn(move || connection(stream, shared));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn pose_ticker(shared: Arc<Shared>) {
    while !shared.shutdown.load(Ordering::SeqCst) {
        std::thread::sleep(POSE_TICK);
        let mut st = shared.lock();
        let version = st.pose_version;
        if st.guests.is_empty() {
            continue;
        }
        let mut all: Vec<(PeerId, WirePose)> = Vec::new();
        if let Some(p) = st.host_pose {
            all.push((0, p));
        }
        all.extend(
            st.guests
                .iter()
                .filter(|(_, g)| g.joined)
                .filter_map(|(id, g)| g.pose.map(|p| (*id, p))),
        );
        for (id, g) in st.guests.iter_mut() {
            if !g.joined || g.sent_version == version {
                continue;
            }
            g.sent_version = version;
            let others: Vec<_> = all.iter().filter(|(pid, _)| pid != id).copied().collect();
            if !others.is_empty() {
                let _ = g
                    .out
                    .send(Out::msg(Opcode::PoseBatch, gm::encode_pose_batch(&others)));
            }
        }
    }
}

fn remaining(deadline: Instant) -> Duration {
    deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1))
}

/// One accepted socket: Hello, version check, join, then the read loop.
fn connection(mut stream: TcpStream, shared: Arc<Shared>) {
    let conn_id = {
        let mut st = shared.lock();
        if st.conns.len() >= MAX_PENDING_CONNS || shared.shutdown.load(Ordering::SeqCst) {
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
        let id = st.next_conn;
        st.next_conn += 1;
        if let Ok(c) = stream.try_clone() {
            st.conns.push((id, c));
        }
        id
    };
    let peer = run_connection(&mut stream, &shared);
    let _ = stream.shutdown(Shutdown::Both);
    {
        let mut st = shared.lock();
        st.conns.retain(|(id, _)| *id != conn_id);
    }
    if let Some(id) = peer {
        remove_guest(&shared, id);
    }
}

fn reject(stream: &mut TcpStream, reason: RejectReason) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let _ = stream.write_all(&encode_hello_reject(reason));
    let _ = stream.flush();
}

/// Returns the peer id once registered (so the caller cleans up).
fn run_connection(stream: &mut TcpStream, shared: &Arc<Shared>) -> Option<PeerId> {
    let deadline = Instant::now() + HELLO_DEADLINE;
    let _ = stream.set_read_timeout(Some(remaining(deadline)));
    let frame = read_frame(stream).ok()?;
    let name = match decode_hello(&frame) {
        Ok(n) => n,
        Err(reason) => {
            reject(stream, reason);
            return None;
        }
    };

    let session_id = random_session_id();
    let (id, out_tx) = {
        let mut st = shared.lock();
        if st.guests.len() + 1 >= MAX_PLAYERS {
            drop(st);
            reject(stream, RejectReason::ServerFull);
            return None;
        }
        let lower = name.to_ascii_lowercase();
        if lower == shared.host_name.to_ascii_lowercase()
            || st
                .guests
                .values()
                .any(|g| g.name.to_ascii_lowercase() == lower)
        {
            drop(st);
            reject(stream, RejectReason::UsernameTaken);
            return None;
        }
        let id = (1..MAX_PLAYERS as u8).find(|i| !st.guests.contains_key(i))?;
        let (tx, rx) = channel();
        let write_half = stream.try_clone().ok()?;
        let kill_half = stream.try_clone().ok()?;
        let writer = spawn_writer(write_half, session_id, 2, rx);
        st.guests.insert(
            id,
            Guest {
                name: name.clone(),
                character: 1,
                joined: false,
                out: tx.clone(),
                pose: None,
                sent_version: 0,
                stream: kill_half,
                writer: Some(writer),
            },
        );
        (id, tx)
    };
    let _ = out_tx.send(Out::Raw(encode_hello_ack(id, session_id)));

    // ClientVersion within 10 s of the ack.
    let deadline = Instant::now() + HELLO_DEADLINE;
    let _ = stream.set_read_timeout(Some(remaining(deadline)));
    let Ok(frame) = read_frame(stream) else {
        return Some(id);
    };
    if frame.opcode != Opcode::ClientVersion as u16 {
        return Some(id);
    }
    let Ok(client_build) = gm::decode_client_version(&frame.payload) else {
        return Some(id);
    };
    let ok = client_build == shared.build;
    let _ = out_tx.send(Out::msg(
        Opcode::VersionVerdict,
        gm::encode_version_verdict(shared.build, ok),
    ));
    if !ok {
        let _ = out_tx.send(Out::Close);
        // Wait for the writer to flush the verdict before the caller shuts the socket.
        let writer = shared
            .lock()
            .guests
            .get_mut(&id)
            .and_then(|g| g.writer.take());
        if let Some(w) = writer {
            let _ = w.join();
        }
        return Some(id);
    }

    // Join: world info + everyone present, then announce the newcomer.
    {
        let mut st = shared.lock();
        if shared.shutdown.load(Ordering::SeqCst) || !st.guests.contains_key(&id) {
            return Some(id);
        }
        let host_char = st.host_char;
        let info = encode_world_info(&st.world_info);
        let mut intro = vec![
            Out::msg(Opcode::WorldInfo, info),
            Out::msg(
                Opcode::PlayerJoined,
                gm::encode_player_joined(0, host_char, &shared.host_name),
            ),
        ];
        for (gid, g) in st.guests.iter().filter(|(gid, g)| g.joined && **gid != id) {
            intro.push(Out::msg(
                Opcode::PlayerJoined,
                gm::encode_player_joined(*gid, g.character, &g.name),
            ));
        }
        let me = st.guests.get_mut(&id)?;
        me.joined = true;
        let character = me.character;
        for m in intro {
            let _ = me.out.send(m);
        }
        broadcast(
            &st,
            Some(id),
            Opcode::PlayerJoined,
            gm::encode_player_joined(id, character, &name),
        );
        let _ = shared.tx.send(NetEvent::PlayerJoined {
            id,
            name: name.clone(),
            character,
        });
    }

    let _ = stream.set_read_timeout(None);
    let mut assembler = GameAssembler::new(Dir::ToHost);
    let (mut window, mut count) = (Instant::now(), 0u32);
    loop {
        let frame = match read_frame(stream) {
            Ok(f) => f,
            Err(ReadFrameError::TimedOut) => continue,
            Err(_) => break,
        };
        if window.elapsed() >= Duration::from_secs(1) {
            (window, count) = (Instant::now(), 0);
        }
        count += 1;
        if count > MAX_FRAMES_PER_SEC {
            break;
        }
        match Opcode::from_u16(frame.opcode) {
            Some(op) if op.is_game() => {
                if handle_game(shared, id, op, &frame, &mut assembler).is_err() {
                    break;
                }
            }
            Some(Opcode::WorldReady) => {
                let Ok(ready) = decode_world_ready(&frame.payload) else {
                    break;
                };
                serve_world_ready(shared, id, &ready);
            }
            Some(Opcode::WorldStatusRequest) => serve_status(shared, id),
            Some(Opcode::ChunkRequest) => {
                let Ok(req) = decode_chunk_request(&frame.payload) else {
                    break;
                };
                serve_chunk_request(shared, id, &req);
            }
            Some(Opcode::MapImageRequest) => serve_map_image(shared, id),
            Some(Opcode::SyncStatus) => {
                // Guest progress report; nothing acts on it yet (WP-8).
                // Malformed = corrupt stream, drop the guest.
                if decode_sync_status(&frame.payload).is_err() {
                    break;
                }
            }
            Some(Opcode::SkinChange) => {
                let Ok(character) = gm::decode_skin_change(&frame.payload) else {
                    break;
                };
                let mut st = shared.lock();
                if let Some(g) = st.guests.get_mut(&id) {
                    g.character = character;
                }
                broadcast(
                    &st,
                    Some(id),
                    Opcode::SkinChange,
                    gm::encode_skin_changed(id, character),
                );
                let _ = shared.tx.send(NetEvent::SkinChanged { id, character });
            }
            Some(Opcode::PoseUpdate) => {
                let Ok(pose) = gm::decode_pose_update(&frame.payload) else {
                    break;
                };
                let mut st = shared.lock();
                if let Some(g) = st.guests.get_mut(&id) {
                    g.pose = Some(pose);
                    st.pose_version += 1;
                    st.guest_pose_version += 1;
                }
            }
            _ => {}
        }
    }
    Some(id)
}

/// One gameplay frame from guest `id`: delivered to the host sim, and
/// `Train` relayed to the other guests with the sender id (`FieldOps` are
/// relayed by the sim, after it checked them).
/// `Err` drops the guest (corrupt data).
fn handle_game(
    shared: &Arc<Shared>,
    id: PeerId,
    op: Opcode,
    frame: &voxel_net::Frame,
    assembler: &mut GameAssembler,
) -> Result<(), ()> {
    let Some(body) = assembler.feed(op, frame)? else {
        return Ok(());
    };
    let Some((_, msg)) = decode_game(op, &body, Dir::ToHost)? else {
        return Ok(());
    };
    if matches!(msg, GameMsg::Train(_)) && frame.flags == 0 {
        let mut relayed = Vec::with_capacity(1 + body.len());
        relayed.push(id);
        relayed.extend_from_slice(&body);
        let st = shared.lock();
        for (gid, g) in &st.guests {
            if g.joined && *gid != id {
                let _ = g.out.send(Out::msg(op, relayed.clone()));
            }
        }
    }
    let _ = shared.tx.send(NetEvent::Msg { from: id, msg });
    Ok(())
}

fn serve_status(shared: &Arc<Shared>, id: PeerId) {
    let mut st = shared.lock();
    let fresh = st
        .status
        .as_ref()
        .filter(|(_, at)| at.elapsed() <= STATUS_MAX_AGE)
        .map(|(b, _)| b.clone());
    match fresh {
        Some(body) => {
            if let Some(g) = st.guests.get(&id) {
                let _ = g.out.send(Out::Chunked {
                    op: Opcode::WorldStatus as u16,
                    body,
                });
            }
        }
        None => {
            if !st.status_pending.contains(&id) {
                st.status_pending.push(id);
            }
        }
    }
}

/// The "sync complete" `SyncStatus` body (phase 4, everything done).
fn complete_sync_status(done: u32) -> Vec<u8> {
    encode_sync_status(&SyncStatus {
        phase: 4,
        chunks_done: done,
        chunks_total: done,
        last_key: (0, 0),
    })
}

/// WP-6: the joiner finished generating and reports its cache root hash.
/// Matching root → nothing to download: confirm with a complete
/// `SyncStatus` (unchunked). Otherwise → the full chunk table. No
/// snapshot installed → no-op (proto 1.0 behaviour; the guest stays
/// connected and `WorldStatus` keeps running as before).
fn serve_world_ready(shared: &Arc<Shared>, id: PeerId, ready: &WorldReady) {
    let st = shared.lock();
    let Some(snapshot) = st.snapshot.clone() else {
        return;
    };
    let Some(g) = st.guests.get(&id) else {
        return;
    };
    if ready.root_hash == snapshot.root_hash {
        let done = snapshot.table.entries.len() as u32;
        let _ = g
            .out
            .send(Out::msg(Opcode::SyncStatus, complete_sync_status(done)));
        return;
    }
    match encode_chunk_table(&snapshot.table) {
        Ok(body) => {
            let _ = g.out.send(Out::Chunked {
                op: Opcode::ChunkTable as u16,
                body: Arc::new(body),
            });
        }
        Err(e) => log::warn!("chunk table not sendable: {e}"),
    }
}

/// WP-6: the joiner's missing-chunk list. Every unique key the snapshot
/// holds is answered with its stored blob as one `ChunkData` transfer
/// (entry hash from the table, blob as-is — R2.10). Unknown keys and
/// missing blobs are silently skipped: there is no error opcode yet.
fn serve_chunk_request(shared: &Arc<Shared>, id: PeerId, req: &ChunkRequest) {
    let st = shared.lock();
    let Some(snapshot) = st.snapshot.clone() else {
        return;
    };
    let Some(g) = st.guests.get(&id) else {
        return;
    };
    let mut answered: HashSet<(i32, i32)> = HashSet::new();
    for key in &req.keys {
        if !answered.insert(*key) {
            continue;
        }
        let Some(blob) = snapshot.blobs.get(key) else {
            continue;
        };
        // Table entries are in strictly ascending key order.
        let Ok(idx) = snapshot
            .table
            .entries
            .binary_search_by(|e| (e.x, e.z).cmp(key))
        else {
            continue;
        };
        let entry = &snapshot.table.entries[idx];
        let body = ChunkData {
            x: entry.x,
            z: entry.z,
            hash: entry.hash,
            flags: entry.flags,
            blob: blob.clone(),
        };
        match encode_chunk_data(&body) {
            Ok(body) => {
                let _ = g.out.send(Out::Chunked {
                    op: Opcode::ChunkData as u16,
                    body: Arc::new(body),
                });
            }
            Err(e) => log::warn!("chunk {key:?} not sendable: {e}"),
        }
    }
}

/// WP-6: the joiner wants the world map image. The request carries no
/// codec (PACKET_DESIGN: empty payload), so any payload is accepted. No
/// image stored → no-op (joiners keep their cached copy).
fn serve_map_image(shared: &Arc<Shared>, id: PeerId) {
    let st = shared.lock();
    let Some(image) = st.map_image.clone() else {
        return;
    };
    if let Some(g) = st.guests.get(&id) {
        let _ = g.out.send(Out::Chunked {
            op: Opcode::MapImageChunk as u16,
            body: image,
        });
    }
}

fn remove_guest(shared: &Arc<Shared>, id: PeerId) {
    let mut st = shared.lock();
    let Some(mut g) = st.guests.remove(&id) else {
        return;
    };
    st.status_pending.retain(|p| *p != id);
    let _ = g.out.send(Out::Close);
    let _ = g.stream.shutdown(Shutdown::Both);
    drop(g.writer.take());
    if g.joined {
        broadcast(&st, None, Opcode::PlayerLeft, gm::encode_player_left(id));
        let _ = shared.tx.send(NetEvent::PlayerLeft { id });
    }
}
