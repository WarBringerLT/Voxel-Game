//! Manual Hello client: talk to a running `vxmp_server` from another terminal.
//!
//! See the crate README for the Windows commands.

use std::env;
use std::net::ToSocketAddrs;
use std::process::ExitCode;
use std::time::Duration;

use voxel_net::{DEFAULT_PORT, HelloError, HelloTimeouts, RejectReason, hello_with_timeouts};

const USAGE: &str = "\
Usage: vxmp_hello [--timeout SECS] <host[:port]> <username>

Connect to a Voxel-Game VXMP server, send Hello, print the outcome.

  host[:port]   default port is 43933 when omitted
  username      4–16 ASCII letters/digits (validated before connecting)
  --timeout N   connect + handshake timeout in seconds (default 10)

Exit codes: 0 = admitted, 1 = rejected / connection failure, 2 = bad arguments";

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn run(args: Vec<String>) -> Result<ExitCode, String> {
    let mut timeout_secs: u64 = 10;
    let mut positional = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            "--timeout" => {
                i += 1;
                let value = args.get(i).ok_or("--timeout needs a value")?;
                timeout_secs = value
                    .parse()
                    .map_err(|_| format!("invalid --timeout value: {value}"))?;
                if timeout_secs == 0 {
                    return Err("--timeout must be at least 1".into());
                }
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown argument: {other}"));
            }
            other => positional.push(other.to_owned()),
        }
        i += 1;
    }

    if positional.len() != 2 {
        return Err("expected <host[:port]> and <username>".into());
    }
    let addr = normalize_addr(&positional[0])?;
    let username = &positional[1];

    // Resolve once so the printed address is concrete.
    let resolved: Vec<_> = addr.to_socket_addrs().map_err(|e| e.to_string())?.collect();
    if resolved.is_empty() {
        return Err(format!("could not resolve {addr}"));
    }
    println!("Connecting to {} as {username} …", resolved[0]);

    let timeouts = HelloTimeouts {
        connect: Duration::from_secs(timeout_secs),
        handshake: Duration::from_secs(timeout_secs),
    };

    match hello_with_timeouts(addr.as_str(), username, timeouts) {
        Ok(session) => {
            println!(
                "OK  peer_id={}  session_id={:#018x}  username={}",
                session.peer_id, session.session_id, session.username
            );
            Ok(ExitCode::SUCCESS)
        }
        Err(err) => {
            print_error(&err);
            Ok(ExitCode::from(1))
        }
    }
}

fn normalize_addr(raw: &str) -> Result<String, String> {
    if raw.is_empty() {
        return Err("host must not be empty".into());
    }
    // Bare IPv6 needs brackets; if the caller already supplied a port (has ':')
    // and it is not a bracketed IPv6, keep it. Otherwise append the default port.
    if raw.starts_with('[') {
        if raw.contains("]:") {
            return Ok(raw.to_owned());
        }
        return Ok(format!("{raw}:{DEFAULT_PORT}"));
    }
    match raw.matches(':').count() {
        0 => Ok(format!("{raw}:{DEFAULT_PORT}")),
        1 => Ok(raw.to_owned()),
        _ => Err("ambiguous host:port — for IPv6 use [addr]:port or a bare [addr]".into()),
    }
}

fn print_error(err: &HelloError) {
    match err {
        HelloError::InvalidUsername(inner) => {
            eprintln!("FAIL  invalid username: {inner}");
        }
        HelloError::ConnectionRefused { addr } => {
            eprintln!("FAIL  connection refused ({addr})");
        }
        HelloError::TimedOut => eprintln!("FAIL  timed out"),
        HelloError::ClosedWithoutReply => {
            eprintln!("FAIL  connection closed without a Hello reply");
        }
        HelloError::MalformedReply(inner) => {
            eprintln!("FAIL  malformed reply: {inner}");
        }
        HelloError::Rejected(reason) => {
            let hint = match reason {
                RejectReason::VersionMismatch => "version mismatch",
                RejectReason::ServerFull => "server full (4/4)",
                RejectReason::BadUsername => "bad username",
                RejectReason::UsernameTaken => {
                    "username taken — reconnect with a different name (Join UI: Change & Connect)"
                }
                RejectReason::Malformed
                | RejectReason::FrameTooLarge
                | RejectReason::UnexpectedOpcode => "generic protocol error",
                RejectReason::Unknown(code) => {
                    eprintln!(
                        "FAIL  rejected: UNKNOWN({code}) — treat as a generic connection error until the client knows this code"
                    );
                    return;
                }
            };
            eprintln!("FAIL  rejected: {reason} ({hint})");
        }
        HelloError::Io(inner) => eprintln!("FAIL  I/O: {inner}"),
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_addr;

    #[test]
    fn default_port_is_appended() {
        assert_eq!(normalize_addr("127.0.0.1").unwrap(), "127.0.0.1:43933");
        assert_eq!(normalize_addr("localhost").unwrap(), "localhost:43933");
        assert_eq!(
            normalize_addr("127.0.0.1:44000").unwrap(),
            "127.0.0.1:44000"
        );
    }
}
