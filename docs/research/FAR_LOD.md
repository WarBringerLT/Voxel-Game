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
They scale with **LOD Distance** and **Far LOD Distance**.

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

## Not done here (next steps)

* **Clipmap streaming:** the proxy only needs column max/min + one summary
  per column, so far tiles can stay resident without their bricks
  (the full `homestead_01` would need ~35 M bricks; the atlas holds ~4.2 M).
* **Wind on the proxy:** cheap per-column sway, faded out before the near rings.
* **Irradiance probes** from brick summaries for bounce light under canopies.
