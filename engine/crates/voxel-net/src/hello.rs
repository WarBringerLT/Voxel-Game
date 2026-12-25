//! Hello / HelloAck / HelloReject payloads (proto 1.0).

use std::fmt;

use crate::error::MalformedReply;
use crate::frame::{Frame, Opcode, PROTO_MAJOR, PROTO_MINOR, encode_frame};
use crate::username::Username;

/// `HelloReject` reason codes from PACKET_DESIGN.md.
///
/// Unknown wire codes map to [`RejectReason::Unknown`] so the Join screen can show a
/// generic error without panicking when the server grows new reasons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RejectReason {
    VersionMismatch,
    ServerFull,
    BadUsername,
    Malformed,
    FrameTooLarge,
    UnexpectedOpcode,
    /// A connected player already holds this username (case-insensitive). Join UI: rename.
    UsernameTaken,
    /// Wire code we do not recognise yet (forward-compatible).
    Unknown(u16),
}

impl RejectReason {
    pub fn from_u16(code: u16) -> Self {
        match code {
            1 => Self::VersionMismatch,
            2 => Self::ServerFull,
            3 => Self::BadUsername,
            4 => Self::Malformed,
            5 => Self::FrameTooLarge,
            6 => Self::UnexpectedOpcode,
            7 => Self::UsernameTaken,
            other => Self::Unknown(other),
        }
    }

    pub fn as_u16(self) -> u16 {
        match self {
            Self::VersionMismatch => 1,
            Self::ServerFull => 2,
            Self::BadUsername => 3,
            Self::Malformed => 4,
            Self::FrameTooLarge => 5,
            Self::UnexpectedOpcode => 6,
            Self::UsernameTaken => 7,
            Self::Unknown(code) => code,
        }
    }
}

impl fmt::Display for RejectReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::VersionMismatch => f.write_str("VERSION_MISMATCH"),
            Self::ServerFull => f.write_str("SERVER_FULL"),
            Self::BadUsername => f.write_str("BAD_USERNAME"),
            Self::Malformed => f.write_str("MALFORMED"),
            Self::FrameTooLarge => f.write_str("FRAME_TOO_LARGE"),
            Self::UnexpectedOpcode => f.write_str("UNEXPECTED_OPCODE"),
            Self::UsernameTaken => f.write_str("USERNAME_TAKEN"),
            Self::Unknown(code) => write!(f, "UNKNOWN({code})"),
        }
    }
}

/// Successful HelloAck fields the client must store for later frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelloAck {
    pub peer_id: u8,
    pub session_id: u64,
}

/// Encode a proto 1.0 `Hello` for a validated username.
pub fn encode_hello(username: &Username) -> Vec<u8> {
    encode_hello_bytes(username.as_bytes(), PROTO_MAJOR, PROTO_MINOR)
        .expect("validated username fits a control frame")
}

/// Encode a `Hello` from raw username bytes (used by conformance tests).
///
/// Does **not** validate the username charset; callers that talk to the network
/// should use [`encode_hello`] after [`Username::new`](crate::Username::new).
pub fn encode_hello_bytes(
    username: &[u8],
    proto_major: u16,
    proto_minor: u16,
) -> Result<Vec<u8>, MalformedReply> {
    if username.len() > u8::MAX as usize {
        return Err(MalformedReply::BadPayload);
    }
    let mut payload = Vec::with_capacity(1 + username.len());
    payload.push(username.len() as u8);
    payload.extend_from_slice(username);
    encode_frame(
        Opcode::Hello as u16,
        &payload,
        0,
        0,
        0,
        proto_major,
        proto_minor,
    )
}

/// Decode a server `HelloAck` frame. Proto 1.0 payload is one `peer_id` byte;
/// a higher `proto_minor` may append fields (ignored).
pub fn decode_hello_ack(frame: &Frame) -> Result<HelloAck, MalformedReply> {
    if frame.opcode != Opcode::HelloAck as u16 {
        return Err(MalformedReply::UnexpectedOpcode(frame.opcode));
    }
    if frame.flags != 0 {
        return Err(MalformedReply::BadFlags(frame.flags));
    }
    if frame.session_id == 0 || frame.seq != 1 {
        return Err(MalformedReply::BadHeader);
    }
    if frame.payload.is_empty() {
        return Err(MalformedReply::BadPayload);
    }
    // Equal major, our minor: exact payload. Higher minor may append.
    let peer_id = frame.payload[0];
    if !(1..=4).contains(&peer_id) {
        return Err(MalformedReply::BadPeerId(peer_id));
    }
    if frame.payload.len() > 1 && !newer_minor(frame.proto_minor) {
        return Err(MalformedReply::BadPayload);
    }
    Ok(HelloAck {
        peer_id,
        session_id: frame.session_id,
    })
}

/// Decode a server `HelloReject` frame.
pub fn decode_hello_reject(frame: &Frame) -> Result<RejectReason, MalformedReply> {
    if frame.opcode != Opcode::HelloReject as u16 {
        return Err(MalformedReply::UnexpectedOpcode(frame.opcode));
    }
    if frame.flags != 0 {
        return Err(MalformedReply::BadFlags(frame.flags));
    }
    if frame.session_id != 0 || frame.seq != 0 {
        return Err(MalformedReply::BadHeader);
    }
    if frame.payload.len() < 2 {
        return Err(MalformedReply::BadPayload);
    }
    if frame.payload.len() > 2 && !newer_minor(frame.proto_minor) {
        return Err(MalformedReply::BadPayload);
    }
    let code = u16::from_le_bytes(frame.payload[0..2].try_into().expect("len checked"));
    Ok(RejectReason::from_u16(code))
}

/// Server side: validate a connection's first frame as `Hello` and return the username.
/// Mirrors `server/vxmp_server/protocol.py::decode_hello`; the error is the reason to put in
/// the `HelloReject`.
pub fn decode_hello(frame: &Frame) -> Result<String, RejectReason> {
    if frame.opcode != Opcode::Hello as u16 {
        return Err(RejectReason::UnexpectedOpcode);
    }
    if frame.flags != 0 || frame.session_id != 0 || frame.seq != 0 {
        return Err(RejectReason::Malformed);
    }
    let payload = &frame.payload;
    let Some(&len) = payload.first() else {
        return Err(RejectReason::Malformed);
    };
    let end = 1 + len as usize;
    if payload.len() < end {
        return Err(RejectReason::Malformed);
    }
    if payload.len() > end && !newer_minor(frame.proto_minor) {
        return Err(RejectReason::Malformed);
    }
    let raw = &payload[1..end];
    match std::str::from_utf8(raw) {
        Ok(name) if crate::username::is_valid_username(name) => Ok(name.to_owned()),
        _ => Err(RejectReason::BadUsername),
    }
}

/// Server side: `HelloAck` (first server frame, seq 1).
pub fn encode_hello_ack(peer_id: u8, session_id: u64) -> Vec<u8> {
    encode_frame(
        Opcode::HelloAck as u16,
        &[peer_id],
        0,
        session_id,
        1,
        PROTO_MAJOR,
        PROTO_MINOR,
    )
    .expect("tiny frame")
}

/// Server side: `HelloReject` (session 0, seq 0).
pub fn encode_hello_reject(reason: RejectReason) -> Vec<u8> {
    encode_frame(
        Opcode::HelloReject as u16,
        &reason.as_u16().to_le_bytes(),
        0,
        0,
        0,
        PROTO_MAJOR,
        PROTO_MINOR,
    )
    .expect("tiny frame")
}

/// Spec: equal major, higher minor may append fields; same/older minor may not.
fn newer_minor(peer_minor: u16) -> bool {
    peer_minor > PROTO_MINOR
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{decode_frame, decode_prefix};

    fn parse(hex: &str) -> Frame {
        let bytes = hex_to_bytes(hex);
        let prefix = decode_prefix(&bytes[..12]).unwrap();
        decode_frame(prefix, &bytes[12..]).unwrap()
    }

    fn hex_to_bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn decode_ack_and_rejects_from_vectors() {
        let ack = decode_hello_ack(&parse(
            "56584d5002000000110000000200000088776655443322110100000001",
        ))
        .unwrap();
        assert_eq!(
            ack,
            HelloAck {
                peer_id: 1,
                session_id: 0x1122_3344_5566_7788
            }
        );

        assert_eq!(
            decode_hello_reject(&parse(
                "56584d500200000012000000030000000000000000000000000000000300"
            ))
            .unwrap(),
            RejectReason::BadUsername
        );
    }

    #[test]
    fn server_encoders_match_vectors() {
        let hex = |b: Vec<u8>| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(
            hex(encode_hello_ack(1, 0x1122_3344_5566_7788)),
            "56584d5002000000110000000200000088776655443322110100000001"
        );
        assert_eq!(
            hex(encode_hello_reject(RejectReason::BadUsername)),
            "56584d500200000012000000030000000000000000000000000000000300"
        );
    }

    #[test]
    fn decode_hello_roundtrip_and_rejects() {
        let name = Username::new("Farmer01").unwrap();
        assert_eq!(
            parse_bytes(&encode_hello(&name)).map(|f| decode_hello(&f)),
            Some(Ok("Farmer01".into()))
        );
        let bad = encode_hello_bytes(b"ab", PROTO_MAJOR, PROTO_MINOR).unwrap();
        assert_eq!(
            decode_hello(&parse_bytes(&bad).unwrap()),
            Err(RejectReason::BadUsername)
        );
        let mut f = parse_bytes(&encode_hello(&name)).unwrap();
        f.payload.push(0);
        assert_eq!(decode_hello(&f), Err(RejectReason::Malformed));
        f.payload.clear();
        assert_eq!(decode_hello(&f), Err(RejectReason::Malformed));
        f.payload = vec![9, b'a'];
        assert_eq!(decode_hello(&f), Err(RejectReason::Malformed));
        f.opcode = 2;
        assert_eq!(decode_hello(&f), Err(RejectReason::UnexpectedOpcode));
    }

    fn parse_bytes(b: &[u8]) -> Option<Frame> {
        let prefix = decode_prefix(&b[..12]).ok()?;
        decode_frame(prefix, &b[12..]).ok()
    }

    #[test]
    fn unknown_reason_code_is_forward_compatible() {
        assert_eq!(RejectReason::from_u16(7), RejectReason::UsernameTaken);
        assert_eq!(RejectReason::from_u16(0), RejectReason::Unknown(0));
        assert_eq!(RejectReason::from_u16(99), RejectReason::Unknown(99));
        assert_eq!(RejectReason::Unknown(42).as_u16(), 42);
    }
}
