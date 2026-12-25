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

**Frame layout (LOCKED; unchanged in proto 2.0):**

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

## Opcode table (v2)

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

## Handshake wire format (proto 2.0, byte-exact)

Implemented in cleartext by **WP-N01** (`server/`). This section is the contract for the Rust client. Conformance vectors: [handshake_vectors.json](handshake_vectors.json) — single frames with their expected reply, and multi-connection scenarios for the rules that depend on who is already connected. The server tests replay every entry over TCP.

### Frame bytes

All integers are unsigned little-endian. There is no padding.

| Offset | Size | Field | Value |
|---:|---:|---|---|
| 0 | 4 | `magic` | bytes `56 58 4D 50` (`VXMP`) |
| 4 | 2 | `proto_major` | `2` |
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

The payload has no version field (the frame header carries it) and, in proto 2.0, nothing after the username.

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
56 58 4d 50  02 00  00 00  19 00 00 00   # magic, 2.0, frame_len 25
01 00  00 00                             # opcode Hello, flags 0
00 00 00 00 00 00 00 00  00 00 00 00     # session_id 0, seq 0
08 46 61 72 6d 65 72 30 31               # username_len 8, "Farmer01"
```

`HelloAck`, `peer_id` 1, `session_id` `0x1122334455667788`:

```
56 58 4d 50  02 00  00 00  11 00 00 00   # magic, 2.0, frame_len 17
02 00  00 00                             # opcode HelloAck, flags 0
88 77 66 55 44 33 22 11  01 00 00 00     # session_id, seq 1
01                                       # peer_id 1
```

`HelloReject`, `BAD_USERNAME`:

```
56 58 4d 50  02 00  00 00  12 00 00 00   # magic, 2.0, frame_len 18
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

Byte-exact in [Handshake wire format](#handshake-wire-format-proto-20-byte-exact) above.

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

## World sync (open world)

Joiners regenerate the identical seeded world locally, then fetch the live state. All integers/floats little endian. Opcodes are `u16` in the frame header; these live in the `0x006x` block. Flags are always `FLAG_CHUNK` (0x0008) for chunked messages and 0 otherwise; no zstd (the PNG is already compressed, status is small). Encryption follows the session rules like other post-handshake frames.

| Opcode | Name | Dir | Body |
|---|---|---|---|
| 0x0060 | `WorldInfo` | Host→S (announce), S→joiner after `HelloAck` | 64 bytes |
| 0x0061 | `WorldReady` | joiner→S | 36 bytes |
| 0x0062 | `MapImageRequest` | joiner→S | empty |
| 0x0063 | `MapImageChunk` | S→joiner; Host→S upload | chunk (below) |
| 0x0064 | `WorldStatusRequest` | joiner→S | empty |
| 0x0065 | `WorldStatus` | S→joiner; Host→S push | chunk (below) |
| 0x0066 | `ChunkTable` | Host→S; S→joiner | chunk (below) |
| 0x0067 | `ChunkRequest` | joiner→S | ≤ 4096 keys |
| 0x0068 | `ChunkData` | Host→S; S→joiner | entry header + blob, chunk (below) |
| 0x0069 | `SyncStatus` | either | 17 bytes |

**Numbering deviation:** the design plan (D8) reserved `ChunkTable` = 0x64 and `ChunkRequest` = 0x65, but those slots were already taken by `WorldStatusRequest` / `WorldStatus` in the implemented protocol. Chunk-sync shifted to 0x66–0x69; the deviation is recorded in the codecs (`engine/crates/voxel-net/src/frame.rs`, `server/vxmp_server/protocol.py`).

### `WorldInfo` (64 bytes; a newer minor may append, receivers ignore extra bytes)

| Off | Size | Field |
|---|---|---|
| 0 | 8 | `seed: u64` |
| 8 | 4 | `generator_version: u32` |
| 12 | 16 | `world_bounds: [i32;4]` = x0, z0, x1, z1 (cubes) |
| 28 | 12 | `spawn: [f32;3]` (finite) |
| 40 | 4 | `pregen_radius_cubes: u32` |
| 44 | 4 | `map_image_len: u32` (≤ 16 MiB; 0 = no map image) |
| 48 | 8 | `map_image_hash: u64` (opaque; game-chosen hash, 0 = none) |
| 56 | 8 | `game_seconds: f64` |

### `WorldReady` (36 bytes; proto 2.0)

`generated_radius_cubes: u32`, `root_hash: [u8;32]` — the BLAKE3 world root hash of the joiner's local `table.v1` cache index (`game/src/mp_cache.rs`); 32 zero bytes = no cache index yet, in which case the host must send a full `ChunkTable`. Proto 1.0 carried `have_map_image_hash: u64` (12-byte body); the incompatible layout change is the reason for the proto 2.0 major bump.

### Chunk payload (`MapImageChunk`, `WorldStatus`; `FLAG_CHUNK` always set)

`offset: u32`, `total: u32`, then data (≤ 128 KiB, `CHUNK_DATA_MAX`). Chunks arrive in order on the TCP stream: the first has `offset 0`; every later one has `offset` = bytes received so far and the same `total`; the transfer is complete when received == `total`. `total` > cap, out-of-order, changed `total`, overflow, or an empty chunk with `total` > 0 is a protocol error (disconnect). A body of 0 bytes is one chunk (offset 0, total 0). An `offset 0` chunk restarts a transfer. Seq numbers increase by one per frame. Caps: map image 16 MiB, `WorldStatus` body 48 MiB.

### `WorldStatus` body (reassembled)

| Field | Type |
|---|---|
| `game_seconds` | f64 |
| `field_count` | u32 (≤ 1 000 000, and `count*29` ≤ remaining bytes) |
| `fields[]` | `FieldStatus`, 29 bytes each |
| `layout_field_count` | u32 (same bounds, ×4) |
| `layout_fields[]` | u32 field ids covered by `layout` |
| `layout_len` | u32 (≤ 16 MiB, must equal remaining bytes exactly) |
| `layout` | opaque bytes (game's RLE field-save blob; carried, never interpreted) |

`FieldStatus` (29 bytes): `id u32` (≥ 1), `crop u8` (0 none), `cover u8` (0 unknown, 1 growing, 2 harvested, 3 ploughed, 4 harrowed, 5 mud, 6 sown, 7 collected), `stage u8`, `stages_total u8`, `sown_game_day f64`, `ripe_game_day f64` (NaN = unknown), `seeded_permille u16` (0..=1000), `fertilised_permille u16` (0..=1000), `owner u8` (0 nobody/for sale, 1 host farm, 2+ player slot). `layout` is used for fields under 95 % seeded so all clients see the identical sown pattern. Trailing bytes after `layout` are an error.

### `ChunkTable` (0x0066; reassembled, `FLAG_CHUNK`)

The host's seed-keyed chunk index, mirroring the on-disk `table.v1` format (`game/src/mp_cache.rs`) minus the magic. Reassembly is capped at `MAX_CHUNK_TABLE_BYTES` (header + 1 000 000 × 41 B).

| Field | Type |
|---|---|
| `format_version` | u16 (only `1` exists) |
| `seed` | u64 |
| `map_level` | u8 length (1..=64) + UTF-8 bytes |
| `generator_version` | u32 |
| `fields_overlay_hash` | [u8;32] (BLAKE3-32 of the canonical fields overlay; 32 zeros = none received yet) |
| `map_image_hash` | u64 (FNV-1a of the map image; 0 = none) |
| `entry_count` | u32 (≤ 1 000 000, and `count × 41` ≤ remaining bytes) |
| `entries[]` | 41 B each: `x i32`, `z i32`, `hash [u8;32]`, `flags u8` |

Entries travel in strictly ascending canonical key order `(x, z)`; a duplicate or out-of-order row is rejected. `flags` is reserved — always 0 today (future: stock/edited bit), mirroring `mp_cache`.

### `ChunkRequest` (0x0067)

`count: u32` (≤ 4096), then `count` × `x i32, z i32`: the chunk keys the joiner is missing. Duplicate keys are allowed and harmless; the host answers each unique key once.

### `ChunkData` (0x0068; reassembled, `FLAG_CHUNK`)

One transfer per chunk: a 41-byte `ChunkTableEntry` header (`x i32`, `z i32`, `hash [u8;32]`, `flags u8`) followed by the compressed canonical blob. Split and reassembled exactly like `MapImageChunk` (`split_into_chunk_frames` + `ChunkAssembler`); reassembly cap `MAX_CHUNK_DATA_BYTES` = 41 + 64 MiB. The joiner verifies `hash` against the blob before writing it to its cache.

### `SyncStatus` (0x0069; 17 bytes, never chunked)

`phase: u8` (0 idle, 1 table, 2 request, 3 transfer, 4 complete, 5 failed), `chunks_done: u32`, `chunks_total: u32`, `last_key: i32, i32` (key of the chunk most recently sent/received, for progress display). Fixed length; any other length is rejected.

### Host and server rules

- **Host election:** the first admitted client that sends `WorldInfo` while no host exists becomes the host (no separate message). A second `WorldInfo` (even from the host) disconnects the sender. When the host disconnects, the server drops all stored world state.
- The host then uploads the map image (`MapImageChunk`, total must equal `map_image_len`) and pushes `WorldStatus` whenever it changes; the server keeps only the latest of each in memory.
- Joiners receive `WorldInfo` immediately after `HelloAck` if a host world exists. `MapImageRequest` is answered with the chunked image; `WorldStatusRequest` is answered with the chunked latest status only after `WorldReady`. Requests with nothing stored are ignored (no error opcode yet). Host-only opcodes from a non-host, or any other opcode, disconnect.
- The chunk-sync opcodes (0x0066–0x0069) are the WP-5 wire contract; server and host handling is implemented. The server stores and forwards: a host uploads its `ChunkTable` and `ChunkData` blobs (chunked, capped), joiners receive the stored table after `WorldReady`, `ChunkRequest` is answered from the stored blobs (unknown keys silently skipped), and `SyncStatus` from any peer is accepted and dropped. The embedded host serves the same messages from an installed `ChunkSnapshot`: `WorldReady` with a matching root hash gets `SyncStatus` complete, a stale root gets the chunk table, `ChunkRequest`/`MapImageRequest` are answered from the snapshot, and guest `SyncStatus` is accepted and dropped; with no snapshot installed the frames are no-ops. The guest download flow (diff, verify, atomic apply) is WP-7.
- Frames after `HelloAck` must carry the assigned `session_id`.

## Gameplay packets (embedded host, "magic packets")

Used by the in-game host (`game/src/net`, `voxel_net::game_msg`). Same VXMP frame, little endian, no flags. After `HelloAck` peers are addressed by their 1-byte id (host = 0); names travel once in `PlayerJoined`. Every body is fixed length (or length-prefixed) and decoders reject any other length.

| Opcode | Name | Dir | Body |
|---|---|---|---|
| 0x0051 | `SessionEnd` | H→G | `reason u8` (0 shutdown, 1 kicked) |
| 0x0070 | `ClientVersion` | G→H | `build u32` |
| 0x0071 | `VersionVerdict` | H→G | `host_build u32`, `ok u8` (host closes after `ok = 0`) |
| 0x0080 | `PlayerJoined` | H→G | `id u8`, `character u8`, `name_len u8` (1–16), `name` |
| 0x0081 | `PlayerLeft` | H→G | `id u8` |
| 0x0082 | `SkinChange` | G→H: `character u8` · H→G: `id u8`, `character u8` | |
| 0x0083 | `PoseUpdate` | G→H | 15 B: `x,y,z i32` (1/16 cube), `yaw u16` (2π/65536), `flags u8` (bit0 = driving) |
| 0x0084 | `PoseBatch` | H→G | `count u8` (≤ 8), then per player `id u8` + 15 B pose (16 B each) |

Flow after `HelloAck`: guest sends `ClientVersion` → host answers `VersionVerdict` (guest compares builds: host lower = "Host/Server is outdated!", host higher = "Your client is outdated! Please update and try again!") → host sends `WorldInfo`, then `PlayerJoined` for the host and every guest present, and announces the newcomer to the others → guest sends its `SkinChange` at once (default skin) → guest generates the world, sends `WorldReady` + `WorldStatusRequest` → host answers with chunked `WorldStatus` (cached ≤ 10 s, otherwise refreshed first). Poses: guests send ≤ 20 Hz; the host sends each guest one `PoseBatch` (everyone else, host included) every 50 ms when something changed. A full 4-player update is at most 49 bytes + the 28-byte frame prefix/header.

Limits: 4 players including the host (peer ids 1..=3 for guests), Hello within 10 s of connect, `ClientVersion` within 10 s of the ack. Reject reasons as in the handshake section (`SERVER_FULL`, `USERNAME_TAKEN` also against the host's own name, `BAD_USERNAME`).

## Farm and vehicle sync (opcodes 0x0090–0x009F)

Little endian, same VXMP frame. `blob` = `len u32` + bytes (host → guest ≤ 4 MiB, guest → host ≤ 256 KiB); bodies above 100 KiB travel as `FLAG_CHUNK` frames (`split_into_chunk_frames`, one transfer per opcode, frames back to back). `text` = `len u8` + UTF-8 (≤ 255 bytes). Every decoder checks exact lengths and never panics; a corrupt frame or > 1000 frames/s drops the guest. Opcodes sent in the wrong direction are ignored. Positions are `i32` at 1/16 cube, angles `u16` (2π/65536, decoded to −π..π).

| Opcode | Name | Dir | Body |
|---|---|---|---|
| 0x0090 | `EconRequest` | G→H | `id u16`, blob (`economy::EconCommand`, postcard) |
| 0x0091 | `EconReply` | H→G | `id u16`, `ok u8`, text |
| 0x0092 | `EconState` | H→G | blob (postcard snapshot) |
| 0x0093 | `QuestEvent` | G→H | blob |
| 0x0094 | `QuestState` | H→G | blob |
| 0x0095 | `Clock` | H→G | blob |
| 0x0096 | `Weather` | H→G | blob |
| 0x0097 | `DevCommand` | G→H | blob |
| 0x0098 | `DevReply` | H→G | `ok u8`, text |
| 0x0099 | `VehicleRoster` | H→G | blob (postcard `Roster`, see `vehicle_net.rs`) |
| 0x009A | `Occupy` | G→H | `vehicle u32` |
| 0x009B | `Vacate` | G→H | `vehicle u32` |
| 0x009C | `Occupancy` | H→G | `count u8` (≤ 64), `(vehicle u32, peer u8)` each |
| 0x009D | `Train` | G→H · H→G | G→H: body; H→G: `from u8` + body |
| 0x009E | `FieldOps` | G→H · H→G | same prefix rule; `count u16` (≤ 512) + ops |
| 0x009F | `Notice` | H→G | text |

Routing: requests, `Occupy`, `Vacate` reach the host sim only. `Train` from a guest reaches the host sim and is relayed unchanged to every other guest with the sender's id prepended; `FieldOps` from a guest reach the host sim only, which replays the ops its rights check accepted and sends just those to every other guest (sender's id prepended, never back to the sender); the host's own `send` reaches all guests (sender 0), `send_to` one guest.

`Train` (27 B + 25 B per part, ≤ 8 parts): `vehicle u32`, `x,y,z i32`, `yaw,pitch,roll u16`, `speed i16` (1/128 m/s), `steer i8` (×127), `flags u8`, `parts u8`. Flags: bit0 engine, bit1 lights, bit2 beacon, bit3 working, bit4 auger out, bit5 dumping, bit6 header down, bit7 header on (bits 4–7 combine). Part: `vehicle u32`, `x,y,z i32`, `yaw,pitch,roll u16`, `flags u8` (bit0 lowered, bit1 powered, bit2 unloading), `fold u8`, `fill u8` (×255).

`FieldOps` op (40 B): `kind u8`, `arg u8`, `prev 4×i32` (bar ends x0,z0,x1,z1), `cur 4×i32`, `yaw u16`, `extra f32`. Kinds: 1 `work_bar` (`arg & 15` attachment id, `arg >> 4` seed crop), 2 `collect_bar` (`extra` = room litres), 3 `harvest_bar` (`arg` crop bitmask, `extra` = room litres). Senders snap bars and yaw to the wire grid (`snap_pos`, `snap_yaw`) before making the call themselves, so replays are identical.
