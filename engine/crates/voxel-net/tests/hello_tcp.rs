//! End-to-end Hello against the real Python `vxmp_server`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use voxel_net::{
    HelloError, HelloTimeouts, PREFIX_LEN, RejectReason, decode_frame, decode_hello_reject,
    decode_prefix, exchange_raw_hello, hello_with_timeouts,
};

struct ChildServer {
    child: Child,
    port: u16,
}

impl ChildServer {
    fn spawn() -> Self {
        let server_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../server");
        assert!(
            server_dir.join("vxmp_server").is_dir(),
            "server package missing at {}",
            server_dir.display()
        );

        let mut child = spawn_server(&server_dir);
        let port = wait_for_port(&mut child);
        Self { child, port }
    }

    fn addr(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }
}

impl Drop for ChildServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn_server(server_dir: &PathBuf) -> Child {
    let mut last_err = None;
    for bin in ["python3", "python"] {
        // Some systems have a broken `python3` (e.g. the Windows Store stub)
        // that spawns fine but immediately exits with an error. Probe the
        // interpreter first so we fall through to a working one instead of
        // handing back a child that dies before printing anything.
        if !interpreter_works(bin) {
            last_err = Some((bin, std::io::Error::other("interpreter not usable")));
            continue;
        }
        match Command::new(bin)
            .current_dir(server_dir)
            .env("PYTHONUNBUFFERED", "1")
            .args(["-m", "vxmp_server", "--host", "127.0.0.1", "--port", "0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => return child,
            Err(err) => last_err = Some((bin, err)),
        }
    }
    let (bin, err) = last_err.expect("at least one attempt");
    panic!("could not spawn {bin} -m vxmp_server: {err}");
}

/// Returns true if `bin` is a working Python interpreter (exits 0 on
/// `--version`). Broken stubs like the Windows Store alias spawn but exit
/// with a non-zero status, so a successful spawn alone is not enough.
fn interpreter_works(bin: &str) -> bool {
    Command::new(bin)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn wait_for_port(child: &mut Child) -> u16 {
    let stdout = child.stdout.as_mut().expect("stdout piped");
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut buf = Vec::new();
    let mut chunk = [0u8; 256];
    while Instant::now() < deadline {
        match stdout.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Ok(text) = std::str::from_utf8(&buf) {
                    if let Some(port) = parse_listening_port(text) {
                        return port;
                    }
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => panic!("reading server stdout: {err}"),
        }
        // Blocking read may hang forever if the line never comes; use a short
        // sleep only when we got a partial line.
        if buf.contains(&b'\n') {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let stderr = child
        .stderr
        .as_mut()
        .map(|s| {
            let mut t = String::new();
            let _ = s.read_to_string(&mut t);
            t
        })
        .unwrap_or_default();
    panic!(
        "server did not print a listening line; stdout={} stderr={stderr}",
        String::from_utf8_lossy(&buf)
    );
}

fn parse_listening_port(text: &str) -> Option<u16> {
    // "VXMP server listening on 127.0.0.1:54321"
    for line in text.lines() {
        if let Some(idx) = line.rfind(':') {
            if let Ok(port) = line[idx + 1..].trim().parse() {
                return Some(port);
            }
        }
    }
    None
}

fn short_timeouts() -> HelloTimeouts {
    HelloTimeouts {
        connect: Duration::from_secs(2),
        handshake: Duration::from_secs(2),
    }
}

#[test]
fn hello_against_python_server_admits() {
    let server = ChildServer::spawn();
    let session = hello_with_timeouts(server.addr(), "Farmer01", short_timeouts())
        .expect("Hello should be admitted");
    assert_eq!(session.peer_id, 1);
    assert_ne!(session.session_id, 0);
    assert_eq!(session.username.as_str(), "Farmer01");
}

#[test]
fn fifth_player_is_server_full() {
    let server = ChildServer::spawn();
    let mut holders = Vec::new();
    for i in 1..=4 {
        let name = format!("Player{i}");
        let session =
            hello_with_timeouts(server.addr(), &name, short_timeouts()).expect("admit player");
        holders.push(session);
    }
    let err = hello_with_timeouts(server.addr(), "Player5", short_timeouts())
        .expect_err("fifth must be rejected");
    match err {
        HelloError::Rejected(RejectReason::ServerFull) => {}
        other => panic!("expected SERVER_FULL, got {other}"),
    }
    // Holders stay open until drop so the fifth truly sees a full server.
    drop(holders);
}

#[test]
fn username_taken_is_typed() {
    let server = ChildServer::spawn();
    let holder = hello_with_timeouts(server.addr(), "Farmer01", short_timeouts()).unwrap();
    let err = hello_with_timeouts(server.addr(), "FARMER01", short_timeouts()).unwrap_err();
    match err {
        HelloError::Rejected(RejectReason::UsernameTaken) => {}
        other => panic!("expected USERNAME_TAKEN, got {other}"),
    }
    // A free name still works while the holder stays connected.
    let other = hello_with_timeouts(server.addr(), "Farmer02", short_timeouts()).unwrap();
    assert_eq!(other.peer_id, 2);
    drop(holder);
}

#[test]
fn bad_username_from_server_decodes_as_reject() {
    // The public API refuses bad names before connect; exercise the wire path
    // with a crafted Hello from the conformance vectors.
    let server = ChildServer::spawn();
    let underscore = hex("56584d500100000016000000010000000000000000000000000000000561625f6364");
    let mut stream = TcpStream::connect(server.addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();

    let outcome = exchange_raw_hello(&mut stream, &underscore).unwrap();
    assert_eq!(outcome, Err(RejectReason::BadUsername));
}

#[test]
fn local_username_gate_does_not_open_a_socket() {
    // Nothing listening on this port; a bad username must fail before connect.
    let err = hello_with_timeouts("127.0.0.1:1", "ab_cd", short_timeouts()).unwrap_err();
    assert!(matches!(err, HelloError::InvalidUsername(_)), "got {err}");
}

#[test]
fn connection_refused_is_typed() {
    // Bind then drop a listener so the port is unused, or pick a high closed port.
    let err = hello_with_timeouts("127.0.0.1:1", "Farmer01", short_timeouts()).unwrap_err();
    assert!(
        matches!(
            err,
            HelloError::ConnectionRefused { .. } | HelloError::TimedOut | HelloError::Io(_)
        ),
        "got {err}"
    );
}

#[test]
fn closed_without_reply_on_bad_magic() {
    let server = ChildServer::spawn();
    let bad_magic =
        hex("56584d51010000001900000001000000000000000000000000000000084661726d65723031");
    let mut stream = TcpStream::connect(server.addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    stream.write_all(&bad_magic).unwrap();
    // Server closes with no reply — reading a Hello reply must surface that.
    let mut prefix = [0u8; PREFIX_LEN];
    let result = stream.read_exact(&mut prefix);
    assert!(result.is_err(), "server must close without a VXMP reply");
}

#[test]
fn decoder_still_understands_a_live_reject_frame() {
    let server = ChildServer::spawn();
    // Fill the server, then capture the fifth reject on the wire and decode it.
    let mut holders = Vec::new();
    for i in 1..=4 {
        holders.push(
            hello_with_timeouts(server.addr(), &format!("Hold{i:02}"), short_timeouts()).unwrap(),
        );
    }
    let mut stream = TcpStream::connect(server.addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let hello = voxel_net::encode_hello(&voxel_net::Username::new("Extra01").unwrap());
    stream.write_all(&hello).unwrap();
    let mut prefix_buf = [0u8; PREFIX_LEN];
    stream.read_exact(&mut prefix_buf).unwrap();
    let prefix = decode_prefix(&prefix_buf).unwrap();
    let mut body = vec![0u8; prefix.frame_len as usize];
    stream.read_exact(&mut body).unwrap();
    let frame = decode_frame(prefix, &body).unwrap();
    assert_eq!(
        decode_hello_reject(&frame).unwrap(),
        RejectReason::ServerFull
    );
    drop(holders);
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}
