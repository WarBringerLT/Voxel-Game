# Worlds, stock maps, and delta saves

Saves **never duplicate** the stock map.

## Stock map `homestead_01` (**LOCKED**)

Sole Stage 2 map.

### Default envelope (**LOCKED** proposed default)

| Axis | Default | Notes |
|---|---|---|
| Horizontal | **320 m × 320 m** playable | Midpoint of prior 256–384 m band; ~98 chunks/side at 3.25 m/chunk |
| Vertical band | **48 m** useful solids | Headroom for house + silo walls |
| Contents | House + barn, grass/gold **field objective**, lawnmower pad, **bunker silo**, dirt tracks | Art direction: [../art/ART_DIRECTION.md](../art/ART_DIRECTION.md) |

Chunking: [STREAMING.md](STREAMING.md). Budget fit: [PERFORMANCE.md](PERFORMANCE.md) 10–24 GB WS / 6 GB VRAM.

### Homestead layout sketch (art-aligned, meters, origin = map center, +Z north)

| Landmark | Approx placement | Motif |
|---|---|---|
| Farmhouse (cream + red roof) | near spawn, SE of field | Player home |
| Barn (brown + red roof) | adjacent west of house | Landmark / storage read |
| Dirt double-track | N–S then toward silo | Tractor path |
| Dense gold/grass **field objective** | center-north strip | A★ mow target |
| Bunker silo | north edge of field | Dump + visual fill |
| Lawnmower pad | by house | Free starter vehicle |
| Meadow + wildflowers | south/west of track | Accent greens + red/blue flowers |
| Pumpkin / dark soil patch | SE corner optional Stage 5 | Orange pops |
| Birch / tall trees | field borders | Vertical landmarks + long shadows |
| Gentle hills | map rim | Haze catches valleys |

Exact authored coords TBD in WP-C02; keep readable from aerial + tractor third-person (refs 01, 04, 05).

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
