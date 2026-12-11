# Multiplayer security

**Session crypto ≠ login auth.** v1 has **no accounts/passwords**. Anyone who can reach `:43933` may attempt connect (Minecraft-like). Crypto protects **on-wire confidentiality/integrity/replay** among accepted peers — it does **not** stop a malicious host, and does **not** replace future auth.

TCP **:43933**, ≤4 players, host-authoritative — see [ARCHITECTURE.md](ARCHITECTURE.md).

## Threat model (honest)

| Attacker | Goal | v1 mitigation | Residual |
|---|---|---|---|
| Passive LAN sniff | Read positions/deltas | AEAD after handshake | Pre-crypto Hello visible |
| Active MITM on LAN | Impersonate | Optional TOFU pin later; v1: trust network | **MITM possible** without pin/auth |
| Malicious peer | Forge wallet/world | Host ignores non-input; AEAD+seq | Host can still lie |
| Malicious **host** | God-mode, steal credit | **None in host-auth** | Players must trust host |
| Replay old packets | Dup inputs / confuse sync | Monotonic seq + AEAD nonce | — |
| Oversized flood | DoS memory | Max frame / max blob / disconnect | Server CPU still burnable |
| Idle or half-open connections | Exhaust sockets / hold player slots | 10 s `Hello` deadline; ≤16 connections awaiting `Hello`; they hold no player slot | An admitted peer that vanishes keeps its slot until TCP notices (needs `Ping`); anyone can keep the 16 pending places busy |
| Mid-transfer drop | Corrupt world | Chunk hashes + resume | Must not apply partial blob |

## v1 crypto suite (**LOCKED recommendation**)

| Piece | Choice | Why |
|---|---|---|
| Key exchange | **X25519** ECDH | Fast, standard, good Rust/Python libs |
| KDF | **HKDF-SHA256** | Derive AEAD keys both directions |
| AEAD | **ChaCha20-Poly1305** | Fast in software; solid on 5600H |
| Hash (integrity) | **BLAKE3** | Fast chunk/whole delta checksums |
| Replay | Per-dir **seq** in AD / nonce | See below |

Libraries (implement later): Rust `x25519-dalek` + `chacha20poly1305` + `blake3`; Python `cryptography` / `PyNaCl` + `blake3`.

### Handshake sketch

1. TCP connect.  
2. `Hello` (clear) → username check.  
3. `HelloAck` includes **server ephemeral X25519 public** + `peer_id` + random `session_id`. The `session_id` travels in the frame header and is shared by every peer of the coop session ([PACKET_DESIGN.md](PACKET_DESIGN.md#handshake-wire-format-proto-10-byte-exact)).  
4. `ClientEphemeral` sends **client ephemeral public**.  
5. Both compute shared secret → HKDF → `key_c2s`, `key_s2c` (and optional `key_host_broadcast` derivation on host path).  
6. `CryptoReady` → all further frames set `FLAG_ENCRYPTED`.

**No long-term identity keys in v1** (no auth). Ephemeral per connection. Future: pin host public key (TOFU) or real accounts.

### AEAD construction

```
nonce = 96-bit:  zero_pad(32) || seq_u32_le || zero_pad(32)   # unique per key+seq
aad   = magic || proto || opcode || flags || session_id || seq
ciphertext = ChaCha20-Poly1305_seal(key_dir, nonce, aad, plaintext_payload)
```

Reject: tag fail, seq reuse, wrong session_id, body over max.

## What the client may never dictate

Peers must **never** be believed for:

- Brick edits, pile upserts, silo fill, `silo_reward_paid`, wallet  
- Other players’ transforms  
- Granting mounts/items without host rules  
- `TransferOffer` contents (only host emits authoritative blobs)

Client → host: **InputFrame** (+ chat later). Host validates ranges (speed, interact distance) with generous tolerance then simulates.

## World sync integrity

Join/full refresh uses [PACKET_DESIGN.md](PACKET_DESIGN.md) transfer opcodes:

1. `TransferOffer` with `blake3_whole`.  
2. Chunks with `blake3_chunk`.  
3. Receiver verifies each chunk; NACK/resume on mismatch.  
4. Assemble → verify whole → **only then** apply to world.  
5. Never mount a half-applied delta.

## Failure modes

| Event | Response |
|---|---|
| Mid-transfer disconnect | Peer may `TransferResume` with last good index on reconnect **same session_id**; else new join + new transfer |
| Hash mismatch | `TransferCancel`; host may retry once; then kick |
| Frame_len > max / blob > max | Disconnect; log |
| Decrypt fail | Disconnect (possible attack) |
| Clock skew | **Do not** trust client clocks for rewards; host sim time only. Ping RTT is informational |
| Host disconnect | Session ends (no migration v1) |
| Malicious peer spam | Rate-limit InputFrames; disconnect on flood |

## Residual cheat vectors (document, don’t paper over)

1. **Host can cheat** — spawn money, edit world, lie in snapshots. Accept for friend host-auth; dedicated trusted server is a later architecture.  
2. **No auth** — anyone on the network path can join if port open; use LAN/VPN/firewall.  
3. **MITM without TOFU** — possible on hostile networks.  
4. **Client prediction** — visual only; host corrects. Speed hacks that only affect client render are harmless; input injection still rate-limited by host.  
5. **Python relay compromise** — can drop/reorder within TCP limits, delay peers; cannot forge AEAD if it doesn’t have keys… **Relay keying note:** if server is pure byte relay of encrypted host↔peer channels, server shouldn’t see plaintext. **v1 practicality:** many messages are host↔server↔peers with server needing SessionInfo — **default v1:** server terminates TCP and **has session keys** for routing (simpler). Then a compromised server can read/modify. Mitigate later with host↔peer encrypted envelopes the relay can’t open.

### v1 key topology choice (**LOCKED for implementers**)

**Server-mediated encryption:** each client does X25519 with the **Python server**; server holds keys and can relay decrypted/re-encrypted host traffic. Simpler; matches “server validates username.” Accept server trust = session trust.

**Future:** host–peer sealed blobs for delta transfers so relay is blind.

## Related

[PACKET_DESIGN.md](PACKET_DESIGN.md) · [PROTOCOL.md](PROTOCOL.md) · [ARCHITECTURE.md](ARCHITECTURE.md)
