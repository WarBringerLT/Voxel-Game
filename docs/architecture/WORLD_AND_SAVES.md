# Worlds, stock maps, and delta saves

Saves **never duplicate** the stock map.

## Stock map `homestead_01` (**LOCKED**)

Sole Stage 2 map.

### Default envelope (**LOCKED** proposed default)

| Axis | Default | Notes |
|---|---|---|
| Horizontal | **320 m × 320 m** playable | Midpoint of prior 256–384 m band; ~98 chunks/side at 3.25 m/chunk |
| Vertical band | **48 m** useful solids | Headroom for house + silo walls |
| Contents | House spawn, grass **field objective**, lawnmower pad, **bunker silo** | Art places props inside envelope |

Chunking: [STREAMING.md](STREAMING.md). Budget fit: [PERFORMANCE.md](PERFORMANCE.md) 10–24 GB WS / 6 GB VRAM.

### Field objective (save fields)

Persist in deltas / sim:

- `objective_grass_liters`  
- `dumped_objective_liters`  
- `silo_stored_liters`, `silo_capacity_liters`  
- `silo_reward_paid` (bool) — £3000 one-shot  

See [../gameplay/FARMING_SIM_LOOP.md](../gameplay/FARMING_SIM_LOOP.md).

## Save deltas

Edits, piles, vehicles (tank liters), economy, objective/silo flags — **not** stock bricks, settings, or airborne debris (force-settle).

Load: stock by id → stream → apply deltas.

Coop: host slot is truth.

## Related

[../ux/SAVES.md](../ux/SAVES.md) · [../multiplayer/ARCHITECTURE.md](../multiplayer/ARCHITECTURE.md)
