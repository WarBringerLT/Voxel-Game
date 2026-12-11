# Multiplayer docs

Coop: **max 4**, **TCP :43933**, host-authoritative, stock + **deltas**, session crypto without login auth.

| Doc | Covers |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | Authority, sync, failure modes, trust |
| [PROTOCOL.md](PROTOCOL.md) | Lifecycle, message classes, server role |
| [PACKET_DESIGN.md](PACKET_DESIGN.md) | Magic `VXMP`, opcodes, byte-exact handshake, compression, chunk transfer |
| [handshake_vectors.json](handshake_vectors.json) | Handshake conformance vectors (hex frames + expected server reply) |
| [SECURITY.md](SECURITY.md) | X25519/AEAD, replay, checksums, honest cheat residual |
| [UX.md](UX.md) | Menu Host/Join, username gate |

Packages: `WP-N*` in [../WORK_PACKAGES.md](../WORK_PACKAGES.md). Server: [`server/`](../../server/README.md).
