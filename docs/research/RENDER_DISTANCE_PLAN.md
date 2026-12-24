# Render distance, LOD residency & view-settings unification (plan v2)

Status: **Phases 1–3 implemented** (2026-12-23 … 2026-12-24 — see
`AI/PR_RENDER_DISTANCE_TASKS.md`); P3.3 FSR 2 deferred (owner decision,
T5.1). Owner goal: 60+ FPS at 1080p with a
large view distance on the 3060 Laptop 6 GB, no render-scale reduction.
Branch `feat/voxel-props` is the current base; PR #133 merge state unchanged.
Includes the T1.10 regression fix (2026-12-24): the streamer's requested
GPU window is capped at the eviction high water, which removed the Extreme
loading deadlock found during Phase-3 probing.

**v2 changes:** owner answers to §7 folded in (preset granularity kept;
macro granularity decided; FSR explained, decision deferred); web-research
findings from `AI/research/render-lod-web-findings.md` (subagent,
2026-12-22) merged with citations; new §8 (engine assessment, owner
question) and §9 (codebase answers to the research open questions).

Related contracts: `docs/architecture/PERFORMANCE.md` (budgets, locks),
`docs/ux/SETTINGS.md` (the setting rows), `docs/research/FAR_LOD.md`
(existing ring-3 proxy design), `docs/research/WGPU_VULKAN_3060.md`
(device limits), `AI/research/render-lod-web-findings.md` (web sources).

## 1. Problem statement

1. **Console spam / playability cliff.** At view distances above Normal the
   log fills with `resident: full; dropped BrickPos { ... }` at the far
   edge of the streamed window. The owner reports the game is "basically
   unplayable" until the distance is lowered.
2. **Two confusing distance settings.** The Video tab has a *Render
   distance* slider (0.5–2.0×) *and* a *View distance* click-to-cycle
   preset (Auto → Extreme). The name "render distance" suggests the latter.
3. **Resolution scaling must drop below 100 %** to hold 60 FPS at large
   distances.

## 2. Root causes (mapped to code)

### 2.1 The spam: presets exceed the hard residency cap, with no eviction

| Setting | Value | Source |
|---|---|---|
| Atlas hard cap `MAX_RESIDENT_BRICKS` | 4,194,304 (4.0 Mi bricks, 16 parts × 262,144) | `engine/crates/voxel-upload/src/resident.rs:20`, `:48` |
| Cell budget | 1 byte/cell ⇒ 8³ brick = 512 B; ~2.0–2.2 GiB at full cap | `resident.rs:19` |
| Atlas storage | 16 storage-buffer parts (128 MiB cells each = the **portable per-binding storage limit**), created in `renderer.rs:405-420`; grow on demand by powers of two (`renderer.rs:978-1013`, `grow_atlas_capacity`) | verified 2026-12-22 |
| `GPU_BRICK_WINDOW` (Normal preset) | 2,600,000 bricks (~1.25 GiB) | `game/src/loading.rs:31` |
| Preset budgets Far / VeryFar / Extreme | 4.5 M / 7 M / 10 M bricks | `game/src/settings.rs:967-993` |

`BrickStreamer::set_limits(max_bricks, half)` (`stream.rs:477`) sizes the
column window to `max_bricks`, then `choose_rings` picks ring counts up to
that budget (`stream.rs:824`). Once the resident set is full,
`ResidentBricks::upsert_brick` (`resident.rs:167-189`) **warns and drops**
every new brick: the streamer keeps re-requesting the same outer-ring
columns (its ring choice is bounded by `max_bricks`, not by residency), so
the spam is continuous. Two compounding bugs:

- **Bug A (capacity):** Far/VeryFar/Extreme request more bricks than the
  atlas can hold *by construction* (4.5 M > 4.0 Mi). The `settings.rs`
  comment ("300 m needs ~25 M bricks = 16 GB") shows the numbers were
  aspirational. The cap itself is **software**: 16 parts × the portable
  128 MiB storage-binding limit (§9, Q8) — growable in principle, but
  `PERFORMANCE.md` budgets the GPU brick atlas ≤2.5 GB soft, and on a 6 GB
  card that budget is shared with framebuffers, TAA history and the
  vehicles/props passes. Growing the fine atlas is the wrong lever; the
  right lever is §4 P2.
- **Bug B (no eviction):** `resident.rs` only frees on explicit removals;
  there is no distance-ranked LRU. `REMOVE_BUDGET_FACTOR = 2` gates
  *streamer* removals, but with a full atlas nothing drains, so adds keep
  failing (`stream.rs:638` waits for removals while removals cannot keep up
  with re-adds of dropped columns).

The visible symptom positions (x≈1050, z≈720) are exactly outer-ring
columns of the follow-window at the far preset.

**Research validation:** this is the textbook failure GigaVoxels was
designed to prevent — a small GPU "brick pool" backed by a full CPU/RAM
cache with paging, where "the pool being full is *normal*; the fix is
eviction + re-request, not a bigger pool" (Crassin et al., SIGGRAPH/Euro-
Graphics 2009, gigavoxels.inria.fr). wgpu 31.0.1 has **no sparse
residency / bindless** support (verified against the complete
`wgpu::Features` list, docs.rs v31.0.1; tracking issue gfx-rs/wgpu#3637),
so there is no driver-level fix — app-level eviction is the only path.

### 2.2 The two settings do different things

| Setting | What it scales | Code |
|---|---|---|
| *Render distance* slider (0.5–2.0) | March far clip only: `max_trace = 8192 × scale` cubes (8192 ≈ 208 m base, 2.0 ⇒ ~416 m) | `renderer.rs:828`, `settings.rs:789`, clamp `:1165` |
| *View distance* preset | GPU brick budget + skip-grid half (`gpu_bricks`, `grid_half`, derived land radii ~85–215 m) | `settings.rs:900-1017`, wiring `session.rs:277-289`, `overlay.rs:631-640` |

They are orthogonal (trace clip vs streamed residency) but the labels imply
otherwise, producing the "hollow world" edge where geometry is streamed but
the clip cuts it, or the clip runs past the streamed window into void.

### 2.3 Why 60 FPS breaks at large distance (per-frame cost model)

Per-pixel march cost grows with the *distance band* walked:

- `max_trace` (far clip) sets ray length; `MAX_TRACE_STEPS = 512`
  (`cpu_trace.rs:41`) is shared by CPU and GPU traces.
- The pre-pass proves air with the height grid until ring-1 enter
  (`march.wgsl`, beam on when `skips.height`), then walks the skip grid
  (1 word/column, 8 B) with LOD rings 2×/4× (`lod.rs`, `gpu_radii`).
- Ring 3 = per-brick tight AABB boxes (`FAR_LOD.md` line 15; the AABBs live
  in the 112 B `GpuBrickHeader`, `batch.rs:367-373`) + the procedural field
  proxy. The proxy is cheap but only covers *fields*.
- Bricks beyond residency fall back to "the cube below"
  (`march.wgsl:1669`) — missing far detail becomes coarse/incorrect rather
  than absent, but only where a coarse summary exists.

At Far+ the GPU walks a longer band (clip up to 416 m) whose outer part is
void-fallback (wrong) or proxy (fine), while the CPU streamer thrashes
(Bug A/B) and re-uploads dropped columns (256 bricks / 1 MiB per poll,
`voxel-upload/src/budget.rs`), stealing frame time.

## 3. Research answers to the owner's questions

### 3.1 "Nvidia drivers / CUDA cores — how does Minecraft do 256 chunks?"

Short answer: **CUDA is not usable by this engine, and Minecraft's
distance is not GPU-memory-bound the way we imagine.** (Full source list:
`AI/research/render-lod-web-findings.md` §8, items 1–33.)

- **CUDA: no, definitively.** wgpu 31 + Vulkan (`engine/Cargo.toml`) has no
  CUDA path, and there is no "extra" CUDA capacity anyway: a Vulkan compute
  shader already occupies the same Ampere SMs — "using CUDA cores" for a
  ray-marcher gains nothing (NVIDIA CUDA Programming Guide §4.22;
  r/GraphicsProgramming practitioner consensus). CUDA↔Vulkan interop
  exists at driver level but reaching it from wgpu means raw-Vulkan hal
  hacks + a C++ toolchain: Windows-centric, fragile, high maintenance.
  Verdict: do not pursue; it is not a shortcut to render distance.
- **wgpu is current:** repo pins wgpu/naga 31.0.1 (2026-12-05), the latest
  release — zero upgrade delta. v31 extras relevant to us:
  `UNRESTRICTED_BYTES_PER_ROW` (tight brick writes), DXGI-swapchain option
  for Vulkan on Windows (steadier pacing, default-off), Reflex
  (`VK_NV_low_latency2` via hal), experimental RT pipelines (not for us;
  see §5). **No sparse textures/buffers/residency** (see §2.1).
- **What "Nvidia drivers" actually buys us** (all in-repo, no driver
  tweaks): persistent pipeline cache (`Features::PIPELINE_CACHE`, Vulkan —
  kills first-run SPIR-V compile stutter), the Reflex low-latency hook,
  the DXGI swapchain option, and keeping VRAM headroom so the driver never
  spills to system RAM (spilling = PCIe thrash + stutter; our eviction is
  what prevents it). Everything beyond that is placebo for a well-behaved
  Vulkan app.
- **Minecraft's "256 chunks":** two different things. Vanilla Java MC at
  high distance is CPU/mesh-bound (single-threaded chunk build + meshing +
  upload), which is why Sodium rewrites the pipeline for 2–3× FPS. The 256-
  chunk experience is really **Distant Horizons**: it *changes the
  representation* — per-chunk LOD summaries (heightmap-style), generated
  async, cached to disk (~2.5 GB for 4096-block radius ⇒ summaries are
  ~0.1 % of full voxel data), rendered as simplified geometry with quality
  falling off by distance. It does not stream real chunk geometry that far.
  Lesson (validated by our own numbers): huge render distance = **different
  (coarser) representation at distance**, generated off the critical path,
  cached persistently. That is exactly §4 P2.

### 3.2 "Far stuff matters less — keep it in system RAM" (64 GB available)

Exactly the right instinct — it is the GigaVoxels design, and it matches
`FAR_LOD.md`'s open "clipmap streaming" item. Numbers:

- Fine bricks are 512 B/brick. A macro-block summary (height + occupancy,
  8³ fine bricks per block) is ~2.6–16 KB vs 512 B × 512 = 256 KB of fine
  bricks ⇒ **16–100× cheaper per world volume**. Distant Horizons' disk
  footprint (~0.1 % of full data) shows the same ratio at planet scale.
- RAM residency of coarse data for the full streamed disc is trivial for
  64 GB (a few hundred MB at ring-2 granularity), eliminating void-fallback
  inside the streamed disc at any distance.
- **PCIe is not the constraint:** the 3060 Laptop is typically PCIe 4.0 x8
  (~12–16 GB/s; exact lanes vary by OEM — check GPU-Z, §9 Q5). At 60 fps a
  sustained 4–6 MB/frame is comfortable (~0.3 GB/s); 1,000 bricks = 0.5 MB,
  so refilling an entire evicted ring costs ~1–2 ms of PCIe time. Bandwidth
  is abundant; allocation churn and sync are the real costs (wgpu#9123:
  batch `write_buffer`, reuse atlas slots, never create/destroy buffers per
  brick).

### 3.3 Proof the architecture class is right (new in v2)

**Svet** (IgorKonovalov/voxel-engine, Apache-2.0/MIT): streaming 10 cm
voxels ray-marched in wgpu/WGSL compute; near field marched, distant
terrain to ~1 km drawn as a **three-level clipmap** (raster far-field);
includes **FSR 2**; target baseline **60 fps @ 1080p (FSR 2 at 2×) on a
6 GB card** (GTX 1660 class). This is our engine class, our VRAM class,
our target — and their public architecture/NFR docs are worth studying as
reference (not dependency; pre-alpha). Combined with GigaVoxels (eviction)
and Distant Horizons (LOD-at-distance), the design in §4 is not speculative:
every piece has a working precedent.

## 4. The plan

### Phase 1 — Stop the bleeding (small, safe, no new systems) — **DONE (PR A, 2026-12-23)**

**P1.1 Keep the fine-grained preset ladder (owner decision, §7 Q1).**
Do NOT drop VeryFar/Extreme. Instead:

- Reconcile each preset's `gpu_bricks` with reality: the **fine-brick**
  budget may grow to the atlas cap (4.0 Mi − 64 K slack for headers/skip),
  but presets whose land radius exceeds what the fine atlas can hold are
  *labelled honestly* and backed by the coarse tier (P2). Until P2 lands,
  a preset above the fine cap degrades gracefully (P1.3 eviction) instead
  of spamming.
- Owner wants **more granularity as currently is**: keep the 5-step ladder
  and add intermediate steps where the gaps are wide (e.g. between Normal
  and Far). After P2, the ladder can extend further (each step = larger
  far-tier radius) because coarse distance is cheap — that is the payoff
  for keeping the presets.
- `settings.rs:967-993` re-derived; the aspirational comment deleted.

**P1.2 One distance control in the UI.**
Merge the two rows into a single **"View distance"** control: a slider
0.5–2.0 that sets *both* the trace clip and the streamer budget/grid from
one place (`resolve_distance(settings) -> Resolved` in `settings.rs`), so
the clip never runs past the streamed window (`clip =
min(max_trace, streamed_land_radius × 1.05)`). The click-to-cycle preset
stays as a quick path labelled "distance presets" — it jumps the same
slider + budget together. Removes the hollow-world edge and the duplicate
labels with one change of semantics.

**P1.3 Eviction instead of drop (GigaVoxels policy).**
`resident.rs`: replace warn-and-drop with **distance-ranked eviction** in
`upsert_brick`'s full path. Policy (from the research, §4 of findings):

- rank key = brick column distance to focus (updated on `set_focus`);
  there is currently **no per-brick last-hit tracking** (§9 Q2) — add a
  cheap hit counter or distance key at insert.
- **high/low water marks** with hysteresis: evict down to ~60 % of cap when
  full at ~85 %+ high-water, so the boundary does not thrash.
- **pin** coarse/header data (small, always needed — ring-3 boxes live in
  headers, §9 Q3).
- **velocity prefetch**: evict opposite to camera movement direction so
  moving forward does not evict-then-immediately-refetch.
- log **once per window change**, not per brick.

This converts the spam into a graceful rolling window: at any budget, the
outer ring becomes a buffer instead of a failure. Hook lives where capacity
lives (`ResidentBricks::evict_farthest(focus, n)`); the streamer decides
when to call it.

**P1.4 Log hygiene.** Rate-limit the residency warning to 1 line/second
with a counter so future regressions stay visible without spamming.

*Verification:* `cargo test -p voxel-upload` (eviction tests: full atlas +
far insert ⇒ furthest evicted, no panic; water-mark hysteresis),
`cargo test -p game` (settings clamp), manual run at Extreme 60 s: log
silent, frame time flat, no void ring.

### Phase 2 — Two-tier residency (the real fix; makes the big presets real) — **DONE (2026-12-23/24; evidence in `AI/PR_RENDER_DISTANCE_TASKS.md` T2.1–T2.6)**

**P2.1 Macro-block summaries in RAM — granularity 8³ (decided, §7 Q3).**
A macro block = 8³ fine bricks (512 bricks, 2⁹ cells). Rationale for 8³
over 4³: it matches the existing LOD ring ratios (1/2/4×), aligns with
GigaVoxels' pyramid octrees, and halves the per-block metadata overhead
versus 4³ while still giving silhouette-correct far shapes. New module
(suggest `voxel-stream::macros` or inside `voxel-upload`): toroidal window
of macro blocks keyed by (bx/8, bz/8), each holding a height field (u16
per column) + occupancy summary (1 bit/cell, or 8-bit material class where
lighting needs it), target ≤ 8 KB/block typical. Sized to the *streamed
disc* (not the GPU window): at `STREAM_GRID_HALF` = 1300 the full window
is a few hundred MB RAM at ring-2 granularity. Loaded from the frontier
chunk cache (`frontier.rs` `world_cache_bytes()`), resident until
`DROP_RADIUS`. **Reuse the field proxy's heightfield columns where
possible** so there is one summary pipeline, not two (§9 Q6).

**P2.2 Coarse visibility buffer on the GPU.**
The skip grid becomes two-tier: fine tier (current 1 word/brick column
within `gpu_bricks`) + coarse tier (1 word/macro block, full disc) in a
second buffer. `march.wgsl` sampling order: fine bricks → coarse tier
(silhouette-correct occupancy, no per-brick detail) → height-grid/void
fallback (only beyond the disc). This removes the `march.wgsl:1669`
wrong-detail fallback inside the streamed disc and realises FAR_LOD.md's
"far tiles can stay resident without their bricks" (line 146).

**P2.3 Upload path.** Macro blocks upload as words, not bricks: a full-disc
refresh is a few MiB — fits the 1 MiB/poll budget with headroom, 256-brick
cap untouched. Follow wgpu#9123: few large batched `write_buffer` calls,
persistent-mapped buffers for the coarse tier, never per-block buffers.
`UNRESTRICTED_BYTES_PER_ROW` (v31) removes 256-byte pitch pain if parts
become textures.

*Verification:* macro round-trip vs `BrickMap` unit tests; screenshot diff
at ring boundaries; FPS probe at Extreme with the cap removed.

### Phase 3 — Marcher cost + upscaling (the 60 FPS floor) — **P3.1 + P3.2 DONE (2026-12-24); P3.3 FSR 2 deferred (owner decision)**

**P3.1 Step budget by distance band.** Rays entering the coarse tier use
larger DDA steps (the coarse word proves occupancy at 8³ granularity);
`MAX_TRACE_STEPS = 512` stays for the near band only. Target: far-band
rays ≤ 128 steps. Standard practice: cap steps per pixel, dither the start
offset per frame, let temporal accumulation resolve the noise (GigaVoxels
+ marcher convention; our TAAU already accumulates).

**P3.2 Sky/miss-ray shortcut.** Rays exiting the streamed disc with
occupancy proven at the macro tier terminate at disc edge + fog, not
`max_trace`. Cheap win at high view distance where most pixels are sky.
Optional later: HiZ/depth-prepass early-out (reuse last frame's depth;
GigaVoxels uses occlusion to guide production).

**P3.3 Upscaling — FSR 2 is now realistic (owner decision deferred).**
*What FSR is:* FidelityFX Super Resolution, AMD's open-source (MIT)
upscaler — render internally below output resolution (FSR 2 Quality ≈ 67 %
linear, i.e. 1280×720 → 1920×1080), then reconstruct + sharpen using
previous frames. Net effect: near-full-res image at a fraction of the GPU
cost — "free" performance that buys distance. DLSS (Nvidia, works on the
3060 Laptop but needs their Streamline/DLSS SDK: license + registration +
raw-Vulkan interop from wgpu) and XeSS (Intel; works on our card via DP4a,
similar inputs to FSR 2) are alternatives; **FSR 2 is the wgpu-native
choice** (`cwfitzgerald/wgpu-ffx` — FidelityFX shader ports by a wgpu
maintainer, incl. jitter helpers).

**New finding that changes the risk picture:** the engine **already has the
two hardest FSR 2 prerequisites** — `taa.rs` (TAAU) traces jittered primary
rays with a history buffer at `render_scale`, and `renderer.rs:1168-1186`
applies NDC jitter to the projection. Motion vectors are the remaining
piece (reprojection delta, cheap to emit). So FSR 2 is an *increment on
existing machinery*, not a new system; the historical risk (history
artifacts) is already managed by TAAU. Fallback if artifacts appear: FSR 1
spatial (CAS-style sharpen, ~free, no history). Note honestly: every
upscaler renders internally below 100 % — "no render-scale drop" in the
*settings* sense is achievable (output stays 1080p, UI crisp), but the
internal pixels are fewer; the far representation (P2), not upscaling, is
what makes distance affordable.

*Verification:* perf probe (F3-gated timing collection already exists,
PR #101) at 1080p Extreme, 3 scenes; owner manual pass on the 3060 Laptop.

## 5. What we deliberately do NOT do

- **No CUDA / DXR / DLSS.** CUDA: same SMs, no wgpu path (§3.1). DXR/RT:
  wgpu 31 has experimental RT pipelines but voxel grids give *analytic* DDA
  shadows in plain compute already — RT cores win for triangles, not
  uniform grids; revisit after P1/P2 land. DLSS: works on the 3060 Laptop
  (DLSS 2 SR; FG is 40-series-only) but SDK/license/interop friction is
  high and FSR 2 covers the need; optional badge later if owner wants.
- No Bevy/Unity (see §8 — owner reconsidered, assessment stands: no voxel
  gain, full rewrite cost).
- No atlas growth beyond the ~2 GiB cell budget on 6 GB cards: the cap is
  software (16 × 128 MiB portable binding limit, §9 Q8) and *could* grow,
  but `PERFORMANCE.md` budgets ≤2.5 GB and 6 GB VRAM is shared with
  framebuffers/TAA/vehicles. A VRAM-query auto-tier (8–10 GB cards grow
  the atlas) is a possible future increment; the 3060 Laptop stays at cap.
- No "256 chunks" promise: with 1-bit macro summaries the honest ceiling is
  the streamed disc (~215 m land at Extreme, extendable per owner's
  granularity wish after P2), beyond which the procedural field proxy +
  haze own the horizon (existing FAR_LOD design). Distant Horizons reaches
  planet scale by *rasterizing LOD geometry* — a different representation
  we already have (field proxy) but not a voxel-march promise.

## 6. Implementation order & PR shape

1. **PR A (Phase 1, small):** preset ladder reconciled (granularity kept +
   extra steps) + unified distance UI + water-mark eviction + log
   rate-limit. Tests: eviction unit tests, settings clamp tests. No shader
   changes. *Effect:* spam gone, Extreme playable (horizon still capped at
   the fine atlas — honest degradation).
2. **PR B (Phase 2):** macro summaries + coarse tier. Larger; frontier
   integration + shader sampling changes. *Effect:* the big presets actually
   render far; this is what makes the owner's granularity wish real.
3. **PR C (Phase 3):** step budget + sky shortcut + FSR 2 row (optional).

Each PR: `cargo fmt --all -- --check`, `cargo clippy --workspace
--all-targets -- -D warnings`, `cargo test --workspace`, voxelize/server
unittests, per repo rules. Docs: `docs/ux/SETTINGS.md` rows (PR A),
`docs/architecture/PERFORMANCE.md` budgets (PR B), this doc's status per
phase.

## 7. Open questions — RESOLVED (owner, 2026-12-22)

1. **VeryFar/Extreme:** owner wants them kept, with more granularity as
   currently is. → P1.1 rewritten accordingly; ladder grows after P2.
2. **FSR:** owner did not know what it is. Explained in P3.3 (chat
   2026-12-22). Decision deferred — remains an optional PR C row; the
   TAAU finding makes it lower-risk than originally stated.
3. **Macro-block granularity:** owner deferred → **decided 8³** (rationale
   in P2.1). Revisit only if silhouette quality at the ring boundary shows
   blockiness in testing.

## 8. Engine assessment: custom vs "more polished" engine (owner question, 2026-12-22)

**The honest answer: the doubt about "custom engine = maximum performance"
is correct — that was never the real reason. But switching engines would
not fix the problems in this doc, and the evidence says the custom engine
is the right tool for *this* game.**

1. **Performance comes from algorithms, not from who wrote the engine.**
   Every problem above (residency cap, no eviction, two-tier data) is
   architectural and would exist — with *less* control — in Unity, Bevy or
   Unreal. wgpu 31 is current and is the same low-level layer any modern
   engine sits on.
2. **No polished engine has a better voxel story.** Unity/Godot: voxel
   worlds are third-party weak spots; deformable voxel terrain (digging,
   farming, vehicle tracks) is not their model; we would still write
   compute shaders for marching. Bevy: also Rust + wgpu — same layer, plus
   ECS overhead, and nothing mature for this. Unreal: Nanite/World
   Partition is real far-distance tech but triangle-rasterization, C++,
   and a voxel ray-marcher is not its model. Switching = full rewrite of
   1+ year of work (farms, MP, vehicles, props, characters, worldgen) with
   zero voxel-path gain and high regression risk.
3. **The custom core is exactly where custom wins.** The product *is* the
   deformable voxel world; the marcher + brick world is the moat. Every
   off-the-shelf engine is weakest at precisely that.
4. **Where the doubt IS legitimate:** the hidden cost of a custom engine is
   everything *around* rendering — UI, input, saves, networking, audio,
   profiling — and we have been paying it for over a year. The right
   question is not "is my engine slow?" but "is total cost worth total
   result?" So far the answer is yes; the fix for the current pain is the
   plan above, engine-agnostic.
5. **The pragmatic middle path (this plan):** stop building polish from
   scratch — borrow MIT components where they exist (`wgpu-ffx` for FSR,
   `wgpu-profiler` for GPU timing, study Svet's architecture/NFR docs as
   reference), keep the custom voxel core. That buys "polished engine"
   benefits without the rewrite.
6. **Decision rule:** stay custom now; execute P1→P3; if after PR B the
   horizon/perf still falls short, revisit with results in hand — not from
   frustration. The `AI/HANDOFF.md` "no Bevy/Unity" rule stands unless the
   owner explicitly overturns it after seeing PR B's outcome.

## 9. Codebase answers to the research open questions (`AI/research/render-lod-web-findings.md` §9)

1. **Atlas internals:** paged storage-buffer atlas — cells in 16 buffer
   parts (`renderer.rs:405-420`, `part_bricks`/`header_part_bricks`),
   indexed by page table (`mix3_page`, must match `march.wgsl`), 112 B
   `GpuBrickHeader` per brick (`batch.rs:367`). Slot reuse already exists
   (parts + free-list on removal); no per-brick buffer creation.
2. **Where is the cap check / hit tracking:** `resident.rs::upsert_brick`
   (167-189); the streamer tracks focus + rings but **no per-brick
   last-hit time** — eviction needs a distance key (cheap: column distance
   at insert, refreshed on `set_focus`). §9 Q2 of the findings stands as
   the work item.
3. **Do coarse LODs consume the atlas cap:** ring-3 boxes are AABBs in the
   **header** (already resident with their brick), not extra cell data;
   the field proxy is procedural. So the ~4.19 M cell budget is available
   for fine bricks — pinning headers separately (P1.3) costs nothing extra.
4. **Step budget / TAA:** `MAX_TRACE_STEPS = 512` exists (CPU + GPU);
   **TAAU exists** (`taa.rs`: jittered primary rays, history, `render_scale`;
   PR #136 "eager TAA pipeline") — history + jitter for FSR 2 are in place;
   motion vectors are the remaining piece.
5. **PCIe link width:** manual check (GPU-Z on the laptop) — expected PCIe
   4.0 x8; does not change the plan (bandwidth is abundant either way, §3.2).
6. **Field proxy as coarse tier:** the proxy is procedural (generates its
   own field data); the macro-summary pipeline (P2.1) should reuse its
   heightfield columns where possible to avoid a second summary path.
7. **GPU timing plumbing:** exists — F3-gated timing collection (PR #101:
   prof markers, GPU stamps, sampler, spike log); `wgpu-profiler` optional
   upgrade if a timeline UI is wanted.
8. **Ownership of 4,194,304:** software cap = 16 parts × 262,144, each part
   sized to the **portable 128 MiB storage-buffer binding limit**
   (`renderer.rs:414-415` comment). Growable (more parts, or the
   non-portable `maxStorageBufferRange`), but bounded by the
   PERFORMANCE.md ≤2.5 GB budget — so the design choice stands: fine atlas
   at cap, coarse tier in RAM.