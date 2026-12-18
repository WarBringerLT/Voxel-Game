# Multiplayer architecture

**LOCKED v1:** host-authoritative · ≤4 players · stock map + **delta** sync · Python server **TCP :43933** · **no login auth** · **session crypto** (see SECURITY) · magic framed packets (see PACKET_DESIGN).

## Goals

- Coop A★ loop with shared piles / silo-depot / tractors + implements; **shared wallet + shared quest state** ([../gameplay/STORY_AND_PROGRESSION.md](../gameplay/STORY_AND_PROGRESSION.md)).  
- Parallel agent lanes: Python server, Rust net client, engine.  
- SP = same sim with local host, no sockets.

## Authority

| Domain | Authority | Clients |
|---|---|---|
| Bricks / piles / silo / wallet | **Host** | Apply host transfers & live deltas only |
| Vehicle / pawn poses | **Host** (inputs forwarded) | Predict local pawn |
| Graphics settings | Local | — |

**Host leave ⇒ session ends.** No migration in v1.

### Trust boundary (critical)

- Client may send **InputFrame** only (plus handshake).  
- Anything else world-mutating from a peer is **protocol violation → disconnect**.  
- **Host can still cheat** under host-auth — documented in [SECURITY.md](SECURITY.md); friend-host model.

## Process roles

```
[Rust Host sim] ──TCP crypto── [Python server :43933] ──TCP crypto── [Rust peers]
```

1. Host runs sim (SP code path).  
2. Server: accept, handshake, size limits, relay.  
3. Peers: thin clients; load **stock locally**; apply **delta transfers**.

## Sync strategy

| Phase | Mechanism |
|---|---|
| Join / resync | Chunked `Transfer*` of delta blob + BLAKE3 (PACKET_DESIGN) |
| Live | `DeltaLive` + `EntitySnapshot` |
| Never | Full stock map over wire |

Resume after mid-transfer disconnect via `TransferResume` same `transfer_id` / session when possible.

## Failure modes (summary)

| Event | Behaviour |
|---|---|
| Host disconnect | SessionEnd; host save is truth |
| Peer disconnect | Despawn after grace; piles remain |
| Transfer hash fail | Cancel; retry once; else kick |
| Oversized frame/blob | Disconnect |
| Decrypt/replay fail | Disconnect |
| Desync | Full TransferOffer refresh |

Detail: [SECURITY.md](SECURITY.md), [PACKET_DESIGN.md](PACKET_DESIGN.md).

## Security posture (v1)

- **Session crypto:** X25519 ECDH → ChaCha20-Poly1305; seq replay protection.  
- **Not auth:** usernames only; open port = joinable.  
- **Server-mediated keys** for implementability; relay compromise = session compromise.  
- Integrity of map deltas via **per-chunk + whole BLAKE3**.

## Related

[PROTOCOL.md](PROTOCOL.md) · [PACKET_DESIGN.md](PACKET_DESIGN.md) · [SECURITY.md](SECURITY.md) · [UX.md](UX.md) · [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md)

## Embedded host (in-game)

Besides the dedicated Python relay, a running game can be the host (`game/src/net/host.rs`): an accept thread, one reader and one writer thread per guest (`std::sync::mpsc` to the sim thread), a 20 Hz pose ticker. The host sim is authoritative; guests run their own sim from the same seed and apply `WorldStatus` diffs. Guests use `game/src/net/client.rs`. Threads never block the sim: it drains `NetEvent`s once per tick and pushes poses/skins through `NetHandle`.
