# Shops, world services & config-only upgrades

**Status:** Owner need — **LOCKED** intent.  
Prebuilt **vehicle store**, **attachment store**, and **mechanic** on `homestead_01`, plus lease/buy catalog and **config-only under-hood upgrades** (no mesh change yet).

Map markers: [../ux/MAP_UI.md](../ux/MAP_UI.md). Land sales: [PLOTS.md](PLOTS.md).

---

## World content (stock map)

### Buildings / yards (prebuilt voxels)

Align to [../art/refs/07-homestead-map-v1.png](../art/refs/07-homestead-map-v1.png).

| POI | Motif | Notes |
|---|---|---|
| Farmhouse + **one** barn | Cream / brown + red roofs | Compact SE starter — **no** extra campus sheds |
| **Field sheds** | Small red-roof | On some mid + **all** large plots (land purchase) |
| **Vehicle store** | Long halls + asphalt apron | SW commercial yard |
| **Attachment store** | Warehouse bay | Same yard |
| **Mechanic** | Garage | Same yard |
| **Collection hubs** | Bunker silos, grain tanks, crop tips | Spread map-wide; grass/wheat/beet/other |
| Optional plot board | Kiosk | Property listings |

All are **stock props** — not runtime-generated. Map **art** draws empty aprons (**no** vehicles).

### Roads

| Type | Use |
|---|---|
| **Asphalt** (primary) | Dense multi-artery network; every plot & collection hub paved access |
| **Dirt** (secondary) | Minor pastoral accents only |

Roads **cut plot boundaries**. **No fence lines.** Palette: `asphalt`, `dirt_track`, `concrete_silo`.

---

## Shop types

### 1. Vehicle store

- Catalog: starter → mid → heavy tractors (Classic 65 Open → Titan 4WD 320; red hero tractor when unlocked).  
- Actions: **Lease** / **Buy** / preview stats.  
- Spawns purchased/leased vehicles on the asphalt apron pads.

### 2. Attachment store

- Rake/collector, decks, trailers (staged).  
- Attach to compatible vehicle; Stage 2 stub may auto-unlock collector cheaply.

### 3. Mechanic (upgrades)

- Operates on **owned or leased** machines currently near garage **or** selected in UI from owned list.  
- Installs **config-only** upgrades (below).  
- v1: **no visual mesh change** — stats only; mesh swaps are a later art pass.

### 4. Property desk (can live inside vehicle store tab)

- Lists for-sale plots with area / rectangularity / £ — same data as map panel.

---

## Lease vs buy

| Mode | Pay | Outcome |
|---|---|---|
| **Lease** | Upfront + £ / in-game day | Use item; upgrades stripped on return (default) |
| **Buy** | Full price | Owned; upgrades persist on instance |

Prefer **lease** mid-tier early (after the first grass sales); **buy** later. Data flag `economy_placeholder`.

**Lease model (LOCKED 2026-12-14):** upfront ≈ **20 % of buy price** + **~1.5 % of buy price per game day**, returnable anytime. Full tables in [STORY_AND_PROGRESSION.md](STORY_AND_PROGRESSION.md) §6.2–6.3.

### Placeholders

| Item | Lease upfront | / day | Buy |
|---|---|---|---|
| Rake/collector | £440 | £33 | £2,200 |
| Grass trailer | £380 | £28 | £1,900 |
| Plough | £360 | £27 | £1,800 |
| Seed drill | £480 | £36 | £2,400 |
| Fertilizer sprayer | £420 | £32 | £2,100 |
| Front mower | £320 | £24 | £1,600 |
| **Starter harvester** (combine) | **~£2,400** | **~£180** | **~£12,000** |
| Mid mower | £1,200 | £80 | £7,500 |
| Utility tractor (Stage 4) | £3,500 | £150 | £28,000 |

Fuel is charged at the farm/shops (placeholder **£1.50/L**); a full tank ≈ 30 min runtime on the starter tractor, ≈ 40 min on a good tractor (owner spec — burn rebalance open). See [STORY_AND_PROGRESSION.md](STORY_AND_PROGRESSION.md) §6.6.

---

## Config-only under-hood upgrades (**LOCKED** intent)

Upgrades are **data rows**, not crafted meshes. They tweak numeric vehicle/attachment stats only.

### Allowed stat targets (v1)

| Stat | Meaning |
|---|---|
| `max_speed` | Top speed |
| `torque` | Accel / drawbar feel |
| `fuel_capacity` | Tank size |
| `fuel_efficiency` | Consumption mul (lower use) |
| `tank_liters` | Collector capacity (attachments) |
| `cut_width` | Optional mower width (if exposed) |

### Schema sketch

```
upgrade_id = "eng_torque_1"
item_filter = ["mower_mid", "tractor_util"]  # or tag
slot = "engine"
op = "add" | "mul"
stat = "torque"
value = 0.08
cost_gbp = 450
mesh_change = false   # v1 always false
```

### Rules

1. One upgrade per named **slot** (`engine`, `fuel`, `drivetrain`, `implement`).  
2. No duplicate `upgrade_id` on one instance.  
3. Leased machines: `lease_keeps_upgrades = false` by default.  
4. Host applies in coop; persist on vehicle instance in save deltas.  
5. UI shows before/after numbers; never silent buffs.

### Example pack (placeholders)

| ID | Slot | Effect | £ |
|---|---|---|---|
| `spd_1` | drivetrain | `max_speed += 1.5 km/h` | 300 |
| `trq_1` | engine | `torque mul 1.08` | 450 |
| `fuel_cap_1` | fuel | `fuel_capacity += 20 L` | 280 |
| `fuel_eco_1` | fuel | `fuel_efficiency mul 0.92` | 320 |
| `collect_cap_1` | implement | `tank_liters += 200` | 350 |

---

## UX flow

```
Approach POI / open from map when in range
  → Vehicle | Attachments | Upgrades | Property
  → select → Lease/Buy/Install
  → wallet debit → unlock/spawn/stat mutate
```

Currency **£**. English. Shared wallet in coop.

Walkable farm (`walkable_test_01`): press **F** at the seeds and fertilizer shop, the tractor shop, or the attachment shop. The notice-board catalog lists buy prices. Confirm spends the wallet and updates the money HUD. Lease, mechanic upgrades, and the property desk stay later.

---

## Staging

| Stage | Ship |
|---|---|
| 2 | World shells (buildings/roads) can exist as scenery; shop UI **stub**; free/cheap collector unlock |
| 3 | Vehicle + attachment stores live; lease flow; map POIs |
| 4 | Mechanic upgrades + buy clarity + property desk polish |
| 5+ | Mesh-visible upgrade tiers optional |

---

## Anti-goals

- Real-money / mtx  
- Random loot upgrades  
- Server-authoritative economy (host Rust remains truth)  
- Under-hood upgrades that secretly change voxel meshes in v1  

## Related

[PLOTS.md](PLOTS.md) · [FARMING_SIM_LOOP.md](FARMING_SIM_LOOP.md) · [../ux/MAP_UI.md](../ux/MAP_UI.md) · [../content/BLOCKS.md](../content/BLOCKS.md) · [../research/FS_ECONOMY_AND_SILO.md](../research/FS_ECONOMY_AND_SILO.md)
