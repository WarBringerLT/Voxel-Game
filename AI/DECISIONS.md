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
| D14 | `homestead_01` default envelope **1280×1280 m** (map-v1; was 640² / 320²) | WORLD_AND_SAVES, VISION |
| D15 | Lease equipment early, purchase later (FS-like) | FARMING_SIM_LOOP, ROADMAP |
| D16 | MP framing magic `VXMP`, LE, zstd bulk, chunked delta sync + BLAKE3 | PACKET_DESIGN, PROTOCOL |
| D17 | Session crypto: X25519 ECDH + ChaCha20-Poly1305 + seq replay; **≠ login auth** | SECURITY |
| D18 | v1 **server-mediated** keys (relay can read); host still world authority | SECURITY, ARCHITECTURE |
| D19 | Art direction: golden-hour dense pastoral voxels (refs in `docs/art/refs/`) | ART_DIRECTION, VISION |
| D23 | Minimap + full map on `M`; fog-of-war **off** v1 | MAP_UI, VISION |
| D24 | Purchasable irregular plots; price size × rectangularity; tiers ~10/15/4–5/3 | PLOTS, VISION |
| D25 | Vehicle + attachment stores + mechanic; config-only upgrades (no mesh v1) | SHOPS_AND_UPGRADES, VISION |
| D26 | Primary layout `07-homestead-map-v1.png`; hills/dips; collection hubs; no fence/label/vehicle/legend on map art | ART_DIRECTION, MAP_UI, PLOTS |
| D27 | Usernames unique per server: a colliding join is refused (`HelloReject` 7 `USERNAME_TAKEN`) and the client prompts a rename with only **Disconnect** / **Change & Connect** | `docs/multiplayer/PACKET_DESIGN.md`, `docs/multiplayer/UX.md` |

**D27, owner's words (2026-12-11):** "Usernames if they collide on the server reject the join and prompt the client to rename as that name in this server is already taken and "Disconnect" or "Change & Connect" will be the only available buttons that will attempt reconnect with the new username".

Readings the owner did not spell out: names compare **without letter case** (`Bob` = `bob`; owner told, no objection recorded yet); the accepted new name **replaces the saved username** (not yet confirmed by owner).

### Proposed (awaiting owner ack — see CONCEPT_LEAD.md)

| ID | Proposal | Default in lead |
|---|---|---|
| D20 | Keep silo visual fill after £3000 | **Keep** (trophy / capacity) |
| D21 | Lease fee / plot £/m² placeholders for UI wiring | Collector £400+£25/day; see PLOTS rates |
| D22 | Exact authored polygons for plots/POIs on **1280²** (trace map-v1) | WORLD_AND_SAVES + refs/07 |

Update VISION when promoting proposals to locked rows.
