# Multiplayer protocol (v1)

**Port: `43933`** (Join UI prefilled).  
**Transport: TCP only (**LOCKED**).**  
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
- `Hello` / `HelloAck` / `HelloReject` are byte-exact in [PACKET_DESIGN.md](PACKET_DESIGN.md#handshake-wire-format-proto-10-byte-exact), with reject reason codes, the 10 s `Hello` deadline and test vectors ([handshake_vectors.json](handshake_vectors.json)).  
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
