# Working notes

- Cost driver = **ray steps** + **edit/GPU sync**, not total cubes.
- Never animate debris inside world bricks.
- 3060 6GB: prefer cascade shadows; keep warm GPU residency bounded.
- Capacity UI = **liters** first.
- Bunker silo = flat concrete **horizontal** silo (naming).
- Field objective ≥80% dumped → **£3000 once**; visual fill separate.
- Networking **TCP only**.
- `homestead_01` default **320×320 m**.
- Server is Python relay v1; voxel truth stays on host Rust sim.
- Research notes under `docs/research/` — summaries + links only.
- MP frames: magic **VXMP**, zstd chunks, BLAKE3; crypto X25519+ChaCha20-Poly1305; session crypto ≠ login auth.
- Host can still cheat under host-auth — by design for v1 friends.
