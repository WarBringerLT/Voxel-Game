# voxel-net

Rust client for the Voxel-Game **VXMP** wire format and the cleartext **Hello** handshake (WP-N03 handshake slice).

| Contract | Path |
|---|---|
| Byte-exact Hello | [`docs/multiplayer/PACKET_DESIGN.md`](../../../docs/multiplayer/PACKET_DESIGN.md) |
| Vectors | [`docs/multiplayer/handshake_vectors.json`](../../../docs/multiplayer/handshake_vectors.json) |
| Python server | [`server/`](../../../server/) |

Out of scope here: session crypto (WP-N01b), menus, anything under `server/`.

## Public API (network thread / Join screen)

```rust
use voxel_net::{hello, HelloError, RejectReason};

match hello("127.0.0.1:43933", "Farmer01") {
    Ok(session) => {
        // session.peer_id      // 1..=4
        // session.session_id   // echo on later frames
        // session.stream       // keep on the net thread
        // session.username
    }
    Err(HelloError::InvalidUsername(_)) => { /* inline form error; never connected */ }
    Err(HelloError::ConnectionRefused { .. }) => { /* generic connection error */ }
    Err(HelloError::TimedOut) => { /* timeout */ }
    Err(HelloError::ClosedWithoutReply) => { /* generic connection error */ }
    Err(HelloError::MalformedReply(_)) => { /* generic connection error */ }
    Err(HelloError::Rejected(RejectReason::VersionMismatch)) => { /* version mismatch */ }
    Err(HelloError::Rejected(RejectReason::ServerFull)) => { /* full */ }
    Err(HelloError::Rejected(RejectReason::BadUsername)) => { /* bad user */ }
    Err(HelloError::Rejected(RejectReason::UsernameTaken)) => {
        // Join UI: Disconnect / Change & Connect (UX.md); new TCP + Hello
    }
    Err(HelloError::Rejected(RejectReason::Unknown(_))) => {
        // Forward-compatible: show a generic connection error
    }
    Err(HelloError::Rejected(_)) => { /* other known codes → generic */ }
    Err(HelloError::Io(_)) => { /* generic connection error */ }
}
```

Username is validated **before** connect (4–16 of `A-Za-z0-9`, same rule as the server).

## Manual test (Windows)

Terminal 1 — start the Python server from the repo:

```bat
cd /d D:\Programming\Voxel-Game\server
py -m vxmp_server
```

You should see: `VXMP server listening on 0.0.0.0:43933`.

Terminal 2 — build and run the Hello client (from the repo root):

```bat
cd /d D:\Programming\Voxel-Game
cargo run -p voxel-net --bin vxmp_hello -- 127.0.0.1 Farmer01
```

Success looks like:

```
Connecting to 127.0.0.1:43933 as Farmer01 …
OK  peer_id=1  session_id=0x................  username=Farmer01
```

Reject examples:

```bat
cargo run -p voxel-net --bin vxmp_hello -- 127.0.0.1 ab
```

→ `FAIL  invalid username: …` (local gate; no TCP).

Fill four clients, then a fifth → `FAIL  rejected: SERVER_FULL (server full (4/4))`.

## Tests

From the repo root:

```
cargo test -p voxel-net
```

Includes: every vector in `handshake_vectors.json`, a property/fuzz pass over the decoder, and live TCP Hellos against `python3 -m vxmp_server` (bad-username + server-full included).

## Layout

| Path | Holds |
|---|---|
| `src/frame.rs` | `VXMP` prefix/frame encode + decode |
| `src/hello.rs` | Hello / Ack / Reject payloads + `RejectReason` |
| `src/username.rs` | Local username gate |
| `src/client.rs` | TCP connect + Hello exchange |
| `src/bin/vxmp_hello.rs` | CLI for hand testing |
