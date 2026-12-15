# Farming sim loop

Long-term: FS-like field care and many machines. **Near-term: A★ mow → collect → sell** (quest-driven; see [STORY_AND_PROGRESSION.md](STORY_AND_PROGRESSION.md)).

## A★ onboarding (**LOCKED** — amended 2026-12-14)

```
New Game on homestead_01
  → alpha welcome modal (once) → grandpa's handover
  → spawn at HOUSE beside grandpa's two GRASS FIELDS (~0.2 ha each)
  → starter TRACTOR + MOWER HEAD parked outside the barn (free)
  → mow field 1 (practice) then field 2 — quest completes at ≥95% cut
  → return the mower head to the barn
  → lease GRASS COLLECTOR + GRASS TRAILER at the attachment store
  → mow + collect into the hopper, empty into the trailer
  → haul to the SILO/DEPOT → dump → SELL PER LITRE (+ £250 first-delivery bonus)
  → grind ~4–6 trailer loads → wheat chapter: plough → sow → fertilize → harvest → sell
  → later: lease better kit → buy plots → shops → config upgrades
```

| Element | Spec |
|---|---|
| Spawn | House + visible grass **field objective** parcel (two ~0.2 ha fields) |
| Starter | Free **starter tractor + front mower head** (grandpa's) |
| Collect | **Grass collector + grass trailer** — cut+collect into tank (**liters** UI) |
| Dump | **Bunker silo / depot** |
| Fill UX | **Visual fill level** on/in the silo (0–100% of silo display capacity) |
| Reward | **Sell economy**: pay per litre at the depot; one-time **first-delivery bonus £250** on the first sale |
| Economy path | Prefer **lease** mid-tier equipment early; **purchase** later |
| Deferred | Full ferment/compact/blanket; lime. Plough/sow/fertilize/harvest run as **quest-driven chapter 2** ([STORY_AND_PROGRESSION.md](STORY_AND_PROGRESSION.md)) |

## Field objective & selling (**LOCKED** — amended 2026-12-14)

### Tracking

- Map authors a **field objective** region (AABB / parcel id) with `objective_grass_liters` = estimated cuttable grass volume in **liters** (or cube-equivalent converted to liters).  
- Sim tracks `dumped_objective_liters` — only material originating from that field (or all grass dumped during tutorial — **default: any grass liters dumped to silo count toward the objective** for Stage 2 simplicity; refine to provenance later if abused).  
- Progress UI: per-field ledgers (mowed / ploughed / sown / growth / harvested %) plus the sell total — see [STORY_AND_PROGRESSION.md](STORY_AND_PROGRESSION.md) §5.

### Visual fill

- Bunker silo shows a **mesh/voxel fill** height proportional to `silo_stored_liters / silo_capacity_liters`.  
- Fill is cosmetic + capacity gate (cannot dump beyond capacity without emptying — Stage 2 may auto-credit and keep fill as progress prop).

### Sell economy (replaces the one-shot £3000)

```
on dump at depot:
    wallet += litres * price_per_litre   # grass ~£0.30/L, wheat ~£0.80/L (placeholders)
    if !first_delivery_bonus_paid:
        wallet += 250                    # one-time quest bonus
        first_delivery_bonus_paid = true # persist in save deltas
```

- Currency symbol in UI: **£**.  
- Never re-award the bonus after load if `first_delivery_bonus_paid`.  
- Coop: host pays into the **shared farm wallet**.  
- Quest completion thresholds use **≥95% cut** per field (owner's number), not an 80% silo objective.

### Future lease → own, plots, shops (document now, implement staged)

| Phase | Behaviour |
|---|---|
| Stage 2 | Free mower; unlock/lease rake-collector cheaply; minimap; scenery stores/roads OK |
| Stage 3 | Full map **`M`**; **buy irregular plots** (size × rectangularity); vehicle + attachment stores |
| Stage 4 | Mechanic **config-only** upgrades; buy vs lease clarity |
| Later | Used-market / mesh upgrade skins — not required for A★ exit |

Deep dives: [PLOTS.md](PLOTS.md) · [SHOPS_AND_UPGRADES.md](SHOPS_AND_UPGRADES.md) · [../ux/MAP_UI.md](../ux/MAP_UI.md).

## Deferred FS systems (do not pull into Stage 2)

> **2026-12-14:** the story pulls plough/sow/fertilize/harvest forward as **quest-driven
> chapter 2** content ([STORY_AND_PROGRESSION.md](STORY_AND_PROGRESSION.md)). The stage
> numbers below stay as **implementation staging**; the quest chain defines the content.

| System | Earliest stage | Notes |
|---|---|---|
| Silo compact / blanket / ferment | 5+ | Research: FS_ECONOMY_AND_SILO |
| Cultivate / plow | 5 | Towable Plough already implemented (IMPLEMENTS.md) |
| Sow / plant | 5 | Seed drill implemented; one crop (wheat) first |
| Fertilize | 5+ park | Sprayer implemented; WP-G14 |
| Lime | 5+ park | |
| Multi-crop harvest chains | 5–6 | Harvester (combine) is the new machine |
| Livestock | Park | |

## Stage map

| Stage | Focus |
|---|---|
| 2 | A★ + visual silo + **sell economy + £250 first-delivery bonus** + delta save + minimap |
| 2b | Coop on same objective / wallet / plots |
| 3 | Map `M` + plot buy + vehicle/attachment stores + **lease flow** |
| 4 | Mechanic upgrades; buy vs lease clarity; **fuel cost** |
| 5 | First arable slice on owned plots (= story chapter 2, quest-driven) |
| 6 | Polish / optional FoW |

## Related

- [PLOTS.md](PLOTS.md) · [SHOPS_AND_UPGRADES.md](SHOPS_AND_UPGRADES.md)  
- [../research/FS_ECONOMY_AND_SILO.md](../research/FS_ECONOMY_AND_SILO.md)  
- [../architecture/PHYSICS.md](../architecture/PHYSICS.md)  
- [../ROADMAP.md](../ROADMAP.md)
