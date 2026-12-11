//! Typed failures for the Hello exchange and username gate.

use std::io;
use std::net::SocketAddr;

use thiserror::Error;

use crate::hello::RejectReason;

/// Why a username was refused before any socket opened.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UsernameError {
    #[error("username must be {min}–{max} characters, got {len}")]
    Length { len: usize, min: usize, max: usize },
    #[error("username may only contain ASCII letters and digits")]
    Charset,
}

/// A server reply that looked like VXMP but broke the HelloAck / HelloReject contract.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MalformedReply {
    #[error("bad magic (not VXMP)")]
    BadMagic,
    #[error("unsupported proto major {0}")]
    VersionMismatch(u16),
    #[error("frame_len {0} is below the 16-byte header")]
    FrameLenTooSmall(u32),
    #[error("frame_len {0} exceeds the 256 KiB cleartext limit")]
    FrameLenTooLarge(u32),
    #[error("reserved or conflicting frame flags: {0:#06x}")]
    BadFlags(u16),
    #[error("unexpected opcode {0:#06x}")]
    UnexpectedOpcode(u16),
    #[error("HelloAck/HelloReject header fields are wrong")]
    BadHeader,
    #[error("HelloAck peer_id {0} is not in 1..=4")]
    BadPeerId(u8),
    #[error("payload shape does not match the opcode")]
    BadPayload,
    #[error("truncated frame body")]
    Truncated,
}

/// Every distinct outcome the Join screen / network thread needs to handle.
#[derive(Debug, Error)]
pub enum HelloError {
    /// Local username gate failed; nothing was sent.
    #[error(transparent)]
    InvalidUsername(#[from] UsernameError),

    /// TCP connect was refused (nothing listening, or firewall reset).
    #[error("connection refused to {addr}")]
    ConnectionRefused { addr: SocketAddr },

    /// Connect or handshake timed out.
    #[error("timed out waiting for the server")]
    TimedOut,

    /// The peer closed (or reset) without a HelloAck / HelloReject.
    #[error("connection closed without a Hello reply")]
    ClosedWithoutReply,

    /// Bytes arrived that are not a valid HelloAck / HelloReject.
    #[error("malformed Hello reply: {0}")]
    MalformedReply(#[from] MalformedReply),

    /// Server sent `HelloReject` with a reason code.
    #[error("server rejected Hello: {0}")]
    Rejected(RejectReason),

    /// Other I/O (name resolution, mid-handshake reset that is not a clean close, …).
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

impl HelloError {
    /// Map a connect-time `io::Error` into a typed variant when possible.
    pub(crate) fn from_connect(err: io::Error, addr: Option<SocketAddr>) -> Self {
        match err.kind() {
            io::ErrorKind::ConnectionRefused => {
                if let Some(addr) = addr {
                    return Self::ConnectionRefused { addr };
                }
            }
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => return Self::TimedOut,
            _ => {}
        }
        Self::Io(err)
    }

    pub(crate) fn from_read(err: io::Error) -> Self {
        match err.kind() {
            io::ErrorKind::UnexpectedEof => Self::ClosedWithoutReply,
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Self::TimedOut,
            io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted => {
                Self::ClosedWithoutReply
            }
            _ => Self::Io(err),
        }
    }
}
