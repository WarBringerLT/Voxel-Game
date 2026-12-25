//! Outer VXMP TCP frame (cleartext until session keys).

use crate::error::MalformedReply;

/// ASCII `VXMP` as four bytes (wire order). Spec also writes the LE u32 `0x504D5856`.
pub const MAGIC: [u8; 4] = *b"VXMP";

/// Proto 2.0 (owner decision 2026-12-24): `WorldReady` carries the BLAKE3
/// world root hash and the chunk-sync opcodes 0x0066–0x0069 join the world
/// sync block. A MAJOR bump: mixed-version peers can never connect (the
/// server rejects other majors and the game version-gates on the exact build).
pub const PROTO_MAJOR: u16 = 2;
pub const PROTO_MINOR: u16 = 0;

pub const PREFIX_LEN: usize = 12;
pub const HEADER_LEN: usize = 16;

/// Inclusive bounds on the `frame_len` field (bytes after that field).
pub const MIN_FRAME_LEN: u32 = HEADER_LEN as u32;
pub const MAX_FRAME_LEN: u32 = 256 * 1024;

pub const FLAG_ZSTD: u16 = 0x0001;
pub const FLAG_LZ4: u16 = 0x0002;
pub const FLAG_ENCRYPTED: u16 = 0x0004;
pub const FLAG_CHUNK: u16 = 0x0008;
const KNOWN_FLAGS: u16 = FLAG_ZSTD | FLAG_LZ4 | FLAG_ENCRYPTED | FLAG_CHUNK;

/// Handshake opcodes used by this crate. Other opcodes exist in PACKET_DESIGN but are out of scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Opcode {
    Hello = 0x0001,
    HelloAck = 0x0002,
    HelloReject = 0x0003,
    /// Host → guest: the session is over (reason u8).
    SessionEnd = 0x0051,
    /// World sync (open world), see PACKET_DESIGN "World sync (open world)".
    WorldInfo = 0x0060,
    WorldReady = 0x0061,
    MapImageRequest = 0x0062,
    MapImageChunk = 0x0063,
    WorldStatusRequest = 0x0064,
    WorldStatus = 0x0065,
    /// Chunk sync (seed-keyed multiplayer cache, proto 2.0). The plan drafted
    /// these at 0x0064–0x0067, but 0x0064/0x0065 are taken by
    /// WorldStatusRequest/WorldStatus, so the block starts at 0x0066.
    ChunkTable = 0x0066,
    ChunkRequest = 0x0067,
    ChunkData = 0x0068,
    SyncStatus = 0x0069,
    ClientVersion = 0x0070,
    VersionVerdict = 0x0071,
    PlayerJoined = 0x0080,
    PlayerLeft = 0x0081,
    SkinChange = 0x0082,
    PoseUpdate = 0x0083,
    PoseBatch = 0x0084,
    // Farms / sync gameplay messages (`game_msg`, PACKET_DESIGN "Farm and vehicle sync").
    EconRequest = 0x0090,
    EconReply = 0x0091,
    EconState = 0x0092,
    QuestEvent = 0x0093,
    QuestState = 0x0094,
    Clock = 0x0095,
    Weather = 0x0096,
    DevCommand = 0x0097,
    DevReply = 0x0098,
    VehicleRoster = 0x0099,
    Occupy = 0x009A,
    Vacate = 0x009B,
    Occupancy = 0x009C,
    Train = 0x009D,
    FieldOps = 0x009E,
    Notice = 0x009F,
}

impl Opcode {
    /// Farm / vehicle sync messages (0x0090..=0x009F).
    pub fn is_game(self) -> bool {
        (0x0090..=0x009F).contains(&(self as u16))
    }

    pub fn from_u16(value: u16) -> Option<Self> {
        match value {
            0x0001 => Some(Self::Hello),
            0x0002 => Some(Self::HelloAck),
            0x0003 => Some(Self::HelloReject),
            0x0051 => Some(Self::SessionEnd),
            0x0060 => Some(Self::WorldInfo),
            0x0061 => Some(Self::WorldReady),
            0x0062 => Some(Self::MapImageRequest),
            0x0063 => Some(Self::MapImageChunk),
            0x0064 => Some(Self::WorldStatusRequest),
            0x0065 => Some(Self::WorldStatus),
            0x0066 => Some(Self::ChunkTable),
            0x0067 => Some(Self::ChunkRequest),
            0x0068 => Some(Self::ChunkData),
            0x0069 => Some(Self::SyncStatus),
            0x0070 => Some(Self::ClientVersion),
            0x0071 => Some(Self::VersionVerdict),
            0x0080 => Some(Self::PlayerJoined),
            0x0081 => Some(Self::PlayerLeft),
            0x0082 => Some(Self::SkinChange),
            0x0083 => Some(Self::PoseUpdate),
            0x0084 => Some(Self::PoseBatch),
            0x0090 => Some(Self::EconRequest),
            0x0091 => Some(Self::EconReply),
            0x0092 => Some(Self::EconState),
            0x0093 => Some(Self::QuestEvent),
            0x0094 => Some(Self::QuestState),
            0x0095 => Some(Self::Clock),
            0x0096 => Some(Self::Weather),
            0x0097 => Some(Self::DevCommand),
            0x0098 => Some(Self::DevReply),
            0x0099 => Some(Self::VehicleRoster),
            0x009A => Some(Self::Occupy),
            0x009B => Some(Self::Vacate),
            0x009C => Some(Self::Occupancy),
            0x009D => Some(Self::Train),
            0x009E => Some(Self::FieldOps),
            0x009F => Some(Self::Notice),
            _ => None,
        }
    }
}

/// Validated 12-byte prefix. Callers must not read `frame_len` body bytes until this succeeds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FramePrefix {
    pub proto_major: u16,
    pub proto_minor: u16,
    pub frame_len: u32,
}

/// One decoded frame after a valid prefix + body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub proto_major: u16,
    pub proto_minor: u16,
    pub opcode: u16,
    pub flags: u16,
    pub session_id: u64,
    pub seq: u32,
    pub payload: Vec<u8>,
}

/// Encode a frame. Panics are impossible for callers who keep payload ≤ `MAX_FRAME_LEN - 16`.
pub fn encode_frame(
    opcode: u16,
    payload: &[u8],
    flags: u16,
    session_id: u64,
    seq: u32,
    proto_major: u16,
    proto_minor: u16,
) -> Result<Vec<u8>, MalformedReply> {
    let frame_len = (HEADER_LEN + payload.len()) as u32;
    if frame_len > MAX_FRAME_LEN {
        return Err(MalformedReply::FrameLenTooLarge(frame_len));
    }
    let mut out = Vec::with_capacity(PREFIX_LEN + frame_len as usize);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&proto_major.to_le_bytes());
    out.extend_from_slice(&proto_minor.to_le_bytes());
    out.extend_from_slice(&frame_len.to_le_bytes());
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&session_id.to_le_bytes());
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

/// Validate the first 12 bytes. Does not allocate.
pub fn decode_prefix(data: &[u8]) -> Result<FramePrefix, MalformedReply> {
    if data.len() < PREFIX_LEN {
        return Err(MalformedReply::Truncated);
    }
    let magic: [u8; 4] = data[0..4].try_into().expect("len checked");
    if magic != MAGIC {
        return Err(MalformedReply::BadMagic);
    }
    let proto_major = u16::from_le_bytes(data[4..6].try_into().expect("len checked"));
    let proto_minor = u16::from_le_bytes(data[6..8].try_into().expect("len checked"));
    let frame_len = u32::from_le_bytes(data[8..12].try_into().expect("len checked"));

    // Version before frame_len: another major may lay out the rest differently.
    if proto_major != PROTO_MAJOR {
        return Err(MalformedReply::VersionMismatch(proto_major));
    }
    if frame_len < MIN_FRAME_LEN {
        return Err(MalformedReply::FrameLenTooSmall(frame_len));
    }
    if frame_len > MAX_FRAME_LEN {
        return Err(MalformedReply::FrameLenTooLarge(frame_len));
    }
    Ok(FramePrefix {
        proto_major,
        proto_minor,
        frame_len,
    })
}

/// Parse the `frame_len` bytes that follow a validated prefix.
pub fn decode_frame(prefix: FramePrefix, body: &[u8]) -> Result<Frame, MalformedReply> {
    if body.len() != prefix.frame_len as usize {
        return Err(MalformedReply::Truncated);
    }
    let opcode = u16::from_le_bytes(body[0..2].try_into().expect("len checked"));
    let flags = u16::from_le_bytes(body[2..4].try_into().expect("len checked"));
    let session_id = u64::from_le_bytes(body[4..12].try_into().expect("len checked"));
    let seq = u32::from_le_bytes(body[12..16].try_into().expect("len checked"));

    if flags & !KNOWN_FLAGS != 0 {
        return Err(MalformedReply::BadFlags(flags));
    }
    if flags & FLAG_ZSTD != 0 && flags & FLAG_LZ4 != 0 {
        return Err(MalformedReply::BadFlags(flags));
    }

    Ok(Frame {
        proto_major: prefix.proto_major,
        proto_minor: prefix.proto_minor,
        opcode,
        flags,
        session_id,
        seq,
        payload: body[HEADER_LEN..].to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn farmer01_hello_matches_spec_hex() {
        let payload = {
            let name = b"Farmer01";
            let mut p = Vec::with_capacity(1 + name.len());
            p.push(name.len() as u8);
            p.extend_from_slice(name);
            p
        };
        let bytes = encode_frame(Opcode::Hello as u16, &payload, 0, 0, 0, 2, 0).unwrap();
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "56584d50020000001900000001000000000000000000000000000000084661726d65723031"
        );
    }

    #[test]
    fn rejects_oversized_frame_len_before_body() {
        let mut prefix = Vec::from(MAGIC);
        prefix.extend_from_slice(&PROTO_MAJOR.to_le_bytes());
        prefix.extend_from_slice(&0u16.to_le_bytes());
        prefix.extend_from_slice(&262145u32.to_le_bytes());
        assert_eq!(
            decode_prefix(&prefix),
            Err(MalformedReply::FrameLenTooLarge(262145))
        );
    }

    #[test]
    fn rejects_old_major_before_looking_at_frame_len() {
        // A proto 1.0 prefix is refused by the version gate even though its
        // frame_len would be fine: the rest of the layout may differ.
        let mut prefix = Vec::from(MAGIC);
        prefix.extend_from_slice(&1u16.to_le_bytes());
        prefix.extend_from_slice(&0u16.to_le_bytes());
        prefix.extend_from_slice(&16u32.to_le_bytes());
        assert_eq!(
            decode_prefix(&prefix),
            Err(MalformedReply::VersionMismatch(1))
        );
    }

    #[test]
    fn rejects_bad_magic_without_allocating_a_body() {
        let mut data = Vec::from(b"VXMQ");
        data.extend_from_slice(&[1, 0, 0, 0, 16, 0, 0, 0]);
        assert_eq!(decode_prefix(&data), Err(MalformedReply::BadMagic));
    }
}
