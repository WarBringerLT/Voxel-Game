# Physics architecture

Player, vehicles, cut debris, and **ground piles**. Design only.

## Principles

1. World bricks are static until edited; queries are grid traces / AABB sweeps against solid cubes.
2. **Debris leaves the world while flying** — never animate by per-frame world delete/write (video: ~70 syncs/cube × tens of thousands airborne).
3. **Bulk crop truth = ground piles** (**LOCKED**). Inventory / trailer carry is temporary secondary storage.
4. When counts explode: **GPU flight plans** and mass-land into piles — degrade fidelity, not frame time.
5. Prefer simple integrators until Stage 3 proves need for a heavier engine.

## Player (**LOCKED**: realistic scale)

| Property | Default |
|---|---|
| Collider | Capsule ≈ **0.35 m** radius, **1.7 m** height (~14 × 67 inch-cubes) |
| Move | Walk / sprint; grounded on cube support |
| Step | Auto-step 1 cube; jump half the standing height (0.85 m from 1.7 m) |
| Interact | Camera ray; reach ~5 m |

Swept capsule vs solids; no tunneling. Eye height realistic relative to tractor seats later.

**Walkable package:** [WP-P00](../WORK_PACKAGES.md) implements this player section first (gravity, walk/jump, FP camera) for the test map; vehicles and debris stay later (V*/P01+).

## Vehicles

### Starter tractor + mower head (Stage 2 starter — LOCKED, amended 2026-12-14)

- Grandpa's free **starter tractor** + **front mower head** (was: free lawnmower); see
  [../gameplay/STORY_AND_PROGRESSION.md](../gameplay/STORY_AND_PROGRESSION.md).
- Cut volume under the mower head; batch `CutQuery` per tick; surplus → piles or into **tank liters**.
- Capacity UI: **liters primary** (kg optional via Settings).

### Rake / collector attachment (Stage 2–3)

- Hitch/attach to the starter tractor; **cuts + collects** into shared/extended capacity.
- Dump interaction targets the **bunker silo** (flat concrete horizontal silo).

### Later machines (Stage 3+)

- Chassis: rigid body; wheel raycasts or box suspension vs height samples.
- Collision: swept OBB vs solid cubes; resolve least-penetration on grid axes.
- **Implement width cuts:** cut volume = implement AABB extruded along motion; batch once per tick.
- Hitch: logical attach; implement owns cut/collect volume.

Avoid per-cube tire collision. Large piles = height bump, not N contacts.

## Cutting

```
CutQuery {
  shape: Sphere | Capsule | Box,
  filter: flags (CUTTABLE),
  max_cubes: u32,
  cause: Tool | Implement,
}
```

1. Enumerate cuttable solids (cap `max_cubes`).  
2. **One** batched remove from bricks → dirty set.  
3. Spawn debris entities **or** GPU plans **or** mass-cut → piles.

## Debris — leave world, reinsert on rest

| Field | Notes |
|---|---|
| `block_id` | Material |
| `pos`, `vel` | World space (entity / particle) |
| `state` | Flying / Settling / Planned |
| `land_pile` | Target consolidation cell (optional) |

### Integration tiers

| Count | Mode |
|---|---|
| &lt; ~256 | CPU rigid; collide vs world (+ optional debris–debris) |
| ~256–4096 | CPU vs world only |
| ≥ **4096** (tunable) | **GPU-planned flight** — visual/ballistic params; no narrow-phase until land window |
| Field-scale (10⁵–10⁶+) | Mass path: few visuals + deferred **pile stamps** |

### Re-enter / piles

On rest (low vel + support) or mass-land:

1. Prefer **UpsertPile** at cell (same `block_id` stacks count) — consolidation reduces brick fragmentation.  
2. Else stamp solid cubes upward in a small column (FS-like heap).  
3. If blocked, search ±1–2 cells; last resort temporary carry capacity.

**Do not** keep “falling” as world voxels.

## Mass-cut surplus (**LOCKED**: piles)

When cut exceeds spawn budget:

1. Remove all cut solids from world (authoritative).  
2. Spawn only N visual debris / GPU plan samples.  
3. Remainder → **ground piles** near cut footprint (not full inventory credit).  
4. Inventory/trailer gather remains an explicit collect action with a tool/vehicle.

## Collect vs inventory

| Path | Role |
|---|---|
| Hand gather / vacuum | Small temporary carry to depot or trailer |
| Collect vehicle / header | Pulls **piles** into tank/trailer capacity |
| Sell | Depot converts carry/trailer contents to currency |

Piles left in field are valid mid-loop state (FS workflow).

## When **not** to simulate per-cube

- Shadow of every grass blade  
- Debris–debris in crowds  
- Airborne cubes as brick edits  
- Tire vs each soil cube (use height samples)  
- Deterministic bit-identical flight on GPU plans (visual-only OK)

## Determinism

Single-player: not bit-identical across GPUs early. **Save:** force-settle airborne → piles/deltas ([WORLD_AND_SAVES.md](WORLD_AND_SAVES.md)). Sim tick for vehicles/player should be stable; flight plans may be visual-only.

## Pitfalls checklist

| Pitfall | Symptom | Fix |
|---|---|---|
| World-synced falling | FPS collapse on cut | Leave-world debris |
| One entity per crop cube | 4M entities / 2 FPS | GPU plans + piles |
| Wide implement per-cube loop | Spikes each tick | Batched cut volume |
| Pile as millions of singles | Memory blow | Consolidated pile counts |
| Vehicle vs dense debris contacts | Hitch | Height bump / ignore light debris |

## Related

- [ENGINE.md](ENGINE.md) · [PERFORMANCE.md](PERFORMANCE.md) · [../gameplay/FARMING_SIM_LOOP.md](../gameplay/FARMING_SIM_LOOP.md)
