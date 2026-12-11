# Multiplayer protocol (v1 sketch)

**Default port: `43933`** (prefilled in Join UI).  
**Transport: TCP only (**LOCKED**)** — length-prefixed frames for accuracy/reliability (Python + Rust). No UDP in v1.

Agents implement against this contract; bump `protocol_version` on breaking changes.

## Framing

```
u32 le frame_len   # bytes following this field
u16 le msg_type
u16 le flags
payload[frame_len - 4]
```

Max frame: 1 MiB (reject larger). Endianness: little-endian.

## Handshake

1. Client → Server `Hello { protocol_version: 1, username }`  
2. Server validates username: length 4–16, `^[A-Za-z0-9]+$`  
3. Server → Client `HelloAck { peer_id, max_players: 4 }` or `HelloReject { reason }`  
4. If Host: Client → Server `HostAnnounce { stock_map_id, save_slot_hint? }`  
5. If Join: wait for `SessionInfo` from server (filled by host)

No passwords, tokens, or accounts in v1.

## Message types (initial set)

| ID | Name | Direction | Purpose |
|---:|---|---|---|
| 1 | Hello | C→S | Connect |
| 2 | HelloAck / HelloReject | S→C | |
| 3 | HostAnnounce | Host→S | Session create |
| 4 | SessionInfo | S→C | map id, player list |
| 5 | JoinRequest | C→S | Non-host ready |
| 6 | DeltaBlob | Host→S→C | World deltas chunk |
| 7 | EntitySnapshot | Host→S→C | Poses, capacities (liters) |
| 8 | InputFrame | C→S→Host | Move, interact, vehicle |
| 9 | Chat | C↔ | Optional later |
| 10 | PeerLeft | S→C | |
| 11 | SessionEnd | S→C | Host gone / shutdown |

Exact binary layouts land in `server/protocol.md` or generated schemas during WP-N01 — this doc is the behavioural contract.

## Tick rates

| Stream | Rate | Notes |
|---|---|---|
| Input | 30–60 Hz | Client → host |
| Entity snapshot | 10–20 Hz | Host → peers |
| Delta ops | event | Batched per sim tick |

## Python server responsibilities

- Bind `0.0.0.0:43933` (configurable).  
- Accept ≤4 clients.  
- Relay host packets to peers; relay inputs to host.  
- Do **not** author voxel truth in v1.  
- Log connections; graceful Ctrl-C shutdown → SessionEnd.

## Related

- Scaffolding: [../../server/README.md](../../server/README.md)  
- UX: [UX.md](UX.md)
