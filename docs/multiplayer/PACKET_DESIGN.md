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
| Max `frame_len` | **256 KiB** cleartext control / encrypted frame; reject larger |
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
| 0x0001 | `Hello` | C→S | no | username, proto |
| 0x0002 | `HelloAck` | S→C | no | peer_id, server_ephemeral_pub |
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

## Inner payloads (logical)

Exact serde can be `bincode`/custom; document fields:

### Hello

`username: [u8;≤16]` length-prefixed; charset enforced server-side.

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

- Each direction maintains `seq` starting at 1 after session assign.  
- Receiver rejects `seq <= last_seq` (replay) or `seq > last_seq + WINDOW` (gap — TCP usually prevents gaps; treat gap as protocol error → disconnect).  
- Encrypted layer adds AEAD nonce derived from seq (SECURITY.md).

## Backpressure

- Sender of `TransferChunk` waits for acks every **N** chunks (N=8 default) or when TCP buffer high.  
- Host caps concurrent transfers to 1 full sync per peer.  
- Live `DeltaLive` may pause during join transfer or queue until transfer completes.

## Related

[SECURITY.md](SECURITY.md) · [PROTOCOL.md](PROTOCOL.md) · [ARCHITECTURE.md](ARCHITECTURE.md)
