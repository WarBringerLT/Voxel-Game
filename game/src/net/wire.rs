//! Shared plumbing for the host and join threads: outgoing queue + writer.

use std::io::Write;
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;
use std::time::Duration;

use voxel_net::game_msg::{self as gm, WirePose};
use voxel_net::{
    ChunkAssembler, FLAG_CHUNK, Frame, Opcode, PROTO_MAJOR, PROTO_MINOR, encode_frame,
    split_into_chunk_frames,
};

use super::{GameMsg, PeerId, Pose};

/// One queued outgoing message.
#[derive(Clone)]
pub(super) enum Out {
    /// A ready-made frame (HelloAck).
    Raw(Vec<u8>),
    Msg {
        op: u16,
        body: Vec<u8>,
    },
    /// A big body sent as chunk frames (`WorldStatus`).
    Chunked {
        op: u16,
        body: Arc<Vec<u8>>,
    },
    /// Flush what is queued, then close the socket.
    Close,
}

impl Out {
    pub(super) fn msg(op: voxel_net::Opcode, body: Vec<u8>) -> Out {
        Out::Msg {
            op: op as u16,
            body,
        }
    }
}

/// Spawns the writer thread: frames each [`Out`] with the session id and a
/// counting seq (`first_seq`), and shuts the socket down when it ends.
pub(super) fn spawn_writer(
    mut stream: TcpStream,
    session_id: u64,
    first_seq: u32,
    rx: Receiver<Out>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        let mut seq = first_seq;
        'outer: while let Ok(out) = rx.recv() {
            let frames: Vec<Vec<u8>> = match out {
                Out::Raw(bytes) => vec![bytes],
                Out::Msg { op, body } => {
                    let f = encode_frame(op, &body, 0, session_id, seq, PROTO_MAJOR, PROTO_MINOR);
                    seq = seq.wrapping_add(1);
                    match f {
                        Ok(f) => vec![f],
                        Err(_) => continue,
                    }
                }
                Out::Chunked { op, body } => {
                    match split_into_chunk_frames(op, &body, session_id, seq) {
                        Ok(frames) => {
                            seq = seq.wrapping_add(frames.len() as u32);
                            frames
                        }
                        Err(_) => continue,
                    }
                }
                Out::Close => break 'outer,
            };
            for f in frames {
                if stream.write_all(&f).is_err() {
                    break 'outer;
                }
            }
        }
        let _ = stream.flush();
        let _ = stream.shutdown(Shutdown::Both);
    })
}

pub(super) fn pose_to_wire(p: &Pose) -> WirePose {
    WirePose::from_parts(p.feet, p.yaw, p.driving)
}

pub(super) fn wire_to_pose(w: WirePose) -> Pose {
    let (feet, yaw, driving) = w.to_parts();
    Pose { feet, yaw, driving }
}

/// Which way a frame travels (decides what a decoder accepts).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Dir {
    ToHost,
    ToGuest,
}

/// Opcodes whose body may arrive as chunk frames.
fn chunkable(op: Opcode) -> bool {
    matches!(
        op,
        Opcode::EconRequest
            | Opcode::EconReply
            | Opcode::EconState
            | Opcode::QuestEvent
            | Opcode::QuestState
            | Opcode::Clock
            | Opcode::Weather
            | Opcode::DevCommand
            | Opcode::VehicleRoster
    )
}

/// Reassembles chunked gameplay bodies (one transfer per opcode; the
/// writer sends each transfer's frames back to back).
pub(super) struct GameAssembler {
    max: usize,
    per_op: std::collections::HashMap<u16, ChunkAssembler>,
}

impl GameAssembler {
    pub(super) fn new(dir: Dir) -> Self {
        Self {
            max: match dir {
                Dir::ToHost => gm::GUEST_BLOB_MAX + 8,
                Dir::ToGuest => gm::BLOB_MAX + 8,
            },
            per_op: Default::default(),
        }
    }

    /// The complete body of this frame, `None` while chunks are pending.
    pub(super) fn feed(&mut self, op: Opcode, f: &Frame) -> Result<Option<Vec<u8>>, ()> {
        if f.flags & FLAG_CHUNK == 0 {
            return Ok(Some(f.payload.clone()));
        }
        if !chunkable(op) {
            return Err(());
        }
        let max = self.max;
        self.per_op
            .entry(f.opcode)
            .or_insert_with(|| ChunkAssembler::new(max))
            .push(&f.payload)
            .map_err(|_| ())
    }
}

fn blob_out(op: Opcode, body: Vec<u8>) -> Out {
    if body.len() > gm::BLOB_INLINE_MAX {
        Out::Chunked {
            op: op as u16,
            body: Arc::new(body),
        }
    } else {
        Out::msg(op, body)
    }
}

fn prefixed(from: Option<PeerId>, body: Vec<u8>) -> Vec<u8> {
    match from {
        Some(id) => {
            let mut v = Vec::with_capacity(1 + body.len());
            v.push(id);
            v.extend_from_slice(&body);
            v
        }
        None => body,
    }
}

/// Encodes one gameplay message for the queue. `from` is set on the host's
/// way to guests and prefixes `Train` / `FieldOps` with the sender id.
pub(super) fn encode_game(msg: &GameMsg, from: Option<PeerId>) -> Vec<Out> {
    use Opcode as O;
    match msg {
        GameMsg::EconRequest { id, body } => {
            vec![blob_out(O::EconRequest, gm::encode_id_blob(*id, body))]
        }
        GameMsg::EconReply { id, ok, text } => vec![Out::msg(
            O::EconReply,
            gm::encode_econ_reply(*id, *ok, text),
        )],
        GameMsg::EconState { body } => vec![blob_out(O::EconState, gm::encode_blob(body))],
        GameMsg::QuestEvent { body } => vec![blob_out(O::QuestEvent, gm::encode_blob(body))],
        GameMsg::QuestState { body } => vec![blob_out(O::QuestState, gm::encode_blob(body))],
        GameMsg::Clock { body } => vec![blob_out(O::Clock, gm::encode_blob(body))],
        GameMsg::Weather { body } => vec![blob_out(O::Weather, gm::encode_blob(body))],
        GameMsg::DevCommand { body } => vec![blob_out(O::DevCommand, gm::encode_blob(body))],
        GameMsg::DevReply { ok, text } => {
            vec![Out::msg(O::DevReply, gm::encode_flag_text(*ok, text))]
        }
        GameMsg::VehicleRoster { body } => {
            vec![blob_out(O::VehicleRoster, gm::encode_blob(body))]
        }
        GameMsg::Occupy { vehicle } => {
            vec![Out::msg(O::Occupy, gm::encode_vehicle_id(*vehicle))]
        }
        GameMsg::Vacate { vehicle } => {
            vec![Out::msg(O::Vacate, gm::encode_vehicle_id(*vehicle))]
        }
        GameMsg::Occupancy { seats } => {
            vec![Out::msg(O::Occupancy, gm::encode_occupancy(seats))]
        }
        GameMsg::Train(t) => vec![Out::msg(O::Train, prefixed(from, gm::encode_train(t)))],
        GameMsg::FieldOps(ops) => ops
            .chunks(gm::FIELD_OPS_MAX)
            .map(|c| Out::msg(O::FieldOps, prefixed(from, gm::encode_field_ops(c))))
            .collect(),
        GameMsg::Notice { text } => vec![Out::msg(O::Notice, gm::encode_text(text))],
    }
}

/// Decodes one complete gameplay body. `Ok(None)`: valid but not accepted
/// in this direction (ignored). `Err`: corrupt (the caller drops the peer).
/// The returned id is the sender carried by relayed `Train` / `FieldOps`
/// (guest side), else 0.
pub(super) fn decode_game(
    op: Opcode,
    body: &[u8],
    dir: Dir,
) -> Result<Option<(PeerId, GameMsg)>, ()> {
    use Opcode as O;
    let bad = |_| ();
    let max = match dir {
        Dir::ToHost => gm::GUEST_BLOB_MAX,
        Dir::ToGuest => gm::BLOB_MAX,
    };
    let owned = |b: &[u8]| b.to_vec();
    let to_host = dir == Dir::ToHost;
    let msg = match op {
        O::EconRequest if to_host => {
            let (id, b) = gm::decode_id_blob(body, max).map_err(bad)?;
            GameMsg::EconRequest { id, body: owned(b) }
        }
        O::QuestEvent if to_host => GameMsg::QuestEvent {
            body: owned(gm::decode_blob(body, max).map_err(bad)?),
        },
        O::DevCommand if to_host => GameMsg::DevCommand {
            body: owned(gm::decode_blob(body, max).map_err(bad)?),
        },
        O::Occupy if to_host => GameMsg::Occupy {
            vehicle: gm::decode_vehicle_id(body).map_err(bad)?,
        },
        O::Vacate if to_host => GameMsg::Vacate {
            vehicle: gm::decode_vehicle_id(body).map_err(bad)?,
        },
        O::EconReply if !to_host => {
            let (id, ok, text) = gm::decode_econ_reply(body).map_err(bad)?;
            GameMsg::EconReply { id, ok, text }
        }
        O::EconState if !to_host => GameMsg::EconState {
            body: owned(gm::decode_blob(body, max).map_err(bad)?),
        },
        O::QuestState if !to_host => GameMsg::QuestState {
            body: owned(gm::decode_blob(body, max).map_err(bad)?),
        },
        O::Clock if !to_host => GameMsg::Clock {
            body: owned(gm::decode_blob(body, max).map_err(bad)?),
        },
        O::Weather if !to_host => GameMsg::Weather {
            body: owned(gm::decode_blob(body, max).map_err(bad)?),
        },
        O::DevReply if !to_host => {
            let (ok, text) = gm::decode_flag_text(body).map_err(bad)?;
            GameMsg::DevReply { ok, text }
        }
        O::VehicleRoster if !to_host => GameMsg::VehicleRoster {
            body: owned(gm::decode_blob(body, max).map_err(bad)?),
        },
        O::Occupancy if !to_host => GameMsg::Occupancy {
            seats: gm::decode_occupancy(body).map_err(bad)?,
        },
        O::Notice if !to_host => GameMsg::Notice {
            text: gm::decode_text(body).map_err(bad)?,
        },
        O::Train | O::FieldOps => {
            let (from, rest) = if to_host {
                (0, body)
            } else {
                match body.split_first() {
                    Some((f, r)) => (*f, r),
                    None => return Err(()),
                }
            };
            let msg = if op == O::Train {
                GameMsg::Train(gm::decode_train(rest).map_err(bad)?)
            } else {
                GameMsg::FieldOps(gm::decode_field_ops(rest).map_err(bad)?)
            };
            return Ok(Some((from, msg)));
        }
        _ => return Ok(None),
    };
    Ok(Some((0, msg)))
}
