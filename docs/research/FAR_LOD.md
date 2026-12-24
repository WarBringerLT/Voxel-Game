# Far LOD: brick boxes + field proxy

Distant terrain should cost what it looks like, not what it is. Past a few
cubes per pixel the marcher stops stepping cubes and draws coarse stand-ins
that keep the same silhouette and colour. Idea source: tile / aggregate
rendering of distant vegetation (a forest is drawn as "forest", not as
trees). Code: `engine/crates/voxel-march` (`shaders/march.wgsl`, `skip.rs`,
`renderer.rs`), `engine/crates/voxel-upload/src/batch.rs` (brick summaries).

## The two far LODs

| LOD | Starts at | What draws | Saves |
|---|---|---|---|
| Rings 0–2 (unchanged) | 0 / 384 / 768 cubes × LOD Distance | 1×, 2×, 4× virtual cubes | — |
| **Ring 3: brick boxes** | ~4 cubes per pixel (≈ 90 m at 1080p, 70° FOV) | each brick = its tight solid AABB, one colour | the cube DDA inside every far brick + 4 colour probes per pixel |
| **Field proxy** | ~5 cubes per pixel (≈ 112 m at 1080p), jittered ±8 % per column | each **heightfield-safe brick column** = one prism (column min → max), no page probes while marching | all per-brick work over fields and open ground |

Both start distances follow the pixel footprint (`grade.w`, radians per
pixel of the traced image), so a lower Render Scale or a smaller window
moves them closer, and never start inside ring 2 (`≥ 1.25 × ring-2 enter`).
They scale with **LOD Distance** and **Far LOD Distance** (View distance
moves the far clip and the streamed land radius, not the far-LOD starts).

### Heightfield-safe columns

`ColumnSkipGrid` now counts, per brick column, the cube columns that have
**air under a solid cube** above the column's lowest brick (`overhang`). A
column is safe when `overhang ≤ 16` of 64 (`PROXY_MAX_OVERHANG`): crops,
grass, roads, soil and ploughed ground pass; tree crowns, roofs, the barn
and anything floating do not and keep the normal path (ring 3 still helps
them). Safety is packed into the GPU min word (`min − 2^28`,
`PROXY_SAFE_BIAS`) so the column buffer layout and every old emptiness test
(`min <= max`) are unchanged.

The prism is never used for the column a ray **starts** in (shadow rays leave
fine surfaces that sit under their own column's top).

### Brick summaries (colour without cube reads)

`voxel_upload::brick_summary` runs once per streamed brick (cells are on the
CPU then) and is stored in the two spare header words:

* `aabb_min.w` — **top**: two most common topmost ids over the 64 cube
  columns + share of the first + coverage (columns holding anything).
* `aabb_max.w` — **side**: two most common ids of cubes with air beside them
  in the top three layers + share + relief (how much stands free; flat
  ground = 0).

Proxy top colour blends **ground** (the brick under the top brick, darkened
by the canopy) and **crop** (top → side by relief at grazing angles) with
the share of plant actually seen:
`seen = 1 − (1 − coverage)^(1/|dir.y|)`. Looking down you see soil between
rows; across the field you see a wall of wheat.

### Lighting

Far hits share the one `sun_visibility` call in `shade()` (a second inlined
`trace_world` doubled the shader and crashed lavapipe). Up-facing far
surfaces use the existing heightfield cascade; side faces trace with ring 3.

## Settings and debug

Settings → **LOD** tab (all live, saved in `settings.json`):

| Row | Default |
|---|---|
| Far Brick LOD (8× boxes) | On |
| Far Field Proxy | On |
| Far LOD Distance | 100 % (50–200 %) |
| LOD Debug Tint | Off — blue 2×, green 4×, orange brick boxes, magenta field proxy |

Render Distance (Video) now goes to 200 % (16384 cubes ≈ 416 m).

## Measuring (`--lod-shots`)

`voxel_game --lod-shots DIR` loads the farm, then for each view × config
(`off`, `boxes`, `proxy`, `both`, `tint`) times 24 presented frames, writes
`DIR/<view>_<config>.ppm` and `DIR/lod_report.txt` (ms per frame), and
exits. See `game/README.md` → *Launch arguments for quick tests*.

Lavapipe (software Vulkan, 640×360, full `walkable_test_01` farm), ms per
frame — relative only, the RTX 3060 is far faster:

| View | off | boxes | proxy | both |
|---|---|---|---|---|
| eye_north (standing) | 328 | 304 | 332 | 318 (−3 %) |
| rise_25m (25 m up) | 466 | 335 | 333 | 311 (−33 %) |

Eye-level views are dominated by near rings, so they barely change; the win
grows with how much of the frame is far terrain (elevated views, the full
1280 m map later).

## Field edges (2026-12-13 fix)

Owner report: a field beside a road, seen from 10–40 m at a low angle,
"sometimes" showed its outer side as the field's carved-out inside (a
cross-section) instead of its real edge. View `field_edge_side` in
`--lod-shots` reproduces it on `walkable_test_01`. Two causes, both fixed:

1. **Hollow interior open to the road (the main look).** Tall ripe crops are
   generated hollow more than `EDGE_FULL` (48) cubes in from a plot's edge:
   only the head and a 4-cube collar stand, 18 cubes above the soil, so rays
   skip the empty mid bricks. A plot's `edge` is measured to the roads,
   tracks, yards and margins that bound it, but the two **tutorial fields**
   measured it to their rectangles only, and the farm driveway runs over
   both rectangles. Along the driveway the visible edge was therefore
   hollow: from the road you looked under a floating canopy at the soil
   floor (the reddish furrowed "strip" in the owner's screenshot) and at the
   inside of the field. The 48-cube rim at the rectangle's own edges was
   full, which is why only some edges looked wrong. Fix: `Fields::surface`
   (voxel-walkable-map) measures tutorial edges to the nearer of the
   rectangle and the same open ground ordinary plots use; the tutorial
   margin distance is square-cornered like the margin itself. Generator
   version 18 (19 once merged with the crop calendar start stages). Test `hollow_crop_interior_is_never_near_open_ground` checks
   every hollow plot column has field all round it within the full rim.
2. **LOD rings 1×/4× flicker (all fields at 10–20 m).** `select_lod_near`
   in `march.wgsl` had both `select()` calls with their arguments swapped
   (WGSL `select(f, t, cond)` returns `t` when `cond` holds). From ring 0
   a ray jumped to **4×** at the 1× edge (~10 m), and from 4× inside the
   ring-2 exit it dropped back to **1×**, so between ~10 and ~15 m the ring
   alternated 1×/4× per brick step and up to ~20 m it was 4×; ring 1 (2×)
   was only ever used for one step. Crop walls there were drawn as solid
   4-cube blocks with 1× stripes, and the pattern moved with the camera.
   Fix: plain branches matching `lod::select_lod`. GPU test
   `tests/shader_lod_rings.rs` cuts both WGSL functions out of the real
   shader, runs them in a compute pass and compares every (ring, distance)
   pair with the CPU rings.

Not causes (checked): ring 3 boxes and the field proxy start at ≥ 24 m and
only draw columns whose bricks are already a full stalk wall at the rim
(hollow canopy columns are not heightfield-safe, so the proxy never covers
them); `sample_virtual_cell` coverage and side colours match the 1× look once
the rings are right (`field_edge_road`, `off` vs `--lod-distance 2`).

**Cuts stay correct.** Working a column (`set_cover` / `set_worked`) queues
its 16 × 16 tile and the 8 around it for `fill_hollow_stalk`, and
`stamp_budgeted` runs those fills before any stamp, so a cut strip exposes
full stalks, never the hollow interior. The edits reach the GPU through the
normal path: `upload_queue.enqueue_dirty` → `ResidentBrickSet::apply_batch_owned`
recomputes each touched column's `ColumnSkip` (min/max/overhang, so proxy
safety follows the new stalks) and its tile max, and every re-uploaded
brick gets a fresh `brick_summary`.

## Not done here (next steps)

* **Clipmap streaming:** *partly done* by the coarse macro tier
  (T2.3/T2.4, 2026-12-24): one `i32` word per 64×64-cube block (max solid
  world Y, `i32::MIN` = empty) keeps far tiles' silhouettes resident
  without their bricks — `march.wgsl` samples fine bricks → coarse tier →
  height-grid/void, so far detail inside the streamed disc degrades to a
  coarse summary instead of going absent (the old "cube below" fallback
  void hole is gone). Remaining: per-column min/max + summary proxy data
  for field-accurate far tiles beyond the brick disc (the full
  `homestead_01` would need ~35 M bricks; the atlas holds ~4.2 M).
* **Wind on the proxy:** cheap per-column sway, faded out before the near rings.
* **Irradiance probes** from brick summaries for bounce light under canopies.
