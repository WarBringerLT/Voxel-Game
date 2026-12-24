# Performance bible

**Frame time is dominated by ray steps and edit/GPU sync churn — not by “how many cubes exist.”**

## Reference hardware (**LOCKED**)

| Part | Spec |
|---|---|
| GPU | **NVIDIA RTX 3060 Laptop 6 GB** |
| CPU | **AMD Ryzen 5 5600H** |
| System RAM | **64 GB DDR4** available; game **working set target 10–24 GB** |
| VRAM | **6 GB** — stay conscious; brick atlas + cascades + flight plans must fit with headroom |

### FPS targets (1080p, default settings, this laptop)

| Scenario | Target |
|---|---|
| Typical farm play (LOD on) | **≥ 60 FPS** |
| Comfortable headroom / light scenes | **~100 FPS** aspirational |
| Worst acceptable dip (dense grass + mower + moderate debris) | **≥ 57 FPS** before auto-quality |

Cross-links: [ENGINE.md](ENGINE.md) · [STREAMING.md](STREAMING.md) · [PHYSICS.md](PHYSICS.md) · [../ux/SETTINGS.md](../ux/SETTINGS.md)

---

## Locked brick size: **8³**

| Choice | Value | Why |
|---|---|---|
| Brick edge | **8 cubes** (~20.3 cm) | Sparse brickmap / video-style LOD; thin grass skip; 512-bit mask |
| Rejected 16³/32³ | — | Nearly-empty large bricks punish shadow/camera steps |

LOD: coarsen when a fine cube subtends ≈ **one pixel**.

---

## Memory / VRAM budgets (3060 6 GB)

| Pool | Soft budget | Notes |
|---|---|---|
| CPU working set | **10–24 GB** | Stock streaming + deltas + audio + macro-summary tier (RAM, ≤ ~0.75 GB at Extreme); do not require >24 GB |
| GPU brick atlas / page table | ≤ **2.5 GB** | Resident hot/warm only |
| GPU coarse macro word grid | ≤ **2 MiB** | 1 × i32 per 64×64-cube block (max solid Y); side cap 1024 → ≤ 4 MiB absolute; presets 90 KiB (Near) … 1.9 MiB (Extreme@2.0) |
| Shadow cascades (default) | ≤ **256 MB** | e.g. 3 × 1024² depth or R8 occupancy |
| Debris / flight plan buffers | ≤ **256 MB** | Cap instances |
| Framebuffers / HI-Z / UI | ≤ **500 MB** | Render scale helps |
| Headroom | ≥ **1 GB VRAM** | Driver / spikes |

If VRAM pressure: shrink warm GPU residency first, then cascade resolution, then render scale.

### RAM working-set guidance

- Prefer memory-mapped / pooled chunk caches inside the 10–24 GB band.  
- Do not keep entire `homestead_01` fine bricks in RAM if streaming can cold-store them.  
- 64 GB machine is for comfort (browser/IDE/agents), not a license to ignore the 24 GB game cap.

---

## Video pain → engineered response

| Pain | Fix |
|---|---|
| Dense field 20–30 FPS | LOD + render distance + skips |
| Airborne still in world (~70 syncs/cube) | **Leave-world** debris |
| Shadow rays crawl thin grass | **Default cascaded heightfield/brick-mip shadows** (not uncapped world shadow rays) |
| 4M airborne → 2 FPS | GPU flight plans + **ground piles** |
| LOD pop | Hysteresis + blend |
| Blame “cube count” | Profile **ray steps**, dirty bricks, upload MB |

---

## Shadows (**LOCKED** default)

**Default: Cascaded heightfield / brick-mip shadow maps**

1. Build cheap cascades from **max-height / brick occupancy mips** (not per-blade ray walks).  
2. Sample in the primary marcher for sun visibility.  
3. Fits RTX 3060 VRAM; avoids the video’s grass shadow-ray crawl.

**Alternate (Settings → Shadow technique):** `Cascades (default)` | `Budgeted ray taps` | `Off`  
Ray taps use strict step caps + coarser LOD sooner — quality option for players who can pay. **WP-E10** ships Cascades working and Ray taps/Off as **selectable stubs** (`ShadowTechnique` in `voxel-march`; `--shadow` / F5 until WP-U02). Cascades sample the interim column max-Y heightfield with near/mid/far brick-mip strides (not cube DDA through stalks).

Shadow **quality** dropdown still scales cascade resolution / tap count.

---

## Cost model & frame budgets (16.6 ms @ 60)

```
frame_ms ≈ present
         + pixels × primary_steps × step_cost
         + shadow_cost (cascades ≪ uncapped rays)
         + sim + upload + ui
```

| Bucket | Soft cap |
|---|---|
| Primary visibility | ≤ 8.0 ms |
| Shadows / sunbeams | ≤ 3.0 ms |
| Sim | ≤ 2.0 ms |
| Debris CPU tier | ≤ 1.0 ms else GPU plan |
| GPU upload | ≤ 1.5 ms (capped bricks/MB; default **256 bricks or 1 MiB**/frame via `voxel-upload::UploadBudget`) |
| UI | ≤ 0.5 ms |

---

## Ray-step budget

Empty-brick skip → height-map skip → canopy skip → LOD rings → `max_primary_steps` hard cap.  
Instrument steps on the 3060 reference.

### WP-E07 (landed in `voxel-march`)

| Layer | Implementation |
|---|---|
| Empty-brick | Sparse page table miss + empty local AABB → skip cube DDA |
| Height | Dense brick-column min/max solid Y (with E03 `HeightMap` on CPU edits); jump onto `max_y+1` looking down; **XZ macro jumps** above max / empty so sky rays do not crawl empty Y stacks |
| Canopy | Per-brick solid AABB from occupancy mask; ray–AABB before cube DDA |
| Heatmap | F4 toggles step-count false colour (cool→hot); CPU `TraceStats` for A/B |

Baseline vs skips: `cargo test -p voxel-march skips_reduce_steps_vs_baseline_above_flat_ground -- --nocapture`.

### WP-E08 LOD rings (landed in `voxel-march`)

| Knob | Default | Role |
|---|---|---|
| `ring1_enter` | 96 cubes | Promote to 2× virtual cubes |
| `ring1_exit` | 72 cubes | Demote to 1× (hysteresis band) |
| ring2 (derived) | `2×` enter/exit | Promote to 4× for far outdoor fields |

Far 2×/4× sampling OR-merges fine cells and steps DDA by scale — fewer voxel steps past the near ring. CPU: `TraceOptions::with_lod` / `lod_near_is_fine_far_is_coarse_and_cuts_voxel_steps`.

### Render-distance overhaul — measured results (2026-12-24, Phases 1–3)

Honest framing: Phase 3 is a **tail/cost-model change** (worst-case steps),
not an FPS win; the probe deltas are within measurement noise. The real
wins are playability (no drop-spam, no loading hang) and bounded worst-case
frame cost.

**Marcher cost (Phase 3, `march.wgsl` + `cpu_trace.rs`):**

- Far band (past the coarse-tier entry) is capped at `entry + 128` steps
  (`FAR_STEP_BUDGET`); `MAX_TRACE_STEPS = 512` stays near-band-only.
  Per-frame start dither (`hash21(clip.xy + jitter.xy·1024)`) is resolved
  by the existing TAAU; `select_lod` hysteresis untouched.
- Sky shortcut: rays whose entire in-clip path the macro tier proves
  solid (`macro_path_proven`, ≤256-cell DDA lookahead) end via the normal
  miss/fog path instead of marching to `max_trace`. Only a word ≠ EMPTY
  may end a ray early (soundness gate).
- Measured worst-case steps @1280×720, 10 views: max 512–519 →
  coarse-entry+128 (aerial 512→130, expanded 519→138, farmyard 518→142,
  road 306→194, standing 317→175). >128-step share ≈ flat (road
  2.68→2.69 %) — those are legitimate near-band rays.
- Sampling-error cost (budget cuts far hits to sky): 6/10 views
  pixel-identical; aerial 0.021 %, farmyard 0.120 %, road 0.285 %,
  standing 0.831 % of pixels differ — all confined to narrow horizon
  bands (seam concentration ~29–32×); sky pixels 0.0000 % diff. Shimmer
  A/B (8 jitter phases): flat, worst-case fireflies unchanged.
- 1080p Extreme probes (eye_north / rise_25m / aerial_70m, F3 wall time):
  before 33.15 / 33.29 / 33.25 ms vs after 34.79 / 31.98 / 31.24 ms —
  inside the ±1.5 ms noise band (3-run baseline). Owner manual Extreme
  run owed (CP5 package).

**Residency (Phase 1 + T1.10 fix):**

- Water-mark eviction (0.85 latch / 0.60 drain) + starved-adder fixes;
  drop-spam replaced by once-per-crossing info logs.
- **T1.10:** the streamer's requested window is capped at the eviction
  high water (0.85 × 4,194,304 = 3,565,158 bricks) at both computation
  sites. Before: Extreme requested 3,725,315 ⇒ the `loading.rs` gate
  (`resident ≥ expected`) was unsatisfiable ⇒ **loading hung at Extreme**.
  After: window 3,563,010 ≤ high water ⇒ load completes (probe-proven).
- **Watch item (zero-headroom churn):** with the window sitting exactly
  at high water, sustained motion drains to 60 % while the streamer
  refills — observed once as 135,410 dropped bricks + a 100 ms sim stall
  during an aerial probe measurement. The owner's Normal auto-path has
  ~27 % headroom and never trips it. If the manual Extreme run shows
  hitching, the concrete follow-up is a headroom margin
  (window ≤ high water × ~0.95). Owner decision.

**Macro tier cost (Phase 2):** measured ≈ 0 (road view 1280×720 @2 M:
30.1 ms ON vs 30.4 ms OFF, RTX 3060 Laptop). RAM ≤ ~727 MiB at Extreme
(≈ 3 % of the 10–24 GB band); GPU word grid 90 KiB (Near) … 506 KiB
(Extreme) … 1.89 MiB (Extreme@2.0) — see budget table above.

Evidence: `AI/PR_RENDER_DISTANCE_TASKS.md` (SSOT, T1.x–T3.x rows + CP
log); captures/probes under `%TEMP%\opencode\t3_evidence\` (temp).

---

## Debris leave-world + GPU plans + piles

Forbidden: animate via per-frame world rewrite.  
Required: entity/GPU plan while flying; **pile** on rest; force-settle on save.  
Crowd → GPU plans; field-scale → mass piles ([PHYSICS.md](PHYSICS.md)).

**WP-E09:** crate `voxel-debris` — cut once, then ≤1k CPU entities fly with `BrickMap` dirty count staying 0. Drawer is instanced cubes after the marcher. Pile stamp / GPU plans remain P01–P03.

---

## Map size 1280×1280 m

Envelope is **~16×** the original 320² area (4× linear vs 320; 2× vs interim 640). Contracts:

- Stream rim cold; do not keep entire fine brick set warm.  
- Map UI uses **atlas**, not a second march.  
- Gentle hills are LOD-visible height, not cliff meshes.  
- Profile working set still **10–24 GB** target — cut LOD / residency before raising the ceiling.

## Dense foliage (art direction)

Owner refs show **carpet-density** wheat/flowers at inch scale ([../art/ART_DIRECTION.md](../art/ART_DIRECTION.md)). On the 3060 this is the stress case (tractor-in-field FPS pain class).

| Rule | Why |
|---|---|
| Cut never keeps motion in world bricks | Avoid 70× syncs/cube |
| Canopy min/max + brick AABB | Rays skip thin stalk bricks when possible |
| Cascades for shadows (not uncapped stalk rays) | Golden-hour long shadows without crawl |
| Haze owns far field | LOD can coarsen gold carpets early |
| Auto-quality: sunbeams → fog quality before nuking near crop read | Preserve fantasy |
| Mass mow → GPU plans + piles | Full-field cut |

Instrument `primary_steps` in dense gold fields as a named benchmark scene (WP-E11).

---

## Profiling hooks (Stage 1+)

### Perf overlay (`voxel-perf-hud`) — WP-E12

Owner-facing panel (F3, **on by default**; wired in `voxel_game`). This is **WP-E12**; one HUD only — later Stage 1 lines (ray steps, dirty bricks, upload MB) **extend this panel**, they do not invent a second overlay.

**Visibility gating:** timing collection — prof scope markers, GPU timestamp queries, host sampler, lag-spike log (`perf_spikes.log`) — is gated on F3 overlay visibility; F3 remains **on by default**. While hidden: no per-frame scope markers, no GPU stamps, sampler paused, `perf_spikes.log` not written. Opening F3 clears stale pre-hide rows; the table fills in over ~1 s (avg window). `--no-overlay` starts hidden **and** not collecting.

| Crate | Role |
|---|---|
| `engine/crates/voxel-perf-hud` | Frame stats, host sampler (CPU/RAM/GPU), WGSL panel |

**Text/UI choice (docs were silent):** embedded 5×7 monospace bitmap font + one WGSL pass. Menus (WP-U01) should reuse that drawer (or extract it) rather than throw it away for a second stack.

**Metric contract (labels also appear on the panel):**

| Line | Definition |
|---|---|
| FPS | Frames in the last **1.0 s** ÷ window span |
| Low (1% avg) | Mean of the slowest `ceil(n×1%)` frames in the window, as FPS |
| High (99% avg) | Mean of the fastest `ceil(n×1%)` frames in the window, as FPS |
| Frame | Mean frame time (ms) in the window |
| CPU process | This process, **% of all logical CPUs** |
| CPU system | Whole-machine busy % |
| RAM | Process RSS/working set in **MiB**, and **% of physical system RAM** (denominator shown) |
| GPU util / VRAM | NVML when present; else **n/a** (never crash) |
| Overlay | CPU µs of the last panel encode (shown as ms) |

Host sampling runs on a **background thread**. Missing GPU sources must show **n/a**.

Still planned on the same panel: primary/shadow costs, bricks resident/uploaded, debris mode, ray-step heatmap. E11 acceptance still needs those counters visible (may share this panel).

Auto-quality if FPS &lt; 57 for &gt;1 s: shadow quality → sunbeams → render distance → clouds → render scale.

---

## Related packages

`WP-E07`–`WP-E12`, `WP-P02`–`P03`, `WP-S*` — [../WORK_PACKAGES.md](../WORK_PACKAGES.md).
