# Multiplayer protocol (v2)

**Port: `43933`** (Join UI prefilled).  
**Transport: TCP only (**LOCKED**).**  
**Proto version: 2.0** — major bump: the `WorldReady` layout changed (chunk-sync index `root_hash`); see [PACKET_DESIGN.md](PACKET_DESIGN.md).  
**Framing / opcodes / compression:** [PACKET_DESIGN.md](PACKET_DESIGN.md) (`VXMP` magic, LE, zstd).  
**Crypto / replay / trust:** [SECURITY.md](SECURITY.md) (X25519 + ChaCha20-Poly1305; session crypto ≠ login auth).

Agents implement against these contracts; bump `proto_major` on breaks.

## Connection lifecycle

```
TCP connect :43933
  → Hello (clear, username)
  → HelloAck + server X25519 pub  |  HelloReject
  → ClientEphemeral
  → CryptoReady
  → encrypted session
      Host: HostAnnounce → SessionInfo to peers
      Join: JoinRequest → TransferOffer/Chunks (delta) → EntitySnapshot → play
```

- Max **4** clients. The host is one of the four. A connection counts once its `Hello` is accepted and until its TCP connection closes.  
- Username: 4–16 chars, `^[A-Za-z0-9]+$` — **no password/auth**. Checked per ASCII byte; a trailing newline or a non-ASCII letter or digit is invalid.  
- Usernames are **unique per server**, compared without letter case. A `Hello` with a name a connected player holds is refused with `HelloReject` `USERNAME_TAKEN`; the client then offers a rename ([UX.md](UX.md#name-already-taken)).  
- `Hello` / `HelloAck` / `HelloReject` are byte-exact in [PACKET_DESIGN.md](PACKET_DESIGN.md#handshake-wire-format-proto-20-byte-exact), with reject reason codes, the 10 s `Hello` deadline and test vectors ([handshake_vectors.json](handshake_vectors.json)).  
- **Implemented so far:** WP-N01 covers the first two lifecycle lines in cleartext. `HelloAck` does not yet carry the X25519 key, and the server closes a connection that sends anything after `HelloAck`; `ClientEphemeral` onward is WP-N01b.  
- Stock map agreed (`homestead_01`); **never** send full stock voxels — **deltas only**.

## Message classes

| Class | Opcodes (see PACKET_DESIGN) | Notes |
|---|---|---|
| Handshake | Hello…CryptoReady | Cleartext |
| Session | HostAnnounce, SessionInfo, JoinRequest, PeerLeft, SessionEnd | Encrypted |
| Input | InputFrame | Client→host only; validated |
| Live state | EntitySnapshot, DeltaLive | Host→peers |
| World sync | TransferOffer/Chunk/Ack/Cancel/Resume | Chunked compressed deltas + BLAKE3 |

## World sync (join / full refresh)

1. Host builds uncompressed delta blob (same logical content as save deltas — [WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md)).  
2. `TransferOffer` with `uncompressed_len`, `chunk_count`, `blake3_whole`.  
3. Stream `TransferChunk` (64 KiB slices, zstd per chunk, `blake3_chunk`).  
4. Peer acks with backpressure; on drop → `TransferResume`.  
5. Peer verifies hashes → apply atomically → then accept live deltas.

Live play uses small `DeltaLive` ops; if desync suspected, host starts a new transfer.

## Tick rates

| Stream | Rate |
|---|---|
| InputFrame | 30–60 Hz |
| EntitySnapshot | 10–20 Hz |
| DeltaLive | event / sim tick batch |
| TransferChunk | as fast as ack window allows |

## Python server (v1)

- Bind TCP `0.0.0.0:43933`.  
- Terminate sessions; run handshake + **server-mediated** crypto (SECURITY).  
- Enforce max frame size, max players, username charset.  
- Close connections that send a bad magic or no complete `Hello` within 10 s; cap connections still awaiting `Hello` at 16.  
- Relay / route; **do not** author voxels.  
- Host Rust sim remains world authority.

## Related

[PACKET_DESIGN.md](PACKET_DESIGN.md) · [SECURITY.md](SECURITY.md) · [ARCHITECTURE.md](ARCHITECTURE.md) · [UX.md](UX.md) · [../../server/README.md](../../server/README.md)

## World sync flow (open world)

1. Connect → `Hello` → `HelloAck`.
2. Server sends `WorldInfo` (seed, generator version, bounds, spawn, pregen radius, map image len/hash, clock).
3. Client regenerates the world from the seed around spawn out to `pregen_radius_cubes`; in parallel, if `map_image_hash` differs from its cached copy, sends `MapImageRequest` and reassembles the `MapImageChunk` stream.
4. Client sends `WorldReady` (generated radius + `root_hash` of its local chunk-cache index; 32 zero bytes = no cache yet, so the host sends a full `ChunkTable`).
5. Client sends `WorldStatusRequest`; the server returns the chunked `WorldStatus` (field summaries + exact layout blob for under-95 %-seeded fields). The client applies it and its clock offset.
6. Live play (`DeltaLive`, snapshots). The host pushes fresh `WorldStatus` to the server periodically; late joiners get the latest.

Byte layouts, caps and host election: [PACKET_DESIGN.md](PACKET_DESIGN.md) "World sync (open world)".

## Embedded host (in-game hosting)

The game can host without the Python server: `net::NetHandle::host` listens on TCP `0.0.0.0:43933` and speaks the same framing, `Hello`/`HelloAck`/`HelloReject` and world-sync opcodes (`WorldInfo`, `WorldReady`, `WorldStatusRequest`, `WorldStatus`), plus the gameplay opcodes in [PACKET_DESIGN.md](PACKET_DESIGN.md#gameplay-packets-embedded-host-magic-packets) (version check, join/leave, skins, quantised batched poses). The map image is not transferred; joiners render it from the seed (`MapImageRequest` is never sent). The Python server does not know the gameplay opcodes yet. The chunk-sync opcodes (`ChunkTable`, `ChunkRequest`, `ChunkData`, `SyncStatus`) are the WP-5 wire contract; the server (store-and-forward) and the embedded host (from an installed `ChunkSnapshot`) handle them; the guest download flow is WP-7.
