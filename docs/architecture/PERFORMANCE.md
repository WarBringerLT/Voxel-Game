# Performance bible

Hard lessons from fine-cube / brick-ray engines (and the reference video author’s pain points). **Frame time is dominated by ray steps and edit/GPU sync churn — not by “how many cubes exist in the map.”** Target: **≥60 FPS** typical outdoor farm play, **~100 FPS** headroom on reference NVIDIA mid/high cards at 1080p/1440p with default settings, **≥57 FPS** worst-case acceptable dips (dense field + implement + moderate debris) before quality auto-scales.

Cross-links: [ENGINE.md](ENGINE.md) · [STREAMING.md](STREAMING.md) · [PHYSICS.md](PHYSICS.md) · [../ux/SETTINGS.md](../ux/SETTINGS.md)

---

## Locked brick size: **8³**

| Choice | Value | Why |
|---|---|---|
| Brick edge | **8 cubes** (inch-scale → ~20.3 cm brick) | Matches sparse **brickmap** practice used in fine-voxel ray engines with LOD rings: small enough that thin grass does not force huge “non-empty” bricks for skip logic; large enough that brick DDA stays cheap. Occupancy fits a **512-bit** mask. |
| Rejected 16³ / 32³ | — | One blade of grass marks a much larger brick non-empty → shadow/camera rays crawl more cells inside “almost empty” bricks (video pain). Coarser bricks also couple edit dirty regions to more GPU bytes per cut. |

LOD visual quality goal (video-style): promote a coarser ring when a **fine cube subtends ≈ one pixel** at the current resolution/FOV — detail you give up is detail you could not see.

---

## Video pain → engineered response

| Pain (observed class) | Failure mode | Our solution |
|---|---|---|
| Tractor into dense field → 20–30 FPS | Ray steps explode in filled near field; LOD not aggressive enough | LOD rings + render-distance setting; canopy/height skips; effect budget for shadows in grass |
| Falling cubes still **in world** → ~70 brick/GPU ops per cube; ~80k airborne | Each airborn cube = delete + write + dirty upload while moving | **Debris leave the world** while flying; reinsert only on rest; never keep motion inside brick store |
| Shadow rays crawl thin grass | Non-empty bricks with sparse solids | 8³ bricks + brick AABB/mask skip inside brick; **shadow step caps**; grass uses canopy band / cheap shadow LOD |
| Full-field cut → 4M+ airborne → ~2 FPS | CPU integrate + sync every cube | Mass-cut → **GPU flight plans** + representative visuals; bulk lands as **ground piles** (not 4M entities) |
| LOD pop / giant far cubes | Abrupt ring switch | Hysteresis + blend/morph window; ring radii from settings |
| “Cube count” blamed | Mis-profile | Instrument **ray step counts**, dirty bricks/frame, upload MB/frame, debris mode |

---

## Cost model

```
frame_ms ≈ present_overhead
         + (pixels × primary_steps × step_cost)
         + (pixels × shadow_rays × shadow_steps × step_cost)   // if enabled
         + sim_ms + streaming_ms + upload_ms + ui_ms
```

**Primary lever:** reduce **steps per pixel** (empty brick skip, height/canopy skip, LOD coarsening, max distance).  
**Secondary lever:** reduce **pixels** (render scale) and **shadow rays/steps**.  
**Edit lever:** never pay per-airborne-cube world sync.

### Frame budgets (indicative, 16.6 ms @ 60 Hz)

| Bucket | Soft cap | Notes |
|---|---|---|
| Primary visibility | ≤ 8.0 ms | March + shade |
| Shadows / sunbeams | ≤ 3.0 ms | First to degrade |
| Sim (player/vehicles) | ≤ 2.0 ms | Fixed tick OK |
| Debris (CPU tier) | ≤ 1.0 ms | Else promote GPU plan |
| Streaming workers | async | Must not stall render |
| GPU upload | ≤ 1.5 ms CPU map/copy | Cap bricks/MB per frame |
| UI | ≤ 0.5 ms | |

Reference GPU: **NVIDIA** discrete from day one (driver feature set + tooling). Quality presets assume that class; Intel/AMD may come later with lower defaults — not a Stage 1 blocker.

---

## Ray-step budget

Per primary ray:

1. **Max distance** = f(render distance setting, fog end).
2. **Brick empty skip** — missing page-table entry ⇒ jump to next brick face (Amanatides–Woo on brick grid).
3. **Inside brick** — bitmask / local AABB: skip empty regions; DDA only through possibly solid cells.
4. **Height-map skip** — if ray Y above column max solid, advance `t` to the plane of that max (or miss).
5. **Canopy skip** — optional min/max Y slab for sparse overhead foliage; rays missing the slab skip it.
6. **LOD ring** — beyond ring boundary, step in virtual cubes of size 2ⁿ (or sample brick-mip colour and treat brick as homogeneous).
7. **Hard step cap** — kill ray into fog colour if steps exceed `max_primary_steps` (setting-derived).

### Shadow / sunbeam rays

- Separate, stricter caps: fewer taps, shorter max distance, coarser LOD sooner.
- In `GRASS`/`LEAVES`-heavy bricks, prefer **brick-average transmittance** or skip self-shadow below a density threshold (setting: shadow quality).
- Sunbeams/godrays: screen-space or low-res radial samples — **not** full world shadow rays per pixel at Ultra unless budget allows.

---

## LOD rings (pixel-matched)

| Ring | Virtual cube | Enter when fine cube ≲ N px (indicative) | Role |
|---|---|---|---|
| 0 | 1× | always near | Gameplay truth, edits |
| 1 | 2× | ~1.0–1.5 px | Mid field |
| 2 | 4× | ~1 px at 2× already | Far |
| 3 | 8× / heightfield | horizon | Impostor |

`render_distance` setting scales ring radii in world cubes. Hysteresis: enter/exit thresholds differ by ~10–15% to stop thrash. Optional temporal blend (few frames) reduces pop the video showed with giant far cubes.

**Authoritative edits always at ring 0.** LOD is view-only.

---

## Debris leave-world + reinsert-on-rest

**Forbidden anti-pattern:** animate a cube by repeatedly deleting/writing world cells and uploading dirty bricks each frame (~tens of GPU syncs per cube × 80k = death).

**Required pattern:**

1. Cut removes solids from bricks **once** (batched dirty set).
2. Airborne representation is an **entity / GPU particle** — not a world voxel.
3. On rest (or mass-land): **reinsert** into bricks (pile consolidation) in bounded batches per frame.
4. Save path: **force-settle** all airborne into piles/deltas (see [WORLD_AND_SAVES.md](WORLD_AND_SAVES.md)).

Crowd thresholds and GPU flight plans: [PHYSICS.md](PHYSICS.md).

---

## Mass-debris GPU flight plans

When airborne count would explode (field cut):

1. Do not allocate 4M CPU entities.
2. Build a **flight plan buffer** on GPU: start pos, velocity params, land time, `block_id`, pile target cell.
3. Draw with instancing / compute; **visual-only** until land window.
4. Landing applies **pile stamps** in chunks across frames (stream into dirty upload queue).

Gameplay truth for bulk crop: **ground piles**, not inventory (LOCKED).

---

## Grass / canopy acceleration

- Keep grass as sparse solids but maintain **canopy min/max Y** and per-brick **solid AABB**.
- Shadow quality Low: no self-shadow in grass bricks.
- Prefer majority-mip for LOD rings so distant fields do not march every blade.

---

## Profiling hooks (required from Stage 1)

Debug HUD / CSV toggle:

- `primary_steps_avg/max`, `shadow_steps_avg`
- `bricks_resident`, `bricks_uploaded`, `upload_bytes`
- `debris_count`, `debris_mode` (CPU / GPU_PLAN / MASS)
- `dirty_bricks_queue`, `settle_stamps_this_frame`
- frame time buckets matching the budget table

Heatmap view: colour pixels by step count (video-style diagnosis that steps — not cube totals — are the cost).

---

## Auto quality (optional Stage 6, design now)

If rolling FPS &lt; 57 for &gt; 1 s: reduce shadow quality → lower sunbeams → shrink render distance one notch → lower clouds. Restore slowly when headroom returns. Never silently break gameplay sim rate.

---

## Related packages

`WP-E07`, `WP-E08`, `WP-E10`–`WP-E12`, `WP-P02`, `WP-P03`, `WP-S01`+ in [../WORK_PACKAGES.md](../WORK_PACKAGES.md).
