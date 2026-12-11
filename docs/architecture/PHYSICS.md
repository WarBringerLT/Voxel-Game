# Physics architecture

How the player, vehicles, and cut debris interact with the cube world. Design only.

## Principles

1. **World bricks are static** until edited; queries are grid traces / AABB sweeps against solid cubes.
2. **Debris is temporary entity state**; settled cubes re-enter bricks.
3. Prefer **simple integrators** (semi-implicit Euler) over a full general-purpose engine until Stage 3 proves need.
4. When cut counts explode, **degrade fidelity**, do not degrade frame time: GPU-planned flight, then mass-cut fallback.

## Player

| Property | Stage 1–2 default |
|---|---|
| Collider | Capsule (radius ~0.35 m ≈ 14 cubes, height ~1.7 m) — **Open question:** tune to inch-cube feel |
| Move | Walk / sprint on ground normal from cube support |
| Step | Auto-step 1 cube; jump clears ~1.2 m |
| Interact | Ray from camera; reach ~5 m; primary = cut/gather per tool |

Grounding: sample solid cubes under capsule feet; snap without tunneling using swept AABB along velocity.

## Vehicles (Stage 3)

- Tractor = rigid body with wheel raycasts or box suspension stubs against height samples.
- Collision vs world: swept OBB vs solid cubes; reject penetration by axis of least penetration on grid.
- Power take-off / hitch: logical attach point; implement has its own cut volume.

No soft-body tires early.

## Cutting

A cut request:

```
CutQuery {
  shape: Sphere | Capsule | Box,   // in world cubes
  filter: flags (CUTTABLE),
  max_cubes: u32,
  cause: Tool | Implement,
}
```

Pipeline:

1. Enumerate solid cuttable cubes in shape (cap `max_cubes`).
2. Remove from world bricks (batch dirty).
3. Spawn debris entities **or** enter mass-cut path.

## Debris entities

Per cube (or merged chunk of same `block_id`):

| Field | Notes |
|---|---|
| `block_id` | Material |
| `pos`, `vel`, `ang` | World space |
| `mass_g` | From block table |
| `state` | Flying / Sliding / Settling |
| `age` | For despawn / gather magnet |

### Integration tiers

| Debris count | Mode |
|---|---|
| &lt; ~256 | CPU rigid cubes, collide vs world + simple cube–cube |
| ~256–crowd threshold | CPU integrate, collide vs world only (skip debris–debris) |
| ≥ crowd threshold (default **4096**, tunable) | **GPU-planned flight**: compute shader assigns ballistic / noise trajectories; no narrow-phase until settle window |

### Re-enter the world

When `vel` low and supported by solid (or timer), **stamp** `block_id` into the cube cell:

- If cell empty (air) → write block, kill entity.
- If cell occupied → try neighbour within 1 cube; else add to inventory overflow / despawn with logged loss (debug).

Gather tool: magnet radius converts flying/settling debris to inventory without stamping.

## Mass-cut fallback

When `CutQuery` would exceed `max_cubes` or crowd threshold mid-frame:

1. Still remove cubes from world (authoritative).
2. Do **not** spawn one entity per cube.
3. Spawn **N representative debris** (shader particles or pooled entities) with randomised velocities.
4. Award gather credit / inventory for the remainder immediately **or** drop as “loose pile” stamped into nearby air (gameplay choice — default: **inventory credit for soft crops**, stamped pile for soil/stone).

**Open question:** inventory credit vs stamped pile for soil — see PR questions.

## Vehicles hitting debris

- Light debris: impulse and continue.
- Large piles: treat as rough height bump; do not simulate thousands of contacts.

## Determinism

Single-player: not required bit-identical across platforms early. Saves store settled world + entity lists; do not store every particle if GPU-planned — store seed + counts if mid-flight on save (Stage 2 may force-settle all debris on save for simplicity).

**Stage 2 save rule (recommended):** force-settle or convert debris to inventory on save to keep the format small.

## Related

- Engine entity vs world: [ENGINE.md](ENGINE.md)
- Mass / sell fields: [DATA.md](DATA.md)
- Gameplay gather/sell: [../gameplay/FARMING_SIM_LOOP.md](../gameplay/FARMING_SIM_LOOP.md)
