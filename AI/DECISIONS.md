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

Update VISION when adding rows.
