# Decision log (pointers)

Canonical prose lives in `docs/`. This file is a checklist for agents.

| ID | Decision | Canonical doc |
|---|---|---|
| D01 | Brick 8³ | `docs/architecture/ENGINE.md`, PERFORMANCE |
| D02 | English UI | SETTINGS, VISION |
| D03 | Piles-first mass-cut | PHYSICS, FARMING_SIM_LOOP |
| D04 | In-process splash + threads + NVIDIA | SETTINGS |
| D05 | Realistic player scale | PHYSICS |
| D06 | **Rust + wgpu** custom engine | VISION, SETTINGS, engine/README |
| D07 | Ref HW RTX 3060 6GB + 5600H; RAM WS 10–24 GB | PERFORMANCE |
| D08 | A★ lawnmower, rake/collector, bunker silo, liters | FARMING_SIM_LOOP |
| D09 | One stock map `homestead_01` | WORLD_AND_SAVES |
| D10 | Shadow default = cascaded heightfield/brick-mip | PERFORMANCE, SETTINGS |
| D11 | MP ≤4, host-auth, Python :43933, no auth | `docs/multiplayer/*` |
| D12 | Silo visual fill; **£3000 once** at **≥80%** field objective dumped | FARMING_SIM_LOOP, SAVES |
| D13 | Networking **TCP only** | PROTOCOL, ARCHITECTURE |
| D14 | `homestead_01` default envelope **320×320 m** | WORLD_AND_SAVES |
| D15 | Lease equipment early, purchase later (FS-like) | FARMING_SIM_LOOP, ROADMAP |
| D16 | MP framing magic `VXMP`, LE, zstd bulk, chunked delta sync + BLAKE3 | PACKET_DESIGN, PROTOCOL |
| D17 | Session crypto: X25519 ECDH + ChaCha20-Poly1305 + seq replay; **≠ login auth** | SECURITY |
| D18 | v1 **server-mediated** keys (relay can read); host still world authority | SECURITY, ARCHITECTURE |
| D19 | Art direction: golden-hour dense pastoral voxels (refs in `docs/art/refs/`) | ART_DIRECTION, VISION |

### Proposed (awaiting owner ack — see CONCEPT_LEAD.md)

| ID | Proposal | Default in lead |
|---|---|---|
| D20 | Keep silo visual fill after £3000 | **Keep** (trophy / capacity) |
| D21 | Lease fee placeholders for UI wiring | Collector £400+£25/day; mid mower later |
| D22 | Exact authored coords for `homestead_01` landmarks | Sketch in WORLD_AND_SAVES + CONCEPT_LEAD §3C |

Update VISION when promoting proposals to locked rows. D19 is **art direction** (locked on PR #1); do not reuse that ID for proposals.
