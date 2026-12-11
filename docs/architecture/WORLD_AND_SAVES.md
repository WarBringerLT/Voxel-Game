# Worlds, stock maps, and delta saves

Saves **never duplicate** the stock map. They reference `stock_map_id` and store **deltas only**.

## One stock map for now (**LOCKED**)

| Id | Role |
|---|---|
| `homestead_01` | Sole playable stock map at Stage 2 |

Multi-map / multi-agent map packs come later. `blank_farm` is **not** required for Stage 2.

### Size envelope (`homestead_01`)

| Axis | Envelope | Intent |
|---|---|---|
| Horizontal | **≈ 256–384 m** playable square (big-but-not-huge) | House + grass field + bunker silo + room to explore later detail |
| Vertical band | **≈ 32–64 m** useful solids | Inch cubes; streaming Y as needed |
| Chunking | STREAMING.md (16³ bricks / chunk) | Residencies around player/vehicles |

Exact authored bounds TBD (open art question) but **must stay inside this envelope** so 3060 + 10–24 GB working set remain feasible.

Contents (design): **house** spawn, **decent grass field**, free **lawnmower** pad, **bunker silo** (flat concrete horizontal silo), depot/currency sink as needed (silo dump may be the sink).

## Stock package layout (future)

`assets/maps/homestead_01/` — immutable chunks + `map.toml` (`stock_map_id`, spawn, silo AABB, content_version).

## Save deltas

| In save | Not in save |
|---|---|
| Edits, piles, grown/destroyed voxels | Stock bricks |
| Player, vehicles, **capacity liters** | Airborne debris (force-settle) |
| Economy / unlocks | User settings |
| Coop: host save is truth | Peer-only cosmetics |

Load: stock by id → stream chunks → apply deltas ([STREAMING.md](STREAMING.md)).

### Coop

Host save slot holds shared deltas. Peers do not write the canonical slot unless host transfers (out of scope v1).

## Force-settle on save

Airborne → piles / capacity per PHYSICS; then serialize deltas.

## Versioning

`format_version`, `content_version`, `stock_map_content_version` — refuse unknown future versions; migrate forward only.

## Related

- [../ux/SAVES.md](../ux/SAVES.md) · [../gameplay/FARMING_SIM_LOOP.md](../gameplay/FARMING_SIM_LOOP.md) · [../multiplayer/ARCHITECTURE.md](../multiplayer/ARCHITECTURE.md)
