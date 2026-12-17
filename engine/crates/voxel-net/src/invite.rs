//! Game invite codes: an IPv4 address + port packed into 10 characters
//! of `A-Z0-9`, shown as `XXXXX-XXXXX`.
//!
//! OWNER: agent A. Contract: `AI/MENUS_MP_PLAN.md`.
#![allow(dead_code)]

use std::net::SocketAddrV4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InviteError {
    #[error("an invite code has 10 letters and digits")]
    Length,
    #[error("invite codes only use the letters A-Z and digits 0-9")]
    Character,
    #[error("this invite code is not valid")]
    Checksum,
}

/// `addr` → `"XXXXX-XXXXX"`.
pub fn encode_invite(addr: SocketAddrV4) -> String {
    todo!("agent A: {addr}")
}

/// Accepts any case, spaces and dashes.
pub fn decode_invite(code: &str) -> Result<SocketAddrV4, InviteError> {
    todo!("agent A: {code}")
}
