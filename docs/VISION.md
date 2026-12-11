# Vision

## What it is

**Voxel-Game** is a broad **farming simulator** on a **custom cube-first** voxel engine (**Rust + wgpu**) — inch cubes, **8³** bricks, LOD rings, leave-world debris, ground piles, and an **A★ lawnmower → bunker silo** onboarding loop. Solid **single-player**; up to **4-player coop** (TCP).

## A★ fantasy (**LOCKED**)

House + grass field → free **lawnmower** → **rake/collector** → dump **bunker silo** (visual fill) → at **≥80%** of field objective dumped, one-shot **£3000** start money → lease better kit → own later.

## Locked decisions (Stage 0)

| # | Decision | Status |
|---|---|---|
| 1 | Brick **8³** | **LOCKED** |
| 2 | UI **English** | **LOCKED** |
| 3 | Mass-cut → **ground piles** | **LOCKED** |
| 4 | In-process splash; threads; NVIDIA settings | **LOCKED** |
| 5 | Realistic player scale | **LOCKED** |
| 6 | Stack **Rust + wgpu** | **LOCKED** |
| 7 | Ref HW **RTX 3060 6GB + 5600H**; RAM WS **10–24 GB** | **LOCKED** |
| 8 | A★ lawnmower / rake / bunker silo / liters | **LOCKED** |
| 9 | One map **`homestead_01`** | **LOCKED** |
| 10 | Shadows: **cascades** default | **LOCKED** |
| 11 | MP ≤4 host-auth, Python **:43933**, no auth | **LOCKED** |
| 12 | Silo: **visual fill**; **£3000 once** at **≥80%** field objective dumped | **LOCKED** |
| 13 | Networking: **TCP only** | **LOCKED** |
| 14 | `homestead_01` default envelope **320 m × 320 m** playable | **LOCKED** (art may place within) |
| 15 | MP session crypto: **X25519 + ChaCha20-Poly1305** + seq replay; framing **VXMP**/zstd/BLAKE3 chunk sync | **LOCKED** (≠ login auth) |

## Remaining true opens

1. Art layout of house / field / silo inside the 320 m envelope.  
2. Keep silo visual fill after £3000 vs reset (default keep).  
3. Lease fee placeholder values.  
4. Optional later: TOFU host key pin / blind relay (not v1).

## Pillars

Cubes + piles truth · A★ first · 3060 perf by ray steps · stock+delta saves · agent packages + `AI/` cache · TCP coop.

## Non-goals (early)

Full FS ferment/lime chains in Stage 2 · auth/matchmaking · UDP · multi-map · separate launcher.

## Related

[ROADMAP.md](ROADMAP.md) · [gameplay/FARMING_SIM_LOOP.md](gameplay/FARMING_SIM_LOOP.md) · [research/](research/) · [../AI/](../AI/)
