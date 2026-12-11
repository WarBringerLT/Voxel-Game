//! TCP Hello client for the network thread and Join screen.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use crate::error::{HelloError, MalformedReply};
use crate::frame::{Frame, Opcode, PREFIX_LEN, decode_frame, decode_prefix};
use crate::hello::{HelloAck, decode_hello_ack, decode_hello_reject, encode_hello};
use crate::username::Username;

/// Timeouts for connect + reading the Hello reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelloTimeouts {
    /// `TcpStream::connect_timeout` budget.
    pub connect: Duration,
    /// Read/write deadline for sending Hello and reading the reply.
    pub handshake: Duration,
}

impl Default for HelloTimeouts {
    fn default() -> Self {
        Self {
            // Match the server's 10 s Hello deadline so a stalled peer fails visibly.
            connect: Duration::from_secs(10),
            handshake: Duration::from_secs(10),
        }
    }
}

/// An admitted coop peer after a successful HelloAck.
///
/// The open [`TcpStream`] is returned so the network thread can continue the
/// session (WP-N01b crypto next). `peer_id` is 1..=4; `session_id` is the
/// non-zero value from the Ack header and must be echoed on later frames.
#[derive(Debug)]
pub struct AdmittedSession {
    pub stream: TcpStream,
    pub peer_id: u8,
    pub session_id: u64,
    pub username: Username,
}

impl AdmittedSession {
    pub fn ack(&self) -> HelloAck {
        HelloAck {
            peer_id: self.peer_id,
            session_id: self.session_id,
        }
    }
}

/// Connect, send Hello, return the admitted session or a typed error.
///
/// Username is validated **before** connecting (same rule as the server).
pub fn hello(addr: impl ToSocketAddrs, username: &str) -> Result<AdmittedSession, HelloError> {
    hello_with_timeouts(addr, username, HelloTimeouts::default())
}

/// Same as [`hello`] with explicit timeouts (useful for tests).
pub fn hello_with_timeouts(
    addr: impl ToSocketAddrs,
    username: &str,
    timeouts: HelloTimeouts,
) -> Result<AdmittedSession, HelloError> {
    let username = Username::new(username)?;
    let addrs: Vec<SocketAddr> = addr.to_socket_addrs()?.collect();
    if addrs.is_empty() {
        return Err(HelloError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "address resolved to no endpoints",
        )));
    }

    let mut last_err = None;
    let mut stream = None;
    let mut connected_addr = None;
    for candidate in addrs {
        match TcpStream::connect_timeout(&candidate, timeouts.connect) {
            Ok(s) => {
                stream = Some(s);
                connected_addr = Some(candidate);
                break;
            }
            Err(err) => {
                last_err = Some(HelloError::from_connect(err, Some(candidate)));
            }
        }
    }
    let mut stream = match stream {
        Some(s) => s,
        None => {
            return Err(last_err.unwrap_or_else(|| {
                HelloError::Io(std::io::Error::new(
                    std::io::ErrorKind::ConnectionRefused,
                    "all addresses failed",
                ))
            }));
        }
    };

    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(timeouts.handshake))?;
    stream.set_write_timeout(Some(timeouts.handshake))?;

    let frame = encode_hello(&username);
    if let Err(err) = stream.write_all(&frame) {
        return Err(HelloError::from_read(err));
    }
    if let Err(err) = stream.flush() {
        return Err(HelloError::from_read(err));
    }

    let reply = read_hello_reply(&mut stream)?;
    match classify_reply(&reply)? {
        Reply::Ack(ack) => Ok(AdmittedSession {
            stream,
            peer_id: ack.peer_id,
            session_id: ack.session_id,
            username,
        }),
        Reply::Reject(reason) => {
            // Drop the socket; the server half-closes after HelloReject.
            let _ = (stream, connected_addr);
            Err(HelloError::Rejected(reason))
        }
    }
}

enum Reply {
    Ack(HelloAck),
    Reject(crate::hello::RejectReason),
}

fn classify_reply(frame: &Frame) -> Result<Reply, HelloError> {
    match Opcode::from_u16(frame.opcode) {
        Some(Opcode::HelloAck) => Ok(Reply::Ack(decode_hello_ack(frame)?)),
        Some(Opcode::HelloReject) => Ok(Reply::Reject(decode_hello_reject(frame)?)),
        Some(Opcode::Hello) | None => Err(MalformedReply::UnexpectedOpcode(frame.opcode).into()),
    }
}

/// Read exactly one HelloAck / HelloReject, never buffering more than `MAX_FRAME_LEN`.
pub(crate) fn read_hello_reply(stream: &mut TcpStream) -> Result<Frame, HelloError> {
    let mut prefix_buf = [0u8; PREFIX_LEN];
    read_exact(stream, &mut prefix_buf)?;
    let prefix = decode_prefix(&prefix_buf).map_err(HelloError::from)?;
    let mut body = vec![0u8; prefix.frame_len as usize];
    read_exact(stream, &mut body)?;
    decode_frame(prefix, &body).map_err(HelloError::from)
}

fn read_exact(stream: &mut TcpStream, buf: &mut [u8]) -> Result<(), HelloError> {
    let mut filled = 0;
    while filled < buf.len() {
        match stream.read(&mut buf[filled..]) {
            Ok(0) => {
                return Err(if filled == 0 {
                    HelloError::ClosedWithoutReply
                } else {
                    MalformedReply::Truncated.into()
                });
            }
            Ok(n) => filled += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(HelloError::from_read(err)),
        }
    }
    Ok(())
}

/// Exchange a pre-encoded first frame (tests / tools). Not for the Join screen.
pub fn exchange_raw_hello(
    stream: &mut TcpStream,
    first_frame: &[u8],
) -> Result<Result<HelloAck, crate::hello::RejectReason>, HelloError> {
    stream
        .write_all(first_frame)
        .map_err(HelloError::from_read)?;
    stream.flush().map_err(HelloError::from_read)?;
    let reply = read_hello_reply(stream)?;
    match classify_reply(&reply)? {
        Reply::Ack(ack) => Ok(Ok(ack)),
        Reply::Reject(reason) => Ok(Err(reason)),
    }
}
