# Worlds, stock maps, and delta saves

Saves **never duplicate** the stock map.

## Stock map `homestead_01` (**LOCKED** name)

Sole Stage 2+ map until multi-map unlock.

### Default envelope (**UPDATED** — plots/shops pass)

| Axis | Default | Notes |
|---|---|---|
| Horizontal | **640 m × 640 m** playable | Was 320² — too small for ~33 irregular plots + roads + stores; ~4× area |
| Vertical band | **48 m** useful solids | Headroom for barns / silo |
| Contents | House, barns/sheds, asphalt + dirt roads, **~10/15/4–5/3** tier plots, bunker silo, vehicle store, attachment store, mechanic | [../gameplay/PLOTS.md](../gameplay/PLOTS.md), [../gameplay/SHOPS_AND_UPGRADES.md](../gameplay/SHOPS_AND_UPGRADES.md), [../art/ART_DIRECTION.md](../art/ART_DIRECTION.md) |

Chunking: [STREAMING.md](STREAMING.md). Budget: [PERFORMANCE.md](PERFORMANCE.md) — 640² raises streaming pressure; keep rim cold; 10–24 GB WS still the target via aggressive LOD + atlas map UI (not a second full-res world).

### Why not 320 m

Target sellable catalog ≈ **10 beginner + 15 mid + 4–5 large + 3 huge** plus campus/commercial footprints. At 320² those parcels collapse to toy strips or force dropping the shop yard. **640² (~41 ha)** is the new design default.

### Homestead layout sketch (meters, origin = map center, +Z north)

| Zone | Approx placement | Motif |
|---|---|---|
| Farm campus | SE quadrant | Cream house, brown barn, sheds, mower pad |
| Starter **field objective** | N of campus | A★ grass/gold; owned at start |
| Bunker silo | N edge of objective | Horizontal concrete bunker |
| Asphalt spine | W–E / N–S ladder | Links campus ↔ commercial yard |
| Dirt double-tracks | Into fields | Art-ref ruts; cut plot edges |
| Commercial yard | W / SW on asphalt | Vehicle store, attachment store, mechanic |
| Beginner plots | Near campus + dirt spurs | ~10 |
| Mid plots | Mid ring | ~15 |
| Large plots | Outer workable belt | ~4–5 |
| Huge plots | N / NW rim inward of haze skirt | ~3 |
| Tree / haze skirt | ≥40 m from edge | No buyable critical POIs |

Exact polygons via WP-C02 + [../art/MAP_IMAGE_GEN_PROMPT.md](../art/MAP_IMAGE_GEN_PROMPT.md) layout refs.

### Field objective (save fields)

- `objective_grass_liters`  
- `dumped_objective_liters`  
- `silo_stored_liters`, `silo_capacity_liters`  
- `silo_reward_paid`  
- Per-plot ownership flags (deltas only — boundaries stay stock)

See [../gameplay/FARMING_SIM_LOOP.md](../gameplay/FARMING_SIM_LOOP.md) · [../gameplay/PLOTS.md](../gameplay/PLOTS.md).

## Save deltas

Edits, piles, vehicles (tank liters, upgrades), economy, plot ownership, objective/silo flags — **not** stock bricks, plot polygons, settings, or airborne debris (force-settle).

Load: stock by id → stream → apply deltas.

Coop: host slot is truth.

## Related

[../ux/SAVES.md](../ux/SAVES.md) · [../ux/MAP_UI.md](../ux/MAP_UI.md) · [../multiplayer/ARCHITECTURE.md](../multiplayer/ARCHITECTURE.md)
