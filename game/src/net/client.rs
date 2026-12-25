//! Join client: connect, Hello, version check, world info, world status,
//! live poses. OWNER: agent C.

use std::collections::BTreeMap;
use std::net::{Shutdown, SocketAddrV4, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use voxel_net::game_msg::{self as gm};
use voxel_net::{
    ChunkAssembler, FLAG_CHUNK, Frame, HelloError, HelloTimeouts, MAX_WORLD_STATUS_BYTES, Opcode,
    PROTO_MAJOR, PROTO_MINOR, ReadFrameError, RejectReason, WorldReady, decode_world_info,
    decode_world_status, encode_frame, encode_world_ready, hello_with_timeouts, read_frame,
};

use super::wire::{
    Dir, GameAssembler, Out, decode_game, encode_game, pose_to_wire, spawn_writer, wire_to_pose,
};
use super::{GameMsg, JoinError, NetEvent, PeerId, Pose};

const POSE_INTERVAL: Duration = Duration::from_millis(50);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
const STEP_TIMEOUT: Duration = Duration::from_secs(10);

pub struct GuestNet {
    addr: SocketAddrV4,
    rx: Mutex<Receiver<NetEvent>>,
    out: Sender<Out>,
    connected: Arc<AtomicBool>,
    closing: Arc<AtomicBool>,
    character: Arc<AtomicU8>,
    stream: Arc<Mutex<Option<TcpStream>>>,
    last_pose: Mutex<Option<Instant>>,
    my_id: Arc<AtomicU8>,
    names: Arc<Mutex<BTreeMap<PeerId, String>>>,
}

struct Ctx {
    addr: SocketAddrV4,
    username: String,
    build: u32,
    tx: Sender<NetEvent>,
    out_tx: Sender<Out>,
    out_rx: Option<Receiver<Out>>,
    connected: Arc<AtomicBool>,
    closing: Arc<AtomicBool>,
    character: Arc<AtomicU8>,
    stream: Arc<Mutex<Option<TcpStream>>>,
    my_id: Arc<AtomicU8>,
    names: Arc<Mutex<BTreeMap<PeerId, String>>>,
}

impl GuestNet {
    pub(super) fn join(addr: SocketAddrV4, username: String, character: u8, build: u32) -> Self {
        let (tx, rx) = channel();
        let (out_tx, out_rx) = channel();
        let this = GuestNet {
            addr,
            rx: Mutex::new(rx),
            out: out_tx.clone(),
            connected: Arc::new(AtomicBool::new(false)),
            closing: Arc::new(AtomicBool::new(false)),
            character: Arc::new(AtomicU8::new(character)),
            stream: Arc::new(Mutex::new(None)),
            last_pose: Mutex::new(None),
            my_id: Arc::new(AtomicU8::new(0)),
            names: Arc::new(Mutex::new(BTreeMap::new())),
        };
        let mut ctx = Ctx {
            addr,
            username,
            build,
            tx,
            out_tx,
            out_rx: Some(out_rx),
            connected: this.connected.clone(),
            closing: this.closing.clone(),
            character: this.character.clone(),
            stream: this.stream.clone(),
            my_id: this.my_id.clone(),
            names: this.names.clone(),
        };
        // Detached: it ends by itself once the socket closes.
        std::thread::spawn(move || {
            if let Err(e) = run(&mut ctx) {
                if !ctx.closing.load(Ordering::SeqCst) {
                    let _ = ctx.tx.send(NetEvent::Failed(e));
                }
            }
            ctx.connected.store(false, Ordering::SeqCst);
        });
        this
    }

    pub fn remote_addr(&self) -> SocketAddrV4 {
        self.addr
    }

    pub fn poll(&self) -> Vec<NetEvent> {
        self.rx
            .lock()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default()
    }

    fn send(&self, op: Opcode, body: Vec<u8>) {
        if self.connected.load(Ordering::SeqCst) {
            let _ = self.out.send(Out::msg(op, body));
        }
    }

    pub fn send_pose(&self, pose: Pose) {
        if !self.connected.load(Ordering::SeqCst) {
            return;
        }
        let Ok(mut last) = self.last_pose.lock() else {
            return;
        };
        let now = Instant::now();
        if last.is_some_and(|t| now.duration_since(t) < POSE_INTERVAL) {
            return;
        }
        *last = Some(now);
        drop(last);
        self.send(
            Opcode::PoseUpdate,
            gm::encode_pose_update(&pose_to_wire(&pose)),
        );
    }

    /// Queues a gameplay message for the host.
    pub fn send_msg(&self, msg: &GameMsg) {
        if self.connected.load(Ordering::SeqCst) {
            for o in encode_game(msg, None) {
                let _ = self.out.send(o);
            }
        }
    }

    pub fn my_id(&self) -> PeerId {
        self.my_id.load(Ordering::SeqCst)
    }

    pub fn names(&self) -> Vec<(PeerId, String)> {
        self.names
            .lock()
            .map(|n| n.iter().map(|(i, s)| (*i, s.clone())).collect())
            .unwrap_or_default()
    }

    pub fn set_skin(&self, character: u8) {
        self.character.store(character, Ordering::SeqCst);
        self.send(Opcode::SkinChange, gm::encode_skin_change(character));
    }

    pub fn world_ready(&self, generated_radius: u32) {
        self.send(
            Opcode::WorldReady,
            encode_world_ready(&WorldReady {
                generated_radius_cubes: generated_radius,
                // Zero root hash = no local cache index yet; the host answers
                // with a full ChunkTable. WP-7 fills in the real mp_cache root.
                root_hash: [0u8; 32],
            }),
        );
        self.send(Opcode::WorldStatusRequest, Vec::new());
    }
}

impl Drop for GuestNet {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::SeqCst);
        let _ = self.out.send(Out::Close);
        if let Ok(s) = self.stream.lock() {
            if let Some(s) = s.as_ref() {
                let _ = s.shutdown(Shutdown::Both);
            }
        }
    }
}

fn map_hello(e: HelloError) -> JoinError {
    match e {
        HelloError::InvalidUsername(_) => JoinError::BadName,
        HelloError::ConnectionRefused { .. } => JoinError::Refused,
        HelloError::TimedOut => JoinError::Timeout,
        HelloError::ClosedWithoutReply => JoinError::Closed,
        HelloError::Rejected(r) => match r {
            RejectReason::ServerFull => JoinError::Full,
            RejectReason::BadUsername => JoinError::BadName,
            RejectReason::UsernameTaken => JoinError::NameTaken,
            RejectReason::VersionMismatch => {
                JoinError::Other("Protocol version mismatch with the host.".into())
            }
            other => JoinError::Other(format!("The host refused the connection ({other}).")),
        },
        HelloError::MalformedReply(_) => {
            JoinError::Other("That address did not answer like a Voxel Game host.".into())
        }
        HelloError::Io(e) => JoinError::Other(format!("Network error: {e}")),
    }
}

fn map_read(e: ReadFrameError) -> JoinError {
    match e {
        ReadFrameError::Closed => JoinError::Closed,
        ReadFrameError::TimedOut => JoinError::Timeout,
        ReadFrameError::Malformed(_) => {
            JoinError::Other("Received corrupt data from the host.".into())
        }
        ReadFrameError::Io(e) => JoinError::Other(format!("Network error: {e}")),
    }
}

fn bad_packet() -> JoinError {
    JoinError::Other("Received a corrupt packet from the host.".into())
}

fn run(ctx: &mut Ctx) -> Result<(), JoinError> {
    let sess = hello_with_timeouts(
        ctx.addr,
        &ctx.username,
        HelloTimeouts {
            connect: CONNECT_TIMEOUT,
            handshake: STEP_TIMEOUT,
        },
    )
    .map_err(map_hello)?;
    let mut stream = sess.stream;
    let session_id = sess.session_id;
    if let Ok(mut slot) = ctx.stream.lock() {
        *slot = stream.try_clone().ok();
    }
    if ctx.closing.load(Ordering::SeqCst) {
        return Ok(());
    }

    // Version check, both directions decided from the host's reported build.
    let version = encode_frame(
        Opcode::ClientVersion as u16,
        &gm::encode_client_version(ctx.build),
        0,
        session_id,
        1,
        PROTO_MAJOR,
        PROTO_MINOR,
    )
    .map_err(|_| bad_packet())?;
    std::io::Write::write_all(&mut stream, &version)
        .map_err(|e| JoinError::Other(format!("Network error: {e}")))?;
    let _ = stream.set_read_timeout(Some(STEP_TIMEOUT));
    let verdict = loop {
        let f = read_frame(&mut stream).map_err(map_read)?;
        if f.opcode == Opcode::VersionVerdict as u16 {
            break f;
        }
        if f.opcode == Opcode::SessionEnd as u16 {
            return Err(JoinError::Closed);
        }
    };
    let (host_build, ok) =
        gm::decode_version_verdict(&verdict.payload).map_err(|_| bad_packet())?;
    if host_build < ctx.build {
        return Err(JoinError::HostOutdated { host_build });
    }
    if host_build > ctx.build {
        return Err(JoinError::ClientOutdated { host_build });
    }
    if !ok {
        return Err(JoinError::Other("The host refused this version.".into()));
    }

    ctx.my_id.store(sess.peer_id, Ordering::SeqCst);
    if let Ok(mut n) = ctx.names.lock() {
        n.insert(sess.peer_id, ctx.username.clone());
    }
    ctx.connected.store(true, Ordering::SeqCst);
    let _ = ctx.tx.send(NetEvent::Connected {
        peer_id: sess.peer_id,
    });
    if let (Ok(write_half), Some(rx)) = (stream.try_clone(), ctx.out_rx.take()) {
        let _ = spawn_writer(write_half, session_id, 2, rx);
    }
    // Default skin goes out at once so others render us immediately.
    let _ = ctx.out_tx.send(Out::msg(
        Opcode::SkinChange,
        gm::encode_skin_change(ctx.character.load(Ordering::SeqCst)),
    ));

    let mut assembler = ChunkAssembler::new(MAX_WORLD_STATUS_BYTES);
    let mut game = GameAssembler::new(Dir::ToGuest);
    let mut got_info = false;
    loop {
        let frame = read_frame(&mut stream).map_err(map_read)?;
        if handle_frame(ctx, &frame, &mut assembler, &mut game)? && !got_info {
            got_info = true;
            let _ = stream.set_read_timeout(None);
        }
    }
}

/// Returns true when the frame was the `WorldInfo`.
fn handle_frame(
    ctx: &Ctx,
    f: &Frame,
    asm: &mut ChunkAssembler,
    game: &mut GameAssembler,
) -> Result<bool, JoinError> {
    let send = |e: NetEvent| {
        let _ = ctx.tx.send(e);
    };
    match Opcode::from_u16(f.opcode) {
        Some(op) if op.is_game() => {
            if let Some(body) = game.feed(op, f).map_err(|_| bad_packet())?
                && let Some((from, msg)) =
                    decode_game(op, &body, Dir::ToGuest).map_err(|_| bad_packet())?
            {
                send(NetEvent::Msg { from, msg });
            }
        }
        Some(Opcode::WorldInfo) => {
            send(NetEvent::WorldInfo(
                decode_world_info(&f.payload).map_err(|_| bad_packet())?,
            ));
            return Ok(true);
        }
        Some(Opcode::WorldStatus) if f.flags & FLAG_CHUNK != 0 => {
            if let Some(body) = asm.push(&f.payload).map_err(|_| bad_packet())? {
                send(NetEvent::WorldStatus(
                    decode_world_status(&body).map_err(|_| bad_packet())?,
                ));
            }
        }
        Some(Opcode::PlayerJoined) => {
            let (id, character, name) =
                gm::decode_player_joined(&f.payload).map_err(|_| bad_packet())?;
            if let Ok(mut n) = ctx.names.lock() {
                n.insert(id, name.clone());
            }
            send(NetEvent::PlayerJoined {
                id,
                name,
                character,
            });
        }
        Some(Opcode::PlayerLeft) => {
            let id = gm::decode_player_left(&f.payload).map_err(|_| bad_packet())?;
            if let Ok(mut n) = ctx.names.lock() {
                n.remove(&id);
            }
            send(NetEvent::PlayerLeft { id });
        }
        Some(Opcode::SkinChange) => {
            let (id, character) = gm::decode_skin_changed(&f.payload).map_err(|_| bad_packet())?;
            send(NetEvent::SkinChanged { id, character });
        }
        Some(Opcode::PoseBatch) => {
            let batch = gm::decode_pose_batch(&f.payload).map_err(|_| bad_packet())?;
            send(NetEvent::Poses(
                batch
                    .into_iter()
                    .map(|(id, p)| (id, wire_to_pose(p)))
                    .collect(),
            ));
        }
        Some(Opcode::SessionEnd) => return Err(JoinError::Closed),
        _ => {}
    }
    Ok(false)
}
