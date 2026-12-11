# Art direction

**Status:** LOCKED look-target from owner reference stills (2026-12-11).  
**Refs:** [refs/](refs/) · Implications in PERFORMANCE, SETTINGS, BLOCKS, homestead layout.

This is **not** a license to ship third-party assets — palette, motifs, and lighting are design contracts. Models/textures remain placeholders until authored under our pipeline.

---

## One-sentence target

**Inch-scale voxel pastoral:** saturated golden crops, lush greens, pop-red tractor/roofs, cream house + brown barn, dirt tracks, dense cuttable foliage, **golden-hour** warmth with **long shadows** and **volumetric haze** — readable from aerial, third-person tractor, and first-person walk.

---

## Atmosphere & lighting (**LOCKED**)

| Trait | Spec |
|---|---|
| Time bias | **Golden hour** default (low sun); midday allowed via settings but not the hero look |
| Sun | Warm key; soft contact; **long shadows** across fields and buildings |
| Haze | **Volumetric / height fog** in warm cream–gold (`#D6C78F` class); softens far rings |
| Godrays | Optional sunbeams through haze (SETTINGS: Sunbeams) — present in refs |
| Sky | Clear azure with soft wisps when haze thins (FP path shot); often washed gold near horizon |
| Mood | Peaceful, saturated, “farm postcard” — not grimdark, not desaturated indie mud |

Cascade heightfield/brick-mip shadows remain the **default technique** ([PERFORMANCE.md](../architecture/PERFORMANCE.md)); quality presets must still deliver **readable long shadows** on the 3060.

---

## Palette (**LOCKED** hero colours)

| Role | Approx hex | Use |
|---|---|---|
| Crop gold | `#EBB400` … `#F2D45C` | Wheat / canola / sunflower fields |
| Deep grass | `#3F7D3A` … `#4B631C` | Meadows, borders |
| Leaf green | `#8DA135` | Trees, vines, pumpkin leaves |
| Tractor / roof red | `#D10000` … `#C43C2C` | Vehicles, barn/house roof tiles |
| Pumpkin orange | `#E07020` | Pumpkins |
| House cream | `#F0E6D4` | Farmhouse walls |
| Barn wood | `#6B4423` … `#8B5A2B` | Vertical plank feel via voxel rows |
| Dirt track | `#9A9080` … `#6B5A45` | Double-rut paths |
| Haze | `#D6C78F` | Fog / distant wash |
| Wildflower accents | `#E02020`, `#3A6FDB`, white | Sparse meadow pops |
| Birch bark | `#E8E4DC` | White trunks as landmarks |

Flat **palette indices** still rule data ([DATA.md](../architecture/DATA.md)); shading tints for golden hour live in lighting, not unique RGB per voxel.

---

## Voxel density & scale

| Trait | Spec |
|---|---|
| Cube scale | **~1 inch** world cubes (already locked) |
| Foliage | **Extremely dense** vertical stalks / flower clusters — “carpet” of cuttable matter |
| Wheat | Thin vertical stacks; jagged heads via offset cubes; green undergrowth + flower accents |
| Pumpkins | Multi-cube rounded forms on dark tilled soil; snaking vine lines |
| Buildings | Clean gables; red tile roofs; cream house; brown barn planks as colour rows |
| Tractor | Blocky saturated red; large rear tires with stepped tread; light cabin glass |

Dense foliage is a **performance first-class citizen** — see Performance implications below (never animate cut stalks as world rewrites).

---

## Camera & views (**LOCKED** motifs)

| Mode | Ref | Notes |
|---|---|---|
| Aerial / scout | 01 | ~45° high look — layout readable; strips of colour |
| Immersive crop | 02, 03 | Low / inside foliage; sell density + haze |
| Third-person tractor | 04, 05 | Behind+above cab; vehicle is hero red; farmstead ahead |
| First-person walk | 06 | Dirt track vanishing point; tool in hand; meadow vs gold field |

Tractor third-person is a **core fantasy camera**, not a debug afterthought.

---

## Content motifs (homestead_01 target)

**Primary layout ref:** [refs/07-homestead-map-v1.png](refs/07-homestead-map-v1.png). Envelope **1280×1280 m**.

Must read in the starter map / Stage 2–5 content:

- **Compact SE starter:** cream house + **one** barn (red roofs) — **no** extra campus sheds  
- **Field sheds** on some mid + **all** large plots (sold with land)  
- **Red tractor** in-game (not on map **art**)  
- **Dense asphalt** road network (dirt secondary); roads cut irregular plots  
- **No fence lines** around plots  
- Dense **wheat / gold** + grass beginners; beet / other crop collection hubs  
- **Vehicle / attachment / mechanic** commercial yard (SW)  
- **Collection points:** grass/bunker silos, wheat, beetroots, other — asphalt access  
- Forest rim, wildflower meadows, optional pumpkin accent  
- **Smooth hills/dips** (LOD-visible); flat starter fields; no cliffs/holes  

Map **art** rules: no labels/ha text, no vehicles, no bottom legend — [MAP_UI.md](../ux/MAP_UI.md).  
Prompts: [MAP_IMAGE_GEN_PROMPT.md](MAP_IMAGE_GEN_PROMPT.md).

---

## Performance implications (dense wheat/flowers)

Refs imply **huge near-field solid counts**. Contracts:

1. **Cut → leave-world debris / GPU plans → piles** (never per-frame brick rewrite).  
2. LOD rings + haze hide far foliage simplification.  
3. Grass/crop bricks: occupancy masks + canopy min/max; shadow **cascades**, not uncapped shadow rays through stalks.  
4. Consider later: instanced crop “stalk” props that still **cut into** world cubes / piles for gameplay truth.  
5. Auto-quality may drop sunbeams / fog quality before destroying crop readability near the player.

See [PERFORMANCE.md](../architecture/PERFORMANCE.md) “dense foliage” subsection.

---

## Settings mapping

| Setting | Art intent |
|---|---|
| Fog quality | Warm golden haze density / noise |
| Sunbeams | Godray strength through haze |
| Shadow quality | Length/softness of golden-hour shadows |
| Shadow technique | Cascades default (locked) |
| Clouds | Soft wisps (FP sky) |
| Render distance | How soon haze owns the horizon |

Defaults already golden-hour biased — [SETTINGS.md](../ux/SETTINGS.md).

---

## Anti-goals

- Purple/neon sci-fi farm  
- Flat noon lighting as the brand look  
- Sparse Minecraft-scale metre cubes as the hero density  
- Photoreal PBR that fights palette cubes  
- Copying reference image pixels/assets into shipping builds  

---

## Open questions

1. Exact sunflower vs canola as Stage 5 crop IDs (both read as “gold carpet”).  
2. Whether Stage 2 grass field uses wheat-gold early or stays green scrub until crop unlock.  
3. Willow / birch as props vs world voxels only.  
4. Store facade voxel detail level vs simple coloured footprints for Stage 2 scenery.

## Related

[VISION.md](../VISION.md) · [MAP_IMAGE_GEN_PROMPT.md](MAP_IMAGE_GEN_PROMPT.md) · [../architecture/WORLD_AND_SAVES.md](../architecture/WORLD_AND_SAVES.md) · [../content/BLOCKS.md](../content/BLOCKS.md) · [../gameplay/FARMING_SIM_LOOP.md](../gameplay/FARMING_SIM_LOOP.md) · [../ux/MAP_UI.md](../ux/MAP_UI.md)
