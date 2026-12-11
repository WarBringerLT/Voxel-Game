//! VXMP multiplayer framing and the cleartext `Hello` client (WP-N03 handshake slice).
//!
//! Byte-level contract: [`docs/multiplayer/PACKET_DESIGN.md`](../../../docs/multiplayer/PACKET_DESIGN.md)
//! section “Handshake wire format (proto 1.0, byte-exact)”. Conformance vectors:
//! [`docs/multiplayer/handshake_vectors.json`](../../../docs/multiplayer/handshake_vectors.json).
//!
//! The network thread and Join screen call [`hello`] (or [`hello_with_timeouts`]). Every failure
//! is a distinct [`HelloError`]; an untrusted peer never panics this crate and never forces an
//! unbounded allocation (frame bodies are capped at [`MAX_FRAME_LEN`]).

#![deny(unsafe_code)]

mod client;
mod error;
mod frame;
mod hello;
mod username;

pub use client::{AdmittedSession, HelloTimeouts, exchange_raw_hello, hello, hello_with_timeouts};
pub use error::{HelloError, MalformedReply, UsernameError};
pub use frame::{
    FLAG_CHUNK, FLAG_ENCRYPTED, FLAG_LZ4, FLAG_ZSTD, Frame, FramePrefix, HEADER_LEN, MAGIC,
    MAX_FRAME_LEN, MIN_FRAME_LEN, Opcode, PREFIX_LEN, PROTO_MAJOR, PROTO_MINOR, decode_frame,
    decode_prefix, encode_frame,
};
pub use hello::{
    HelloAck, RejectReason, decode_hello_ack, decode_hello_reject, encode_hello, encode_hello_bytes,
};
pub use username::{USERNAME_MAX, USERNAME_MIN, Username, is_valid_username, validate_username};

/// Default TCP port for the Python session server (**LOCKED**).
pub const DEFAULT_PORT: u16 = 43933;
