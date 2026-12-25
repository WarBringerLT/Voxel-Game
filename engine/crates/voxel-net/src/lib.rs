//! VXMP multiplayer framing and the cleartext `Hello` client (WP-N03 handshake slice).
//!
//! Byte-level contract: [`docs/multiplayer/PACKET_DESIGN.md`](../../../docs/multiplayer/PACKET_DESIGN.md)
//! section “Handshake wire format (proto 2.0, byte-exact)”. Conformance vectors:
//! [`docs/multiplayer/handshake_vectors.json`](../../../docs/multiplayer/handshake_vectors.json).
//!
//! The network thread and Join screen call [`hello`] (or [`hello_with_timeouts`]). Every failure
//! is a distinct [`HelloError`]; an untrusted peer never panics this crate and never forces an
//! unbounded allocation (frame bodies are capped at [`MAX_FRAME_LEN`]).

#![deny(unsafe_code)]

mod client;
mod error;
mod frame;
pub mod game_msg;
mod hello;
mod invite;
mod io;
mod username;
mod world;

pub use client::{AdmittedSession, HelloTimeouts, exchange_raw_hello, hello, hello_with_timeouts};
pub use error::{HelloError, MalformedReply, UsernameError};
pub use frame::{
    FLAG_CHUNK, FLAG_ENCRYPTED, FLAG_LZ4, FLAG_ZSTD, Frame, FramePrefix, HEADER_LEN, MAGIC,
    MAX_FRAME_LEN, MIN_FRAME_LEN, Opcode, PREFIX_LEN, PROTO_MAJOR, PROTO_MINOR, decode_frame,
    decode_prefix, encode_frame,
};
pub use hello::{
    HelloAck, RejectReason, decode_hello, decode_hello_ack, decode_hello_reject, encode_hello,
    encode_hello_ack, encode_hello_bytes, encode_hello_reject,
};
pub use invite::{InviteError, decode_invite, encode_invite};
pub use io::{ReadFrameError, read_frame};
pub use username::{USERNAME_MAX, USERNAME_MIN, Username, is_valid_username, validate_username};

/// Default TCP port for the Python session server (**LOCKED**).
pub const DEFAULT_PORT: u16 = 43933;

pub use world::{
    CHUNK_DATA_HEADER_LEN, CHUNK_DATA_MAX, CHUNK_HEADER_LEN, CHUNK_TABLE_ENTRY_LEN,
    CHUNK_TABLE_FORMAT_VERSION, CHUNK_TABLE_HEADER_MAX, ChunkAssembler, ChunkData, ChunkRequest,
    ChunkTable, ChunkTableEntry, FIELD_STATUS_LEN, FieldStatus, MAX_CHUNK_BLOB_BYTES,
    MAX_CHUNK_DATA_BYTES, MAX_CHUNK_REQUEST_KEYS, MAX_CHUNK_TABLE_BYTES, MAX_CHUNK_TABLE_ENTRIES,
    MAX_FIELDS, MAX_LAYOUT_BYTES, MAX_MAP_IMAGE_BYTES, MAX_MAP_LEVEL_LEN, MAX_WORLD_STATUS_BYTES,
    SYNC_STATUS_LEN, SYNC_STATUS_MAX_PHASE, SyncStatus, WORLD_INFO_LEN, WORLD_READY_LEN, WorldInfo,
    WorldMsgError, WorldReady, WorldStatus, decode_chunk_data, decode_chunk_payload,
    decode_chunk_request, decode_chunk_table, decode_sync_status, decode_world_info,
    decode_world_ready, decode_world_status, encode_chunk_data, encode_chunk_request,
    encode_chunk_table, encode_sync_status, encode_world_info, encode_world_ready,
    encode_world_status, split_into_chunk_frames,
};
