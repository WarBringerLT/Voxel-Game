//! Shared plumbing for the host and join threads: outgoing queue + writer.

use std::io::Write;
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;
use std::time::Duration;

use voxel_net::game_msg::WirePose;
use voxel_net::{PROTO_MAJOR, PROTO_MINOR, encode_frame, split_into_chunk_frames};

use super::Pose;

/// One queued outgoing message.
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
