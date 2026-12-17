//! Public IPv4 lookup (for the invite code) and the LAN address hint.
//!
//! OWNER: agent A. Contract: `AI/MENUS_MP_PLAN.md`.
#![allow(dead_code)]

use std::net::Ipv4Addr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookupState {
    Pending,
    Found(Ipv4Addr),
    Failed(String),
}

/// Background lookup over plain HTTP (several providers, first answer wins).
pub struct PublicIpLookup {
    _private: (),
}

impl PublicIpLookup {
    /// Starts the lookup thread; never blocks.
    pub fn start() -> Self {
        todo!("agent A")
    }

    /// Non-blocking; the result sticks once known.
    pub fn poll(&mut self) -> LookupState {
        todo!("agent A")
    }
}

/// The machine's LAN IPv4 (no packets sent), for the "same network" hint.
pub fn local_lan_ipv4() -> Option<Ipv4Addr> {
    todo!("agent A")
}
