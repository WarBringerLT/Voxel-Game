# Work packages

Bite-sized packages for later agents. Claim one at a time per [CONTRIBUTING.md](../CONTRIBUTING.md). Respect **Depends on**.

Legend: **WP-D** docs · **WP-E** engine · **WP-S** streaming · **WP-T** tools · **WP-C** content · **WP-U** UX · **WP-G** gameplay · **WP-P** physics/debris · **WP-V** vehicles

---

## Tier 0 — Foundation (docs)

### WP-D01 — Stage 0 docs acceptance
- **Scope:** Accept VISION/ROADMAP/architecture (incl. PERFORMANCE, STREAMING, WORLD_AND_SAVES), UX, A★ loop, work packages; confirm remaining opens (esp. Rust/wgpu).
- **Depends on:** This docs PR.
- **Done when:** Locked decisions acknowledged; Stage 1 unblocked.
- **Parallel-safe:** N/A (gate).

---

## Tier 1 — Engine vertical slice

### WP-E01 — Project skeleton (engine crate)
- **Scope:** `engine` build skeleton; module layout; logging; tests. Default stack: **Rust + wgpu** unless WP-D01 overrides.
- **Depends on:** WP-D01.
- **Done when:** Empty lib builds; README has build command.
- **Parallel-safe:** With WP-T01, WP-C01.

### WP-E02 — Brick storage + edits (8³)
- **Scope:** Sparse brick map, **8³** payloads + occupancy mask, set/get, dirty revisions, GC.
- **Depends on:** WP-E01.
- **Inputs:** DATA.md, ENGINE.md.
- **Done when:** Encode/decode tests; air omission; dirty flag.
- **Parallel-safe:** With WP-E04.

### WP-E03 — Height map build
- **Depends on:** WP-E02.
- **Done when:** Incremental max-Y matches brute force.
- **Parallel-safe:** With WP-E05 after E02.

### WP-E04 — Window + GPU device + thread stubs
- **Scope:** Window, wgpu device (NVIDIA path), clear, frame timing; stub thread channels for sim/stream.
- **Depends on:** WP-E01.
- **Inputs:** SETTINGS.md thread model; PERFORMANCE budgets.
- **Done when:** Presents stably; worker threads join clean on exit.
- **Parallel-safe:** With WP-E02.

### WP-E05 — Brick GPU upload (budgeted)
- **Scope:** Page table + brick buffer; **per-frame brick/MB caps**; no full-world sync.
- **Depends on:** WP-E02, WP-E04.
- **Done when:** Edits appear within N frames; upload HUD counts.
- **Parallel-safe:** No.

### WP-E06 — Primary ray marcher
- **Depends on:** WP-E05.
- **Done when:** Fly camera; CPU reference hit tests pass.
- **Parallel-safe:** No.

### WP-E07 — Skips + ray-step profiling
- **Scope:** Empty-brick, height-map, canopy stubs; **step heatmap** HUD.
- **Depends on:** WP-E03, WP-E06.
- **Inputs:** PERFORMANCE.md.
- **Done when:** Sky camera step count drops with skips on; heatmap visible.
- **Parallel-safe:** No.

### WP-E08 — LOD ring 1 (pixel-aware)
- **Scope:** 2× ring + hysteresis; radii from render-distance stub.
- **Depends on:** WP-E06.
- **Done when:** Far 2× / near 1×; no hard pop at boundary (hysteresis).
- **Parallel-safe:** With WP-E07 after E06.

### WP-E09 — Entity cube render (leave-world)
- **Scope:** Flying cubes as instances — **not** world rewrites.
- **Depends on:** WP-E06.
- **Done when:** 1k animated cubes; brick dirty count stays flat while airborne.
- **Parallel-safe:** With WP-E07/E08.

### WP-E10 — Shadow / effect step caps
- **Scope:** Budgeted shadow taps; quality enum hooks; grass cheap path.
- **Depends on:** WP-E07.
- **Inputs:** PERFORMANCE.md, SETTINGS.md.
- **Done when:** Shadow Off/Low/High change step counters; dense grass scene stays within shadow budget on Low.
- **Parallel-safe:** With WP-E08.

### WP-E11 — Perf acceptance scene
- **Scope:** Tractor-in-field style stress fixture; document FPS vs targets.
- **Depends on:** WP-E08, WP-E09, WP-E10.
- **Done when:** ≥60 FPS on reference NVIDIA at default settings **or** listed gaps filed as follow-ups.
- **Parallel-safe:** N/A.

---

## Tier 1b — Streaming

### WP-S01 — Chunk residency API
- **Scope:** Chunk = 16³ bricks; hot/warm/cold desires; hysteresis helpers (no I/O yet).
- **Depends on:** WP-E02.
- **Inputs:** STREAMING.md.
- **Done when:** Unit tests for load/unload hysteresis.
- **Parallel-safe:** With WP-E04+.

### WP-S02 — Async stock chunk I/O
- **Scope:** Worker pool reads stock chunk blobs; publish to sim thread.
- **Depends on:** WP-S01, WP-E04.
- **Done when:** Hot ring fills without main-thread disk stalls (instrumented).
- **Parallel-safe:** With WP-E05+.

### WP-S03 — Delta apply on chunk mount
- **Scope:** Apply save deltas when chunk becomes resident.
- **Depends on:** WP-S02, WP-U03.
- **Inputs:** WORLD_AND_SAVES.md.
- **Done when:** Edit → unload → reload chunk restores delta.
- **Parallel-safe:** No with U03 world format.

### WP-S04 — Vehicle secondary focus rings
- **Depends on:** WP-S01, WP-V01.
- **Done when:** Chunks under tractor stay warm/hot while driving.
- **Parallel-safe:** After V01.

---

## Tier 1c — Tools & content

### WP-T01 — Voxelize tool stub
- **Depends on:** WP-D01. **Done when:** `.vmodel` fixture roundtrip. **Parallel-safe:** Yes.

### WP-T02 — Blender export stub
- **Depends on:** WP-T01. **Done when:** README exports 8³ prop. **Parallel-safe:** Yes.

### WP-C01 — Blocks table export
- **Depends on:** WP-D01. **Done when:** Unique IDs; `PILEABLE` flag present. **Parallel-safe:** Yes.

### WP-C02 — Stock map: starter_homestead fixture
- **Scope:** Curated small map package (dirt/grass/scrub/depot pad) as stock — not a save.
- **Depends on:** WP-C01, WP-E02.
- **Done when:** Loadable by id `starter_homestead`.
- **Parallel-safe:** With WP-E04+.

### WP-C03 — Stock map: blank_farm fixture
- **Depends on:** WP-C01, WP-E02.
- **Done when:** Open field stock map selectable at New Game.
- **Parallel-safe:** With WP-C02.

---

## Tier 2 — UX shell & saves

### WP-U01 — Game crate + in-process splash → Main Menu
- **Depends on:** WP-E04.
- **Inputs:** MENUS_AND_FLOW.md, SETTINGS.md.
- **Done when:** Splash then menu; New/Settings/Quit stubs.
- **Parallel-safe:** With WP-E05+.

### WP-U02 — Settings store + graphics knobs
- **Scope:** `settings.json`; wire render distance, fog, shadows, sunbeams, clouds, volumes to engine stubs.
- **Depends on:** WP-U01.
- **Done when:** Knobs persist; at least render distance changes LOD radii stub.
- **Parallel-safe:** With WP-U03.

### WP-U03 — Delta save / load I/O
- **Scope:** Slots, meta with `stock_map_id`, `deltas.bin`, atomic write, Continue/Load, force-settle hook.
- **Depends on:** WP-U01, WP-E02.
- **Inputs:** SAVES.md, WORLD_AND_SAVES.md.
- **Done when:** Save size ≪ stock; roundtrip deltas; no full map dump.
- **Parallel-safe:** Coord with WP-S03.

### WP-U04 — Pause overlay
- **Depends on:** WP-U02, WP-U03, WP-G01.
- **Done when:** Continue/Save/Options/Quit to Menu per docs.
- **Parallel-safe:** No.

### WP-U05 — New Game stock map picker
- **Depends on:** WP-U01, WP-C02.
- **Done when:** Player selects stock map before slot write.
- **Parallel-safe:** With WP-U02.

---

## Tier 2 — A★ farm loop

### WP-G01 — Enter world from New Game
- **Depends on:** WP-E06, WP-C02, WP-U01, WP-U05.
- **Done when:** Realistic capsule walks on stock map.
- **Parallel-safe:** No.

### WP-G02 — Cut → leave-world debris
- **Depends on:** WP-G01, WP-E09, WP-P01.
- **Done when:** Cut removes solids once; airborne does not dirty bricks each frame.
- **Parallel-safe:** No.

### WP-G03 — Piles + collect (carry secondary)
- **Scope:** Settle/mass-land → **ground piles**; collect into limited inventory/trailer later.
- **Depends on:** WP-G02, WP-P03.
- **Done when:** Field shows consolidated piles; collect empties piles into carry.
- **Parallel-safe:** No.

### WP-G04 — Depot sell + currency
- **Depends on:** WP-G03, WP-C01.
- **Done when:** Sell carry → wallet++.
- **Parallel-safe:** With WP-U04.

### WP-G05 — Buy basic tractor unlock
- **Depends on:** WP-G04.
- **Done when:** Purchase once; spawn pad entity.
- **Parallel-safe:** No.

### WP-G06 — A★ Stage 2 acceptance
- **Depends on:** WP-G05, WP-U03, WP-U04.
- **Done when:** Cut → piles → collect → sell → buy → save → continue on stock map.
- **Parallel-safe:** N/A.

---

## Tier 2/3 — Physics & debris

### WP-P01 — Debris CPU integration (leave-world)
- **Depends on:** WP-E02, WP-E09.
- **Done when:** Ballistic cube settles without per-frame world rewrites while flying.
- **Parallel-safe:** With WP-G01.

### WP-P02 — Crowd GPU flight plans
- **Depends on:** WP-P01, WP-E05.
- **Done when:** ≥8k planned debris without CPU integrate death.
- **Parallel-safe:** After P01.

### WP-P03 — Mass-cut → ground piles
- **Scope:** Surplus → **piles** (LOCKED); visual samples only; inventory not primary.
- **Depends on:** WP-P01.
- **Done when:** Huge cut accounted as piles; FPS within budget with WP-P02.
- **Parallel-safe:** With WP-P02.

---

## Tier 3 — Vehicles

### WP-V01 — Driveable tractor
- **Depends on:** WP-G05, WP-E06.
- **Done when:** Mount/drive without tunneling.
- **Parallel-safe:** With WP-G06 polish.

### WP-V02 — Cutter implement (mass-cut → piles)
- **Depends on:** WP-V01, WP-P03.
- **Done when:** Batched width cut; piles left in field.
- **Parallel-safe:** No.

### WP-V03 — Collector / trailer (pile pickup)
- **Depends on:** WP-V01, WP-G03.
- **Done when:** Pulls piles into capacity; sells at depot.
- **Parallel-safe:** With WP-V02.

---

## Tier 4–5 — Economy & first FS depth (after A★)

### WP-G10 — Skills stub
- **Depends on:** WP-G06. **Done when:** One skill changes collect radius.

### WP-G11 — Field parcels + minimal till
- **Depends on:** WP-G06. **Done when:** Parcel marked; soil_tilled. **Note:** Full fertilize/limestone **out of scope** here.

### WP-G12 — One crop growth chain
- **Depends on:** WP-G11, WP-T01. **Done when:** Plant → grow → harvest → piles.

### WP-G13 — Season clock
- **Depends on:** WP-G12. **Done when:** Growth rate + sky tint.

### WP-G14 — (Parked) Fertilize / limestone chain
- **Depends on:** WP-G12 + explicit reprioritization.
- **Done when:** N/A until unparked — listed so agents do not invent it inside G11–G13.

---

## Suggested first claims after WP-D01

1. WP-E01 + WP-C01 + WP-T01  
2. WP-E02 → WP-E03; WP-E04 → WP-E05 → WP-E06 → WP-E07/E08/E09  
3. WP-S01 beside E02+  
4. WP-U01 beside E04+; WP-U03 with delta format  
5. A★ packages only after leave-world debris (E09/P01) exists  

Do not start fertilize/limestone (WP-G14) or Tier 5 depth until A★ acceptance (WP-G06).
