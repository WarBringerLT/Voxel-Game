# server/

Python **game server** for coop sessions. So far it implements **WP-N01**: `VXMP` framing and the cleartext `Hello` handshake.

| Contract | Doc |
|---|---|
| Port / protocol | [`docs/multiplayer/PROTOCOL.md`](../docs/multiplayer/PROTOCOL.md) |
| Packets, byte-exact handshake | [`docs/multiplayer/PACKET_DESIGN.md`](../docs/multiplayer/PACKET_DESIGN.md) |
| Handshake test vectors | [`docs/multiplayer/handshake_vectors.json`](../docs/multiplayer/handshake_vectors.json) |
| Crypto | [`docs/multiplayer/SECURITY.md`](../docs/multiplayer/SECURITY.md) |
| Authority | [`docs/multiplayer/ARCHITECTURE.md`](../docs/multiplayer/ARCHITECTURE.md) |
| Packages | `WP-N01`, `N01b`, `N02`, … |

## Run

Needs **Python 3.10 or newer** and nothing else; [`requirements.txt`](requirements.txt) is empty until a later package needs a third-party library. Run from this directory.

Windows:

```
cd server
py -m vxmp_server
```

Linux:

```
cd server
python3 -m vxmp_server
```

The server listens on `0.0.0.0:43933` and prints `VXMP server listening on 0.0.0.0:43933`. Stop it with Ctrl+C (or SIGTERM on Linux). Options: `--host`, `--port` (`0` picks a free port), `--log-level`. To let other machines join, allow inbound TCP 43933 through the firewall.

**Windows stop check:** automated Ctrl+C from a non-console session often never reaches the process (that is a delivery problem, not a hung server). To confirm a real console stop: open a Command Prompt or PowerShell window, `cd` to `server`, run `py -m vxmp_server --host 127.0.0.1 --port 43933`, wait until the listening line appears, press Ctrl+C in that same window, and check that the prompt returns with no traceback. The unit suite includes `tests.test_cli.CtrlC`, which presses a real console Ctrl+C when the runner can deliver one and skips when it cannot.

## Test

```
cd server
python3 -m unittest -v
```

(`py -m unittest -v` on Windows.) The tests start real servers on `127.0.0.1` with OS-assigned ports and talk to them over TCP sockets; one starts the server as a separate process. They replay every vector in `handshake_vectors.json`, so that file, `PACKET_DESIGN.md` and the code cannot drift apart unnoticed.

## What it does now (WP-N01)

- Accepts a `Hello`, validates the username (4–16 of `A-Z a-z 0-9`) and replies `HelloAck` with a `peer_id` (1–4) and the `session_id`.  
- Holds at most **4** players; a fifth `Hello` gets `HelloReject` `SERVER_FULL`. A slot frees when its TCP connection closes.  
- Keeps usernames unique: a `Hello` with a name a connected player holds, in any letter case, gets `HelloReject` `USERNAME_TAKEN`. The name frees with its holder's slot. A full server answers `SERVER_FULL` first.  
- Rejects rather than trusts: bad magic, wrong `proto_major`, `frame_len` outside 16–262144, reserved flags, a first frame that is not `Hello`, malformed payloads, invalid usernames. A frame's length is checked before its body is read.  
- Drops connections that send no complete `Hello` within 10 s, and allows at most 16 connections to be waiting for one.  
- Closes a connection that sends anything after `HelloAck`: nothing later in the lifecycle exists yet.

## Not here yet

- Session crypto (X25519, ChaCha20-Poly1305, replay counters): **WP-N01b**.  
- Session relay, `HostAnnounce` / `SessionInfo`: **WP-N02**. World transfer: **WP-N04**.  
- Liveness: a player whose machine vanishes without closing TCP keeps the slot and the username until the OS notices. Needs `Ping` (WP-N01b / WP-N07).  
- Per-address rate limits (WP-N07).

## Layout

| Path | Holds |
|---|---|
| `vxmp_server/protocol.py` | Frame layout, limits, `Hello` / `HelloAck` / `HelloReject` codecs. No I/O; later packages extend this |
| `vxmp_server/server.py` | asyncio TCP server, player slots, timeouts |
| `vxmp_server/__main__.py` | Command line |
| `tests/` | `unittest` suite |

## v1 role (target)

- Bind TCP **43933**.  
- Accept ≤ **4** clients; validate usernames (**no login auth**).  
- Terminate **session crypto** (X25519 + AEAD) — server-mediated keys in v1.  
- Enforce max frame / transfer sizes; relay host deltas & peer inputs.  
- Does **not** own voxel truth (host Rust sim does).
