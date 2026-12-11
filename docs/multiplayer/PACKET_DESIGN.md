# Packet design (“magic packets”)

Client ↔ server framing that **only our protocol** understands. Small control frames; large world sync is **chunked + compressed**. Complements [PROTOCOL.md](PROTOCOL.md) and [SECURITY.md](SECURITY.md).

## Goals

- Distinctive **magic** so random TCP garbage is rejected fast.  
- **Little-endian** everywhere.  
- **Versioned** opcodes; unknown → disconnect with reason.  
- **Compressed** bulk payloads (deltas); control messages usually uncompressed.  
- Fits **TCP :43933**, ≤4 peers, host-authoritative sim.

## Outer TCP frame (cleartext until session keys)

Before crypto handshake completes, frames are cleartext. After `CryptoReady`, application payloads ride inside encrypted frames (see SECURITY).

**v1 layout (LOCKED recommendation):**

```
[ magic:u32 = ASCII 'VXMP' as LE 0x504D5856 ]
[ proto_major:u16 ][ proto_minor:u16 ]
[ frame_len:u32 ]          # bytes following frame_len
[ opcode:u16 ][ flags:u16 ]
[ session_id:u64 ]         # 0 before session assigned
[ seq:u32 ]                # per-direction monotonic (replay)
[ payload:u8… ]            # frame_len - 16
```

| Constant | Value |
|---|---|
| Magic | ASCII `VXMP` |
| Endianness | **Little-endian** |
| Max `frame_len` | **256 KiB** cleartext control / encrypted frame; reject larger. The limit is on the field's value: `16 ≤ frame_len ≤ 262144`, both inclusive |
| Max assembled delta blob | **64 MiB** (reject / refuse join if host exceeds) |
| Compression | **zstd** level 1–3 default for bulk; flag `FLAG_ZSTD=0x0001` |
| Alt compression | `FLAG_LZ4=0x0002` optional if zstd unavailable on a tool path — **prefer zstd** in Rust+Python |

If both compress flags set → reject. Uncompressed if neither set (small control msgs).

### Flags

| Bit | Name | Meaning |
|---:|---|---|
| 0 | `ZSTD` | payload is zstd of inner blob |
| 1 | `LZ4` | payload is lz4 (discouraged if zstd present) |
| 2 | `ENCRYPTED` | payload is AEAD ciphertext (post-handshake) |
| 3 | `CHUNK` | payload is a `TransferChunk` fragment |
| 4–15 | reserved | must be 0 |

## Opcode table (v1)

| Opcode | Name | Dir | Encrypted? | Notes |
|---:|---|---|---|---|
| 0x0001 | `Hello` | C→S | no | username; proto version is the frame header's |
| 0x0002 | `HelloAck` | S→C | no | peer_id; `session_id` in the frame header; server_ephemeral_pub from WP-N01b |
| 0x0003 | `HelloReject` | S→C | no | reason code |
| 0x0004 | `ClientEphemeral` | C→S | no | client X25519 pub |
| 0x0005 | `CryptoReady` | S→C | no | confirm; thereafter ENCRYPTED |
| 0x0010 | `HostAnnounce` | Host→S | yes* | session create |
| 0x0011 | `SessionInfo` | S→C | yes* | map id, players |
| 0x0012 | `JoinRequest` | C→S | yes | |
| 0x0020 | `InputFrame` | C→Host via S | yes | movement/interact only |
| 0x0021 | `EntitySnapshot` | Host→peers | yes | 10–20 Hz |
| 0x0030 | `TransferOffer` | Host→peer | yes | delta blob metadata + whole hash |
| 0x0031 | `TransferChunk` | Host→peer | yes | chunk index + data + chunk hash |
| 0x0032 | `TransferAck` | peer→Host | yes | cumulative / per-chunk ack |
| 0x0033 | `TransferCancel` | either | yes | abort + reason |
| 0x0034 | `TransferResume` | peer→Host | yes | resume from chunk index |
| 0x0040 | `DeltaLive` | Host→peers | yes | small live edit ops (not full blob) |
| 0x0050 | `PeerLeft` | S→C | yes | |
| 0x0051 | `SessionEnd` | S→C | yes/no | may be clear if keys lost |
| 0x00F0 | `Ping` / `Pong` | either | yes | RTT; not for clock sync authority |

\*After `CryptoReady`. Host’s first announce may complete crypto first.

Bump `proto_major` on incompatible layout; `proto_minor` for additive opcodes.

## Handshake wire format (proto 1.0, byte-exact)

Implemented in cleartext by **WP-N01** (`server/`). This section is the contract for the Rust client. Conformance vectors: [handshake_vectors.json](handshake_vectors.json) — single frames with their expected reply, and multi-connection scenarios for the rules that depend on who is already connected. The server tests replay every entry over TCP.

### Frame bytes

All integers are unsigned little-endian. There is no padding.

| Offset | Size | Field | Value |
|---:|---:|---|---|
| 0 | 4 | `magic` | bytes `56 58 4D 50` (`VXMP`) |
| 4 | 2 | `proto_major` | `1` |
| 6 | 2 | `proto_minor` | `0` |
| 8 | 4 | `frame_len` | bytes after this field = `16 + payload length` |
| 12 | 2 | `opcode` | |
| 14 | 2 | `flags` | |
| 16 | 8 | `session_id` | |
| 24 | 4 | `seq` | |
| 28 | `frame_len − 16` | `payload` | |

The largest frame on the wire is `12 + 262144` bytes. A receiver checks `frame_len` as soon as it has the first 12 bytes and never reads the body of a frame whose length is out of bounds.

### Versions

- A sender puts its own version in every frame.  
- The first 8 bytes (`magic`, `proto_major`, `proto_minor`) keep this layout in every future version. A receiver that sees a different `proto_major` must not interpret anything after them: the server answers `HelloReject` `VERSION_MISMATCH`; the client reports a version mismatch.  
- Equal major, different minor: accepted. A minor version extends a payload only by **appending** fields. A receiver ignores trailing payload bytes from a sender with a **higher** `proto_minor` and treats them as malformed from anyone else.

### `session_id` and `seq` around the handshake

- `Hello` and `HelloReject` carry `session_id = 0` and `seq = 0`.  
- `HelloAck` assigns the session: its header carries the non-zero `session_id` and `seq = 1`. In each direction `seq` counts the frames sent with a non-zero `session_id`, starting at 1, so the client's first frame after `HelloAck` also has `seq = 1`.  
- `session_id` names the **coop session, not the connection**: every player the server admits to a session receives the same value. The server draws it from a CSPRNG and never uses 0. WP-N01 draws one per server start; rotating it on `SessionEnd` belongs to WP-N02.  
- The client stores the `session_id` from `HelloAck`, sends it in every later frame, and treats a server frame with a different value as a protocol error.

### `Hello` (0x0001, C→S)

Must be the first frame on the connection, with `flags = 0`.

```
username_len: u8              # 4..=16
username:     u8[username_len]  # ASCII, every byte in A-Z a-z 0-9; no terminator
```

The payload has no version field (the frame header carries it) and, in proto 1.0, nothing after the username.

### `HelloAck` (0x0002, S→C)

```
peer_id: u8                   # 1..=4, the lowest free player slot; 0 is never assigned
```

The connection stays open and the player holds that slot until the TCP connection closes; a freed `peer_id` is reused. WP-N01b appends `server_ephemeral_pub: [u8;32]` directly after `peer_id` (SECURITY handshake step 3); a WP-N01 server sends the one byte only.

### `HelloReject` (0x0003, S→C)

```
reason: u16
```

| Reason | Name | Sent when | Join UI ([UX.md](UX.md)) |
|---:|---|---|---|
| 1 | `VERSION_MISMATCH` | `proto_major` is not the server's | version mismatch |
| 2 | `SERVER_FULL` | four players are already connected | full |
| 3 | `BAD_USERNAME` | username is not 4–16 bytes of `A-Z a-z 0-9` | bad user |
| 4 | `MALFORMED` | `frame_len < 16`; reserved flag bit set; both compression flags set; `Hello` with non-zero `flags`, `session_id` or `seq`; payload empty, shorter than `1 + username_len`, or with trailing bytes | generic error |
| 5 | `FRAME_TOO_LARGE` | `frame_len > 262144` | generic error |
| 6 | `UNEXPECTED_OPCODE` | first frame is not `Hello` | generic error |
| 7 | `USERNAME_TAKEN` | a connected player already holds this username (compared without letter case) | rename prompt ([UX.md](UX.md#name-already-taken)) |

The server closes the connection after `HelloReject`. A rejected connection never takes a player slot and never holds a username.

### Username uniqueness

Two players on one server never share a username.

- **Comparison:** the whole name, with ASCII letters compared without case. `Bob1`, `bob1` and `BOB1` are the same name; `Bob1` and `Bob10` are not.  
- **Who holds a name:** only an admitted player, from the moment its `Hello` is accepted until its TCP connection closes, exactly as long as it holds its player slot. A connection that has not completed `Hello`, and one that was rejected, hold nothing.  
- **Spelling:** the holder keeps the name as it sent it; a refused `Hello` does not change it.  
- **Full server:** capacity is checked first. With four players connected the answer is `SERVER_FULL` even when the name is also held, because a different name could not get the player in. `USERNAME_TAKEN` therefore always means "a new name will work right now, unless someone else takes the last slot first".  
- **Simultaneous Hellos:** the server decides one `Hello` at a time, and checking the name and claiming it is a single step. Of several `Hello` frames racing for one name, exactly one is admitted (the first the server finishes reading) and every other gets `USERNAME_TAKEN`, or `SERVER_FULL` if the slots ran out first.  
- **After the reject:** the connection is closed, so trying another name needs a new TCP connection and a new `Hello`.  
- **No auth:** names are first come, first served. Nothing reserves a name for a player who is not connected.

### Server checks, in order

The first failing check decides the outcome.

1. Magic is not `VXMP` → close, **nothing sent** (the peer is not speaking this protocol).  
2. `proto_major` → `VERSION_MISMATCH`.  
3. `frame_len` bounds → `MALFORMED` / `FRAME_TOO_LARGE`. Decided before the body is read.  
4. Reserved or conflicting flag bits → `MALFORMED`.  
5. Opcode is not `Hello` → `UNEXPECTED_OPCODE`.  
6. `Hello` header fields and payload shape → `MALFORMED`.  
7. Username length and charset → `BAD_USERNAME`.  
8. Four players connected → `SERVER_FULL`.  
9. Username held by a connected player → `USERNAME_TAKEN`.  
10. Otherwise → `HelloAck`.

Steps 8 to 10 happen as one step with nothing in between, which is what makes the simultaneous-`Hello` rule above hold.

### Limits and close behaviour

- **Hello deadline:** a connection that has not delivered a complete `Hello` within **10 s** of being accepted is closed without a reply.  
- **Pending connections:** at most **16** connections may be waiting to complete `Hello`; further ones are closed at once without a reply. Pending connections are not players and do not count toward the four.  
- **Reject delivery:** after `HelloReject` the server half-closes and discards input until the peer closes (at most 2 s or 1 MiB), so a TCP reset cannot destroy the reply. A client must read the reply before closing and must treat a connection that closes without a `HelloReject` as a generic connection failure.  
- **After `HelloAck` (WP-N01 only):** no further opcode exists yet, so any frame from the client closes the connection without a reply and frees the slot. WP-N01b replaces this with `ClientEphemeral`.

### Examples

`Hello`, username `Farmer01`:

```
56 58 4d 50  01 00  00 00  19 00 00 00   # magic, 1.0, frame_len 25
01 00  00 00                             # opcode Hello, flags 0
00 00 00 00 00 00 00 00  00 00 00 00     # session_id 0, seq 0
08 46 61 72 6d 65 72 30 31               # username_len 8, "Farmer01"
```

`HelloAck`, `peer_id` 1, `session_id` `0x1122334455667788`:

```
56 58 4d 50  01 00  00 00  11 00 00 00   # magic, 1.0, frame_len 17
02 00  00 00                             # opcode HelloAck, flags 0
88 77 66 55 44 33 22 11  01 00 00 00     # session_id, seq 1
01                                       # peer_id 1
```

`HelloReject`, `BAD_USERNAME`:

```
56 58 4d 50  01 00  00 00  12 00 00 00   # magic, 1.0, frame_len 18
03 00  00 00                             # opcode HelloReject, flags 0
00 00 00 00 00 00 00 00  00 00 00 00     # session_id 0, seq 0
03 00                                    # reason 3
```

### Open for later packages

Not needed by WP-N01 and deliberately not decided here:

- `WINDOW` in the replay rule below has no value yet (WP-N01b).  
- `Ping` and `Pong` share opcode 0x00F0 (WP-N01b).  
- The zstd fallback below needs a capability field that `Hello` does not have; add it by appending under a minor bump (WP-N04).  
- “Unknown opcode → disconnect with reason” has no opcode to carry a reason once the handshake is over (WP-N02 / WP-N07).  
- A peer that vanishes without closing TCP keeps its slot **and its username** until the OS notices, so that player can be told its own name is taken when it reconnects; liveness needs `Ping` (WP-N01b / WP-N07).

## Inner payloads (logical)

Exact serde can be `bincode`/custom; document fields:

### Hello / HelloAck / HelloReject

Byte-exact in [Handshake wire format](#handshake-wire-format-proto-10-byte-exact) above.

### TransferOffer (world sync)

```
transfer_id: u64
kind: u8                 # 1 = full delta snapshot for join
stock_map_id: string
content_versions: …
uncompressed_len: u64
chunk_size: u32          # e.g. 64 KiB uncompressed slices before compress-per-chunk OR compress whole then split
chunk_count: u32
blake3_whole: [u8;32]    # hash of uncompressed delta blob
```

**Recommended v1:** slice **uncompressed** delta into `chunk_size` (64 KiB), **zstd each chunk independently**, send `TransferChunk` with `blake3_chunk` of uncompressed slice. Whole-blob blake3 verified after assembly.

### TransferChunk

```
transfer_id: u64
index: u32
uncompressed_len: u32
blake3_chunk: [u8;32]
data: u8[]               # maybe zstd (FLAG_ZSTD on frame)
```

### TransferAck

```
transfer_id: u64
acked_bitmap or highest_contiguous: u32
```

### InputFrame (client may send ONLY this class of authority)

```
client_tick: u32
buttons: u32
move_yaw_pitch: …
interact: enum           # no world-edit opcodes from client
vehicle_input: …
```

Host **ignores** any client packet that tries to set wallet, piles, bricks, silo reward, etc.

## Compression

| Traffic | Codec |
|---|---|
| Hello / crypto / ping | none |
| Input / snapshot | none or tiny; snapshots may zstd if >1 KiB |
| Delta chunks | **zstd** |

Python: `zstandard` package. Rust: `zstd` crate. Negotiate: if peer Hello says no zstd, fall back uncompressed (LAN only) or reject join.

## Sequencing & replay (cleartext layer)

- Each direction maintains `seq` starting at 1 after session assign. Frames with `session_id = 0` carry `seq = 0`; `HelloAck` is the server's `seq = 1` (see Handshake wire format).  
- Receiver rejects `seq <= last_seq` (replay) or `seq > last_seq + WINDOW` (gap — TCP usually prevents gaps; treat gap as protocol error → disconnect).  
- Encrypted layer adds AEAD nonce derived from seq (SECURITY.md).

## Backpressure

- Sender of `TransferChunk` waits for acks every **N** chunks (N=8 default) or when TCP buffer high.  
- Host caps concurrent transfers to 1 full sync per peer.  
- Live `DeltaLive` may pause during join transfer or queue until transfer completes.

## Related

[SECURITY.md](SECURITY.md) · [PROTOCOL.md](PROTOCOL.md) · [ARCHITECTURE.md](ARCHITECTURE.md)
