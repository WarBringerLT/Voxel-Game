# Stage 1 — Engine vertical slice

**Status:** Implementation contract for Stage 1.  
**Handoff brief for agents:** [../AI/STAGE1_ASTAR_HANDOFF.md](../AI/STAGE1_ASTAR_HANDOFF.md).  
**Roadmap:** [ROADMAP.md](ROADMAP.md). **Packages:** [WORK_PACKAGES.md](WORK_PACKAGES.md) WP-E*, WP-S01, WP-C01–C02, WP-U01.

Stage 1 builds the **Rust + wgpu** cube engine far enough that Stage 2 can implement **A★** (mow → collect → sell) without rewriting foundation.

---

## Goal

Ship a runnable game/engine binary that:

1. Creates a wgpu surface on the **NVIDIA** path.  
2. Stores / edits **8³** bricks (palette + occupancy).  
3. Renders via **primary ray march** with skips + **LOD**.  
4. Supports **leave-world** debris entities (no per-frame brick rewrite storms).  
5. Defaults to **cascade** shadows.  
6. Loads stock id **`homestead_01`** (fixture OK if partial residency).  
7. Shows debug HUD (ray steps, dirty bricks, upload MB).  
8. Meets or documents **3060** perf targets (WP-E11).

---

## Walkable test build (first playable — before full Stage 1 exit)

Owner milestone: window + small voxel map + gravity/collision player + ray-marched view + F3 metrics overlay.

Packages: **E02, E04, E05-min, E06, P00, C06, E12, I01** — see [WORK_PACKAGES.md](WORK_PACKAGES.md) "Walkable test build".

This is intentionally **earlier** than LOD/cascades/debris/`homestead_01`/E11. Do not block walkable on S01, C02, U01, E07–E10.

## Non-goals (Stage 1)

- Full A★ economy (sell economy, shop, leases) — Stage 2 *(was "£3000"; amended 2026-12-14 — [gameplay/STORY_AND_PROGRESSION.md](gameplay/STORY_AND_PROGRESSION.md))*  
- Plot purchase / full map `M` polish — Stage 3  
- Fertilize / lime / ferment / multi-crop — Stage 5+  
- Multiplayer join as exit requirement (N* may parallel)  
- Shipping-density carpet foliage everywhere (raise in Stage 2 with piles-first cuts)  
- Bevy/Unity/Unreal product stack  

---

## Technical locks (must honor)

| Lock | Doc |
|---|---|
| Brick **8³** | DATA, ENGINE |
| Inch-scale cubes | PHYSICS / VISION |
| Cost = ray steps + GPU sync | PERFORMANCE |
| Cascades default | PERFORMANCE, SETTINGS |
| Leave-world debris | PHYSICS, PERFORMANCE |
| Map **1280×1280 m** | WORLD_AND_SAVES |
| Layout ref map-v1 | `art/refs/07-homestead-map-v1.png` |
| Golden-hour bias settings | SETTINGS, ART_DIRECTION |
| English UI | SETTINGS |

---

## Work package spine

```
E01 → E02 ∥ E04 ∥ E12 → E05-min + E06 + P00 + C06 → I01   ← walkable
         ↘ E03, S01, E05-full, E07–E10, C02, U01 → E11   ← Stage 1 exit
C01 ∥ E01 (done)
```

### Exit gate — WP-E11

Ref HW (3060 6GB + 5600H), default preset, 1080p:

| Check | Pass |
|---|---|
| Fly cam + LOD + cascades on fixture | Visual |
| HUD ray steps / dirty / upload | Present |
| FPS | ≥60 typical farm view **or** written budget gap filed |
| `cargo build --release` + Windows `build_release.bat` | Green |

---

## Fixture minimum (WP-C02)

Author toward A★ even if gameplay is inert:

- SE compact house + one barn  
- Flat field objective + bunker silo  
- Mower pad placeholder  
- Height: flat near starter; gentle hills farther  
- May omit full 1280² density; **must not** change stock envelope contract  

Streaming: Stage 1 may keep a **warm window** around campus; stub S01 hysteresis.

---

## Bridge to A★ (Stage 2)

Once E11 + U01 + C02 pass, gameplay lane implements FARMING_SIM_LOOP:

G01 spawn → G02 cut leave-world → G03 piles/liters → G04 silo fill + sell economy → G05 collector stub → G06 acceptance → U03 delta saves.

Physics P01–P03 and vehicles V01 parallel as documented.

---

## Related

[architecture/ENGINE.md](architecture/ENGINE.md) · [architecture/PERFORMANCE.md](architecture/PERFORMANCE.md) · [gameplay/FARMING_SIM_LOOP.md](gameplay/FARMING_SIM_LOOP.md) · [art/ART_DIRECTION.md](art/ART_DIRECTION.md)
