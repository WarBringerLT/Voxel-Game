# Roadmap

Spine: **A★ grass → collector → sell per litre (£250 first-delivery bonus)**, then **map/plots awareness**, lease/buy machines, plot purchases, config upgrades, then bounded arable FS chains. Story + quest chain: [gameplay/STORY_AND_PROGRESSION.md](gameplay/STORY_AND_PROGRESSION.md).

```
Stage 0   Docs (locks, research, Windows scripts, AI/, art, plots/map/shops)
Stage 1   Engine vertical slice (Rust/wgpu, 3060 budgets)
Stage 2   A★ SP + silo visual fill + sell economy + £250 first-delivery bonus + delta saves + minimap stub + scenery shells
Stage 2b  Multiplayer ≤4 (TCP :43933) — overlap late Stage 2
Stage 3   Full map M + plot buy + vehicle/attachment stores (lease-first)
Stage 4   Mechanic config upgrades; buy vs lease clarity; fuel cost; skills light
Stage 5   First arable slice (cultivate/sow/… carefully) = story chapter 2, quest-driven
Stage 6   Polish; optional FoW setting; mesh upgrade tiers; ferment/compact
```

## Locked decisions

See [VISION.md](VISION.md). Includes **1280×1280 m** `homestead_01` (map-v1), minimap + **`M`**, plot tiers, shops/mechanic config upgrades.

## Remaining opens

1. Exact plot polygons / POI coords (image-gen prompts in [art/MAP_IMAGE_GEN_PROMPT.md](art/MAP_IMAGE_GEN_PROMPT.md)).  
2. ~~Silo fill after £3000~~ — moot: sell economy keeps the fill as a progress prop (2026-12-14).  
3. Balance pass on £/m² and lease fees (lease **model** locked: 20% + 1.5%/day — [gameplay/STORY_AND_PROGRESSION.md](gameplay/STORY_AND_PROGRESSION.md)).

---

## Stage 0 — Docs

Contracts, research, Windows bats, `AI/`, art direction, plots / map UI / shops. **Landed on `main`.**

## Stage 1 — Engine

Rust+wgpu; 8³; march; skips; LOD; cascade shadows; leave-world debris; profiling on 3060; streaming fit for **1280²**.  
Contract: [STAGE1_VERTICAL_SLICE.md](STAGE1_VERTICAL_SLICE.md) · Agent brief: [../AI/STAGE1_ASTAR_HANDOFF.md](../AI/STAGE1_ASTAR_HANDOFF.md).

## Stage 2 — A★ single-player

`homestead_01` scenery (roads, barns, store shells OK); starter tractor + mower head; piles/liters; bunker silo visual fill; field objective; **sell economy + £250 first-delivery bonus**; settings; delta saves; **minimap on**. Quest chain: [gameplay/STORY_AND_PROGRESSION.md](gameplay/STORY_AND_PROGRESSION.md).

## Stage 2b — Multiplayer

TCP-only Python server :43933; host-auth; shared wallet/objective/plot ownership.

## Stage 3 — Map, plots, stores

**Full map `M`**; purchasable irregular plots; vehicle + attachment stores; lease flow; dirt/asphalt navigation.

## Stage 4 — Upgrades / economy

Mechanic **config-only** upgrades (speed, torque, fuel capacity, efficiency); buy vs lease clarity; light skills.

## Stage 5 — First arable FS slice

Cultivate → sow → harvest for **one** crop on owned plots. Lime / heavy fertilize / ferment still optional.

## Stage 6 — Polish

Auto-quality, audio licenses, map detail, optional FoW, MP robustness, optional bunker compact/ferment, mesh-visible upgrades.

## Explicit deferrals

Fertilize/lime/ferment not in Stage 2. FoW off until optional. Upgrade meshes deferred.

[WORK_PACKAGES.md](WORK_PACKAGES.md) · [research/](research/) · [gameplay/PLOTS.md](gameplay/PLOTS.md) · [ux/MAP_UI.md](ux/MAP_UI.md)
