# server/

**Implementation later.** Python **game server** for coop sessions.

| Contract | Doc |
|---|---|
| Port / protocol | [`docs/multiplayer/PROTOCOL.md`](../docs/multiplayer/PROTOCOL.md) |
| Packets | [`docs/multiplayer/PACKET_DESIGN.md`](../docs/multiplayer/PACKET_DESIGN.md) |
| Crypto | [`docs/multiplayer/SECURITY.md`](../docs/multiplayer/SECURITY.md) |
| Authority | [`docs/multiplayer/ARCHITECTURE.md`](../docs/multiplayer/ARCHITECTURE.md) |
| Packages | `WP-N01`, `N01b`, `N02`, … |

## v1 role

- Bind TCP **43933**.  
- Accept ≤ **4** clients; validate usernames (**no login auth**).  
- Terminate **session crypto** (X25519 + AEAD) — server-mediated keys in v1.  
- Enforce max frame / transfer sizes; relay host deltas & peer inputs.  
- Does **not** own voxel truth (host Rust sim does).

No Python source in Stage 0 beyond this README. Claim WP-N01 → N01b.
