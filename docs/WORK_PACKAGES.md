# Work packages

Bite-sized, **parallel-safe** packages. Claim via PR + note in [`AI/HANDOFF.md`](../AI/HANDOFF.md). Fine detail always in linked docs — do not re-decide contracts here.

**Legend:** WP-D docs · WP-E engine/graphics · WP-S streaming · WP-T tools · WP-C content · WP-U UX · WP-G gameplay · WP-P physics · WP-V vehicles · **WP-N multiplayer** · **WP-CH characters**

## Parallel lanes (ownership)

| Lane | Packages | Paths | Must not touch |
|---|---|---|---|
| Engine / graphics | WP-E* | `engine/` | `server/`, economy UI copy |
| Streaming / saves | WP-S*, WP-U03 | engine stream + game save I/O | MP protocol |
| Gameplay A★ | WP-G*, WP-P*, WP-V* | `game/` sim | Python server internals |
| MP server | WP-N01, N02 | `server/` | Voxel brick formats |
| MP client/UI | WP-N03–N05, U-MP | `game/` net + menus | Authoritative sim on peer |
| Content | WP-C* | `assets/` (+ content crates under `engine/crates/` when needed) | Engine tracer |
| Tools | WP-T* | `tools/` (Python under `tools/voxelize/`, `tools/blender/`; Rust tools under `tools/crates/`) | Engine tracer |
| Characters | WP-CH* | `engine/crates/voxel-character`, `game/src/character*.rs`, `game/src/profile.rs`, `game/src/overlay.rs` | `server/`, voxel-vehicle internals |

Update [`AI/CHANGELOG.md`](../AI/CHANGELOG.md) when a package lands meaningfully.

---

## Tier 0 — Docs

### WP-D01 — Stage 0 acceptance
- **Docs:** all of `docs/`, `AI/`
- **Done when:** locks acknowledged; Stage 1 unblocked  
- **Status:** **COMPLETE** on `main` (PRs #1/#2/#4) — handoff [../AI/STAGE1_ASTAR_HANDOFF.md](../AI/STAGE1_ASTAR_HANDOFF.md)
- **Parallel-safe:** gate

---

## Tier 1 — Engine (Rust + wgpu)

### Walkable test build (owner milestone — before full Stage 1 exit)

Owner ask (2026-12-11): engine/shell, gravity, physics, rendering, and a small map for testing — then polish and F3 metrics. Full Stage 1 exit (LOD, cascades, debris, `homestead_01`, WP-E11) comes **after** this milestone.

```
E01 ✓ → E02 ∥ E04 ∥ E12
         ↘ E05-min + E06 ↘
C01 ✓ → C06 ─────────────→ I01 (voxel_game walkable)
P00 (player) ─────────────→ I01
```

**Exit of this milestone (WP-I01):** window open; procedural test map rendered by the primary marcher; player walks/jumps under gravity with voxel collision and first-person look; F3 overlay on by default; frames-and-exit mode for automated runs on the owner's 3060 PC with screenshots / frame stats.

### WP-E01 — Engine skeleton
- **Status:** **COMPLETE** on `main` (`edc3cc5`, PR #8). Owner 3060 check passed 2026-12-11 (~16:14 UTC): `build_release.bat` OK, RTX 3060 selected over integrated Radeon, GPU self-test passed.
- **Docs:** REPO_LAYOUT, SETTINGS, engine/README
- **Owns:** root Cargo workspace; crate `voxel_engine` (`engine/`); thin exe crate `voxel_game` (`game/`); Vulkan-only wgpu device + NVIDIA-first adapter selection; headless GPU self-test
- **Non-scope:** window/surface (E04); bricks (E02); shaders / `wgsl` feature (E06); raised device limits (E05)
- **Done when:** `cargo build --release` produces `target/release/voxel_game`; README build cmd; `--require-nvidia` path documented
- **Parallel-safe:** with WP-C01, WP-N01, WP-T01

### WP-E02 — 8³ bricks + edits
- **Docs:** [DATA.md](architecture/DATA.md) brick encodings A/B/C; [ENGINE.md](architecture/ENGINE.md) bricks + axes + Brick map API
- **Depends on:** E01 (workspace); C01 (block ids / solidity)
- **Owns:** crate `voxel-bricks` (`engine/crates/voxel-bricks`). CPU-side sparse brick map, occupancy mask, Constant/Palette/Raw payloads, revision + dirty tracking, solid queries and bulk writes used by the marcher, player collision, and test-map generator
- **Non-scope:** GPU upload (E05); height map (E03); streaming residency (S01); disk formats for stock maps (C02); debris (E09); RLE encoding B
- **Exposes / consumes:** consumes `block_id` and solidity rules from `voxel-blocks` / DATA (occupancy vs `SOLID` — D36). Public API: see ENGINE.md “Brick map API” and rustdoc on `BrickMap` / `Brick` / `DirtyBrick` / `SolidTable`
- **Done when:**
  - Unit tests: allocate brick on first solid write; occupancy mask matches solids; dense palette roundtrip; empty brick omit-from-map; revision bumps on edit; dirty set enumerates edited bricks
  - Negative cube coords use Euclidean brick/cell mapping ([ENGINE.md](architecture/ENGINE.md) "World axes")
  - Bulk fill / write_box; solid point + AABB queries; property tests vs naive map; benches reported in ENGINE.md
- **Status:** PR #15 (`cursor/wp-e02-voxel-bricks-198d`)
- **Parallel-safe:** with E04, E12, N*, T*

### WP-E03 — Height map
- **Docs:** ENGINE, DATA (`height_map`), PERFORMANCE (height-map skip)
- **Depends on:** E02
- **Owns:** per-column max solid Y (1 sample per 1×1 cube column for starter); incremental update on edits — in crate `voxel-bricks` (`HeightMap` / `ColumnPos` / `BrickMap::max_solid_y`)
- **Non-scope:** canopy min/max (later / E07); streaming mips
- **Done when:** after a solid write/clear, queried max-Y for that column is correct; bulk edit test updates many columns
- **Status:** in flight (`cursor/wp-e03-height-map-cd6a`)
- **Parallel-safe:** with E05 after E02 · **Not required for walkable I01**

### WP-E04 — Window + threads
- **Docs:** [SETTINGS.md](ux/SETTINGS.md) thread model + boot; PERFORMANCE present budget
- **Depends on:** E01
- **Owns:** OS window + wgpu surface; present path; thread / worker stubs that join clean on exit; fixed-step update loop; input (keyboard/mouse); hooks a later package fills for "render this frame" and "step player/world"; adapter re-selection that **drops adapters failing surface support before ranking** (E01 ranked without a surface)
- **Non-scope:** splash/main menu UI chrome (U01); ray marcher (E06); player controller (P00)
- **Exposes / consumes:** consumes `GpuContext` / adapter policy from E01. Exposes frame loop + input + render/player hooks to E06, P00, E12, I01 — **cite the merged E04 API**
- **Open (recommend):** scripted input replay + frame capture flags on `voxel_game` so Cloud Agents can drive WASD/mouse and grab screenshots on the owner's 3060 PC unattended. If E04 lands these, I01/E06/E12 done-when may require a 3060 captured run; if not, I01 owns a minimal capture path
- **Done when:** window presents clear color at vsync/default; surface-supported adapter selected; workers join on close; input events reachable from the update hook; CI or local smoke does not hang
- **Parallel-safe:** with E02, E12, C06 authoring, N*

### WP-E05 — Budgeted GPU upload
- **Status:** walkable minimum shipped with E06/I01; **full package** in `engine/crates/voxel-upload` (caps + counters)
- **Docs:** [PERFORMANCE.md](architecture/PERFORMANCE.md) VRAM + upload bucket; ENGINE GPU upload strategy
- **Depends on:** E02, E04 (device/queue; surface optional for headless upload tests)
- **Owns:** crate `voxel-upload` — CPU→GPU brick page/atlas upload path; per-frame caps (bricks and MB); dirty-brick drain via [`UploadQueue`]; HUD counters for dirty bricks / upload MB (feeds E12 / `MarchHudCounters`); raises device storage/buffer limit floors for the atlas
- **Walkable minimum (required by E06/I01):** enough of this package (or an E06-owned interim) to get **all bricks of the small C06 test map** onto the GPU once (and again after test edits if any). Caps, staging rings, and eviction may be stubs. **Shipped** with `voxel-march` E05-min; full caps live in `voxel-upload`.
- **Deferred (later):** double-buffer staging rings; warm-residency interplay with S01 eviction policy
- **wgpu:** raise `device` limits above defaults as needed for the atlas/buffers (E01 left defaults). Do **not** add the `wgsl` feature here — E06 owns that
- **Done when (full package):** capped upload respected under a synthetic dirty storm; counters visible or queryable; no unbounded VRAM growth on repeat edits
- **Done when (walkable minimum):** C06 map bricks resident on GPU; E06 can march them
- **Parallel-safe:** after E02; coordinate with E06 if E06 carries the interim upload

### WP-E06 — Primary ray marcher
- **Docs:** [ENGINE.md](architecture/ENGINE.md) ray marching + Hit; PERFORMANCE primary visibility; axes/camera pose in ENGINE
- **Depends on:** E02, E04; walkable-minimum E05 (or interim upload inside this PR); C01 colours
- **Owns:** primary visibility into the E04 swapchain (or engine render hook): brick-grid DDA → masked cube DDA; palette tint / Lambert-enough shading for readable blocks; camera from P00 (FP) or a fly-cam stub for early screenshots; enable wgpu **`wgsl`** feature on `voxel_engine` (E01 shipped `std`+`vulkan` only)
- **Non-scope:** empty-brick/height/canopy skips + step heatmap (E07); LOD rings (E08); cascades (E10); leave-world debris draw (E09)
- **Exposes / consumes:** consumes brick queries from E02, GPU bricks from E05-min, camera eye+yaw+pitch from P00 (ENGINE heading). Exposes "draw world" to I01 via E04's render hook — **cite merged APIs**
- **Done when:**
  - Fly or walk cam sees C06 solids with distinct block colours from `blocks.toml`
  - CPU reference hit test agrees with GPU on a fixture ray (or documented tolerance)
  - On ref HW (or CI lavapipe for correctness-only): frames present without device loss
  - Prefer: 3060 PC captured frames via E04/I01 automation when available
- **Parallel-safe:** no (needs E02+E04); can parallel P00/C06 until glue in I01

### WP-E07 — Skips + step heatmap · **After walkable**
- **Docs:** PERFORMANCE · **Depends on:** E06
- **Owns:** empty-brick / height / canopy skips in `voxel-march` (GPU + CPU reference); F4 ray-step heatmap; interim column height/canopy grid (authoritative `BrickMap::HeightMap` is WP-E03)
- **Non-scope:** LOD rings (E08); cascades (E10); debris (E09); wiring skips to E03 `HeightMap` (follow-up)
- **Done when:** skips reduce steps vs E06 baseline (CPU A/B test); heatmap toggle works · **Parallel-safe:** with E08 after E06
- **Status:** **COMPLETE** on `main` (PR #28)

### WP-E08 — LOD ring 1 · **After walkable**
- **Docs:** ENGINE LOD rings · PERFORMANCE · **Depends on:** E06
- **Owns:** ring 0 (1×) / ring 1 (2× virtual cubes) in `voxel-march` (GPU + CPU); distance hysteresis (`enter`/`exit`); `LodConfig` uniforms
- **Non-scope:** rings 2–3 (4× / heightfield); blend; LOD tint debug view (may land later); cascades (E10)
- **Done when:** 2× far / 1× near + hysteresis · **Parallel-safe:** with E07/E09
- **Status:** **COMPLETE** on `main` (PR #36, `e5ecd03`)

### WP-E09 — Leave-world entity cubes · **After walkable**
- **Docs:** PHYSICS, PERFORMANCE, ENGINE entity table
- **Depends on:** E06 (draw path), E02
- **Owns:** crate `voxel-debris` (`engine/crates/voxel-debris`). Leave-world debris entities, batched `CutQuery` → remove-once + spawn, CPU integrate without brick writes while flying, instance snapshot + [`DebrisDrawer`] after the marcher. `--debris-smoke` on `voxel_game`
- **Non-scope:** settle → piles / `UpsertPile` (WP-P01); GPU flight plans (WP-P02); mass-cut surplus piles (WP-P03); shared world depth with the marcher
- **Done when:** 1k airborne without per-frame brick dirty storm (unit test); cut dirties once then flight keeps `dirty_count == 0`
- **Parallel-safe:** with E07/E08
- **Status:** in flight `cursor/wp-e09-leave-world-debris-e9c1`

### WP-E10 — Cascade shadow default · **After walkable**
- **Docs:** PERFORMANCE shadows, SETTINGS technique dropdown · **Depends on:** E06
- **Owns:** `ShadowTechnique` / cascade heightfield sampling in `voxel-march` (default Cascades); Ray taps + Off selectable stubs (`--shadow`, F5); Medium quality tap scaling
- **Non-scope:** full Settings UI (U02); real budgeted ray-tap implementation; debris (E09); E03 shared height map (rebase when it lands)
- **Done when:** Cascades default works; Ray taps/Off selectable stubs · **Parallel-safe:** after E06 (coord with E05/E08/E09 on marcher files)
- **Status:** **COMPLETE** on `main` (PR #35, `82a2f83`)

### WP-E11 — 3060 acceptance scene · **Stage 1 EXIT (after walkable + fixture)**
- **Docs:** PERFORMANCE targets, STAGE1_VERTICAL_SLICE · **Depends on:** E07, E08, E10, C02, E12, I01 (or successor New Game path)
- **Done when:** ≥60 FPS typical farm view on ref HW **or** gaps filed; HUD shows ray steps / dirty / upload; `build_release.bat` green; captured 3060 evidence preferred
- **Parallel-safe:** N/A

### WP-E12 — F3 debug overlay
- **Docs:** PERFORMANCE profiling hooks; owner request recorded in `AI/USER_REQUIREMENTS.md` when the implementing PR lands
- **Depends on:** E04 (window/input/frame times). Can land before E06 with GPU% stubbed
- **Owns:** a leaf crate under `engine/crates/` for the overlay; panel **on by default**, toggled with **F3**; shows at least FPS, low avg, high avg, GPU %, CPU %, RAM MB and %. Metric formulas and sampling live in the crate — this entry does not redefine them
- **Non-scope:** settings menu page for overlay (U02 may link later); replacing E11 acceptance HUD requirements (ray steps / dirty / upload may appear here or beside it)
- **Done when:** F3 toggles visibility; defaults on; values update while the walkable build runs; unit tests for toggle/state; optional 3060 screenshot with overlay visible
- **Parallel-safe:** with E02, E04, P00, C06

---

## Tier 1b — Streaming

### WP-S01 — Chunk residency + hysteresis
- **Docs:** [STREAMING.md](architecture/STREAMING.md)
- **Depends on:** E02 · **Not required for walkable I01** (test map stays fully resident)
- **Owns:** crate `voxel-stream` (`engine/crates/voxel-stream`). Hot/warm/cold residency rings + load/unload hysteresis around focus (Chebyshev chunk distance; multi-focus union)
- **Non-scope:** async stock file I/O (S02); delta apply (S03); GPU upload; brick map mutation
- **Exposes / consumes:** consumes `ChunkPos` from `voxel-bricks`. Public API: `ResidencyTracker::tick` → `ResidencyEvent::{Mount,Unmount,RingChanged}`; `ResidencyConfig` (`R_load` / `R_unload` / hot / hold ms)
- **Done when:** entering R_load mounts; leaving R_unload + time gate unmounts; no thrash at the boundary in a unit test
- **Status:** **COMPLETE** on `main` (`6fea59b`, PR #24)
- **Parallel-safe:** with E04+

### WP-S02 — Async stock I/O
- **Depends on:** S01, E04 · **Parallel-safe:** with E05+

### WP-S03 — Delta apply on mount
- **Docs:** WORLD_AND_SAVES · **Depends on:** S02, U03  
- **Parallel-safe:** coord with U03

### WP-S04 — Vehicle focus rings
- **Depends on:** S01, V01 · **Parallel-safe:** after V01

---

## Tier 1c — Content / tools

### WP-C01 — Blocks table export
- **Status:** **COMPLETE** on `main` (`b1a0fa4`, PR #6)
- **Owns:** `assets/blocks.toml`; crate `engine/crates/voxel-blocks`
- **Docs:** BLOCKS.md, DATA.md · **Parallel-safe:** yes

### WP-T01 — Voxelize stub
- **Status:** **COMPLETE** on `main` (`fac0f62`, PR #7)
- **Owns:** `tools/voxelize/`; `.vmodel` v1 encoding section in DATA.md
- **Parallel-safe:** yes

### WP-T02 — Blender stub
- **Depends on:** T01 · **Docs:** DATA authoring pipeline; ENGINE "From Blender"
- **Owns:** `tools/blender/` export that applies `(x,y,z)→(x,z,y)` before voxelize; one closed material-per-shell path
- **Non-scope:** shipping Blender itself; large binary brick `.vmodel` version
- **Done when:** a tiny Blender mesh exports to a `.vmodel` that `tools/voxelize` tests accept; README states the axis swap
- **Parallel-safe:** after T01

### WP-C06 — Procedural walkable test map
- **Docs:** ENGINE axes/units; BLOCKS / `assets/blocks.toml`; PHYSICS collision solids
- **Depends on:** E02, C01 · **Does not depend on** C02 / streaming
- **Owns:** code-generated small map (engine or game helper — pick one crate and document it), **not** stock id `homestead_01`. Deterministic seed optional
- **Contents (minimum):** flat ground; a slope or hill; 1-cube steps; a wall; an overhang/cave lip; ≥3 non-air block types from `blocks.toml` (e.g. dirt, grass_top, stone, marker_yellow). Big enough to walk for several seconds; small enough to generate in **≪ 1 s** on a laptop CPU
- **Non-scope:** authored art; plot polygons; bunker silo A★ props; 1280² envelope
- **Exposes:** a load/build function I01 calls after E02 world exists — **cite merged API**
- **Done when:** unit test builds map under a time budget (e.g. <200 ms debug); world reports expected solid counts / known landmarks; player spawn cube is free air with solid underfoot
- **Parallel-safe:** with E04, E06, P00 after E02

### WP-C02 — `homestead_01` stock fixture · **After walkable**
- **Status:** **COMPLETE** on `main` (`686d93a`, PR #29) — crate `voxel-homestead`
- **Docs:** WORLD_AND_SAVES, FARMING_SIM_LOOP, STAGE1_ASTAR_HANDOFF fixture guidance, art refs/07
- **Depends on:** E02; practically E04 for interactive load · **Not on walkable critical path**
- **Owns:** `engine/crates/voxel-homestead`; `assets/maps/homestead_01/` notes; `load_stock_map("homestead_01")`
- **Scope:** SE house + one barn; grass field objective; bunker silo; mower pad; asphalt stub; height flat near starter
- **Non-scope:** full 1280² density; shipping-density foliage; plot purchase data beyond stubs; wiring into `voxel_game` default path (stays C06/I01 until U01/G01)
- **Done when:** loadable by stock id `homestead_01`; envelope contract unchanged (1280²); Stage 1 may resident only a campus window; landmark/spawn tests
- **Parallel-safe:** with E04+ once E02 exists

### WP-C03 — (parked) extra maps — do not start until multi-map unlocked

### WP-I01 — Walkable test build (`voxel_game`)
- **Docs:** this section; SETTINGS boot; ENGINE axes; PHYSICS player
- **Depends on:** E04, E02, E06 (+ E05-min), P00, C06, E12 (overlay may ship same PR or immediately before)
- **Owns:** wiring in `game/` (`voxel_game` exe): open window → build C06 map → upload/march → run P00 → present; **frames-and-exit** (or scripted) mode for automated runs; README "how to walk around"
- **Non-scope:** Main Menu / New Game (U01); `homestead_01` (C02); MP; A★ gameplay
- **Done when:**
  - Manual: WASD + mouse look + jump on C06; F3 overlay visible by default
  - Automated: process exits 0 after N frames (and/or captures screenshot + frame stats when E04 automation exists)
  - Prefer evidence from owner's RTX 3060 PC (unattended build + screenshots allowed)
- **Parallel-safe:** N/A integration

---

## Tier 2 — UX / saves

### WP-U01 — Splash → Main Menu
- **Docs:** MENUS_AND_FLOW, SETTINGS · **Depends on:** E04  
- **Owns:** in-process splash → Main Menu shell (New/Continue/Load/Settings stubs OK)
- **Non-scope:** walkable I01 may ship first with a direct-into-world path; U01 replaces that for Stage 2
- **Done when:** boot reaches Main Menu without a separate launcher process; Quit works
- **Parallel-safe:** with E05+, N03 shell · **Not on walkable I01 critical path**
- **Status:** **COMPLETE** on `main` (`0e6e772`, PR #26) — default boot = menu; `--walkable` / New Game → I01

### WP-U02 — Settings + graphics knobs (incl. shadow technique, liters display)
- **Parallel-safe:** with U03

### WP-U03 — Delta save/load (`homestead_01`)
- **Docs:** SAVES, WORLD_AND_SAVES  
- **Done when:** save ≪ stock; force-settle  
- **Parallel-safe:** coord S03

### WP-U04 — Pause overlay · **Depends on:** U02, U03, G01

### WP-U05 — Profile username create/change + rename-on-taken
- **Docs:** multiplayer/UX.md "Name already taken" (D27), SETTINGS Profile
- **Depends on:** U01 (menus); N03 for live Join/Host · **Parallel-safe:** shell with U02
- **Owns:** profile username create/change; **Disconnect** / **Change & Connect** rename prompt when HelloReject 7
- **Done when:** colliding join shows the UX.md prompt; Change & Connect retries Hello with the new name

### WP-U06 — Minimap + full map on `M`
- **Docs:** MAP_UI.md (FoW off v1; owned/unowned colours; whole **1280²** map; no atlas labels/fences/vehicles)  
- **Done when:** realtime minimap; `M` toggles full atlas map; player/vehicle/shop markers  
- **Depends on:** U01, C05 atlas stub (or flat colour fallback)  
- **Parallel-safe:** with G* after HUD shell exists

### WP-U07 — Map plot/shop side panel
- **Docs:** MAP_UI.md, PLOTS.md, SHOPS_AND_UPGRADES.md  
- **Done when:** click plot/POI → stats + Buy/Lease actions wired  
- **Depends on:** U06, G07/G08

---

## Tier 2 — A★ gameplay

### WP-G01 — New Game spawn (house + starter tractor)
- **Docs:** FARMING_SIM_LOOP, STORY_AND_PROGRESSION, PHYSICS  
- **Depends on:** E06, C02, U01  
- **Done when:** drive the starter tractor (grandpa's) + attach the mower head parked beside the barn

### WP-G02 — Cut leave-world · **Depends on:** G01, E09, P01

### WP-G03 — Piles + tank liters + collect
- **Docs:** PHYSICS, FARMING_SIM_LOOP (liters UI)  
- **Done when:** piles + capacity liters update

### WP-G04 — Depot sell economy + first-delivery bonus
- **Docs:** FARMING_SIM_LOOP (sell per litre + **£250** once), STORY_AND_PROGRESSION, WORLD_AND_SAVES  
- **Done when:** dump pays `litres × price/L` into the shared wallet; first-delivery bonus pays once and persists in save; visual fill updates  
- **Parallel-safe:** after G03

### WP-G05 — Unlock / lease rake-collector attachment
- **Docs:** FARMING_SIM_LOOP, SHOPS_AND_UPGRADES  
- **Done when:** attachable; cut+collect into liters; lease stub acceptable before full shop  
- **Parallel-safe:** after G04 or parallel with shop UI stub

### WP-G06 — A★ SP acceptance
- **Done when:** house→mow→(piles|tank)→trailer→silo fill→**sell per litre + £250 bonus**→save→continue

### WP-G07 — Plot ownership + purchase
- **Docs:** PLOTS.md, MAP_UI.md  
- **Done when:** for-sale plots purchasable; wallet debit; save deltas; map colours update  
- **Depends on:** G04 (wallet), U06, C02 plot data  
- **Parallel-safe:** with V* / N* after wallet exists

### WP-G08 — Vehicle + attachment store flows
- **Docs:** SHOPS_AND_UPGRADES.md  
- **Done when:** lease/buy from POIs; spawn on apron; catalog config-driven  
- **Depends on:** G05 stub, U06 markers  
- **Parallel-safe:** with G07

### WP-G09 — Mechanic config-only upgrades
- **Docs:** SHOPS_AND_UPGRADES.md  
- **Done when:** install speed/torque/fuel_capacity/efficiency (and collector liters); no mesh change; persist on instance  
- **Depends on:** G08  
- **Parallel-safe:** Stage 4

---

## Tier 2/3 — Physics

### WP-P00 — Player capsule + first-person camera (**walkable**)
- **Docs:** [PHYSICS.md](architecture/PHYSICS.md) Player; [ENGINE.md](architecture/ENGINE.md) axes / heading / units (D05, D28–D30)
- **Depends on:** E02 (solid queries), E04 (input + fixed step). Rendered view needs E06 but controller unit tests do not
- **Owns:** player controller in `engine/` or `game/` (document choice): gravity, walk/sprint, jump (half standing height, 0.85 m), auto-step 1 cube, swept capsule vs solids (no tunneling), grounded detection, first-person yaw/pitch camera at realistic eye height. Capsule ≈ 0.35 m radius × 1.7 m height → ~14 × 67 cubes
- **Non-scope:** vehicles (V01); interact/reach ray beyond what camera already needs; debris; network prediction
- **Exposes:** pose (eye position cubes + yaw + pitch) to E06/I01 each tick — **cite merged API**
- **Done when:** unit tests cover fall onto floor, walk into wall, step up 1 cube, hit overhang head, jump clearance; manual/I01: WASD + mouse on C06
- **Parallel-safe:** with E06, C06 after E02/E04

### WP-P01 — Debris CPU leave-world settle → piles · **After walkable**
### WP-P02 — GPU flight plans  
### WP-P03 — Mass-cut → piles (not inventory-primary)  
**Docs:** PHYSICS, PERFORMANCE · **Parallel-safe:** P02∥P03 after P01

---

## Tier 2b — Multiplayer (**parallel to late Stage 2**)

Docs lane: `docs/multiplayer/{PROTOCOL,PACKET_DESIGN,SECURITY,ARCHITECTURE,UX}.md`

### WP-N01 — Framing + Python Hello (cleartext)
- **Status:** **COMPLETE** on `main` (`8d31a9e`, PR #9)
- **Docs:** PACKET_DESIGN ("Handshake wire format"), PROTOCOL, `server/README.md`
- **Owns:** `server/vxmp_server/`; TCP :43933; vectors in `handshake_vectors.json`

### WP-N01b — Session crypto handshake
- **Docs:** SECURITY (X25519 + ChaCha20-Poly1305 + seq replay); PACKET_DESIGN "Open for later packages"
- **Depends on:** N01  
- **Also owns from that open list:** replay `WINDOW` size; `Ping`/`Pong` sharing opcode `0x00F0`; liveness ping so vanished peers free slots
- **Done when:** CryptoReady; encrypted Ping works; replayed seq dropped  
- **Parallel-safe:** with E* / C*

### WP-N01c — Unique usernames (server) — **COMPLETE** on `main` (`a534597`, PR #12)
- **Lock:** D27 · **Docs:** PACKET_DESIGN username uniqueness; UX.md "Name already taken"
- **Owns (done):** server `USERNAME_TAKEN` (reason 7); case-insensitive compare
- **Client remaining:** rename prompt UI is **WP-U05** (full contract in UX.md)

### WP-N02 — Session relay (HostAnnounce / SessionInfo / peers)
- **Depends on:** N01b  
- **Also:** post-handshake disconnect-reason opcode (shared with N07 per PACKET_DESIGN open list)
- **Done when:** host+1 peer listed encrypted  
- **Parallel-safe:** with E* / G* until world sync

### WP-N03 — Rust client net module
- **Docs:** PROTOCOL, PACKET_DESIGN ("Handshake wire format"), SECURITY  
- **Depends on:** N01 (cleartext Hello can land before U01); crypto features need N01b  
- **Owns:** leaf crate under `engine/crates/` (or `game/` net module — document choice) + small CLI client that completes Hello against `server/vxmp_server`
- **Done when:** connect API; CLI Hello/Ack against local server; peer cannot inject world ops  
- **Parallel-safe:** with G* / walkable E* if feature-flagged

### WP-N04 — Chunked delta transfer + integrity
- **Docs:** PACKET_DESIGN Transfer*, SECURITY hashes  
- **Depends on:** N03, U03  
- **Scope:** TransferOffer/Chunk/Ack/Resume; zstd; BLAKE3 per-chunk + whole; backpressure; apply only after verify  
- **Also from PACKET_DESIGN open list:** zstd capability field (append under Hello minor bump)
- **Done when:** join applies stock+delta; corrupt chunk detected; mid-disconnect resume path stubbed  
- **Parallel-safe:** after U03 delta format stable

### WP-N05 — Live DeltaLive + EntitySnapshot
- **Depends on:** N04, G01  
- **Done when:** 2 clients see shared piles/silo credit under host auth  
- **Parallel-safe:** with V* carefully

### WP-N06 — Multiplayer menu UX
- **Docs:** UX.md  
- **Depends on:** U05, N03  
- **Done when:** Host/Join; port 43933 default

### WP-N07 — Failure modes / abuse hardening
- **Depends on:** N04, N05  
- **Done when:** host leave ends session; flood/rate-limit; hash fail kicks; documented residual host-cheat  
- **Parallel-safe:** N/A integration

---

## Tier 3 — Vehicles depth

### WP-V01 — Lawnmower drive feel / collision  
### WP-V02 — Rake/collector implement depth  
### WP-V03 — (parked) deeper FS machines — after G06

---

## Tier 4–5

### WP-G10 skills  
### WP-G11 — (absorbed) field parcels → see **WP-G07** / PLOTS.md  
### WP-G12 one crop · WP-G13 seasons  
### WP-G14 fertilize/limestone — **PARKED**

### WP-C04 — Roads + campus + store voxel shells on `homestead_01`
- **Docs:** WORLD_AND_SAVES, SHOPS_AND_UPGRADES, ART_DIRECTION  
- **Done when:** asphalt spine, dirt tracks, house/barn/sheds/silo/stores present as stock  

### WP-C05 — Map atlas bake
- **Docs:** MAP_UI.md  
- **Done when:** top-down atlas for **1280²** feeds minimap/full map (align to map-v1)  

### WP-C02 note — plot polygons
Author ~10/15/4–5/3 tiers; use [art/MAP_IMAGE_GEN_PROMPT.md](art/MAP_IMAGE_GEN_PROMPT.md).

---

## Suggested waves (walkable first)

```
Done on main: D01, E01, C01, T01, N01, CI

Walkable (owner "where's the game?" path)
  E02 ∥ E04 ∥ E12 ∥ C06(after E02) ∥ P00(after E02+E04) ∥ N03(cleartext)
       └─ E05-min + E06 → I01 → pixels + WASD on 3060

Then Stage 1 exit spine
  E03, S01, E05-full, E07, E08, E09, E10, C02, U01 → E11

MP continues in parallel: N01b → N02 → N04… (see PACKET_DESIGN open list)
```
