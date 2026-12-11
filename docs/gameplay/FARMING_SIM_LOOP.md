# Farming sim loop

Long-term: FS-like field care and many machines. **Near-term: A★ lawnmower loop only** — do not rabbit-hole into cultivate/fertilize/limestone until A★ is solid.

## A★ onboarding loop (**LOCKED**)

```
New Game on homestead_01
  → spawn at HOUSE beside a decent GRASS FIELD
  → free low-tier slow DRIVABLE LAWNMOWER
  → cut grass (debris leave-world → piles / into mower capacity)
  → unlock / attach RAKE-COLLECTOR (cuts + collects into capacity)
  → dump at BUNKER SILO (flat concrete horizontal silo)
  → earn currency → buy next machine
```

| Element | Spec |
|---|---|
| Spawn | By **house**; visible grass field |
| Starter vehicle | Free **lawnmower** — slow, low tier, drivable |
| Collect progression | **Rake/collector attachment** — cut+collect into tank |
| Capacity UI | **Liters primary**; optional kg conversion in Settings |
| Dump target | **Bunker silo** — flat concrete horizontal silo (use this name in UI/docs) |
| Bulk truth | Ground **piles** when not in tank; inventory secondary |
| Deferred | Tractor fleets, cultivate, fertilize, limestone, headers, etc. |

### Stage 2 exit fantasy

Player mows grass near the house, fills liters (or leaves piles), dumps at the **bunker silo**, sees currency rise, and understands the next unlock is a better machine — without needing a full FS prep chain.

### Coop note

Up to 4 players share the same A★ field; default **one lawnmower per player** cloned from starter template ([../multiplayer/ARCHITECTURE.md](../multiplayer/ARCHITECTURE.md)).

## What A★ excludes (parked)

Cultivate / plow chains, fertilize, limestone, slurry, livestock, NPC contracts, multi-map — park until WP-G06-class acceptance.

## Stage map

| Stage | Focus |
|---|---|
| 2 | House, field, lawnmower, piles, bunker silo dump, delta save |
| 3 | Rake/collector feel, better handling, streaming around vehicles |
| 4 | Economy/skills on A★ |
| 5 | First FS depth slice (one crop) — still not full prep chain |
| 6 | Polish |

## Related

- [PHYSICS.md](../architecture/PHYSICS.md) · [../ROADMAP.md](../ROADMAP.md) · [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md)
