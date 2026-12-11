# server/

**Implementation later.** Python **game server** for coop sessions.

| Contract | Doc |
|---|---|
| Port / protocol | [`docs/multiplayer/PROTOCOL.md`](../docs/multiplayer/PROTOCOL.md) |
| Authority | [`docs/multiplayer/ARCHITECTURE.md`](../docs/multiplayer/ARCHITECTURE.md) |
| Packages | `WP-N01`, `WP-N02`, … |

## v1 role

- Bind **43933** (configurable).  
- Accept ≤ **4** clients; validate usernames.  
- Relay host snapshots/deltas and peer inputs.  
- **No auth.**  
- Does **not** own voxel truth (host Rust sim does).

No Python source in Stage 0 docs PR beyond this README. Claim WP-N01 to scaffold.
