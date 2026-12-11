# Multiplayer docs

Coop design for Voxel-Game. **Max 4 players.** Single-player remains first-class (local host sim without network).

| Doc | Covers |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | Authority, ownership of world/piles/vehicles, join-in-progress, failure modes |
| [PROTOCOL.md](PROTOCOL.md) | Port **43933**, framing, message types, Python server ↔ Rust client |
| [UX.md](UX.md) | Main-menu Multiplayer flow, username gate, host/join |

Work packages: `WP-N*` in [../WORK_PACKAGES.md](../WORK_PACKAGES.md). Server scaffolding: [`server/`](../../server/README.md).
