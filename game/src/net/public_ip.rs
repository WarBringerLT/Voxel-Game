//! Public IPv4 lookup (for the invite code) and the LAN address hint.
//!
//! OWNER: agent A. Contract: `AI/MENUS_MP_PLAN.md`.
#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(3);
const PROVIDERS: [(&str, &str); 3] = [
    ("api.ipify.org", "/"),
    ("ipv4.icanhazip.com", "/"),
    ("checkip.amazonaws.com", "/"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookupState {
    Pending,
    Found(Ipv4Addr),
    Failed(String),
}

/// Background lookup over plain HTTP (several providers, first answer wins).
pub struct PublicIpLookup {
    rx: Receiver<Result<Ipv4Addr, String>>,
    done: Option<LookupState>,
}

impl PublicIpLookup {
    /// Starts the lookup thread; never blocks.
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("public-ip".into()).spawn({
            let tx = tx.clone();
            move || {
                let mut last = String::from("no provider answered");
                for (host, path) in PROVIDERS {
                    match fetch(host, path) {
                        Ok(ip) => {
                            let _ = tx.send(Ok(ip));
                            return;
                        }
                        Err(e) => last = format!("{host}: {e}"),
                    }
                }
                let _ = tx.send(Err(last));
            }
        });
        if spawned.is_err() {
            let _ = tx.send(Err("could not start the lookup".into()));
        }
        Self { rx, done: None }
    }

    /// Non-blocking; the result sticks once known.
    pub fn poll(&mut self) -> LookupState {
        if let Some(state) = &self.done {
            return state.clone();
        }
        let state = match self.rx.try_recv() {
            Ok(Ok(ip)) => LookupState::Found(ip),
            Ok(Err(e)) => LookupState::Failed(e),
            Err(TryRecvError::Empty) => return LookupState::Pending,
            Err(TryRecvError::Disconnected) => LookupState::Failed("lookup stopped".into()),
        };
        self.done = Some(state.clone());
        state
    }
}

fn fetch(host: &str, path: &str) -> Result<Ipv4Addr, String> {
    let addrs: Vec<SocketAddr> = (host, 80)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .filter(SocketAddr::is_ipv4)
        .collect();
    let mut stream = None;
    for addr in addrs {
        if let Ok(s) = TcpStream::connect_timeout(&addr, TIMEOUT) {
            stream = Some(s);
            break;
        }
    }
    let mut stream = stream.ok_or("could not connect")?;
    stream.set_read_timeout(Some(TIMEOUT)).ok();
    stream.set_write_timeout(Some(TIMEOUT)).ok();
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: voxel-game\r\nAccept: text/plain\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    // Responses are tiny; cap the read anyway.
    let _ = stream.take(4096).read_to_end(&mut raw);
    parse_http_response(&raw).ok_or_else(|| "unexpected reply".to_string())
}

/// Pulls the IPv4 out of a plain `HTTP/1.x 200` response. Tolerates chunked
/// bodies (size lines are skipped) and surrounding whitespace.
pub(crate) fn parse_http_response(raw: &[u8]) -> Option<Ipv4Addr> {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text.split_once("\r\n\r\n")?;
    let status = head.lines().next()?;
    let mut parts = status.split_whitespace();
    if !parts.next()?.starts_with("HTTP/1.") || parts.next()? != "200" {
        return None;
    }
    body.lines().find_map(|l| l.trim().parse::<Ipv4Addr>().ok())
}

/// The machine's LAN IPv4 (no packets sent), for the "same network" hint.
pub fn local_lan_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_response() {
        let r = b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\n203.0.113.9\n";
        assert_eq!(parse_http_response(r), Some(Ipv4Addr::new(203, 0, 113, 9)));
    }

    #[test]
    fn parses_chunked_response() {
        let r =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nc\r\n198.51.100.2\r\n0\r\n\r\n";
        assert_eq!(parse_http_response(r), Some(Ipv4Addr::new(198, 51, 100, 2)));
    }

    #[test]
    fn rejects_bad_responses() {
        assert_eq!(
            parse_http_response(b"HTTP/1.1 403 Forbidden\r\n\r\n1.2.3.4"),
            None
        );
        assert_eq!(parse_http_response(b"HTTP/1.1 200 OK\r\n\r\n<html>"), None);
        assert_eq!(parse_http_response(b"HTTP/1.1 200 OK\r\n\r\n::1"), None);
        assert_eq!(parse_http_response(b"garbage"), None);
    }
}
