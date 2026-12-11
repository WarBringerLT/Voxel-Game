# Farming sim loop

Long-term: FS-like field care and many machines. **Near-term: A★ lawnmower → bunker silo only.**

## A★ onboarding (**LOCKED**)

```
New Game on homestead_01
  → spawn at HOUSE beside marked GRASS FIELD (objective)
  → free low-tier slow DRIVABLE LAWNMOWER
  → cut grass (leave-world debris → piles and/or tank liters)
  → rake/collector attachment (lease or unlock) cut+collect
  → dump into BUNKER SILO (flat concrete horizontal silo)
  → visual fill rises
  → when ≥80% of FIELD OBJECTIVE volume is dumped → one-shot £3000
  → later: lease better kit → eventually own (FS-like)
```

| Element | Spec |
|---|---|
| Spawn | House + visible grass **field objective** parcel |
| Starter | Free **lawnmower** |
| Collect | **Rake/collector** — cut+collect into tank (**liters** UI) |
| Dump | **Bunker silo** |
| Fill UX | **Visual fill level** on/in the silo (0–100% of silo display capacity) |
| Tutorial reward | When dumped volume ≥ **80% of field objective** → **£3000 once** (company start money) |
| Economy path | Prefer **lease** mid-tier equipment early; **purchase** later |
| Deferred | Full ferment/compact/blanket; cultivate/sow/fertilize/lime/harvest arable chains |

## Field objective & silo reward (**LOCKED**)

### Tracking

- Map authors a **field objective** region (AABB / parcel id) with `objective_grass_liters` = estimated cuttable grass volume in **liters** (or cube-equivalent converted to liters).  
- Sim tracks `dumped_objective_liters` — only material originating from that field (or all grass dumped during tutorial — **default: any grass liters dumped to silo count toward the objective** for Stage 2 simplicity; refine to provenance later if abused).  
- Progress UI: `min(100, dumped / objective * 100)%` toward the **80% threshold** (separate from silo visual fill if silo capacity ≠ objective).

### Visual fill

- Bunker silo shows a **mesh/voxel fill** height proportional to `silo_stored_liters / silo_capacity_liters`.  
- Fill is cosmetic + capacity gate (cannot dump beyond capacity without emptying — Stage 2 may auto-credit and keep fill as progress prop).

### One-shot £3000

```
if !reward_paid && dumped_objective_liters >= 0.80 * objective_grass_liters:
    wallet += 3000  # GBP display £
    reward_paid = true  # persist in save deltas
```

- Currency symbol in UI: **£**.  
- Never re-award after load if `reward_paid`.  
- Coop: host awards once to the **shared farm wallet**.

### Future lease → own (document now, implement staged)

| Phase | Behaviour |
|---|---|
| Stage 2 | Free mower; unlock/lease rake-collector cheaply |
| Stage 3–4 | Shop: **Lease** (upfront + periodic fee) vs **Buy**; used-market later |
| Later | Full FS-like finance — not required for A★ exit |

## Deferred FS systems (do not pull into Stage 2)

| System | Earliest stage | Notes |
|---|---|---|
| Silo compact / blanket / ferment | 5+ | Research: FS_ECONOMY_AND_SILO |
| Cultivate / plow | 5 | |
| Sow / plant | 5 | One crop first |
| Fertilize | 5+ park | WP-G14 |
| Lime | 5+ park | |
| Multi-crop harvest chains | 5–6 | |
| Livestock | Park | |

## Stage map

| Stage | Focus |
|---|---|
| 2 | A★ + visual silo + £3000 objective + delta save |
| 2b | Coop on same objective |
| 3 | Lease shop feel; better collector |
| 4 | Skills / prices; buy vs lease clarity |
| 5 | First arable crop slice |
| 6 | Polish |

## Related

- [../research/FS_ECONOMY_AND_SILO.md](../research/FS_ECONOMY_AND_SILO.md)  
- [../architecture/PHYSICS.md](../architecture/PHYSICS.md)  
- [../ROADMAP.md](../ROADMAP.md)
