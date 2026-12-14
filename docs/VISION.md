# Vision

## What it is

**Voxel-Game** is a broad **farming simulator** on a **custom cube-first** voxel engine (**Rust + wgpu**) — inch cubes, **8³** bricks, LOD rings, leave-world debris, ground piles, and an **A★ mow → collect → sell** onboarding loop (story + quests: [gameplay/STORY_AND_PROGRESSION.md](gameplay/STORY_AND_PROGRESSION.md)). Solid **single-player**; up to **4-player coop** (TCP).

**Look:** golden-hour pastoral voxels — saturated gold crops, lush greens, red tractor/roofs, cream house + brown barn, dense cuttable foliage, long shadows, warm volumetric haze — see [art/ART_DIRECTION.md](art/ART_DIRECTION.md).

## A★ fantasy (**LOCKED** — amended 2026-12-14)

House + grandpa's two grass fields → starter **tractor** + **mower head** → mow → **grass collector + trailer** (lease) → **sell per litre** at the depot (visual silo fill; one-time **first-delivery bonus £250**) → full arable chain (plough → sow → fertilize → **harvest**) → sell wheat → expand: buy **plots**, shop machines, config upgrades. Story, quest chain and economy: [gameplay/STORY_AND_PROGRESSION.md](gameplay/STORY_AND_PROGRESSION.md). *(Was: free lawnmower → rake/collector → bunker silo → one-shot £3000 at ≥80%.)*

## Locked decisions (Stage 0+)

| # | Decision | Status |
|---|---|---|
| 1 | Brick **8³** | **LOCKED** |
| 2 | UI **English** | **LOCKED** |
| 3 | Mass-cut → **ground piles** | **LOCKED** |
| 4 | In-process splash; threads; NVIDIA settings | **LOCKED** |
| 5 | Realistic player scale | **LOCKED** |
| 6 | Stack **Rust + wgpu** | **LOCKED** |
| 7 | Ref HW **RTX 3060 6GB + 5600H**; RAM WS **10–24 GB** | **LOCKED** |
| 8 | A★ mow → collect → **sell per litre**; starter tractor + mower head; liters | **LOCKED** (amended 2026-12-14; was free lawnmower / rake / bunker silo) |
| 9 | One map **`homestead_01`** | **LOCKED** |
| 10 | Shadows: **cascades** default | **LOCKED** |
| 11 | MP ≤4 host-auth, Python **:43933**, no auth | **LOCKED** |
| 12 | Silo/depot: **visual fill**; **sell economy** (per litre) + one-time first-delivery bonus **£250** | **LOCKED** (amended 2026-12-14; was £3000 once at ≥80% field objective) |
| 13 | Networking: **TCP only** | **LOCKED** |
| 14 | `homestead_01` default envelope **1280 m × 1280 m** playable | **LOCKED** (map-v1 ~2× prior 640²) |
| 15 | MP session crypto: **X25519 + ChaCha20-Poly1305** + seq replay; framing **VXMP**/zstd/BLAKE3 chunk sync | **LOCKED** (≠ login auth) |
| 16 | Art direction: golden-hour haze, dense inch foliage, house+barn+red tractor, gold/green/red palette | **LOCKED** — [art/ART_DIRECTION.md](art/ART_DIRECTION.md) |
| 17 | Realtime **minimap** + full map on **`M`**; FoW **off** in v1 | **LOCKED** — [ux/MAP_UI.md](ux/MAP_UI.md) |
| 18 | Purchasable irregular **plots**; price by **size × rectangularity**; tiers ~10/15/4–5/3; no fences; sheds on some mid + all large | **LOCKED** — [gameplay/PLOTS.md](gameplay/PLOTS.md) |
| 19 | Vehicle store + attachment store + mechanic; **config-only** under-hood upgrades (no mesh change v1) | **LOCKED** — [gameplay/SHOPS_AND_UPGRADES.md](gameplay/SHOPS_AND_UPGRADES.md) |
| 20 | Layout primary ref **07-homestead-map-v1.png**; hills/dips; collection hubs; map art: no labels/vehicles/legend | **LOCKED** — ART_DIRECTION, MAP_UI |
| 21 | Story & progression: grandpa-handover quest chain (Ch 0–2 scripted, Ch 3+ open sandbox); lease = **20% upfront + 1.5%/game-day**; starter fields **~0.2 ha**; **combine harvester**; realistic fuel (30/40-min tank); shared coop quest state | **LOCKED** (2026-12-14) — [gameplay/STORY_AND_PROGRESSION.md](gameplay/STORY_AND_PROGRESSION.md) |

## Remaining true opens

1. Exact polygon authorship (trace map-v1).  
2. ~~Keep silo visual fill after £3000 vs reset~~ — moot: sell economy keeps the fill as a progress prop (2026-12-14).  
3. Lease fee / plot rate placeholders → balance pass (lease **model** locked: 20% + 1.5%/day; numbers still placeholders).  
4. Optional later: TOFU host key pin / blind relay (not v1).  
5. Stage 2 field look: green scrub vs early gold wheat carpet (art open).  
6. Whether unowned-plot cutting is allowed (PLOTS default: yes, no ownership claim).

## Pillars

Cubes + piles truth · A★ first · **golden-hour dense foliage look** · plots/shops progression · 3060 perf by ray steps · stock+delta saves · agent packages + `AI/` cache · TCP coop.

## Non-goals (early)

Full FS ferment/lime chains in Stage 2 · auth/matchmaking · UDP · multi-map · separate launcher · fog-of-war · mesh-changing upgrades in v1.

## Related

[ROADMAP.md](ROADMAP.md) · [art/ART_DIRECTION.md](art/ART_DIRECTION.md) · [gameplay/FARMING_SIM_LOOP.md](gameplay/FARMING_SIM_LOOP.md) · [gameplay/PLOTS.md](gameplay/PLOTS.md) · [ux/MAP_UI.md](ux/MAP_UI.md) · [../AI/](../AI/)
