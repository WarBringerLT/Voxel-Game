# Field plots (purchasable farmland)

**Status:** Owner need — **LOCKED** intent.  
**Primary layout reference:** [../art/refs/07-homestead-map-v1.png](../art/refs/07-homestead-map-v1.png) (owner-generated top-down). Trace polygons from this image — do not invent a conflicting campus.

Farmland is sold as **named irregular parcels** (FS-like). Price rises with **usable size** and **rectangularity** (cleaner rectangle → more expensive per m²). **Asphalt** roads cut parcels; shapes may be L / trapezoid / road-clipped. **No fence lines** around plots (world or map art).

Canonical map UX: [../ux/MAP_UI.md](../ux/MAP_UI.md). Economy: [SHOPS_AND_UPGRADES.md](SHOPS_AND_UPGRADES.md).

---

## Envelope (**LOCKED**)

| Axis | Value | Rationale |
|---|---|---|
| Playable | **1280 m × 1280 m** | ~**2×** prior 640² plan; matches map-v1 scale (starter house reads small vs fields) |
| Area | ~164 ha | Room for tiered plots + collection hubs + dense asphalt |

See [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md).

---

## Target catalog on `homestead_01`

| Tier | Count (target) | Typical area (order) | Role |
|---|---:|---|---|
| **Beginner** | **~10** | ~0.15–0.4 ha | Near starter campus (SE); flat |
| **Mid** | **~15** | ~0.5–1.2 ha | Main ring; some get a **shed** |
| **Large** | **~4–5** | ~1.5–3 ha | **All** include a field shed (in purchase) |
| **Huge** | **~3** | ~4–8+ ha | Outer belt; shed optional / large pad |

**≈32–33 sellable plots** plus free **A★** starter objective parcel(s) owned at New Game.

Scale areas with the **1280²** envelope; exact m² from traced polygons in WP-C02.

### Included buildings on purchase

| Tier | Shed / pad |
|---|---|
| Beginner | None (campus barn/house serve starter) |
| Mid | **Some** (~half) include a small red-roof shed on the plot |
| Large | **All** include a field shed (land purchase covers it) |
| Huge | Large pad / shed as authored on map-v1 |

Sheds are **stock voxels** on the plot — not a separate shop SKU.

---

## Terrain (**LOCKED** intent)

- Slight **hills and dips**: smooth, natural rolling; readable in LOD / long shadows.  
- **No cliffs, caves, or holes.**  
- **Starter / small beginner fields stay flat** (easy mow / tutorial).  
- Mid→huge may drape over gentle slopes (as in map-v1 upper-left / top-center).

---

## Collection points (FS-like)

Spread across the map, on **asphalt** access (not dirt-only dead ends):

| Kind | Role |
|---|---|
| **Grass / bunker silos** | A★ + silage-style dump (horizontal bunkers + vertical tanks as on map-v1) |
| **Cultivated wheat** intake | Later arable sell/dump |
| **Beetroots** / root intake | FS-like crop diversity |
| **Other crop** tips | Placeholder slots for Stage 5+ crops |

Map-v1 shows hubs at periphery (e.g. NW silo clusters, NE processing/domes, SW commercial). Author `collection_point_id` + crop tags in map data; asphalt spurs required.

---

## Plot record

| Field | Meaning |
|---|---|
| `plot_id` | Stable string |
| `tier` | beginner \| mid \| large \| huge |
| `boundary` | Simple polygon XZ (CCW); **no fence mesh** |
| `area_m2` / `rect_score` / `list_price_gbp` | Computed / formula |
| `ownership` | `unowned` \| `owned_farm` \| `locked` |
| `for_sale` | bool |
| `is_field_objective` | A★ dump target |
| `land_use` | grass \| wheat \| beet \| mixed \| scrub \| … |
| `includes_shed` | bool — mid/large rules above |
| `nearest_collection` | optional POI id |

`locked` = forest rim / under commercial pads — never sold. Borders are **edge adjacency / colour**, not fence props.

---

## Pricing (**LOCKED** formula intent)

Bigger and **more rectangular** → **more expensive**.

```
area_m2        = polygon_area(boundary)
aabb_area      = width_aabb * depth_aabb
rect_score     = clamp(area_m2 / aabb_area, RECT_FLOOR, 1.0)
price = area_m2 * TIER_RATE[tier] * lerp(SHAPE_MIN, SHAPE_MAX, rect_score)
list_price_gbp = round_to_10(price)
```

### Placeholder knobs (`economy_placeholder = true`)

| Knob | Value |
|---|---|
| `RECT_FLOOR` | 0.35 |
| `SHAPE_MIN` / `SHAPE_MAX` | 0.70 / 1.15 |
| `TIER_RATE` beginner→huge | £6 / £9 / £12 / £15 per m² |

UI (side panel, **not** painted on map art): area, rectangularity %, £, tier, shed included yes/no.

---

## Ownership & purchase

1. Full map **`M`** or Property tab at dealership.  
2. Debit shared farm wallet; persist ownership in deltas only.  
3. Buying a mid/large with `includes_shed` grants that shed immediately.  
4. No claim-by-mowing.  

Starter campus plots / A★ objective: `owned_farm` at New Game.

---

## Authoring checklist (WP-C02+)

- [ ] Trace from **07-homestead-map-v1.png**  
- [ ] Envelope **1280²**; starter campus **compact** (SE) — house + **one** barn, **no** extra campus sheds  
- [ ] ~10 / 15 / 4–5 / 3 tiers  
- [ ] Dense **asphalt** grid + field access; collection hubs paved  
- [ ] Sheds on some mid + **all** large  
- [ ] Hills/dips; flat beginners  
- [ ] **No** fence lines; **no** hectare labels in world bake  

## Related

[FARMING_SIM_LOOP.md](FARMING_SIM_LOOP.md) · [SHOPS_AND_UPGRADES.md](SHOPS_AND_UPGRADES.md) · [../ux/MAP_UI.md](../ux/MAP_UI.md) · [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md) · [../art/MAP_IMAGE_GEN_PROMPT.md](../art/MAP_IMAGE_GEN_PROMPT.md)
