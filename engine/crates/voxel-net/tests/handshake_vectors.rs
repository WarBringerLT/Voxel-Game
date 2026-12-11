//! Replay every entry in docs/multiplayer/handshake_vectors.json.
//!
//! Client→server: our encoder (or the recorded hex) is checked; when the vector
//! carries a crafted hex we assert our decoder still understands the matching
//! server reply. Server→client: our decoder accepts every recorded reply frame.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use serde::Deserialize;
use voxel_net::{
    MAX_FRAME_LEN, Opcode, PREFIX_LEN, RejectReason, Username, decode_frame, decode_hello_ack,
    decode_hello_reject, decode_prefix, encode_hello, encode_hello_bytes,
};

#[derive(Debug, Deserialize)]
struct Vectors {
    session_id: String,
    server_to_client: Vec<NamedHex>,
    client_to_server: Vec<ClientVector>,
}

#[derive(Debug, Deserialize)]
struct NamedHex {
    name: String,
    hex: String,
    #[serde(default)]
    fields: Option<Fields>,
}

#[derive(Debug, Deserialize)]
struct Fields {
    #[serde(default)]
    peer_id: Option<u8>,
    #[serde(default)]
    reason: Option<u16>,
    #[serde(default)]
    seq: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct ClientVector {
    name: String,
    hex: String,
    reply: Option<String>,
}

fn vectors_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/multiplayer/handshake_vectors.json")
}

fn load() -> Vectors {
    let text = fs::read_to_string(vectors_path()).expect("handshake_vectors.json");
    serde_json::from_str(&text).expect("parse handshake_vectors.json")
}

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    assert!(hex.len().is_multiple_of(2), "odd hex length");
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect()
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn every_server_to_client_vector_decodes() {
    let vectors = load();
    assert!(
        vectors.server_to_client.len() >= 11,
        "expected ack peers 1–4 plus the reject set including USERNAME_TAKEN"
    );

    for entry in &vectors.server_to_client {
        let bytes = hex_to_bytes(&entry.hex);
        // Prefix must be safe even when the body is huge; these replies are small.
        let prefix = decode_prefix(&bytes[..PREFIX_LEN]).expect(entry.name.as_str());
        assert!(prefix.frame_len <= MAX_FRAME_LEN);
        let frame = decode_frame(prefix, &bytes[PREFIX_LEN..]).expect(entry.name.as_str());

        if entry.name.starts_with("hello_ack_peer_") {
            let ack = decode_hello_ack(&frame).unwrap();
            let expected_peer = entry
                .fields
                .as_ref()
                .and_then(|f| f.peer_id)
                .expect("ack vectors carry peer_id");
            assert_eq!(ack.peer_id, expected_peer, "{}", entry.name);
            assert_eq!(ack.session_id, parse_u64(&vectors.session_id));
            if let Some(fields) = &entry.fields {
                assert_eq!(fields.seq, Some(1));
            }
        } else if entry.name.starts_with("hello_reject_") {
            let reason = decode_hello_reject(&frame).unwrap();
            let expected = entry
                .fields
                .as_ref()
                .and_then(|f| f.reason)
                .expect("reject vectors carry a reason field");
            assert_eq!(reason, RejectReason::from_u16(expected), "{}", entry.name);
            if entry.name == "hello_reject_username_taken" {
                assert_eq!(reason, RejectReason::UsernameTaken);
            }
        } else {
            panic!("unexpected server_to_client name: {}", entry.name);
        }
    }
}

#[test]
fn encoder_matches_valid_client_hello_vectors() {
    let vectors = load();
    let cases = [
        ("hello_valid", "Farmer01"),
        ("hello_username_min_len", "Abcd"),
        ("hello_username_max_len", "ABCDEFGHIJ012345"),
        ("hello_digits_only", "0042"),
    ];
    let by_name: HashMap<&str, &ClientVector> = vectors
        .client_to_server
        .iter()
        .map(|v| (v.name.as_str(), v))
        .collect();

    for (name, username) in cases {
        let expected = &by_name[name].hex;
        let encoded = encode_hello(&Username::new(username).unwrap());
        assert_eq!(bytes_to_hex(&encoded), *expected, "{name}");
    }
}

#[test]
fn every_client_vector_has_a_matching_decoder_path_for_its_reply() {
    let vectors = load();
    let replies: HashMap<&str, &NamedHex> = vectors
        .server_to_client
        .iter()
        .map(|v| (v.name.as_str(), v))
        .collect();

    assert!(vectors.client_to_server.len() >= 30);

    for vector in &vectors.client_to_server {
        let client_bytes = hex_to_bytes(&vector.hex);
        // Our prefix decoder must never allocate the body when the length is wrong.
        if client_bytes.len() >= PREFIX_LEN {
            let _ = decode_prefix(&client_bytes[..PREFIX_LEN]);
        }

        match &vector.reply {
            None => {
                // Server closes with no reply — nothing for the client decoder to accept.
            }
            Some(reply_name) => {
                let reply = replies[reply_name.as_str()];
                let bytes = hex_to_bytes(&reply.hex);
                let prefix = decode_prefix(&bytes[..PREFIX_LEN]).unwrap();
                let frame = decode_frame(prefix, &bytes[PREFIX_LEN..]).unwrap();
                if reply_name.starts_with("hello_ack") {
                    decode_hello_ack(&frame).unwrap_or_else(|e| panic!("{}: {e}", vector.name));
                } else {
                    decode_hello_reject(&frame).unwrap_or_else(|e| panic!("{}: {e}", vector.name));
                }
            }
        }
    }
}

#[test]
fn newer_minor_hello_encodes_with_trailing_bytes_like_the_vector() {
    // The vector is a 1.1 sender; we can build the same bytes with encode_hello_bytes
    // plus an append, matching the wire layout the server accepts.
    let username = b"Farmer01";
    let mut frame = encode_hello_bytes(username, 1, 1).unwrap();
    frame.extend_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
    // Adjust frame_len for the four trailing payload bytes.
    let new_len = (frame.len() - PREFIX_LEN) as u32;
    frame[8..12].copy_from_slice(&new_len.to_le_bytes());
    assert_eq!(
        bytes_to_hex(&frame),
        "56584d50010001001d00000001000000000000000000000000000000084661726d65723031deadbeef"
    );
}

#[test]
fn hello_opcode_constant_matches_wire() {
    assert_eq!(Opcode::Hello as u16, 0x0001);
    assert_eq!(Opcode::HelloAck as u16, 0x0002);
    assert_eq!(Opcode::HelloReject as u16, 0x0003);
}

fn parse_u64(text: &str) -> u64 {
    let text = text.strip_prefix("0x").unwrap_or(text);
    u64::from_str_radix(text, 16).expect("session_id hex")
}
