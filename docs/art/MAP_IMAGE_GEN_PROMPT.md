# Homestead map — image-generation prompts

**Purpose:** Paste-ready prompts for orthographic top-down layout refs.  
**Primary locked layout:** [refs/07-homestead-map-v1.png](refs/07-homestead-map-v1.png) — treat as homestead_01 authorship baseline; iterate from it, do not restart from blank unless regenerating intentionally.

Also mirrored: `/cursor/stores/self/docs/map-image-gen-prompt.md`.

**Map contract (post map-v1 iteration):** **1280×1280 m**; ~10/15/4–5/3 plot tiers; dense **asphalt**; smooth hills/dips; collection hubs; compact SE starter (house + one barn, **no** extra campus sheds); sheds on some mid + all large; **no fences, no labels/ha text, no vehicles, no bottom legend**.

---

## PRIMARY (bake iteration locks — paste this)

```
Create a single ultra-clear orthographic top-down farm layout of an entire 1280 by 1280 meter homestead (about twice the feel of a 640 m map), viewed straight down with zero perspective and zero isometric tilt. North is up. Dense inch-scale voxel pastoral style, saturated golden-hour warmth: gold wheat carpets, lush green starter meadows, cream farmhouse, brown/red-roof barn, bright red field sheds, dark asphalt roads, concrete bunker silos and silver grain tanks, deep forest rim. Soft long shadow stamps to reveal gentle hills and dips. Warm haze only at the far forest rim.

HARD RULES (do not violate):
- NO fence lines around fields.
- NO text, NO labels, NO hectare numbers, NO bottom legend, NO watermark, NO UI chrome.
- NO vehicles, tractors, cars, or machines sitting on roads or yards (empty asphalt aprons OK).
- NO cliff faces, sinkholes, or broken terrain — only smooth natural hills and shallow dips.
- Starter/small green fields near the house stay FLAT; larger gold fields may roll over gentle slopes.

LAYOUT (match the locked map-v1 spirit):
1) SCALE: vast countryside; starter base in the BOTTOM-RIGHT must feel SMALL relative to the whole map.
2) STARTER CAMPUS (SE): only a cream house with red roof + ONE matching barn/red-roof farm building + tiny garden. REMOVE extra sheds from the starter campus.
3) ASPHALT: many more asphalt roads — a dense connected network (multiple N–S and E–W arteries, T and cross intersections) with paved spurs into fields and hubs. Dirt tracks optional as minor accents only; asphalt dominates.
4) COMMERCIAL YARD (SW): large paved vehicle store / attachment store / mechanic complex with long red-roof halls — no vehicles drawn.
5) COLLECTION POINTS spread across the map, each with asphalt access: grass/bunker silos (horizontal concrete bunkers + vertical tanks), cultivated wheat intake, beetroot/root intake, and at least one other FS-like crop tip. Place hubs toward edges/corners as readable industrial pads (e.g. silo clusters, processing domes) without labels.
6) FIELD PLOTS (~33 irregular parcels, road-cut, organic shapes):
   - ~10 small BEGINNER green plots around starter (flat)
   - ~15 MID gold/green plots — SOME include a single small red-roof shed on the plot
   - ~4–5 LARGE gold plots — EVERY large plot includes a field shed
   - ~3 HUGE dominant fields toward outer belts
7) TREES: dense forest border + clumps between fields; rocky outcrops OK if soft.
8) COLOUR: crop gold #EBB400–#F2D45C, grass #3F7D3A–#4B631C, roof/shed red #C43C2C–#D10000, house cream #F0E6D4, asphalt dark grey, silo concrete/silver, forest deep green, haze #D6C78F.

QUALITY: high-res, sharp parcel edges for tracing, diagram-legible voxel farm overview, not photoreal satellite, not cyberpunk, not purple, not isometric dollhouse. Single full-map image, no legend bar.
```

---

## Variation A — hill emphasis

```
Same rules as PRIMARY (1280×1280, orthographic, no fences/text/vehicles/legend). Emphasize smooth rolling hills and shallow valleys across mid/large gold fields with soft shadow modeling; keep SE beginner greens perfectly flat. Dense asphalt grid unchanged. Collection silos and SW commercial yard present. Voxel pastoral golden-hour palette.
```

---

## Variation B — collection-hub clarity

```
Orthographic 1280×1280 voxel farm map, PRIMARY rules. Prioritize readable collection hubs: distinct bunker silo pads, grain tanks, beet/wheat intake yards on asphalt spurs at multiple map edges; still no labels/text. Starter SE compact (house+one barn only). Sheds on some mid and all large plots. No fences, no vehicles, no legend.
```

---

## Variation C — asphalt density pass

```
Orthographic top-down 1280×1280 m voxel homestead, PRIMARY hard rules. Maximize connected asphalt coverage (ladder/grid with diagonals only if natural) so every plot and every collection point has paved access. Reduce dirt tracks to near-zero. Compact SE campus, SW dealership, peripheral silos, ~10/15/4–5/3 fields, sheds on some mid + all large, gentle hills, no fences/labels/vehicles/legend.
```

---

## Usage notes

1. Prefer iterating from **07-homestead-map-v1.png** + PRIMARY locks over a blank regen.  
2. Trace plots in meters (origin center, +Z north, +X east) into WP-C02 data.  
3. Never ship generated pixels as final art — rebuild voxels/atlas per ART_DIRECTION.  
4. Camera rescue prefix: `strict top-down orthographic, pitch −90°, zero perspective.`

## Related

[ART_DIRECTION.md](ART_DIRECTION.md) · [refs/07-homestead-map-v1.png](refs/07-homestead-map-v1.png) · [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md) · [../gameplay/PLOTS.md](../gameplay/PLOTS.md)
