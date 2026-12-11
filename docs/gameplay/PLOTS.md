# Field plots (purchasable farmland)

**Status:** Owner need — **LOCKED** intent.  
Farmland is sold as **named irregular parcels** (FS-like). Price rises with **usable size** and **rectangularity** (cleaner rectangle → more expensive per m²). Roads and buildings cut parcels; shapes may be L / trapezoid / road-clipped.

Canonical map UX: [../ux/MAP_UI.md](../ux/MAP_UI.md). Economy: [SHOPS_AND_UPGRADES.md](SHOPS_AND_UPGRADES.md).

---

## Target catalog on `homestead_01`

| Tier | Count (target) | Typical area | Role |
|---|---:|---|---|
| **Beginner** | **~10** | ~400–900 m² | Cheap first expansions; tutorial-adjacent |
| **Mid** | **~15** | ~1,200–2,500 m² | Main progression after £3000 |
| **Large** | **~4–5** | ~3,500–6,000 m² | Serious arable / gold carpet |
| **Huge** | **~3** | ~8,000–14,000 m² | End-game flex parcels |

**≈32–33 sellable plots** plus the free **A★ field-objective** plot (may count as one beginner/mid owned-at-start, not re-sold).

### Why the envelope grew

At **320×320 m** (~10.2 ha), fitting ~33 irregular plots **plus** house, barns/sheds, asphalt spine, dirt lanes, vehicle store, attachment store, mechanic, bunker silo, and tree belts leaves parcels too cramped or toy-sized.

**New default playable envelope: `640 m × 640 m`** (~41 ha) — see [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md). Rough budget:

| Use | Share of area (order-of-magnitude) |
|---|---|
| Sellable + starter plots | ~45–55% |
| Roads (asphalt + dirt) | ~8–12% |
| Building campus / yards | ~4–6% |
| Tree belts, ditches, unbuildable rim | ~15–20% |
| Streaming / haze skirt (no critical buyables) | ≥40 m inward from edge |

Exact authored polygons land in WP-C02 / plot data — this doc is the contract.

---

## Plot record

| Field | Meaning |
|---|---|
| `plot_id` | Stable string |
| `tier` | beginner \| mid \| large \| huge |
| `boundary` | Simple polygon XZ meters (CCW, no self-intersection) |
| `area_m2` | Authoring tool computes; shipped in data |
| `rect_score` | `area_m2 / aabb_area` clamped |
| `list_price_gbp` | From formula below |
| `ownership` | `unowned` \| `owned_farm` \| `locked` |
| `for_sale` | bool |
| `is_field_objective` | A★ grass dump target (one plot) |
| `land_use` | grass \| arable \| mixed \| scrub |
| `cut_by` | optional road/edge tags for tooling |

Overlaps forbidden except shared fence edges. `locked` = scenic / rim / under buildings — never sold.

---

## Pricing (**LOCKED** formula intent)

Bigger and **more rectangular** → **more expensive**. Awkward road-cut slivers stay cheaper so new players still have options.

```
area_m2        = polygon_area(boundary)
aabb_area      = width_aabb * depth_aabb
rect_score     = clamp(area_m2 / aabb_area, RECT_FLOOR, 1.0)

# Tier sets the £/m² band; rectangularity scales within the band
price = area_m2 * TIER_RATE[tier] * lerp(SHAPE_MIN, SHAPE_MAX, rect_score)
list_price_gbp = round_to_10(price)
```

### Placeholder knobs (`economy_placeholder = true`)

| Knob | Value | Notes |
|---|---|---|
| `RECT_FLOOR` | 0.35 | Extreme wedges |
| `SHAPE_MIN` | 0.70 | At floor rect_score |
| `SHAPE_MAX` | 1.15 | Near-perfect rectangle **premium** |
| `TIER_RATE` beginner | £6 / m² | |
| `TIER_RATE` mid | £9 / m² | |
| `TIER_RATE` large | £12 / m² | |
| `TIER_RATE` huge | £15 / m² | |
| Rounding | nearest £10 | |

**Example intuition:** a 2,000 m² mid plot at rect_score 0.95 costs more than a 2,000 m² mid plot at 0.50; a huge clean rectangle dwarfs beginner wedges.

UI always shows: **area**, **rectangularity %**, **list £**, tier badge, and a one-liner if `rect_score < 0.65` (“Irregular — discounted”).

---

## Ownership & purchase

1. Browse on **full map (`M`)** or **Property** tab at dealership / plot board.  
2. Confirm → debit **shared farm wallet** (SP or coop host).  
3. Save delta: `owned`, `purchase_price_paid`, `purchased_at_tick` — **not** a copy of the polygon.  
4. Cannot buy `locked` or already `owned_farm`.  
5. No “claim by mowing” in Stage 2–4 — purchase is explicit.

Starter **field objective** plot: `owned_farm` at New Game (price 0). Extra beginners unlock after A★ reward (soft gate OK: still purchasable earlier if wallet allows).

---

## Gameplay hooks

- Cuttable solids inside owned plots count toward that plot’s stats later (yield ledgers Stage 5).  
- Stage 2 A★ only requires the objective plot.  
- Unowned plots remain visually farmable **only if** we allow trespass cut — **v1 default: cutting unowned is allowed for juice but liters dumped do not expand ownership**; buying is still required for “your farm” map colour. (Revisit if griefy in coop.)

---

## Authoring checklist (WP-C02+)

- [ ] ~10 / 15 / 4–5 / 3 tier counts hit (±1 OK)  
- [ ] Roads asphalt spine + dirt spurs clip parcels cleanly  
- [ ] Every for-sale plot reachable by vehicle from dealership yard  
- [ ] One `is_field_objective` next to bunker silo  
- [ ] Huge plots not blocking starter path  
- [ ] Map atlas colours match [../ux/MAP_UI.md](../ux/MAP_UI.md)

## Related

[FARMING_SIM_LOOP.md](FARMING_SIM_LOOP.md) · [SHOPS_AND_UPGRADES.md](SHOPS_AND_UPGRADES.md) · [../ux/MAP_UI.md](../ux/MAP_UI.md) · [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md) · [../art/MAP_IMAGE_GEN_PROMPT.md](../art/MAP_IMAGE_GEN_PROMPT.md)
