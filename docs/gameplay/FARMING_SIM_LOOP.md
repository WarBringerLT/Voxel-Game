# Farming sim loop

Core fantasy expanding from a tiny cut/gather/sell loop toward broader FS systems. Stages gate content; the loop itself stays recognizable.

## North-star loop

```
Cut → Gather → Sell → Buy / Upgrade → Return to field → (repeat, wider)
```

Early vehicle fantasy: **buy a tractor** as the first major unlock, then implements and fields.

## Stage 2 — Vertical slice loop

### Cut

- Starter tool (hand saw / clipper) removes `CUTTABLE` cubes in a small radius.
- Soft vegetation and “wild scrub” on the starter plot are the primary targets.
- Debris spawns per [PHYSICS.md](../architecture/PHYSICS.md).

### Gather

- Interact / gather key vacuums debris in a magnet radius into inventory stacks by `block_id`.
- Inventory capacity is limited; full inventory blocks gather (toast).

### Sell

- Walk/drive to a **Depot** volume on the starter map.
- Open depot UI: list gatherable stacks with `sell_price` > 0; confirm sell → currency++.

### Buy tractor

- Depot catalog offers **Basic Tractor** at a fixed price.
- On purchase: unlock flag + spawn tractor at pad; tutorial hint to mount.
- Without tractor, player can still cut/gather on foot (slower fantasy).

### Exit criteria tie-in

A new player completes one full cycle on the tutorial plot in one sitting (see Roadmap Stage 2).

## Stage 3 — Vehicles deepen the loop

- Tractor tows a **cutter** or **trailer**.
- Cutter mass-cuts scrub/crops; trailer hauls more inventory.
- Fuel as a soft constraint (buy at depot) — optional light touch in Stage 3, firm in Stage 4.

## Stage 4 — Economy and skills

- Multiple sell prices; demand can be flat initially.
- Skills: e.g. *Gathering*, *Machinery*, *Farming* — small numeric bonuses and unlocks.
- Buy catalog expands: better tools, fuel cans, first implement.

## Stage 5 — Fields, seasons, crops

Classic FS layering on the same loop:

| Step | Voxel expression |
|---|---|
| Prepare field | Replace ground cubes / soil state flags |
| Plant | Stamp seed / young crop model cubes |
| Grow | Season + time ticks swap growth-stage models |
| Harvest | Cut crop cubes → debris → gather → sell |

Seasons change sky/fog and growth multipliers first; full weather systems later.

## Systems map (what expands where)

| System | Stage | Depends on |
|---|---|---|
| Inventory + depot | 2 | Saves, menus |
| Tractor | 2 unlock / 3 feel | Physics vehicles |
| Implements | 3 | Mass-cut |
| Skills / prices | 4 | Depot |
| Fields / crops / seasons | 5 | Content pipeline, blocks |
| Multi-map / contracts | 6+ | Economy |

## Player guidance (light)

Stage 2 uses short objective toasts, not a heavy quest system:

1. Cut scrub
2. Gather cubes
3. Sell at depot
4. Buy tractor

## Non-goals for the loop doc

- Exact numeric balance (prices, XP curves) — placeholders in content tables until a balance pass
- Multiplayer markets
- Livestock (post Stage 5 park)

## Related

- Blocks & prices: [../content/BLOCKS.md](../content/BLOCKS.md)
- Menus: [../ux/MENUS_AND_FLOW.md](../ux/MENUS_AND_FLOW.md)
- Roadmap: [../ROADMAP.md](../ROADMAP.md)
