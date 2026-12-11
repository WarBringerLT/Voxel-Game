# Homestead map — image-generation prompts

**Purpose:** Paste-ready prompts to generate a **clear orthographic top-down** layout reference for authoring `homestead_01` (plots, roads, buildings).  
**Not** shipping art — design/layout aid. Match [ART_DIRECTION.md](ART_DIRECTION.md) palette & motifs.

Also mirrored at Project store: `/cursor/stores/self/docs/map-image-gen-prompt.md`.

**Map contract:** 640×640 m playable; ~10 beginner + ~15 mid + ~4–5 large + ~3 huge irregular plots; asphalt + dirt roads; house, barns/sheds, bunker silo, vehicle store, attachment store, mechanic.

---

## PRIMARY (paste this first)

```
Create a single ultra-clear orthographic top-down farm layout diagram of an entire 640 by 640 meter homestead, viewed straight down from infinite height like an engineering site plan mixed with a cozy voxel farming game overview. No horizon, no perspective foreshortening, no angled 45-degree isometric: true top-down orthographic only. Center the map in frame with a thin margin. North is up. Style: dense inch-scale voxel pastoral farm, readable blocky voxels, saturated golden-hour warmth even in top-down (warm gold crops, lush greens, cream farmhouse, brown barns, bright red roofs, red tractor parked on asphalt, dirt double-track ruts). Soft long shadow stamps slightly offset to the east-southeast so volumes read, plus a gentle warm haze only at the far rim — do not obscure plot boundaries.

LAYOUT REQUIREMENTS (must all appear, labeled with tiny clean sans-serif tags if possible):
1) ROAD NETWORK: a continuous dark asphalt spine forming a loose “H” or “ladder” through the map connecting a commercial yard to the farm campus; secondary light-brown dirt double-track lanes branching into fields; roads must cut and clip field edges so many plots are irregular (L-shapes, trapezoids, road-notched rectangles), not a perfect grid.
2) FARM CAMPUS (southeast quadrant preference): cream farmhouse with red roof; large brown barn with red roof; 2–4 smaller sheds; lawnmower pad; short dirt apron.
3) BUNKER SILO: flat horizontal concrete rectangle (top view looks like a long capsule/rect bunker), placed near the primary starter grass/gold FIELD OBJECTIVE plot north of campus.
4) COMMERCIAL YARD (west or southwest along asphalt): VEHICLE STORE with show-apron; ATTACHMENT STORE warehouse bay; MECHANIC garage; small parking chevrons on asphalt.
5) FIELD PLOTS: paint approximately 33 farmland parcels with visible fence-line borders:
   - ~10 small BEGINNER plots (tight, cheaper-looking, near campus/dirt lanes)
   - ~15 MID plots (medium, mixed shapes, some road-cut)
   - ~4–5 LARGE plots
   - ~3 HUGE plots (dominant fields toward the north/west rim)
   One mid/large plot beside the silo is the starter objective field — denser saturated gold-green grass texture.
6) COLOUR CODING FOR AUTHORSHIP: owned-looking starter campus fields in richer green; for-sale fields in warm gold-tan with subtle hatch; locked tree-belt rim in muted grey-green. Keep borders crisp for tracing into polygons.
7) LANDSCAPE: gentle rolling value changes, birch/white trunk clusters along borders, wildflower speckles in meadows, optional tiny pumpkin patch, no rivers required. Leave ≥40 m soft haze skirt at the outer edge with no critical buildings.

PALETTE LOCK: crop gold #EBB400–#F2D45C, deep grass #3F7D3A–#4B631C, leaf #8DA135, tractor/roof red #D10000–#C43C2C, house cream #F0E6D4, barn wood #6B4423, dirt track #6B5A45, asphalt dark grey, silo concrete light grey, haze #D6C78F.

QUALITY: high resolution, sharp edges, diagram-legible, game-design reference sheet, not photoreal satellite, not muddy, not cyberpunk, not purple neon, not isometric dollhouse tilt. Single image composition, whole map readable at a glance, plot count roughly matching the tiers above.
```

---

## Variation A — cooler authorship / schematic overlay

```
Orthographic top-down 640×640 m voxel farm map, north up, entire homestead in frame. Same content as a farming-sim layout bible: asphalt H-spine, dirt double-tracks cutting irregular fields, cream house + brown barn + sheds SE, horizontal bunker silo by starter gold-green field, vehicle store + attachment store + mechanic on asphalt yard. Emphasize SCHEMATIC clarity: slightly flatter lighting, stronger black fence outlines, numbered plot callouts 01–33 grouped by size (10 small, 15 medium, 5 large, 3 huge), dashed overlays for road centerlines, legend block in the corner (Owned / For sale / Locked / Stores / Silo). Dense voxel texture still visible inside plots but subordinate to boundaries. Golden-hour tint mild. No isometric angle. No fog-of-war. Clean readable design document illustration.
```

---

## Variation B — denser crops / postcard top-down

```
True orthographic aerial top-down of a lush dense inch-voxel farm countryside square 640 meters on a side, north up. Carpet-like gold wheat and green meadows filling irregular road-cut parcels (~10 tiny, ~15 medium, ~5 large, ~3 huge fields), dirt ruts and asphalt spine, red-roof cream house and brown barn cluster, concrete bunker silo, commercial strip with vehicle dealership, attachment warehouse, mechanic garage, tiny red tractor on the apron. Rich saturated pastoral postcard colours, soft eastern shadow stamps for depth, warm rim haze only, crisp parcel borders still traceable. Not photoreal, not isometric, not low-poly desert. Whole map visible, celebration of golden-hour farming fantasy from directly above.
```

---

## Variation C — infrastructure-first (roads & POIs)

```
Orthographic engineering-style top-down farm map 640×640 m, north up, prioritizing infrastructure readability for game greybox. Thick asphalt routes forming campus-to-dealership connectivity; thinner dirt double-tracks into fields; POIs as simple labelled footprints: HOUSE, BARN, SHED×3, BUNKER SILO, VEHICLE STORE, ATTACHMENT STORE, MECHANIC. Fields shown as pastel polygons with irregular road notches — about 33 parcels in four size classes (10/15/5/3). Minimal foliage noise so roads and building pads dominate; still use voxel-farm palette (cream, barn brown, roof red, gold/green fields, asphalt grey). Straight-down camera only, high contrast edges, layout authorship sheet.
```

---

## Usage notes

1. Run **PRIMARY** first; use A/B/C if boundaries or POIs are weak.  
2. Trace plot polygons in world meters (origin = map center, +Z north, +X east).  
3. Do not paste generated pixels into the shipping game — rebuild as voxels / atlas per ART_DIRECTION.  
4. If a model ignores “orthographic,” prepend: `Camera: strict top-down orthographic, pitch −90°, FOV orthographic, zero perspective.`

## Related

[ART_DIRECTION.md](ART_DIRECTION.md) · [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md) · [../gameplay/PLOTS.md](../gameplay/PLOTS.md) · [../ux/MAP_UI.md](../ux/MAP_UI.md)
