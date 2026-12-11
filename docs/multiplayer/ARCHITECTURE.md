# Multiplayer architecture

**LOCKED v1:** host-authoritative, ≤4 players, stock map + deltas, Python game server on port **43933**, **TCP only**, **no auth**.

## Goals

- Fun coop on the A★ loop (shared field, piles, bunker silo, lawnmowers).  
- Agents can implement **Python server**, **Rust client net**, and **engine** in parallel against [PROTOCOL.md](PROTOCOL.md).  
- Single-player = same sim code paths with a local “host” and zero sockets.

## Authority model (v1)

| Domain | Authority | Clients |
|---|---|---|
| World bricks / deltas | **Host** | Receive delta ops; apply predictively only where allowed |
| Ground piles | **Host** | Same as world |
| Vehicles / lawnmower pose | **Host** (owner input forwarded) | Render remote; local input → host |
| Player capsules | **Host** reconciles | Client-side prediction OK for local pawn |
| Economy / silo credit | **Host** | UI mirrors host wallet events |
| Settings / graphics | Local only | Never synced |

**Why host-authoritative (not migration):** simplest correct model for destructible voxels + piles; avoids split-brain edits. **Host leave ⇒ session ends** (save prompt on host). Host migration is a later package if needed.

The **Python server** is the session hub: accepts sockets, forwards/relays, and in v1 may **embed or defer sim** — see roles below.

### Process roles

```
[Rust client A - Host]
   ↕ protocol :43933
[Python server]  ←── [Rust client B]
                 ←── [Rust client C/D]
```

**v1 preferred split (parallel-friendly):**

1. **Host Rust client** runs the real sim (bricks, piles, vehicles) — same as single-player.  
2. **Python server** accepts connections, validates username length/charset, relays inputs and host snapshots/deltas to peers, enforces max 4.  
3. Non-host clients are **thin**: send input, apply world deltas, predict local pawn.

Alternative (later): move sim into Python/server process — **not** Stage 2; would duplicate voxel authority. Stay host-sim until proven otherwise.

## Sync strategy

- All peers agree on `stock_map_id` (only `homestead_01` for now).  
- Host streams **delta ops** (edits, piles, entity spawns) — never the full stock map.  
- Periodic **snapshot** of dynamic entities (players, vehicles, capacity liters) at ~10–20 Hz.  
- Soft cuts: host batches `CutQuery` results → debris plans local on each client for VFX (visual-only) OR host sends land pile ops only (cheaper, preferred under load).

Join-in-progress:

1. Client connects → username → server assigns `peer_id`.  
2. Host pauses briefly or queues joins; sends `MapHello { stock_map_id, content_versions }` + compressed **delta blob** + entity snapshot.  
3. Client loads stock locally, applies deltas, spawns pawn at join point near house/field.

## Ownership / input

- Each peer owns input for one pawn; may request vehicle mount; host grants/denies.  
- One lawnmower can be claimed; others wait or spawn extra low-tier mowers if catalog allows (Stage 3+). Stage 2 coop: **one shared mower** or **one mower per player** — **default one mower per player** cloned from starter template (document in gameplay).

## Failure modes

| Event | Behaviour |
|---|---|
| Host disconnect | Server notifies peers; session ends; host’s last save is source of truth |
| Peer disconnect | Pawn despawn or linger 30s then remove; world keeps their piles |
| Server process crash | Session dead; host should detect and fall back to SP or quit |
| Desync suspected | Host forces full delta refresh to peer; peer reloads stock+delta |
| Cheat / bad packet | Drop peer (no auth yet — best-effort validation only) |

## Security (honest)

**No auth** for now (Minecraft-like IP:port). LAN/friend use. Do not expose to open internet without a later auth package.

## Related

- [PROTOCOL.md](PROTOCOL.md) · [UX.md](UX.md) · [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md)
