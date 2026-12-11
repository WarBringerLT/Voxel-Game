# Worlds, stock maps, and delta saves

Saves **never duplicate** the stock map.

## Stock map `homestead_01` (**LOCKED** name)

Sole Stage 2+ map until multi-map unlock.

### Default envelope (**LOCKED** — map-v1 pass)

| Axis | Default | Notes |
|---|---|---|
| Horizontal | **1280 m × 1280 m** playable | **2×** prior 640²; matches owner map-v1 scale |
| Vertical band | **64 m** useful solids | Headroom for gentle hills + silo tanks |
| Layout ref | [../art/refs/07-homestead-map-v1.png](../art/refs/07-homestead-map-v1.png) | **Primary** authorship image |

### Why 1280 m

640² still made the SE starter campus feel oversized vs the intended field catalog and collection hubs. Owner iteration: map ~**2× larger**; house/barn read small; dense asphalt + peripheral silos need space. **1280² (~164 ha)** is the design default.

### Contents (from map-v1 + locks)

| Element | Spec |
|---|---|
| Starter campus (SE) | Cream house + **one** barn; **no** extra campus sheds; compact |
| Commercial yard (SW) | Vehicle / attachment / mechanic on asphalt |
| Roads | **Dense asphalt** network; dirt secondary only |
| Plots | ~10 beginner / ~15 mid / ~4–5 large / ~3 huge; irregular; **no fences** |
| Sheds | Some mid + **all** large plots (included in purchase) |
| Collection points | Grass/bunker silos, wheat, beetroots, other — asphalt access |
| Terrain | Smooth hills/dips; flat starter fields; no cliffs/holes |
| Rim | Forest belt; ≥40 m soft skirt |

Detail: [../gameplay/PLOTS.md](../gameplay/PLOTS.md) · [../gameplay/SHOPS_AND_UPGRADES.md](../gameplay/SHOPS_AND_UPGRADES.md) · [../ux/MAP_UI.md](../ux/MAP_UI.md).

Chunking: [STREAMING.md](STREAMING.md). Perf: [PERFORMANCE.md](PERFORMANCE.md) — 1280² is streaming-heavy; atlas map UI; aggressive LOD; keep 10–24 GB WS target.

### Field objective / economy save fields

- `objective_grass_liters`, `dumped_objective_liters`  
- `silo_stored_liters`, `silo_capacity_liters`, `silo_reward_paid`  
- Per-plot ownership + `includes_shed` already in stock  
- Collection-point fill meters (Stage 3+)

## Save deltas

Edits, piles, vehicles (stats/upgrades), economy, plot ownership — **not** stock bricks, plot polygons, shed meshes, atlas, or airborne debris.

## Related

[../ux/SAVES.md](../ux/SAVES.md) · [../art/MAP_IMAGE_GEN_PROMPT.md](../art/MAP_IMAGE_GEN_PROMPT.md) · [../multiplayer/ARCHITECTURE.md](../multiplayer/ARCHITECTURE.md)
