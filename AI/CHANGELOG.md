# AI changelog

Append-only. **Newest entries at the bottom** (avoids every parallel worker conflicting on the first heading).

## 2026-12-16 — Machine condition, grass collector rebuild, vehicle/attachment HUD

- Every tractor, harvester, implement and header has condition 0–100 % (new = 100 %). Wear from driving, engine hours, field work and towing; impact damage above 1.5 m/s, capped at 30 % per hit.
- Yield scales with condition (floor 20 %). Below 10 % an attachment refuses to lower, turn on or unload; below 20 % the HUD shows a red alert.
- Repair at the mechanic garage (F, within ~9 m): 15 % of buy price × missing condition, min £5. Condition saved in `progress.json` under `condition`; old saves load at 100 %. F8 → Vehicles → Condition sets 100/50/15/5 %.
- Grass collector rebuilt (no floating voxels, gooseneck drawbar, rear discharge elevator). X raises/lowers the pickup; U swings the elevator over a trailer and pours 120 L/s; collects while reversing.
- HUD: vehicle status box bottom-right for every driven vehicle; each attachment gets its own box above with condition, yield and only the keys usable now.
- Docs: new `docs/gameplay/MACHINE_CONDITION.md`, linked from `docs/README.md`.

## 2026-12-11 — WP-E05-min / WP-E06 ray marcher (`voxel-march`)

- New crate `engine/crates/voxel-march`: walkable-minimum GPU brick upload (page table + expanded cells), primary WGSL ray marcher into E04 `RenderTarget`, `CameraSnapshot` / `MarchView` for P00, upload channel for I01, CPU `trace_brick_map` for tests.
- `voxel_engine` enables wgpu `wgsl`. `voxel_game --march-smoke` flies over a tiny test map with F3 overlay.

## 2026-12-11 — WP-E04 window + threads

- `voxel_engine::app`: winit window, wgpu surface present, fixed 60 Hz sim, input (keyboard/mouse + capture), stream/asset worker pools, `Simulation` / `Renderer` hooks, clear-colour presenter until E06.
- Adapter selection with a window drops non-presentable adapters before NVIDIA-first ranking (`GpuContext::new_for_window`, under the process-wide bring-up lock).
- Unattended: `--frames` / `--seconds`, `--demo-input`, `--capture` (PPM), `--stats`. CI Linux smoke runs under Xvfb.
- Docs: ENGINE hooks section; SETTINGS sim rate; WORK_PACKAGES E04; STAGE1_ASTAR_HANDOFF §9 (E01 had no present). Verified on Linux lavapipe+Xvfb; **not yet on the 3060 PC**.
- Branch: `cursor/wp-e04-window-threads-ffbb`

## 2026-12-11 — Server Ctrl+C stop checks

- `tests.test_cli.CtrlC` presses a real console Ctrl+C when the runner can deliver one (skips when it cannot); README documents a manual Windows console stop check. Programmatic Ctrl+C on the play PC failed delivery; the asyncio path itself is unchanged.
- Branch: `cursor/username-taken-reject-1fc1`

## 2026-12-11 — Unique usernames per server (D27)

- Server refuses a `Hello` whose name a connected player holds (any letter case) with new `HelloReject` reason 7 `USERNAME_TAKEN`; a full server still answers `SERVER_FULL` first; of racing same-name Hellos exactly one is admitted.
- `docs/multiplayer/UX.md` "Name already taken" is the full client contract for WP-U05 (prompt, **Disconnect** / **Change & Connect**, saved username). Owner's words in `AI/DECISIONS.md` D27 and `AI/USER_REQUIREMENTS.md`.
- Branch: `cursor/username-taken-reject-1fc1`

## 2026-12-11 — WP-N03 follow-up: lockfile + USERNAME_TAKEN

- Restored `voxel-net` in `Cargo.lock` (dropped by the #14 merge onto main; broke `cargo --locked` on Windows CI).
- Named `RejectReason::UsernameTaken` (wire 7 / D27); TCP + vector coverage; CLI hint for rename/reconnect.
- Branch: `cursor/wp-n03-username-taken-lock-6f8d`

## 2026-12-11 — WP-N03 Hello client (`voxel-net`)

- Added `engine/crates/voxel-net`: VXMP frame encode/decode, cleartext Hello client API, typed `HelloError` / `RejectReason` (unknown codes → `Unknown(u16)`), CLI `vxmp_hello`. Merged as #14 (`cd9ff93`).
- Tests: all `handshake_vectors.json` entries both ways, decoder property pass, live TCP against `python3 -m vxmp_server` (admit + SERVER_FULL + BAD_USERNAME).
- Branch: `cursor/wp-n03-hello-client-6f8d`

## 2026-12-11 — GitHub Actions CI

- Added `.github/workflows/ci.yml`: on every PR and every push to `main`, Rust build/test/clippy/fmt on Linux (GPU tests on software Vulkan, required to run), release build and tests on Windows, Python tests for `tools/voxelize` and `server` on both. Jobs a change cannot affect are skipped; the path rules are in the workflow's `changes` job.
- Branch: `cursor/github-actions-ci-8464`

## 2026-12-11 — WP-E01 follow-up: serialised GPU bring-up

- Owner's exe check passed on the 3060 PC at `edc3cc5`: `build_release.bat` built with MSVC, `voxel_game.exe --require-nvidia` listed the RTX 3060 and the Radeon iGPU, selected the RTX 3060, self-test passed.
- Defect found there: with default test threads, one of the two `gpu_smoke` tests failed with "no Vulkan adapter found" in roughly one run in three. It never failed with `--test-threads=1`.
- Change: `voxel_engine::gpu` now holds a process-wide lock across instance creation, adapter enumeration and device creation. Rule for all engine and game code: bring Vulkan up only through `voxel_engine::gpu` (see `engine/README.md`). New `GpuError::VulkanInitFailed` separates "Vulkan did not start" from "no adapters".
- **Not yet confirmed on the 3060 PC.** The failure does not reproduce on Linux software Vulkan, so the Linux test pass says nothing about it.
- Branch: `cursor/wp-e01-serialize-gpu-bringup-d5f2`

## 2026-12-11 — WP-N01 Python TCP hello

- Added `server/vxmp_server/` (Python 3.10+, stdlib only): `VXMP` framing on TCP :43933, `Hello` / `HelloAck` / `HelloReject`, username check, max 4 players.
- `docs/multiplayer/PACKET_DESIGN.md` now fixes the handshake bytes (payloads, reject reason codes, `session_id` / `seq`, limits), with vectors in `handshake_vectors.json`; the Rust client (WP-N03) reads that section.
- Branch: `cursor/wp-n01-python-tcp-hello-1fc1`

## 2026-12-11 — WP-E01 engine skeleton + Cargo workspace

- Root Cargo workspace (`engine`, `game`, `engine/crates/*`, `tools/crates/*`), committed `Cargo.lock`, `rust-toolchain.toml` (stable), `rust-version` 1.87. How to add a crate: `docs/architecture/REPO_LAYOUT.md`.
- `voxel_engine`: Vulkan-only wgpu device, adapter selection that prefers a discrete NVIDIA GPU and logs the choice, headless self-test. `voxel_game`: thin exe that runs it. No window yet (WP-E04).
- `build_release.bat` now checks for `target\release\voxel_game.exe`. Verified on Linux with software Vulkan only; **not yet run on the 3060 PC**. (Later: it ran there, see the follow-up entry above.)
- `build_release.bat` now checks for `target\release\voxel_game.exe`. Owner 3060 PC check **passed** 2026-12-11 (~16:14 UTC): real `cmd` build, MSVC link, RTX 3060 selected over integrated Radeon, GPU self-test passed.
- Branch: `cursor/wp-e01-engine-skeleton-d5f2`

## 2026-12-11 — WP-T01 voxelize stub

- Added `tools/voxelize/` (Python, stdlib only): closed OBJ mesh → `.vmodel`, 1 cube = 1 inch, block IDs by name from `assets/blocks.toml`.
- `docs/architecture/DATA.md` now fixes the `.vmodel` v1 bytes (JSON, sparse voxel list); loaders read that section.
- Branch: `cursor/wp-t01-voxelize-stub-18b3`

## 2026-12-11 — WP-C01 block table

- Added `assets/blocks.toml` (30 rows, IDs 0–29, `content_version = 1`) and crate `engine/crates/voxel-blocks` (loader, validation, lookups by id/name).
- Tests fail if `blocks.toml` drifts from `docs/content/BLOCKS.md` or the ART_DIRECTION hero palette.
- Branch: `cursor/wp-c01-blocks-table-a0ba`

## 2026-12-11 — Stage 1 → A★ handoff pack

- Added `AI/STAGE1_ASTAR_HANDOFF.md` (agent operating brief) + `docs/STAGE1_VERTICAL_SLICE.md` (Stage 1 contract).
- WP-D01 marked complete; PR #4 merged to `main` (`18eada9`).
- HANDOFF points next agents at E01; G* gated on E06+C02+U01.
- PR: `cursor/stage1-astar-handoff-82df`

## 2026-12-11 — Map-v1 layout lock (1280² + iteration rules)

- Added `docs/art/refs/07-homestead-map-v1.png` as **primary** homestead_01 layout ref.
- Envelope **1280×1280 m** (~2× prior 640 plan); hills/dips; collection hubs; dense asphalt.
- No plot fences; map art: no labels/ha, vehicles, or bottom legend; compact SE campus (no extra sheds); sheds on some mid + all large.
- Rewrote PRIMARY image-gen prompt; updated PLOTS, MAP_UI, WORLD_AND_SAVES, ART_DIRECTION, AI/*.
- PR: https://github.com/WarBringerLT/Voxel-Game/pull/4

## 2026-12-11 — Plots, map UI, shops/upgrades + map image-gen prompts

- Docs: `PLOTS.md`, `MAP_UI.md`, `SHOPS_AND_UPGRADES.md`, `MAP_IMAGE_GEN_PROMPT.md` (store mirror under `/cursor/stores/self/docs/`).
- Envelope then **640×640 m** (later raised to 1280² on map-v1); FoW off v1; plot tiers; config-only upgrades.
- PR branch: `cursor/plots-map-shops-upgrades-82df`

## 2026-12-11 — AI lead: durable user requirements + concept analysis

- Added `AI/USER_REQUIREMENTS.md` — owner needs/locks for post-summarization memory (includes art locks pointer).
- Added `AI/CONCEPT_LEAD.md` — alternatives explored; proposed locks (keep silo fill, lease placeholders, homestead layout sketch); Stage 1 dependency waves; risk register.
- Refreshed `NOTES.md`, `HANDOFF.md`, `README.md` (index new files).
- Restacked onto PR #1 tip after art-direction docs.
- PR: https://github.com/WarBringerLT/Voxel-Game/pull/2

## 2026-12-11 — Art direction from owner refs

- Added `docs/art/ART_DIRECTION.md` + `docs/art/refs/` (6 PNGs copied; store originals intact).
- Locked golden-hour haze, dense inch foliage, house+barn+red tractor, gold/green/red palette.
- Updated VISION, WORLD_AND_SAVES layout sketch, BLOCKS (append IDs), PERFORMANCE dense-foliage, SETTINGS fog/sunbeams defaults.
- PR: https://github.com/WarBringerLT/Voxel-Game/pull/1

## 2026-12-11 — Deep multiplayer packet/crypto design

- Added `docs/multiplayer/PACKET_DESIGN.md` (magic `VXMP`, opcodes, zstd, chunked delta transfer, seq).
- Added `docs/multiplayer/SECURITY.md` (X25519 + ChaCha20-Poly1305, replay, BLAKE3, honest host-cheat residual, session crypto ≠ auth).
- Updated PROTOCOL/ARCHITECTURE; WP-N01b/N04/N07 split for crypto + transfer + hardening.
- PR: https://github.com/WarBringerLT/Voxel-Game/pull/1

## 2026-12-11 — Silo £3000 @ 80%, TCP-only, research, Windows scripts

- Locked: bunker silo **visual fill**; field objective; **one-shot £3000** at ≥80% dumped; **TCP only** net; `homestead_01` default **320×320 m**.
- ROADMAP/FARMING_SIM_LOOP: lease early → buy later; defer cultivate/sow/fertilize/lime/ferment.
- Added `docs/research/` (voxel, FS silo/lease, wgpu/3060) — summaries + links only.
- Added `scripts/windows/` (`pull_latest.bat`, `build_release.bat`, README) for local PC workflow; build fails clearly until Cargo exists.
- PR: https://github.com/WarBringerLT/Voxel-Game/pull/1

## 2026-12-11 — Stage 0 docs: locks + MP + AI cache

- Locked: Rust+wgpu; RTX 3060 6GB / 5600H / 10–24 GB working set; A★ lawnmower→rake/collector→bunker silo (liters); one map `homestead_01`; cascade shadows; 4p host-auth MP, Python server :43933.
- Added `docs/multiplayer/*`, `AI/*`, `server/` scaffold README.
- PR: https://github.com/WarBringerLT/Voxel-Game/pull/1

## 2026-12-11 — Stage 0 docs scaffold + perf expansion

- Initial docs tree, 8³ bricks, PERFORMANCE/STREAMING/WORLD_AND_SAVES/SETTINGS, A★ piles-first.
- PR #1 opened on `cursor/voxel-farm-design-docs-82df`.

## 2026-12-11 — Walkable milestone package specs + axis convention

- Filled Stage 1 walkable packages in `docs/WORK_PACKAGES.md` (E02/E04/E05-min/E06/P00/C06/E12/I01) so parallel agents share interfaces; full E03/E07–E11/C02/S01/U01 remain listed for post-walkable Stage 1 exit.
- Locked gap fills D28–D36 (axes/handedness/units, Blender map, flag bits, `content_version`, roughness defaults, gravel, Vulkan-only v1, occupancy vs SOLID) without changing D01–D27.
- Changelog rule → append at **bottom**; HANDOFF claims mark E01/C01/T01/N01/CI merged; `pull_latest.bat` ASCII-only echoes; REPO_LAYOUT tools lane; README notes `server/vxmp_server`.
- Branch: `cursor/stage1-work-package-specs-7fad`

## 2026-12-11 — WP-E02 8³ bricks + edits

- Crate `voxel-bricks` (`engine/crates/voxel-bricks`): sparse `BrickMap`, Constant/Palette/Raw encodings, dirty-brick `drain_dirty`, `is_solid_at` / `box_hits_solid`, bulk `fill` / `write_box`.
- Axes in `coords` match D28 (+X east, +Y up, +Z north, left-handed, inch voxels); ENGINE.md “Brick map API” + measured memory/bench numbers; linear index order X→Z→Y.
- Branch: `cursor/wp-e02-voxel-bricks-198d` · PR #15

## 2026-12-11 — WP-E12 perf overlay crate (`voxel-perf-hud`)

- Added `engine/crates/voxel-perf-hud` (WP-E12 leaf crate): 1.0 s FPS / 1% low / 99% high, process+system CPU, process RAM MiB (% of system), NVML GPU/VRAM or **n/a**, bitmap-font WGSL panel, overlay self-cost.
- Headless PNG proof at Project `media/perf-overlay/panel-headless.png`. F3 / window draw waits on WP-E04 (rest of E12 done-when).
- Branch: `cursor/perf-overlay-crate-0437` · PR #17

## 2026-12-11 — Main build hotfix + F3 window wire

- Restored `winit` in `engine/Cargo.toml` (dropped on the E04 merge while window source still needed it) and `From<PresentableSelectError> for GpuError` in `engine/src/gpu/mod.rs`; regenerated `Cargo.lock` so `--locked` builds work again.
- Wired WP-E12 into `voxel_game`: F3 toggles `PerfOverlay` (on by default) after the clear present.
- Branch: `cursor/hotfix-main-build-f3-0437`

## 2026-12-11 — WP-C06 procedural walkable test map

- Added `engine/crates/voxel-walkable-map`: stock id `walkable_test_01` (not `homestead_01`), `build_walkable_map(seed)` → `BrickMap` + spawn/bounds/landmarks for I01/P00.
- Terrain: 384³-inch playfield (~9.75 m/side), flat grass, terraced hill, 1-cube steps, stone wall, overhang; dirt/grass/stone/gravel/marker_yellow.
- Release build ~7 ms on Linux VM; debug unit test budget &lt;200 ms.
- Branch: `cursor/wp-c06-walkable-test-map-5720`

## 2026-12-11 — WP-I01 walkable test build (`voxel_game`)

- Default `voxel_game`: `build_walkable_map` → GPU upload → `MarchRenderer` + `PlayerController` on the E04 fixed-step loop; F3 overlay on by default.
- `--march-smoke` keeps the tiny fly-cam slab for WP-E06 regression; unattended `--seconds` / `--demo-input` / `--capture` / `--stats` unchanged.
- Branch: `cursor/wp-i01-walkable-integration-7095`

## 2026-12-11 — WP-S01 chunk residency + hysteresis

- Added `engine/crates/voxel-stream`: hot/warm/cold rings, `R_load` mount / `R_unload` + time-gate unmount, multi-focus union; Chebyshev chunk distance.
- Unit tests: enter load mounts; leave unload + hold unmounts; no thrash oscillating in the hysteresis band; vehicle+player union.
- Docs: STREAMING.md defaults/API; WORK_PACKAGES S01 owns crate; HANDOFF claim `9acf`.
- Branch: `cursor/wp-s01-chunk-residency-9acf` · **Merged** PR #24 (`6fea59b`)

## 2026-12-11 — WP-U01 splash → Main Menu

- Default `voxel_game` boot: in-process splash → English Main Menu (New/Continue/Load/Multiplayer/Settings/Quit). Quit exits; Load/MP/Settings are stubs.
- New Game / Continue open the WP-I01 walkable test build in the same process; `--walkable` skips the menu for unattended/CI walkable smokes.
- Menu text reuses `voxel-perf-hud` `PanelRenderer::encode_text_block` (shared 5×7 atlas; no second UI stack).
- Branch: `cursor/wp-u01-splash-main-menu-6fba`

## 2026-12-11 — WP-E07 skips + step heatmap

- `voxel-march`: empty-brick / height / canopy (AABB) skips in WGSL + CPU `trace_brick_map_stats`; fixed brick entry `t` for cube DDA; interim column min/max solid Y until E03.
- F4 toggles ray-step heatmap in `voxel_game`; unit test proves skips reduce steps vs E06 baseline.
- Branch: `cursor/wp-e07-skips-heatmap-814b`

## 2026-12-11 — Blank walkable render (page-table hash + fog)

- Root cause of 3060 beige frames (bricks resident, F3 only): CPU page-table used 64-bit `mix3`, WGSL used 32-bit → ~0% key agreement, so `brick_slot` always missed; plus fog used `length(far - eye)` (always ≫ `fog_end`) so every pixel became fog beige.
- Fix (stacked on WP-E07 / PR #28): align `mix3_page` with shader; stop far-plane fog; sync WGSL uniforms to vec4 layout. Does **not** duplicate E07’s brick entry-`t` fix.
- Lavapipe `--march-smoke` capture shows solid voxels. Branch: `cursor/fix-blank-walkable-march-a314` · **Merged** #30 (`8ca7e9e`)

## 2026-12-11 — Walkable demo camera off-map (sky-only captures)

- After hash/fog fix, `--walkable --demo-input` captures were still sky-only (3060 + lavapipe): marcher was fine; demo **W held 1.5 s** at real walk speed (~4.5 m/s) across a **~9.75 m** pad, walking off +Z into void before capture. Pitch 0 from ~64-voxel eye height also aims most of the frame at horizon/sky.
- Fix: pad-safe demo script (look down ~0.5 rad, short W/D), log `walkable pose` at tick 120, unit test that demo look hits ground. Lavapipe xvfb capture shows green terrain after fix.
- Branch: `cursor/fix-walkable-demo-camera-1af5` · **Merged** #34 (`232573f`)

## 2026-12-11 — WP-E05 full budgeted GPU upload

- Added `engine/crates/voxel-upload`: `UploadBudget` / `UploadQueue` (per-frame brick + MB caps), dirty coalesce, `UploadCounters`, `ResidentBricks` atlas mirror, `required_device_limits()` floors; page-table `mix3_page` matches WGSL (#30); `GpuBrickHeader` includes E07 AABBs (112 B).
- `voxel_engine::gpu` merges those floors into wgpu `Limits` (clamped to the adapter). `voxel-march` re-exports the upload API and wraps residency with E07 column skips; walkable sim drains via the budgeted queue.
- Tests: synthetic dirty storm respects caps; counters queryable; repeat edits do not grow resident unboundedly; page-hash vectors.
- Branch: `cursor/wp-e05-budgeted-upload-bad4` · **Merged** #32 (`e6c72bf`)

## 2026-12-11 — WP-E08 LOD ring 1

- `voxel-march`: near 1× / far 2× virtual cubes with enter/exit hysteresis (`LodConfig`, GPU `lod_enter`/`lod_exit`); CPU `TraceOptions::with_lod` + step A/B test.
- Docs: ENGINE / PERFORMANCE / WORK_PACKAGES / HANDOFF claim `8acc`.
- Branch: `cursor/wp-e08-lod-ring1-8acc` · **Merged** #36 (`e5ecd03`)

## 2026-12-11 — First-person orientation inverted (NDC Y)

- After demo-camera #34, 3060 walkable capture showed green/brown voxels but **ground in the upper half** and grey void below (upside-down / under-the-plane). Pitch, LH `look_to_lh` / `perspective_lh`, and PPM blit were fine.
- Root cause: march fullscreen UV is built from wgpu Y-up clip (`uv = pos·0.5 + 0.5`), but `fs_main` reconstructed `ndc.y = 1 − uv.y·2` (top-left UV assumption) → vertical flip of primary rays.
- Fix: `ndc = uv·2 − 1` (no extra Y flip). Headless regression: looking-down camera puts more sky-like colour at texture row ~0 than near the bottom. Docs: ENGINE.md NDC note. **Does not** touch `voxel-player` / ground collision (VG-41).
- Branch: `cursor/fix-fp-orientation-ndc-y-3439` · **Merged** #37 (`854c458`)

## 2026-12-11 — WP-E10 cascade shadow default

- `voxel-march`: `ShadowTechnique` (Cascades default / Ray taps stub / Off) + Medium `ShadowQuality`; GPU samples cascaded heightfield/brick-mip sun occlusion from the interim column max-Y grid (near/mid/far strides). Shares uniforms with E08 LOD (208 B frame uniforms).
- `voxel_game --shadow cascades|ray-taps|off`; **F5** cycles technique until WP-U02 settings UI.
- CPU `heightfield_cascade_lit` unit tests; docs ENGINE/PERFORMANCE/WORK_PACKAGES.
- Branch: `cursor/wp-e10-cascade-shadows-7e6a` · **Merged** #35 (`82a2f83`)

## 2026-12-11 — WP-E09 leave-world entity cubes (`voxel-debris`)

- New crate `engine/crates/voxel-debris`: `DebrisStore` / `CutQuery::cut_and_leave` / `fixed_update` (no brick writes while flying) / `DebrisDrawer` instanced cubes after E06.
- Acceptance: `one_thousand_airborne_without_dirty_storm` — 1k entities, many ticks, `dirty_count == 0` after cut drain.
- `voxel_game --debris-smoke` cut+fly demo. Settle→piles stays WP-P01.
- Branch: `cursor/wp-e09-leave-world-debris-e9c1` · **Merged** #39 (`d762c2c`)

## 2026-12-11 — Player ground collision (fall-through)

- Root cause: downward sweep binary search applied the **first colliding** offset (`hi`) for negative deltas, planting feet slightly inside the floor; toe bias then hid the overlap from the next query.
- Fix in `voxel-player`: always apply last-safe `lo`; segment large sweeps; tighten toe bias; `resolve_penetration` + stricter grounded; `snap_to_world` at walkable spawn.
- Tests: land on floor, stay grounded 600 ticks, wall block, thin floor, downward sweep non-penetration, walkable_test_01 spawn.
- Walkable logs `grounded` / feet Y at ticks 1/60/120/…
- Branch: `cursor/fix-player-ground-collision-ad98` · **Merged** #40 (`e267a5f`)

## 2026-12-11 — WP-C02 `homestead_01` stock fixture

- Added `engine/crates/voxel-homestead`: `load_stock_map("homestead_01")` builds a SE+N campus `BrickMap` inside the locked 1280² envelope (house + barn, grass field, bunker silo + dump apron, mower pad, asphalt stub SW, flat starter / gentle northern hills).
- `assets/maps/homestead_01/README.md` documents the stock id; Stage 1 does not fill full-map density.
- Tests: stock id load, envelope/residency, spawn air+underfoot, landmark block probes.
- Branch: `cursor/wp-c02-homestead-fixture-ae43` · **Merged** #29 (`686d93a`)

## 2026-12-11 — WP-E03 height map

- `voxel-bricks`: sparse `HeightMap` / `ColumnPos` — max solid Y per 1×1 column; `BrickMap::max_solid_y` / `height_map`; incremental on `set`, refresh on `fill` / `write_box`; `set_solid_table` rebuilds samples.
- Height samples stored in 8×8 brick-XZ tiles so solid `fill` raises are O(tiles) hash traffic (keeps walkable map debug budget).
- Existing BrickMap APIs for marcher/player unchanged. Unit + API tests cover single-column write/clear and bulk multi-column updates.
- Docs: ENGINE Brick map API, DATA `height_map` runtime note, WORK_PACKAGES E03 status, HANDOFF claim.
- Branch: `cursor/wp-e03-height-map-cd6a`

## 2026-12-11 — Standing FP eye framing + far grass haze (VG-43)

- Root cause: `eye_y≈64` is inch-voxels (~1.6 m above feet, D29) — not 64 m. Bird's-eye capture came from steep demo pitch (dy=180 → −0.45 rad) + grazing voxel edges with fog disabled.
- Demo: mild look (dy=40 → pitch≈−0.1), jump after capture window; physics log adds `eye_above_feet_m`.
- Marcher: hit-distance warm haze (`traced.t` only), distant normal flatten, LOD virtual-cell prefers highest solid (surface grass).
- Branch: `cursor/fix-standing-eye-grass-bae9`

## 2026-12-11 — Horizon-level FP framing (VG-44)

- Post-#45 3060 capture still full-frame grass at pitch=−0.1 (0 sky pixels). CPU inv_view_proj unproject was correct (~70% sky expected on the finite pad); LH `CameraSnapshot::up` was `right×forward` (−Y when level).
- Marcher primary rays now use uploaded cam_forward/right/up + tan(half_fov) (no inv_view_proj mat4). Demo keeps pitch 0 (no look-down). Logs `fwd_y`.
- Branch: `cursor/fix-horizon-fp-framing-bae9`

## 2026-12-11 — Fix menu → walkable EventLoop recreate crash

- Cause: default boot ran splash/menu `app::run`, then `run_walkable` called `EventLoop::new()` again; winit allows one loop per process (`EventLoop can't be recreated` on Windows 3060 Continue).
- Fix: `game/src/session.rs` boot session mode-switches Menu → Walkable inside one `app::run`. New Game / Continue no longer `request_exit`. `--walkable` / smokes still call `app::run` once.
- Tests: menu play actions do not request exit; session routing contract. Docs: ENGINE one-loop invariant, game README, MENUS_AND_FLOW.
- Branch: `cursor/fix-event-loop-menu-play-3ecf`

## 2026-12-11 — Marcher height/sky skips + LOD ring 2 (VG-46)

- Audit: empty-brick, downward height plane jump, canopy AABB, LOD ring1, cascade column-max were already in `march.wgsl`; **sky/level rays above grass still crawled empty Y** up to `max_steps` because height skip only ran when `dir.y < 0`.
- Fix: above-max / empty columns use **XZ macro jumps** (miss when the ray cannot re-enter the height grid); pure +Y sky misses in 1 brick step. LOD defaults 96/72 + derived ring2 4×.
- CPU A/B (flat pad, eye ≈64): sky +Y 512→1; pitch-up 512→29; ground vs sky 3 vs 29.
- Branch: `cursor/marcher-height-sky-skip-0860`

## 2026-12-11 — Walkable 4× farm look + continuous tops (VG-47)

- `walkable_test_01`: half-extent 192→**384** (~**4×** horizontal area); soft concentric hills; dirt track stamped at `max_solid_y` (not coplanar patch).
- Atlas: `MAX_RESIDENT_BRICKS` 8192→**16384**, page table 16384→**32768** (CPU + `march.wgsl`).
- Shading: flatten normals on cube **tops** (sides keep cliffs); side AO + grazing edge fade; lower golden-hour sun + warmer haze range.
- Scope held: no wheat/tractor/buildings in this PR (FPS budget / multi-PR). Release build ~33 ms / ~10k bricks.
- Branch: `cursor/walkable-farm-look-56d0`

## 2026-12-11 — Fix farm look pancake / sawtooth (VG-47 follow-up)

- 3060 capture after #49: world read flat + concentric sawtooth. Root cause: hill peaks were 4–12 voxels (≤30 cm) at inch scale; aggressive top-flatten + fog@64 + sun-Y 0.28 washed height and banded cascades.
- Content: metre-scale mounds (peaks ≈36–56), hill ahead of spawn, ~1 m stone wall/overhang.
- Shade: far-only flatten; milder AO; sun elevation raised; fog 140→480.
- Branch: `cursor/fix-farm-height-look-56d0`

## 2026-12-11 — Rendering overhaul: correct tracer + golden-hour lighting (owner: "everything looks flat")

- **Tracer bugs (GPU `march.wgsl` + CPU `cpu_trace.rs`):**
  - Height-skip re-init computed brick `t_max` relative to the *current* point, not the ray origin, so `t` jumped backwards and rays went underground (hills rendered as flat brown slabs, holes, speckle).
  - Height-plane jump could land several columns away and tunnel through hills; now only legal before the ray leaves the current brick column.
  - Hit normal used the *next* DDA axis instead of the entered face (striped/sawtooth flats). Now exact ray/box entry.
  - LOD 2×/4× boxes rose 1–3 cubes above the true ground (step + shadow band at ring edges). Hit boxes now clipped to the highest solid fine cube; canopy AABB snapped to the ring grid in X/Z.
- **Lighting:** linear colour (blocks.toml sRGB → linear on upload; shader self-encodes on UNORM targets), ACES tonemap + light grade, hemispheric sky/ground ambient, per-face voxel AO + column-grid macro AO, sun shadows via capped brick DDA (near cascade) + heightfield taps (far), golden-hour sun/sky/haze (`SceneLighting`), sun disk/glow, exponential aerial haze, far-field farmland backdrop past the resident pad.
- **Perf:** header field reads instead of 112-byte copies, mask-row LOD sampling, `world_max_y` early-out for up-going rays, shadow rays start on the hit's LOD ring. Upload: page table rebuilt once per batch (was per brick, O(n²)); GPU writes only the live slot prefix.
- **Atlas:** `MAX_RESIDENT_BRICKS` 16384→**32768**, page table 32768→**65536** (~36 MiB).
- **Walkable map:** smooth walkable cosine hills (≤1-cube rise, grass skin), dirt double-track, wheat field + wildflower margin, birches + conifers, cream house + barn + red tractor (~22 k bricks, ~0.2 s release build).
- Tool: `cargo run --release -p voxel-march --example capture_walkable -- out_dir [W H]` (env `CAPTURE_VIEW`, `CAPTURE_SHADOWS=off`, `CAPTURE_HEATMAP=1`, `CAPTURE_BENCH=N`) renders stills on any Vulkan incl. lavapipe.
- Not yet measured on the 3060: lavapipe proxy suggests ~2× the old frame cost. If over budget: `ShadowQuality::Low` / Off first.

## 2026-12-11 — Farm map v2 (owner feedback) + atlas/renderer scale-up

- **Walkable map → designed farm** (`walkable_test_01`, 4608 × 3072 cubes ≈ 117 × 78 m): 5 m asphalt roads (smooth curves, verge, dashed centre line), 4 m driveway, 3.5 m dirt tracks with sunken wheel ruts, plots (wheat ~0.8 m with drill rows / stubble / pasture / meadow) with wildflower margins, woodland belt, birch avenue, flowers on all grass. Farmyard: bigger two-storey house, big barn (tractor-width doors), machine shed, detailed red tractor. Spawn hills removed. Flora is walk-through (map `SolidTable`). The art map image is reference mood only (owner: "that was for you for reference").
- **Player:** auto-step 1 → 25 cm with step-up/move/step-down, best-progress fallback, downhill ground-follow, camera ease. Slopes/terraces/diagonals no longer "hit a wall" (new tests).
- **Renderer:** fine LOD ring 96 → **384** cubes; coverage-tested LOD cells + fine-space colour/texture/AO (no visible ring); far-field backdrop impostor **removed** (owner: no fake ground); 64-cube max-Y tile skipping for long rays; height-plane jump lands just below the plane (fixed holes when a ground top sits on a brick boundary).
- **Atlas:** growable (slots, page table, GPU buffers); page table guarantees ≤ 64 probes; 8-bit cells in four 128 MiB bindings (lavapipe / portable limit); incremental dirty-slot uploads and incremental column-grid updates.
- **voxel-bricks:** `BrickMap::insert_brick_cells` bulk path; column rescans probe by key over the Y range instead of scanning every brick (each top-voxel removal was O(world)).
- `[profile.dev.package.voxel-bricks|voxel-walkable-map] opt-level = 3`.

## 2026-12-11 — LOD walls, fewer flowers, loading screen

- **LOD walls:** coarse (2×/4×) hit boxes are now tight on every side, not just the top, and colour looks through recesses. Windows / trim no longer vanish at 4× or checkerboard at 2× (owner report: "3 proximity levels").
- **Flowers −70%** on grass, margins, meadows, pastures and woodland floor.
- **Loading screen** for New Game / Continue (`game/src/loading.rs`): the farm builds on a worker thread (`build_walkable_map_with_progress` → `BuildStage`). The screen shows a progress bar and a checklist: save → roads/plots → terrain/fields → farmyard → vehicles → trees → GPU upload → spawn. Play starts once the world is resident on the GPU. Continue has no save system yet; it says so and starts the stock farm.

## 2026-12-11 — Smooth road grades, fewer flowers, avenue trees on the verge

- 1-cube ground risers (roads, fields, tracks) are shaded as the top they belong to (shader `is_ground_block` + ramp test), so grades no longer show dark slice lines.
- Flowers reduced another ~80%.
- Avenue birches moved from 180 to 140 cubes off the road centre, so they stand in the grass strip, not the field.

## 2026-12-11 — Level roads

- Main roads and the driveway are perfectly level (terrain swells fade in beyond the verge, over 118–300 cubes), and the farmyard sits at road level. There are no 1-cube steps left on asphalt, so no step-shadow slices.

## 2026-12-11 — Solid tree crowns (perf)

- Birch and oak crowns get a solid leaf core (stacked crossed slabs) with puffs only on the outer shell; conifer tiers get solid inner cores. Primary and shadow rays stop at a crown's edge instead of threading through the gaps (the per-pixel cost of trees; divergence-heavy on real GPUs). Lavapipe proxy: ~4% overall. Remaining open-view cost is horizon/sky rays crossing the map and shadow rays (~25%).

## 2026-12-11 — Less grass clutter, cheaper shadows, map-edge respawn

- Grass tufts reduced ~60% and shortened (owner: read as moss).
- Shadow rays from up-facing ground start just above the grass layer on the 2× LOD ring (they skip crawling through tufts).
- Leaving the map bounds or falling below them respawns the player (the void under the map was ~12 FPS).

## 2026-12-11 — Canopy tighten + wheat hollow (VG-49 render opt)

- **Trees:** leaf/spike puffs pulled onto the solid crown core (smaller radii, milder droop, fewer/smaller puffs); conifer needles hug tier rims. Cuts floating mid-air cubes and empty brick crawl around canopies.
- **Wheat:** interior stalks hollow under the head (keep ~4-cube stem collar + head); plot-edge belt (`edge ≤ 48`) stays full so fields still read solid from typical distances.
- **Marcher:** far up-facing shadow rays start on the 4× LOD ring (grass-column / open-farm shadow win; look unchanged).
- **Stats:** walkable map **915551 → 787756 bricks** (−14%, 475→408 MiB payload). Lavapipe bench (960×540): aerial ~311 ms/frame proxy (not 3060). Verify shots under store `media/window-verify/canopy-*` and `wheat-field-*`.
- Branch: `cursor/canopy-crop-hollow-6883`

## 2026-12-11 — Birch/oak: original puffs, lightly compacted

- Owner: solid-core deciduous crowns read as bubbles; spruce was fine.
- Birch/oak restored to the original puff-scatter crown (no solid ellipsoid core); radii/droop ~12% tighter and puff `r` capped at 0.90 so tips stay closer. Conifer unchanged. Also rustfmt for the wheat-hollow test from #58.
- Branch: `cursor/fix-birch-oak-bubbles-6883`

## 2026-12-11 — Birch dense leaf clusters (ray stop + no tip poles)

- Owner: birch still off; branches/trunk poking the top; scattered leaves force long rays.
- Birch: short trunk under canopy; tip + apex **dense connected leaf clusters** (solid discs) so primary/shadow rays stop; trunk tip overwritten with leaves. Oak gets tip clusters too. Spruce untouched.
- Branch: `cursor/birch-leaf-clusters-6883`

## 2026-12-11 — Birch redesign: skeleton + cut-in clumps (#61)

- Owner rejected the prior #61 canopy (hidden branches / lollipops). Held merge until a redesign matched a Junopii-style reference and owner OK'd captures.
- **Birch:** leaning segmented white trunk; upward primary/secondary forks (intentional skeleton gaps); tip foliage is solid `birch_clump` cube-stamp masses with random AIR surface cut-ins so bubbles aren't perfect. No occluded stub poles through a single blob.
- Oak tip clusters + spruce unchanged. Captures: store `media/window-verify/birch-cutins-*` (+ reference `birch-reference-junopii.png`).
- Branch: `cursor/birch-leaf-clusters-6883`

## 2026-12-11 — Marcher skip wins (VG-50)

- **Shadows (grass-column max):** up-facing hits start shadow DDA on **4×** LOD; switch to column-max heightfield past a short contact band (~96 cubes / `0.25× lod_enter`). Medium near DDA band tightened 2400→768. Side faces keep longer brick DDA with 2× at mid range.
- **Leave-world / off-map:** rays outside the resident height grid jump to the XZ entry instead of crawling empty bricks (CPU + GPU).
- **Shade:** skip far macro-AO column taps once pixel footprint is large (haze already owns far look).
- **Tried / rejected:** `TILE_BRICKS` 8→16 poisoned open-air skips near trees (standing farm view slower); kept 8.
- **Primary LOD** defaults unchanged (384/288) — look lock.
- Lavapipe 960×540 proxy vs main marcher: mean **269→213 ms (−21%)**; standing −10%, farmyard −30%. Captures: store `media/window-verify/march-skip-*`.
- Branch: `cursor/marcher-skip-wins-0eaa`

## 2026-12-12 — Main menu, pause, and settings

- Main menu uses the owner photo `assets/ui/main_menu.jpg` (farm road, birch row, barn, wheat), cover-scaled to the window, with a brown notice-board and hover/press text.
- ESC pause is a 30% tint. The first Escape opens pause and frees the mouse; the second Escape resumes and re-locks. Escape does not quit.
- Settings from the menu and from pause: Video, Audio, and Controls. Sliders apply on release. Controls lists current actions, rebinds a key after a listen prompt (Escape cancels), and has a mouse sensitivity slider from -3 to +3 in 0.2 steps, default 1.0.
- After the map loads, interactive play focuses the window and locks the mouse. Frame/second/capture/demo runs do not.
- F3 overlay stays on by default, with a smaller warm panel.
- Branch: `cursor/menu-pause-settings-30ab`

## 2026-12-12 — Shadow distance, dark crop bubble, barn wall merge

- Cascade shadows now reach farther by default. Video settings add **Shadow Distance** (50–200%, apply on release) and **HQ close shadow render distance** (0–16, default 1, 0 = off).
- Ground shadow rays start above short grass and wheat columns. The dark near-grass band is still present with shadows off: those pixels are side faces with no direct sun, and the walked frame still matches main.
- Barn plank walls average grain across the face and share a vertical board period, so the inner rear wall reads like the outer boards.
- Branch: `cursor/shadow-distance-barn-faces-a435`

## 2026-12-12 — Controls polish and centered rebind prompt

- The rebind prompt is centered on the dark overlay by its ink, horizontally and vertically, at every window size.
- Controls uses two bind columns, centered key chips, a finished sensitivity slider, and a clearer hover hint. Look, sensitivity, and Back are real rows.
- Branch: `cursor/controls-rebind-polish-30ab`

## 2026-12-12 — Field dirt, harvest stubs, and tillage

- New crate `engine/crates/voxel-field`: scan stock fields after map build, leave cheap harvest stubs, stamp plough / harrow / cultivator swaths by attachment width, tyre sink on mud and fresh plough, leave-world drive dirt.
- Append-only blocks `soil_ploughed` 30, `soil_harrowed` 31, `soil_mud` 32. Marcher shades those as ground. Map generator and envelope unchanged.
- New Game scans the overlay and keeps growing crop look. Stamp is budgeted (1024 columns/tick); idle fields write no bricks.
- Capture: `cargo run --release -p voxel-march --example capture_fields`.
- Branch: `cursor/field-dirt-tillage-b9c5`

## 2026-12-12 — Walkable farm enlarged four times

- Measured the previous farm at 4608 × 3072 cubes (≈ 117 × 78 m) and rebuilt `walkable_test_01` at 18432 × 12288 cubes (≈ 468 × 312 m), still inside the locked 1280 m homestead envelope.
- Asphalt continues onto more driving roads; extra dirt tracks; larger fields; plot barns and sheds; NW silo tank with a dump grate; SW mechanic garage with a shutter that lifts, then slides back, with tension springs; sparse walk-through bushes.
- Crops are real types (`CropKind` / `GrowthStage` / `assign_plot`). New Game rolls a seed so each plot gets a crop and a stage.
- GPU atlas holds up to 4 M bricks in 16 cell parts, with headers split so each binding stays under 128 MiB. Play streams the nearest 2 M bricks (about 1.25 GB of atlas) so the RTX 3060 6 GB budget keeps cascade and headroom room, and restreams as the player walks. The CPU farm stays fully resident; 64 GB RAM covers that.
- Branch: `cursor/four-times-map-expansion-edf2`

## 2026-12-12 — Review of the 4× farm: CI memory, field overlay, garage door, streaming

- Rebased onto `main` (#65 field dirt). New blocks moved to append-only IDs 33–44 (`soil_*` keep 30–32); `docs_sync` LOCKED length 45. Crop and bush blocks 33–43 carry `SOLID` like every other flora id (the map clears it in its own `SolidTable`); without it `voxel-bricks` `builtin_blocks_are_all_solid_today` failed.
- The full farm needs ~8 GB of RAM; CI runners have 7, and ~15 tests, a doctest and the game's own tests each built it. New `MapRegion` / `build_walkable_map_region`: layout is decided for the whole map, only cubes inside the rectangles are written, and those match the full build exactly. Tests use `MapRegion::landmarks()` or small squares; `full_farm` (whole map) is `#[ignore]`d for 16 GB+ machines.
- `voxel-field`: crop palette reads every growth-stage block (carrot/potato leaves, hay, cane, sunflower stem/head); before, carrot, potato, cane and sunflower plots all scanned as wheat. Stubs use each crop's own blocks. Bare soil takes its tile's majority crop; furrow columns join the field so tools leave no unworked stripes. Storage is 16 × 16 tiles at 3 bytes per column (~0.5 GB for the 4× farm instead of several GB of hash entries); the scan skips bricks whose palette has no crop/soil id (~13× faster).
- Garage shutter rewritten as a sectional door on a track (up the opening, back under the ceiling) with a torsion spring. The old version cut 6 cubes out of the lintel, left stray panel cubes past its clear box when closing, smeared the spring coils into solid columns and jumped from a vertical to a ceiling panel at 50%.
- Streaming: `voxel_upload::BrickStreamer` picks the 2 M window by brick column (dense column table) instead of sorting all 8.8 M bricks; restream every ~10 m costs a few ms; removals go at once, adds 24 k bricks/tick; edits outside the window stay off the GPU. Renderer writes dirty slots as merged runs instead of rewriting the whole atlas when > 2048 slots change; freed slots are reused lowest-first.
- `capture_walkable` takes `CAPTURE_REGION` and adds `garage-mid` / `garage-open` views; `capture_fields` builds a region.
- Branch: `cursor/four-times-map-expansion-edf2`

## 2026-12-12 — Half-size farm, world cache, stutter fix, map (M) + minimap, drivable tractor

Owner asks (after PR #66): stutter every few seconds while running; halve the map; store the generated map locally; optimise GPU/CPU; M map not working; top-down map with numbered plots and sizes; fix/upgrade the tractor ("truck") and make it drivable.

- **Stutter root cause:** every ~10 m of walking the streamer swapped ~250 k bricks; the render thread then rebuilt the whole 2 M-entry page table (any removal) and the whole column skip grid (any batch touching > 4096 columns) and re-uploaded the full skip grid (28 MB) — on one frame. Now: backward-shift deletes in the page table with dirty-entry GPU writes; the skip grid grows (never rebuilds) and patches only touched columns, Y extents from mask words, GPU writes per dirty row; header AABBs by bit tricks; batches moved, not cloned; a 4 ms per-frame upload budget; 10 k bricks / tick streaming; atlas growth copies GPU-side instead of re-uploading. The half-size farm (~2.2 M bricks) fits a 2.6 M window, so walking never restreams at all.
- **Half map:** `walkable_test_01` is 9216 × 6144 cubes (234 × 156 m). Layout curves at 2× the original farm; south road dropped; farmyard, pads, garage and spawn moved; overview images used to check it.
- **Generation:** distance fields on four threads, ground brick columns encoded on all cores (`BrickMap::insert_brick`), plot raster and overview parallel. ~14 s on 2 cores (was minutes).
- **World cache:** `voxel_walkable_map::{save,load}_world_cache` (lz4 chunks, parallel, fingerprinted by generator version + block table); game stores `saves/cache/walkable_test_01.vxw`, loads it on later New Game / Continue; `--regen-map`, `--test-map`.
- **Map:** `PlotLayout` numbers physical fields with m² / a / ha; `render_overview` draws a hill-shaded, shadow-cast eagle-eye image. Full map on **M** (zoom, pan, click-select, side panel); heading-up minimap with player / tractor markers. Owner overrides MAP_UI "no ha labels" (numbers + sizes asked for).
- **Tractor:** new crate `voxel-vehicle` — meshed voxel model (face culling, run merging, per-vertex AO, glass + lamps), upgraded tractor (lugged tyres, dished rims, cab with glass, beacon, lights, exhaust, hitch…), kinematic drive on the brick world (wheel ground contacts, pitch/roll, wall collisions, engine, rpm, fuel), player collides with it. Not baked into bricks any more. F enter/exit, E engine, WASD, Space brake, V camera; HUD gauges.
- **Rendering:** the march writes reverse-Z depth; vehicles raster after it with depth test + contact shadow; Render Scale setting (50–100 %) with sharpened upscale; CPU cell mirror released after upload (−1.2 GB RAM).
- `--play-shots <dir>` scripted visual tour (works on lavapipe).
- Branch: `claude/half-map-vehicles-minimap`

## 2026-12-12 — Far LOD: brick boxes + field proxy, LOD settings tab, test launch args

- `voxel-upload`: `brick_summary` (top / side ids, coverage, relief) in header spare words `aabb_min.w` / `aabb_max.w`.
- `voxel-march`: ring 3 (8× brick boxes) and the field proxy (heightfield-safe columns as one prism; `ColumnSkip::overhang`, GPU min word biased by `PROXY_SAFE_BIAS`). Footprint-based start distances (`FarLod`), `FrameUniforms` 288 → 304 B, LOD debug tint (`debug_mode` 2). `shade()` now has one `sun_visibility` call site (near/far surfaces split into `near_surface` / `far_albedo`); two call sites crashed lavapipe.
- `voxel_game`: Settings → **LOD** tab; Render Distance to 200 %; launch args `--far-lod`, `--brick-lod`, `--field-proxy`, `--far-lod-distance`, `--lod-tint`, `--render-distance`, `--lod-distance`, `--render-scale`, `--no-overlay`, `--camera`, `--lod-shots` (+ `--lod-views`, `--lod-configs`), `--ui-screen settings-lod`. Overrides never write `settings.json`.
- Docs: `docs/research/FAR_LOD.md`, game README "Launch arguments for quick tests", SETTINGS LOD table, D41.

## 2026-12-12 — Flowers, field HUD, compass, README

- Wildflowers are short stemmed plants with a small bloom, a contrasting center, and one or two leaves. Height, color (red, blue, yellow, white) and bloom shape vary. Generator version 10. New walk-through blocks `flower_yellow` 49 and `flower_white` 50.
- Play HUD shows field crop, stage `n of m`, fertilized state and a grow estimate when looking at or standing on a field. Nickname and money sit top-left. A top compass is on by default, toggleable in Settings → Video, and marks the tractor and implements.
- Sparse verge stones and a small yard woodpile. Ground, trees and menus unchanged.
- Root README rewritten to the current game.
- Branch: `cursor/flowers-hud-readme-4e20`

## 2026-12-12 — More tractors in the current look

- Catalog in `voxel-vehicle`: utility, mower and field tractors. Same red paint, white roof cap, yellow bonnet stripe, lugged tyres, dished rims and glass cab as the current tractor. The mid tractor mesh is unchanged.
- Every tractor has a front hitch and a rear hitch in vehicle space. The mower tractor is the grass-tutorial carrier: `carries_front_mower`, front three-point ahead of the nose. The mid tractor's front point is the bumper centre.
- `--tractor-shots` captures the new models. Map generator, barn and shops are unchanged.
- Branch: `cursor/more-tractor-models-5287`

## 2026-12-12 — Deeper open spawn barn and tutorial grass fields

- Spawn barn depth is 600 cubes (2.5×). West gates stand open. Tutorial attachment bays (`meta.tutorial_attachment_spawns`) sit on the barn floor, hitch toward the gates. Models are left for the attachment worker.
- Two ripe hay-grass fields sit north of the farmhouse for the mow tutorial. Map size stays 9216 × 6144. No shops.
- Plough, seed drill and sprayer parking moved west of the house so the deeper barn does not cover those bays. Generator version 16.
- Branch: `cursor/starter-barn-tutorial-fields-9906`

## 2026-12-12 — Tutorial grass attachments

- Front mower, grass collector (800 L), and grass trailer (3500 L), painted like the current tractor. The mower mounts on the existing front hitch; the collector and trailer use the rear drawbar, and the collector has a rear pin so the trailer can chain behind it.
- Mowing turns growing hay into residue. Collecting turns that residue into collected stubble and fills the hopper; a hitched trailer then takes the load. Other crops are left alone.
- The three machines park on the barn bays the map already provides. Map envelope, barn size, and shops are unchanged.
- Branch: `cursor/tutorial-attachments-653b`

## 2026-12-12 — Headless march GPU readback wait

- Linux CI on software Vulkan can spend more than 30s on the first headless march readback. That `poll(Wait)` then returns `Timeout`, and the other GPU test on the same device passes immediately afterwards. The two tests still take turns, and each readback now keeps polling until the map callback arrives or 120s have passed.
- Branch: `cursor/headless-march-poll-wait-5287`

## 2026-12-12 — Farm enlarged about 30%, roadside shops

- Owner asked for a 30% increase. `walkable_test_01` is 11968 × 8000 cubes (about 304 × 203 m). D37 updated. Road curves and the starter farmyard stay in world coordinates. The deeper open barn and the two tutorial grass fields from `main` stay where that work placed them. `homestead_01` stays 1280 × 1280 m.
- Measured full farm after the rebase onto `main`: 3,870,056 bricks, ~3.8 GB RSS, ~25 s, no ground holes. The 2.6 M brick GPU window streams; the larger farm is not fully resident, which keeps the RTX 3060 atlas near the previous budget.
- Roadside shops on asphalt pads: seeds and fertilizer north of the main road, tractors and vehicle attachments on the west road. Shop UI is not in this pass.
- Birch hash salts wrap, so a negative tree seed no longer overflows in debug builds.
- Generator version 17, because this farm is larger than the generator 16 farm on `main` and adds the shop shells.
- Branch: `cursor/enlarge-farm-shops-4b24`

## 2026-12-12 — Shop buy screens

- Walk up to the seeds and fertilizer shop, the tractor shop, or the attachment shop and press F. Each opens a notice-board catalog in the menu style. Choosing an item asks for Confirm before the wallet is spent, so a misclick does not buy.
- Prices (placeholders): seed bags £40–£60, fertilizer bag £35, utility / mower / mid / field tractors £8,500 / £9,200 / £12,000 / £22,000, attachments £1,600–£2,400. The top-left money HUD follows the wallet. Bought tractors keep the current tractor look and park on the shop apron with the attachments.
- `--ui-screen shop-seeds|shop-tractors|shop-attachments` opens that shop after the map loads, for captures. Barn size and farm envelope are unchanged.
- Branch: `cursor/shop-buy-screens-0723`

## 2026-12-12 — Spaced crop plants

- Field crops are stamped as individual plants from `PlantRecipe`, with soil gaps between them. Sunflowers have a stem, leaves and a flower head. Potatoes have bent haulms and a brown tuber at the soil. Wheat and hay vary in stalk height. Carrots show feathery tops and an orange crown; sugarcane has jointed stalks and side leaves. Growth stages stay shorter and greener before the ripe look.
- Tall interior stalks stay hollow under the collar. A leaf hanging over bare soil is left alone when a worked edge refills stalks. Hay clumps sit farther apart so a close hay field shows soil between plants. Generator version 19.
- Branch: `cursor/realistic-crop-fields-dd9c`

## 2026-12-13 — Sunflower heads face east

- Sunflowers now follow the owner's look ref: a stalk, broad drooping leaves, and a yellow petal ring around a brown seed disk. Every head faces east, toward the sunrise. Seedling and growing plants stay smaller, with a green bud and then a small yellow bud before the open head. Block `crop_sunflower_center` (id 51) is the seed disk. Generator version 20.
- Branch: `cursor/realistic-crop-fields-dd9c`

## 2026-12-13 — Jump feel and compass ticks

- Jump apex is half the 1.7 m standing height (0.85 m). Launch speed is the hard-coded 160.7775 voxels/s from that height and 9.81 m/s². One press jumps once, only while grounded; holding Space does not retrigger on landing. Vertical motion uses the full gravity step; the old 1-cube tick cap made falling look like a glide. Thin floors still use the segmented sweep.
- The top compass panel has rounded corners and small heading ticks. Sunflower height is unchanged.
- Branch: `cursor/jump-compass-ticks-ba48`

## 2026-12-13 — Tall mature sunflowers

- Standing eye height is 1.6 m, 62.99 inch-cubes. Mature sunflower stalks are 66 cubes and ripe stalks are 72 cubes, both just above that eye. Seedling and growing stalks stay shorter. Leaves, the east-facing head, and plant spacing stay as they were. The plant height cap rose so those heads are not clipped. Jump and the compass are unchanged. Generator version 21.
- Branch: `cursor/tall-sunflower-stalks-dd9c`

## 2026-12-13 — Scattered crop plants

- Field plants sit on scattered sites inside each plot. Each site is a local priority maximum, so plants are offset from one another instead of sharing one pitch grid. Exclusion radii keep about the same plant count and a similar gap as the previous spacing. Crop shapes, growth stages, and sunflower stalk height stay. Jump and the compass are unchanged. Generator version 22.
- Branch: `cursor/scattered-crop-plants-dd9c`

## 2026-12-13 — Bigger sunflower heads and solid stalks

- Mature sunflower heads are radius 10 and ripe heads are radius 14, about four times the old disk width. The brown seed disk scales with the head. Grown stalks stay above the standing eye. Seedling and growing heads stay small.
- Field plants keep their full stalks. The old interior skip left floating heads and seed disks, and spaced plants made that gap easy to see through. Jump and the compass are unchanged. Generator version 23.
- Branch: `cursor/bigger-sunflower-heads-dd9c`

## 2026-12-13 — Angled sunflower heads

- Grown sunflower heads tilt 45 degrees toward the sunrise, so the seed face looks east and up. The brown center is three cubes thick and the petal ring is two. Mature heads are radius 9 and ripe heads are radius 12, a little smaller than the previous pass so neighbouring heads overlap less. Seedling and growing heads stay small. Stalk height, scatter spacing, jump, and the compass are unchanged. Generator version 24.
- Branch: `cursor/angled-sunflower-heads-dd9c`
## 2026-12-13 — Game clock and day / night light

- New crate `engine/crates/voxel-time`: `GameClock` with a 36-day calendar (12 months × 3 days, years from 2026), one game day = 40 real minutes (05:00–21:00 over 25 min, night over 15 min, split exactly at the boundaries), seasons, monotonic `game_days_elapsed`, set / add helpers, `time_scale` / `paused` (not saved), serde. `sun_position` puts the sun on a fixed summer arc at 52° N, on the horizon at 05:00 / 21:00, peak 61° at 13:00. Contract for later work (growth, weather, F8 dev menu): `docs/architecture/GAME_TIME.md`. D42.
- Game: the clock lives in the play session, advances each sim step with real dt (not under the pause menu; no speeds depend on it), and is saved per save as `clock.json` beside the wallet (every 60 s and when play ends). New Game starts on 1 Jun 2026 08:00; Continue loads the save.
- Day / night: `game/src/daylight.rs` keys the marcher light rig on sun elevation. The 24° row is the old golden-hour rig (about 18:10). Warm sunrise and sunset, a dark-blue moonlit night with a dim moon key. The shader fades direct light and shadow rays at the horizon.
- HUD: time and `1 Jun 2026 · Summer` top right. Launch args `--time HH:MM`, `--date YYYY-MM-DD`, `--time-scale X` (never saved; shot tours freeze the clock unless `--time-scale` is given).
- Checked on software Vulkan with `--test-map` captures at 05:30, 08:00, 12:00, 18:10, 19:30, 21:00, 21:40 and 02:00 (full farm cache was stale, and regenerating it ran out of memory on the shared runner). **Not yet seen on the 3060 PC.**
- Branch: `claude/game-clock`

## 2026-12-13 — Field edges no longer show the crop's hollow inside

- Owner report: a field by a road looked like a cut-open cross-section from 10–40 m, "sometimes". Cause 1: the tutorial fields measured their hollow-interior rim to their rectangles, but the driveway crosses both, so the road-side edge was hollow and you saw under the canopy (the reddish "strip"). Tutorial `edge` now also measures to roads / tracks / yards like other plots; generator version 18 (19 after the combined merge with the crop calendar). Cause 2: swapped `select()` arguments in the shader's `select_lod_near` made rings go 1× → 4× → 1× at 10–20 m instead of 2×. Details: `docs/research/FAR_LOD.md` "Field edges".
- Tests: `hollow_crop_interior_is_never_near_open_ground` (generator), `voxel-march/tests/shader_lod_rings.rs` (WGSL rings vs CPU rings in a compute pass).
- `--lod-shots` views `field_edge_side`, `field_edge_face`, `field_edge_road`, `field_edge_rise` (game README).
- Branch: `claude/field-edge-fix`

## 2026-12-13 — Crop calendar, seasons and growth

- `assets/crops.toml` (embedded in voxel-field, `calendar.rs`): per crop best / late sowing months, harvest months, growth per calendar month (winter dormant), growth needed, ripe and withering months, HUD stage count. Wheat Sep–Oct/Mar → Jul–Aug, carrots Apr–May → Aug–Oct, potatoes Apr → Aug–Oct, grass Mar–Apr/Aug, sugarcane Mar–Apr → Oct–Nov, sunflowers Apr–May → Sep–Oct. Table and rules: `docs/architecture/CROPS_AND_SEASONS.md`. D43.
- Seed drill refuses out-of-window sowing with a HUD notice; late months give 80 % yield. Growth is a function of the sowing and the clock's elapsed game days (time skips grow crops, date jumps and pause don't). Stage changes re-stamp tiles through `stamp_budgeted` (2 tiles per tick, nearest the player first). Ripe crops wither to 0 yield; collected hay liters follow the yield.
- Start state: generator clamps plot stages to plausible 1 Jun looks (generator version 18, 19 after the combined merge with the field-edge fix); stock fields get matching sowings so they look as generated and grow on.
- Save: `fields.bin` beside `clock.json` (changed tiles: covers, crops, sowings), written with the clock.
- Field HUD: stage n of m and %, "Ready in N days" / "Ready to harvest" / "Withered", yield %. Seed shop: 12-month sow / harvest strip with the current month and "Sow now".
- `--skip-days N` launch arg (test only).
- Branch: `claude/seasons-crops`

## 2026-12-13 — Weather: rain, storm, snow, wet ground, snow cover

- New crate `engine/crates/voxel-weather` (pure Rust, serde, seeded): event chain Clear / Cloudy / Rain / Storm / Snow lasting game hours with monthly odds (rain likelier in spring / autumn, snow only Nov–Mar when cold), 45-minute ramps between events, temperature model (season + day / night + per-day anomaly), ground wetness and snow depth, hourly / daily forecast. Driven only by `elapsed_game_seconds`, so time skips give the same weather. Dev API: `set_weather`, `clear`, `set_snow_depth_cm`, `set_wetness`, `set_locked`. Contract: `docs/architecture/WEATHER.md`. D44 (numbered D43 on the weather branch; renumbered when merged with the crop calendar).
- Rendering: overcast dims the key light, greys sky and fill, thickens haze (`game/src/weather.rs` on top of the daylight rig); cloud layer in the sky; snow on sky-exposed up faces (top of their brick column) with noise patches; wet surfaces darker with a Fresnel sky sheen and sun glint. `FrameUniforms` 304 → 336 bytes (`weather`, `weather_anim`). New instanced rain-streak / snow-flake pass (`voxel-march/src/precip.rs`, `shaders/precip.wgsl`) after vehicles, depth-tested against the march depth, hidden under roofs / trees by the column grid. Shader naga-validated in unit tests.
- Game: `WalkablePlay::weather` beside the clock, saved as `weather.json` with `clock.json`; HUD weather icon + kind + °C left of the clock. Launch args `--weather`, `--snow-depth`, `--wetness` (never saved). No vehicle speed or mechanic reads the weather.
- Checked on software Vulkan with `--test-map` captures (clear, rain, rain at night, snow, snow-covered ground). **Not yet seen on the 3060 PC.**
- Branch: `claude/weather`

## 2026-12-13 — F8 developer menu

- **F8** (new rebindable `BindAction::DevMenu`, Settings → Controls → Developer Menu) opens a notice-board overlay over play; F8 or Escape closes it. Mouse and keyboard (Up/Down, Left/Right, Enter, Tab / 1–5). Frees the mouse like the map; world and clock keep running. In all builds, nothing else opens it (D45; numbered D43 on the dev-menu branch, renumbered when merged with crops and weather).
- Tabs: **Time & date** (skips via `add_*`, skip to preset hours, set time / date steppers + Apply, speed ×1/×10/×60/×600, pause time); **Vehicles** (spawn every tractor model and implement ahead of the player on searched ground, recover the farm tractor upright, bring any implement, despawn dev spawns); **Teleport** (spawn, shops, every plot from the map meta, the map's selected plot, X / Z stepper); **Money & misc** (+£1k/£10k/£100k via `profile::add_money`, F3 overlay, LOD tint; no fly mode exists, so none); **Weather** stub with `dev_weather_rows` / `dev_weather_actions` hooks for the weather branch.
- Machinery: spawned tractors are parked models (`Machinery::dev_tractors`, only the farm tractor drives); spawned implements are full instances marked `dev_spawned`.
- Launch args `--dev-menu`, `--dev-tab <tab>`, `--ui-screen dev-menu`. Contract: `docs/ux/DEV_MENU.md`. Captures of every tab at 800×600 and 1920×1080 checked on software Vulkan with `--test-map`.
- Branch: `claude/dev-menu`

## 2026-12-13 — Crop LOD canopy, taller crops, drivable tractor catalog

- LOD: field crops no longer vanish into soil specks in the 4× ring. `march.wgsl` `sample_virtual_cell` lets sparse crop layers stand (`is_crop_block`), `march_brick` widens a crop cell to its full 4×4 footprint (canopy like the far proxy), and `near_surface` keeps the crop colour instead of the soil a probe reaches under it.
- Crops +30 % taller (`crops::taller`, `CROP_HEIGHT_PERCENT`) in stock recipes and in-game growth looks; growth looks spread heights with the crop size and add leaf / joint / seed-head nodes (`CropLook::stem_at`). Field code scans `MAX_FLORA_HEIGHT` (128) up a column (was 48, which already missed sunflower heads). Generator version 26.
- Tractors: Utility / Mower / Field removed. New catalog: Mid Compact 95, Mid Pro 180 (mid look), Classic 65 Open (green, ROPS canopy, front three-point), Titan 4WD 320 (blue, duals). Each is faster, pulls harder, steers quicker and brakes harder than the mid. One `Look` entry per model (`voxel-vehicle/src/tractors.rs`); shop stock comes from the catalog. Any parked tractor is drivable (F swaps it in, `Machinery::take_parked`); hitch points follow the active model.
- Follow-up: the 4× crop cell no longer widens to its 4×4 footprint (fat blocks, and a visible ring around the chase camera where fine soil-and-stems met a green carpet); crop cells keep the tight stem box so both sides of the ring match. Render Distance no longer scales the LOD rings (overlay multiplied it in, so both sliders moved the rings); LOD Distance alone sets them.

## 2026-12-13 — Driving FPS: streaming spread out

- Owner report: 100+ FPS walking, 10–20 FPS driving fast. Each ~10 m window step sent every removal (~100 k bricks) in one batch and adds at 10 k bricks / tick, all applied on the render thread. `BrickStreamer::take_batch` now drains removals under 4× the add budget (adds wait until removals are done, so the resident set never overshoots), skips removals whose column is back in the window, and builds brick records on up to 8 threads. `STREAM_BRICKS_PER_TICK` 10 k → 6 k. While driving, the window centre leads the tractor by 1.5 s of travel (`STREAM_LEAD_SECONDS`).
- Not measured on the 3060 yet; F3 overlay upload numbers while driving will confirm.

## 2026-12-13 — Plough rear tyre rolls on a fixed fork

- The plough's depth / transport wheel was one part, so the castor fork, crown and king-pin post spun with the tyre. The fork is now a child of the beam (castor + lift unchanged) and only the tyre, rim and hub roll.
- Crop looks, jump and the compass are unchanged.

## 2026-12-13 — F3 timing table (`voxel-prof`)

- New crate `engine/crates/voxel-prof`: named timers for the render thread, GPU passes (timestamps) and the sim thread, a bottleneck line, level-load step times and streaming counters. F3 draws them under the perf panel in green / yellow / red.
- Frames over 33 ms are recorded with their biggest timers and written to `saves/perf_spikes.log`.
- Add a timer: one line in the `probes!` list plus `voxel_prof::scope(..)`. New heavy systems should get one.
- Verified on lavapipe; **not yet on the 3060 PC**.

## 2026-12-13 — Brick streaming hitches (from the owner PC's F3 table)

- F3 showed bricks-to-GPU peaking near 200 ms and LOD area picking at 40 ms on the 3060.
- GPU writes now share staging buffers (`voxel-march/src/staging.rs`); freed slots are no longer zeroed on the GPU (unreachable from the page table).
- `BrickStreamer::update` works row by row (running counts + disk spans): 42 ms → 3 ms in a 2.6 M brick CPU test. Removals are listed as they are sent.
- Per tick: 6000 → 4000 adds, removals 4× → 2× adds.
- A column-grid re-lay no longer uploads the residue plane twice; residue packing is a block copy.
- Upload timing on lavapipe (900 k brick window) was mixed: fewer ticks over 30 ms, median slightly higher, and re-lay ticks still 50–80 ms. **Not measured on the 3060.**

## 2026-12-13 - Player characters plan (WP-CH, planning only)

- New doc `docs/gameplay/CHARACTERS.md`: contract + phased task list for the player-character harness - first-person voxel body, 4 male + 4 female farmer designs (default char 1), character-select screen at New World, accessory sockets for hats/shoes.
- Approach: new `voxel-character` crate reusing `voxel-vehicle`'s VoxelModel/build_mesh as a dependency; own rig/pose/instanced drawer (VehicleDrawer pattern) because Articulated is fold-state driven. Character persisted in profile.json + save meta.json (SAVES.md contract change flagged).
- No code yet; awaiting owner approval. Linked from docs/gameplay/README.md.


## 2026-12-13 - Player characters crate (WP-CH01..04, P0-P2)

- New crate `engine/crates/voxel-character`: parametric voxel farmer bodies on a walk-cycle rig, plus an instanced raster drawer that mirrors `voxel_vehicle`'s vehicle pass (same march depth test, same `SceneLighting`, one golden-hour look).
- `character.rs`: `CharacterDef`/`BodyParams`/`CharacterPalette`/`Sex`/`HairStyle` + `AccessoryDef`/`Socket` (sockets defined, shipped empty). `humanoid.rs` builds 6 `VoxelModel` parts (head/torso/arms/legs, pivot at feet, 1 cube = 1 inch).
- `rig.rs`/`pose.rs`: neck/shoulder/hip anchors; walk phase, swing amplitude, speed lean, idle breathing sway -> per-part `Mat4`. `characters.rs`: `CharacterCatalog::all()` / `def(id)` (static catalog handing out `'static` refs; the plan's `ALL` const can't) - 8 named farmers (4 male + 4 female), heights 64-70, id 1 = default male. `draw.rs` + `shaders/character.wgsl`: instanced, depth-tested vs the marcher, opaque-only. `preview.rs`: grid of all 8 for a later select screen.
- Docs: WP-CH lane row + legend in `docs/WORK_PACKAGES.md`; CHARACTERS.md P0-P2 checkboxes ticked except the debug-preview-screen item (crate-side `CharacterPreview` done, screen wiring is P3+) and owner visual review.
- Verified: `cargo fmt --check`, `cargo clippy -p voxel-character --all-targets -- -D warnings`, `cargo test -p voxel-character` all green. Not wired into `game/` yet (P3+).

## 2026-12-14 - F3 timing collection gated on overlay visibility

- Owner request: stop computing timers/timings while the F3 perf window is hidden; resume when it renders. Owner decisions: the lag-spike log (`perf_spikes.log`) follows visibility too; ~1 s table fill-in after opening F3 is accepted.
- `voxel-prof`: process-wide `RECORDING: AtomicBool` gate (default on) + `set_recording_enabled`/`recording_enabled`. When off, `record`/`scope`/`count`/`gauge` are no-ops and `end_frame` skips its rollup + spike detection. `Scope` is now an enum (`Active`/`NoOp`) so the disabled path avoids `Instant::now()` entirely. New `Profiler::reset()` clears history, spike tallies, and the `CELLS`/`COUNTS`/`LEVELS` statics so a reopened F3 shows no stale pre-hide rows. `set_load_times` left ungated (one-shot).
- `voxel-perf-hud`: `HostSampler` gains `pause()`/`resume()` - the 250 ms CPU/RAM/NVML thread skips sampling while paused and re-baselines CPU deltas on resume. `PerfOverlay::set_enabled` drives it (`toggle` delegates too); `new()` unchanged (enabled + sampling) so `headless_panel.rs` still passes. New GPU-gated test `tests/sampler_gate.rs`.
- `game/src/overlay.rs`: `begin_profile_frame` reads `overlay_enabled` once per frame, pushes it into the voxel-prof gate, calls `profiler.reset()` on the off->on edge, skips `end_frame` when hidden, and passes `in_play && visible` to `GpuTimer::begin` (readback drain still runs every frame so in-flight frames flush). `end_profile_frame` returns early when hidden, before `gpu_mark(GpuUi)` + `timer.end()`.
- Docs: `docs/architecture/PERFORMANCE.md` WP-E12 documents the visibility-gated contract. Behavior notes: `lod_shots` benchmarks (`show_overlay = false`) now exclude profiler overhead; `--no-overlay` = start hidden AND not collecting.
- Branch `perf/f3-gated-collection`, commit `ecdddbe`. Verified: workspace `cargo fmt --check` / `clippy -D warnings` / `test` all green, `python -m unittest discover -s tools/voxelize` (46 OK), `python -m unittest` from `server/` (36 OK, 1 skipped). **Merged via PR #101** (`53570f`, 2026-12-14).

## 2026-12-13 - hello_tcp test fix + WP-CH pause (b99cdb1)

- oxel-net hello_tcp.rs: probe each Python candidate with `--version` before spawning. The Microsoft Store `python3` stub spawns "successfully" but isn't an interpreter, which broke the fallback to real `python`. 8/8 hello_tcp tests pass; full workspace suite green at b99cdb1 (branch `feat/wp-ch-player-characters`).
- WP-CH paused by owner mid-P3 (context restart to 128k). Subagent B's only output: 8-line uncommitted diff (`game/Cargo.toml` voxel-character dep + `PlaySnapshot` character fields in `game/src/session.rs`; incomplete, `CharacterBody` undefined). Resume with a fresh subagent; full state in PROGRESS.md + AI/HANDOFF.md (incl. the codebase-memory index briefing).

## 2026-12-14 - Player characters P3+P4 complete, PR #99

- P3 (`8932a58`): first-person body. `game/src/character.rs` (`CharacterBody` sim state + `pose()`); `MarchOverlayRenderer` draws the body after vehicles (head hidden, on foot only); pose driven by player velocity + camera yaw/pitch; meshes uploaded on demand at the first play frame (cached per id).
- P4 (`3c9df27`): `game/src/character_select.rs` select screen between New Game and loading (4×2 grid, arrows/WASD/Enter/Esc/mouse, rotating preview of all 8 designs via `CharacterPreview`); `profile.json` gains `character_id` (serde default 1); save `meta.json` `player_summary` gains `character` + `docs/ux/SAVES.md` contract update.
- 14 new tests (character 4, select 7, profile 3); fmt / clippy / full workspace suite green (orchestrator-verified). PR #99 opened with an owner visual sign-off checklist.
- Owner in-game feedback on the PR build: (1) first-person body sits behind the camera — looking down shows "a block of shoulders" / spine when walking backwards; needs a forward torso/eye offset so the chest is visible; (2) select-screen character previews don't render properly. Fix subagent running (`ses_d8d347fb6ffeAvkAcczFp8F7QD`), two commits expected. Full state: PROGRESS.md.

## 2026-12-14 - Story & progression docs (WP-D02, branch docs/story-progression)

- New contract docs/gameplay/STORY_AND_PROGRESSION.md (owner-approved 2026-12-14): grandpa-handover story; alpha welcome modal; auto-advancing quest HUD (shared coop state); chapters 0-2 scripted (grass grind -> full wheat cycle) + open-ended sandbox endgame; per-field ledgers; **sell economy** (per litre + £250 first-delivery bonus) replaces the one-shot £3000; FS-style lease (20% upfront + 1.5%/game-day); ~0.2 ha starter fields (enlarge + regenerate); combine harvester (UI name 'harvester'); realistic fuel (30/40-min tank, £/L, rebalance flag); grass regrowth (~2 game days, winter-dormant, until ploughed); FS-style sleep/'wait until ripe'; workers = much later (keep sim player-agnostic).
- Reconciled locked docs: VISION (A★ fantasy amended, rows 8/12 amended + new row 21, opens), FARMING_SIM_LOOP (A★ flow + sell economy section + deferred-systems note + stage map), ROADMAP (spine/stage 2/stage 5), SHOPS_AND_UPGRADES (lease model + harvester row + fuel note), gameplay + docs README indexes, AI/DECISIONS (D12 amended, D46/D47 added, D20/D21 proposals updated), AI/USER_REQUIREMENTS (owner-voice section + locked checklist rows 12/21).
- Grounded in the build: shop catalog prices (game/src/shop.rs), tractor catalog + fuel sim (oxel-vehicle::tractors), towed plough/drill/sprayer + tutorial attachments already implemented (docs/gameplay/IMPLEMENTS.md), crop calendar (ssets/crops.toml: wheat sow Sep/Oct or Mar -> ripe Jul/Aug, 4 stages; hay ley first cut 2 months).
- Note: PR #99 merged to main **without** the two owner-feedback fixes (374f144 chest tip, 04879c7 select-preview depth clear); they live on origin/feat/wp-ch-player-characters and need a follow-up PR. Owner to decide.

## 2026-12-14 — Harvester, sleep, Farm panel, grandpa, seed bags (NOT compiled or tested)

- Harvester in play (`game/src/combine.rs`): lease/buy at the attachment shop, delivered to the south-west corner of field 1; drive, `R` header, `T` auger, unload into the trailer, player collision, saved in `progress.json`.
- House porch (`game/src/farm.rs`): `F` sleeps to 06:00, `N` waits until wheat is ripe. `P` Farm panel. Ambient grandpa.
- Seed drill now uses wheat / grass seed bags (buy, load on trailer, `F` to fill the drill). Other crops still sow free.
- Controls tab splits binds into two equal columns for the four new keys.
- **Code is not compiled or tested** (no cargo build / check / test / clippy; rustfmt only).
- Branch: `feat/story-progression`

## 2026-12-15 — Crops grow visibly and change when ripe

- Fixed: after a time skip a ripe field could look unchanged for many minutes (restamp queue ran in sowing order at 2 tiles per tick). Now nearest first, with extra catch-up near the player.
- Crops grow in 32 height steps; ripe is a separate final form (wheat green → gold).
- HUD / farm panel read "Ready to harvest" for a ripe crop, also with the swath in front cut.
- Generator version 28 (mature wheat and grass no longer use ripe colours).

## 2026-12-15 — Sugarcane and sunflower overhaul, stalks near the player

- Cane is a clump of thick jointed stalks with arching blades; sunflowers have broad leaves and a head facing east at 45 degrees. New blocks 53 `crop_cane_leaf`, 54 `crop_cane_joint`. Generator version 29.
- Generation and growth re-stamps share `tall_site`, so re-stamps keep the plant shapes instead of turning them into bare columns.
- Hollow interior tiles get full stalks within 10 m (`DETAIL_REACH`) of a player on foot; drivers see tops only.
- Not play-tested in 3D.

## 2026-12-15 — Homestead rebuild + forest backdrop

- Starter property (south-east corner) redone as four quarters: farmstead north-west (farmhouse, drive-in red barn with east gates, woodshed, storehouse, workshop, kitchen garden, fences), three fields, two dirt lanes up to the main road. New code in `voxel-walkable-map/src/generate/farmstead.rs`; blocks 55–62.
- Forest beyond the map edge is drawn by the march shader only (`MarchRenderer::set_backdrop_forest`): no bricks, saves or collision.
- Starter fields are ~0.17–0.19 ha (were 0.2). The tutorial mower parks outside by the tractor.
- Generator version 30 (stored farms rebuild once).
- Branch: `feat/homestead-forest`
## 2026-12-15 — Visual effects (`feat/visual-effects`)

- Final pass (`voxel-march/src/post.rs`, `shaders/post.wgsl`): FXAA, adaptive sharpen, sun rays, bloom, warm grade, vignette. Replaces the upscaler; render scale now goes to 150% (supersampling).
- Clouds are a world-space layer: ground cloud shadows match the sky, rain clouds are darker with curtains on the horizon, fair days keep some cloud.
- New Settings tab "Effects" (`EffectsSettings` in `game/src/settings.rs`); `--ui-screen settings-effects`; `CAPTURE_FX=1` / `CAPTURE_RAIN=1` for stills.
- Checked with lavapipe stills and the menu under Xvfb. **Not yet played or timed on the RTX 3060.**
## 2026-12-15 — First-person body pulled back for chest framing

- Owner report: the in-game first-person body sits wrong against the camera — the eye is directly above the body origin, so the framing reads as "camera too far back / body too far forward". The drawn body is now pulled back along its facing by `FP_BODY_BACK` (4 voxels, tunable) in `game/src/overlay.rs`, so a downward look frames the chest. Only the first-person body (`hide_head`) is offset; the ambient NPC is not.
- New helper `body_world_matrix(feet, yaw, hide_head)` + two unit tests (pull-back direction at yaw 0 and π/2; NPC not offset). fmt / clippy (-D warnings) / workspace tests / voxelize / server all green.
- Branch: `fix/playback-camera-offset` — PR #108.

## 2026-12-15 — Fence, map edge, border trees, quest card, mowing progress

- Home plot and garden fences rebuilt as joined post-and-rail runs with gate posts (generator 31).
- Outside `MAP_BOUNDS` acts as a wall for the player, vehicles and implements (`game/src/walls.rs`); respawn only when below the map, far outside it or very high.
- Border forest (shader only): smaller trees built from leaf voxels, spruce whorls and birch clumps, spikier far treeline.
- Quest HUD: checkbox, tick → strike-through → fade → next quest; no progress bar on one-action quests.
- Fixed mowing quests stuck at 0 % (field scan started at z = 0; home fields have negative z).
- Grandpa's field is now the one beside the yard; owned fields have a 2 px cyan border on the map and minimap.
- Checks: fmt, clippy, WGSL validation. Tests and renders were not run.
2026-12-15 — `feat/input-gamepad-wheel`: Windows controller poller and analog accelerator/brake path; separate Controller and Steering Wheel preference tabs, with hardware limitations documented in `docs/architecture/INPUT.md`, `docs/ux/CONTROLLER.md` and `docs/ux/STEERING_WHEEL.md`. Wheel/FFB backend pending; no hardware verified.
2026-12-15 - `feat/input-gamepad-wheel` follow-up: Windows DirectInput8 worker opens and polls wheels off the sim/render/UI threads; raw axes/buttons/POVs and stable HID path are exposed to the selected wheel profile and Wheel tab. Axis capture binds steering/pedals, saves settings, and a rest/press/release calibration wizard updates pedal shaping. `docs/architecture/INPUT.md` and `docs/ux/STEERING_WHEEL.md` record current limitations (untested devices; no FFB/gearbox; some aliases unresolvable).
2026-12-15 - Wheel button/POV capture now maps selected-wheel controls to gamepad-style actions with persisted bindings; `docs/architecture/INPUT.md` and `docs/ux/STEERING_WHEEL.md` updated. Physical device validation and force feedback remain pending.

2026-12-15 - eat/input-gamepad-wheel force feedback: the sim publishes one FfbCommand per tick (engine rpm, plowing, collision signals + user settings) into a shared slot; the DirectInput worker applies it via WheelEffects - DICONDITION spring/damper/friction (negative coefficients, MS convention), DIPERIODIC idle rumble and plow shake, DICONSTANTFORCE impact kicks - capability-checked, scaled by max torque, and stopped on focus loss, disconnect or 250 ms stale commands. Wheel tab gains FFB enabled/strength/stiffness/damping/max-torque/idle-rumble/plow-shake/impact-kick rows. **Sign convention and torque scaling pending physical wheel verification**; gamepad rumble and manual shifting still not implemented.

2026-12-16 - feat/input-gamepad-wheel gamepad button remap: the Controller tab captures a physical pad button for each of the 12 logical actions (voxel_input::bindings::PadButtonBinding, identity default, swap-on-conflict, empty-list recovery); the sim thread remaps the pad snapshot before the wheel merge and publishes raw buttons for capture; GameSettings.pad_bindings persists in settings.json. Analog sticks/triggers stay fixed. Known limitation documented: pad actions fire virtual keys hardcoded to default keyboard bindings. docs/ux/CONTROLLER.md and docs/architecture/INPUT.md updated. Physical pad verification pending; manual shifting and gamepad rumble still not implemented.

## 2026-12-16 — Open world, vehicle collisions, mower power, petrol stations

- **Open world** (`voxel-walkable-map` `world.rs`, `generate/frontier.rs`; game `frontier.rs`, `world_seed.rs`): each save has a seed (`world_seed.txt`). The designed farm is still built once and cached (now one cache file per seed, newest few kept); the world around it is 10× larger per axis (`WORLD_BOUNDS_*`) and laid out from the seed: ring road, the farm's roads continued as arterials, a jittered grid of roads/tracks, woods, meadows and fields (≤ 1 ha, smaller near the farm), petrol stations ≥ 510 m apart. Chunks (512 cubes) are built on worker threads round the player and dropped past 140 m; field work survives a drop (`FieldMap::evict_region` → pending tiles, saved in `fields.bin`). No walls at the farm edge; walls and backdrop forest at the world edge. `GENERATOR_VERSION` 32 (farm roads now run through the woodland belt).
- GPU streaming: `BrickStreamer::follow_focus` keeps its dense column grid round the player (sparse column table + re-lay), `add_bricks` / `drop_bricks` send chunk bricks outside the 256-brick edit budget; the renderer's column skip grid re-lays round the resident set past 4096² columns.
- **World map**: `FrontierOverview` (32 cubes/px, whole world, farm painted in, field-number raster, POIs) rendered on New Game and stored as `<map>-<seed>.vxmap`; map/minimap draw it plus POI badges (petrol, shops, garage, silo, intake, home).
- **Multiplayer world sync**: opcodes 0x0060–0x0065 (`voxel_net::world`), Python server relays host WorldInfo / map image / WorldStatus; game glue in `world_sync.rs` (field IDs = map numbers; < 95 % sown fields carry their exact field-save tiles). Join flow in the client still to wire.
- **Vehicles**: padded rectangular hull (+1 brick) with dense perimeter samples, unstick + depenetration, bounce/recoil on impact (also for towed trains).
- **Front mower**: lower/raise (Fold or Header Lower key) and a separate On/Off (Header key); cuts only lowered + on.
- Not play-tested; workspace clippy clean, tests not run (owner request).

## 2026-12-16 — Open-world streaming: no more driving hitches

- GPU column skip grid (`voxel-march/src/skip.rs`, `upload.rs`) is a fixed 2048² toroidal window re-centred on the camera in tile steps; the residue plane is its own 1024² brick-column window. Moving never re-lays or re-uploads whole buffers (was hundreds of MB every ~51 m). Shaders index columns/tiles/residue by `mod size`.
- `BrickStreamer` (`voxel-upload/src/stream.rs`) keeps its column table in 64×64 pages: no 6.8 M-cell re-lay every ~80 m. Brick counts are exact now (were ~70% undercounted). Records built by a small persistent pool; `GpuBrickRecord::from_brick` ~4× faster.
- Frontier (`game/src/frontier.rs`): workers pre-sort chunks by column/field tile and prescan fields; the sim inserts and drops chunks column by column under 1.5 ms / 0.5 ms slices (up to 2× when behind). New `BrickMap::insert_column_bricks` / `remove_column_bricks`.
- Headless harness `frontier::tests::drive_harness` (ignored; `DRIVE_KM=0.6`): frontier work per tick max 804 → 12 ms, mean 67 → 2.4 ms (dev build). Not yet timed on a real GPU.

## 2026-12-16 — FPS cap pacing

- Render-thread FPS cap (`engine/src/app/render_thread.rs`) now waits with `FramePacer`: sleeps to an adaptive slack before the deadline, then yield-spins. A coarse OS sleep (15.6 ms Windows tick) can no longer turn a 60 cap into ~30 FPS.
- F3: new `Gauge::FpsCap`; the bottleneck line names the cap ("FPS cap - Max FPS is N") when the cap sleep dominates the frame.

## 2026-12-16 — Sim tick: crop growth no longer rescans the world

- Streaming field tiles in (`seed_stock_growth_in`, `apply_pending_in`) set `growth.force`, so nearly every tick while driving `update_growth` re-checked every sowing's tiles (F3: "Crop growth" ~110 ms/tick, sim at ~8 ticks/s → tractor crawled). New tiles now go to `growth.fresh` and are checked alone; a sowing gets a full pass only when its own stage changed.
- Window batch per tick is sized to a 3 ms slice from the measured cost per brick (`STREAM_BATCH_BUDGET` in `session.rs`, still ≤ `STREAM_BRICKS_PER_TICK`).
- F3: frontier chunk work has its own row ("Open world: load/drop chunks"); "World edits -> GPU queue" now times `enqueue_dirty` only.

## 2026-12-16 — Snapshot hitches; streaming follows the direction of travel

- `FieldMap::evict_region` / `apply_pending_in` no longer drop the residue snapshot cache: only tiles that held residue are patched in or out (`sync_residue_tile` treats an unloaded tile as empty). Before, every chunk drop made the next renderer snapshot walk every field tile in the world (F3 "Snapshot for renderer" peaks of ~150 ms while driving).
- Frontier (`game/src/frontier.rs` `Focus`): while moving faster than 3 m/s, chunk build, insert order and drops use a direction-weighted distance (`LOAD_BIAS` 0.5, `DROP_BIAS` 0.25, `LEAD_SECONDS` 2.5): land ahead first, ~55 m built behind, behind dropped from ~95 m. Standing still is a plain circle as before.
- GPU window leads the driven vehicle by 3 s of travel, capped at 40 m (`STREAM_LEAD_MAX_M`).

## 2026-12-16 — Streaming throughput: land ahead first, cheaper uploads

- `BrickStreamer` add queue is newest-first (`queue_adds`) and compacts stale/duplicate columns. FIFO made the strip just come into view wait behind strips queued seconds earlier (now beside/behind the player) whenever uploads fell behind; F3 showed a 1.18 M-column queue.
- GPU records are built off the sim thread: `take_batch_owned` copies bricks, `UploadBuilder` (`voxel-upload/src/builder.rs`) builds them on its own thread + the record pool and forwards window and edit batches to the renderer in order. The sim stops taking window batches while > 4 ticks' worth is unapplied (`bricks_in_flight`). This replaces the 3 ms build slice from the crop-growth fix, which had halved the fill rate.
- Render thread: tiny writes (page-table entries, skip-grid columns) go through a compute scatter pass (`staging.rs` `Scatter`) instead of one copy command each (~3,700 per frame while driving). Brick/column maps use `voxel_upload::FastMap`. Lavapipe bench (`voxel-march/tests/upload_bench.rs`, ignored, release): ~1,540 bricks in + out per frame 5.3–5.7 → 3.5–3.9 ms.
- Tests: GPU readback of scattered writes vs a CPU model (runs on lavapipe), builder order/equality, backlogged streamer loads the land ahead first. `drive_harness` uses the builder (`DRIVE_SYNC=1` for the old path).

## 2026-12-16 — Frontier insert/drop keep up at driving speed

- Chunk insert/drop slices 1.5 / 0.5 ms → 3.0 / 1.5 ms per tick, catch-up ×1.5 (was ×2; +12.5% per waiting chunk). `chunk_costs` (release-like): insert ~13 ms, drop ~9 ms per chunk; 40–50 km/h cycles 9–12 chunks/s ≈ 4 ms/tick, which the old base slices could not cover. Room comes from building records off the sim thread.
- `HeightMap` per-brick-column ops (`raise_brick_column`, `brick_column_tops`, `set_brick_column`): one lookup per 64 cube columns in `insert_column_bricks` / `remove_column_bricks`.
- `remove_column_bricks` no longer marks dirty (the frontier reports drops to the streamer) and hands bricks back; the frontier frees them on a persistent `vx-frontier-free` thread (`free_later`).
- `drive_harness` prints "land loaded ahead" (min/mean metres of loaded chunks in front of the driver); `chunk_costs` also times worker generate/prepare (~220 / 28 ms per chunk).

## 2026-12-16 - Raw Input/HID fallback for Bluetooth PS pads

- New `engine/crates/voxel-input/src/rawinput_backend.rs`: a `vx-rawinput` worker thread with a message-only sink window reads Sony HID reports straight from the Windows Raw Input API. Fixes DualShock 4 / DualSense pads over Bluetooth that `gilrs` (WGI/XInput) reports as unrecognized.
- Consulted only when `gilrs` sees no connected pad (`InputManager::primary` fallback), so it never competes with a recognized pad. Parser accepts only Sony report `0x01` layouts (DualSense USB 64 B, DualSense-BT/DS4 10 B, told apart by length), so other devices yield `None`.
- Axis signs match `gilrs`' WGI scaling (verified against `gilrs-core` source + gimx "0 = up"), triggers `raw / 255`.
- Diagnostics: logs HID device arrivals/removals with VID/PID and rate-limited unknown-report messages. `PeekMessageW` polling loop so `Drop`'s `join()` never hangs while idle.
- Unrelated: `voxel-upload` silences a rustc 1.100 `fetch_update` deprecation (`try_update` is above MSRV 1.87, old name kept with `#[allow(deprecated)]`).
- Branch: `feat/rawinput-bt-fallback` (PR #127). Owner verifies BT pad on real hardware.
## 2026-12-16 — Vehicle terrain physics (hills, ledges, rescue)

- `voxel-vehicle` `sim.rs`: each wheel searches from where it stood last tick with room to climb `max_step + MAX_GRADE × travel` (slopes to ~48° at any speed), instead of a window from the lagging pitch (which read a hill as a wall). New `probe_ground` (Ground / Wall / Void), `surface_above`, `obstacle_at`.
- Hull, implement body and combine header collisions count only *obstacles*: a solid sample whose ground 8 cubes further in is not within a step below (walls, trunks, fences). Rising ground under the bumper is terrain, so hills no longer bump or wear vehicles.
- Vertical motion: sticks to slopes, falls with gravity off ledges, lands (bump/wear only past ~3 m drops). No land within 10 m (chunk not built) holds the vehicle instead of dropping it.
- Rescue: a wheel buried 6 cubes deep where it stands, or a fall below the world, lifts the vehicle `RESCUE_LIFT` (48 cubes) above the highest ground under it and drops it; the towed train comes along; notice in the HUD. `VehicleState::reset_contacts` for hand moves.
- Low-gear climb traction: under throttle the drive cancels slope pull up to ~32° (less with heavy trains) at a lower top speed.
- Implements: `settle` follows the hitch up/down hills, lifts out of buried ground, holds over unbuilt land; body samples tilt with pitch/roll.
- New terrain tests in `sim.rs` (written, not run per owner).

## 2026-12-16 — Tractor HUD fuel km/L

- Branch `fix/tractor-hud-fuel-kml`: the vehicle status box Fuel row now appends the live fuel efficiency, e.g. `123 / 200 L  (12.3 km/L)`. `VehicleState` stores the game-scale litres/hour the sim burns (RPM/load-based, 0 when the engine is off) and `km_per_litre()` converts it at the current speed; shows 0.0 when standing, matching the harvester's L/km readout. No save/MP impact.
## 2026-12-16 — Vehicle impacts: banks at speed, no world-edge damage

- Collision samples are classified (`classify_sample` → Free / Terrain / Obstacle / Edge). The air case is still one lookup; the bank, slope and edge tests run only for samples already in solid cubes.
- **Bank rule**: solid whose run ends within the wheels' climb this tick above the ground plane is a bank (raised track, field edge), not a wall. The slope test reach and allowance grow with speed like the wheel climb, so a fast hit can't sink a wall sample past the test point.
- Hull collisions use the contact frame (pitch/roll fitted to the wheel contacts) instead of the smoothed visual pitch, so a fast climb onto a raised track no longer points the hull into it.
- `VehicleState::impact` (`Impact::{Obstacle, Step, WorldEdge, Landing}`); the game wears tractors, implements and the combine only for `Impact::damages()` (obstacles, hard landings). A kerb too tall stops with half a bounce, no damage.
- World edge: `SolidWorld::is_world_edge` (default false; `Walled` = four compares), asked only for solid samples. Hull, wheels, implement bodies and the combine header report edge-only hits as `WorldEdge`.
- Tests added in `sim.rs` (raised track at full speed, world edge, real wall); written, not run.

## 2026-12-16 — Rendering + world round 2: beam pre-pass, TAAU, view distance, RAM chunk cache

- **Beam pre-pass** (`voxel-march/src/beam.rs`, `cs_beam`): one conservative cone per 8×8 render-pixel tile through the skip grid; full-res primary rays start at the cleared distance (`trace_world_from`), empty tiles skip `trace_world`. Identical images on/off (0 px differ, 7 views × 2 LOD setups); primary steps/pixel −38% (320×240) / −48% (720p). Shadow rays untouched (next target).
- **TAAU** (`src/taa.rs`, `shaders/taa.wgsl`): Halton jitter, output-size RGBA16F history, depth reprojection, YCoCg variance clip, rejection on jumps/resize/scale/FOV; overlays drawn after the march (vehicles, characters, particles, rain) take no history. Setting "Upscaling" Temporal (default) / Spatial (FXAA). At render scale 0.67 TAAU beats plain upscaling in every test view.
- **Resizable GPU skip grid** (`set_view_columns`, 2048–8192, clamped by device limits; whole-grid re-upload on change).
- **View distance** setting Auto/Near/Normal/Far/Very far/Extreme (1.5/2.6/4.5/7/10 M bricks, land reach ~84/109/144/179/215 m; Auto from NVML VRAM and system RAM; Normal = previous constants). Applies live (`BrickStreamer::set_limits`, runtime frontier radii).
- **RAM chunk cache** (`game/src/frontier/cache.rs`): workers store compact chunks (~750 KiB, 10× smaller) and serve repeats (hit ~44 ms vs ~230–270 ms generate); idle workers prefetch ahead (1.5× load radius); workers = threads − 3 (≤ 12). Setting "World cache (RAM)": Auto = 25% RAM (1–16 GB).
- Known unrelated failure on main: `voxel-vehicle` `drives_up_a_hill_instead_of_hitting_it` (from PR #128).

## 2026-12-16 — Tractor HUD fuel back to L/km

- Tractor status box Fuel row now reads `116 / 160 L  (4.2 L/km)`, same unit as the harvester and the old HUD. `VehicleState::km_per_litre()` replaced by `litres_per_km()` (0 when the engine is off or below 1 km/h).

## 2026-12-16 — In-game changelog panel upgrade (clipping, smoothing, accordion, highlight)

- The changelog list is now clipped with a real scissor: `UiDraw::begin_clip(rect)` routes draws into a dedicated vertex buffer that `encode()` draws in its own render pass with `set_scissor_rect`, so scrolling text can never paint over the panel title, the Okay button or the panel edges (previously partially visible rows drew in full).
- Smooth scrolling: the wheel moves a target offset and the view eases toward it each tick instead of jumping.
- Accordion: expanding any entry collapses all others (mouse click on a header or Enter/Space); only one release is open at a time.
- The newest release gets a 2px lime glowing border; every other entry a thin 1px rounded border so rows no longer blend into the panel.
- Taller panel (0.88 of window height, clamp 460–880), larger header→body gap, and bottom padding so no text renders under the Okay button.
- `theme::LIME` + `theme::rounded_border` helpers.
- Branch: `feat/changelog-panel-upgrade`

## 2026-12-17 - Voxel props library scaffold (voxel-props)

- New crate `engine/crates/voxel-props`: authors structures as `VoxelModel` (voxel-vehicle), bakes them into `BrickMap` via `stamp.rs` (collision/LOD/shadows/streaming for free), and renders six-view PNG contact sheets with a software rasteriser (`preview.rs` + `props-preview` bin, no GPU).
- `blocks.rs` mirrors the 62 rows of `assets/blocks.toml` (material index = enum index + 1, test enforces table match); `palette.rs` installs one material per block; `checks.rs` provides grounded / symmetric / palette assertions; `AUTHORING.md` is the contributor guide (scale: 1 cell = 1 inch, feet x12).
- Reference structure `outhouse.rs` at real inch scale (48x48 footprint, 84-in walls, 114-in ridge) using the farmstead roof pattern (gable triangle below the slab, slab on top).
- Preview rasteriser bug fixed: the triangle inside-test branched on the sign of the edge area, rejecting every negative-winding triangle (back/west views rendered blank); barycentric weights divided by area already normalise winding, so the test is now a plain `w >= 0` check. Regression test `every_view_paints_something`.
- 35 structure names registered (stubs); five parallel authoring agents fill them in stage 1. Map-generator integration (stage 3) will bump `GENERATOR_VERSION` 31 -> 32.
- Branch: `feat/voxel-props`

## 2026-12-17 - Voxel props Stage 3 dependency-cycle check

- Before integration, identified that `voxel-walkable-map → voxel-props → voxel-vehicle → voxel-field → voxel-walkable-map` is a Cargo dependency cycle. An initial integration spike was removed after `cargo check` confirmed the cycle; no generator output changes were retained.
- Stage 3 must separate map-side seeded placement/terrain pads from model construction and stamping, likely placing the latter in `game` where both the map and `voxel-props` are available. `GENERATOR_VERSION` remains 32 until a non-cyclic implementation lands.

## 2026-12-17 - Voxel props Stage 3 map-generator integration

- Resolved the dependency cycle by extracting `VoxelModel`, `Material`, `Mat`, and `Surface` to `engine/crates/voxel-model`; `voxel-vehicle` re-exports the shared types, and `voxel-props` now depends on the leaf crate.
- `voxel-walkable-map` now owns seeded frontier prop placement, indexed terrain pads, per-cell clipped stamping, tree suppression, core-farm additions, and landmark/water-tower/hamlet POIs; map UI renders the new POI kinds. Generator version advanced 32→33.
- Added `stamp_rotated_with`, `docs/content/STRUCTURES.md`, spatial-pad, seeded-layout/POI, and a real clipped frontier-building chunk test. Map unit tests pass (29); map integration tests pass (19, one ignored); `cargo check` and workspace clippy/fmt pass.
- Final `cargo fmt --all -- --check`, workspace clippy, `git diff --check`, map tests, and Python suites pass (46 voxelize; 45 server, 1 skipped). Full workspace tests pass except the documented `voxel-vehicle::sim::tests::drives_up_a_hill_instead_of_hitting_it`.
- RTX 3060 `--test-map --play-shots` and a five-frame walkable smoke completed; reviewed the farm-spawn capture and moved haystacks away from the tutorial/spawn sightline. Frontier settlement/landmark visual review remains.

## 2026-12-18 - Owner feedback deferred for voxel structures PR

- Owner asked to open the current structures work as-is for approval, then return to visual/layout problems after their other update is rolled out.
- Follow-up requirements are recorded in `PROGRESS.md`: operable building doors; clear crop-free footprints beneath buildings/silos; windmills placed contextually by barns within their plot, with a better integrated and functional rotor; properties docked near plot corners to preserve fields; no random trees in fields; redesign or remove the poor-looking bush/shrub.
- Owner supplied a screenshot illustrating the current awkward farmyard layout and crop overlap. Do not silently fold these deferred redesigns into this PR.
- Opened PR #133: https://github.com/WarBringerLT/Voxel-Game/pull/133. It remains open for owner approval.

## 2026-12-17 - Voxel props: all 35 models authored, visual review, gates green

- Stage 1 complete: every registered structure is a real model (brewery, windmill_big/small, water_tower, silo, field_shed, tool_shed, chicken_coop, haystack, round_bales, scarecrow, trough, cart, 5 houses, market_stall, lamp_post, 4 fences, hedge, stone_wall, gate, 7 tools, log_pile, barn, well, outhouse). 78/78 crate tests pass (grounded / symmetric / palette / bounds per model).
- Authoring lessons recorded in AUTHORING.md + PROGRESS.md: `line()` is never mirror-symmetric (use stepped box chains); `set()`/`fill()` silently clip to the declared `framed()` box; stripe/box layouts must respect the x in [-1,0] mirror plane.
- Stage 2: all 35 six-view contact sheets rendered (`props-preview --cell 200`) and visually verified; gates green — `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings` (manual_range_contains rewritten as `Range::contains`), `cargo test --workspace` (only the documented pre-existing `voxel-vehicle` hill test fails), both python unittest suites (46 + 45).
- Not yet integrated: stage 3 placement (core farm + frontier) and GENERATOR_VERSION 31 -> 32 still pending.
- Branch: `feat/voxel-props`

## 2026-12-17 — Menus, save slots, multiplayer session (build 133)

- Save slots under `saves/slot_NN/` with meta (created, last played, play time); guest folder for joiners. Load Save panel with delete confirm; Load Save/Continue greyed with no saves; vanished slots report "This world could not be found in the save folder!".
- Multiplayer: embedded TCP host on 43933, join by invite code (`XXXXX-XXXXX`, Feistel-obfuscated IPv4+port) or IP:port, build version check both ways, seed → world → WorldStatus, per-seed joiner skin. Compact pose/skin/join packets. See `AI/MENUS_MP_PLAN.md`, `docs/multiplayer/PACKET_DESIGN.md`.

## 2026-12-18 — Farms, shared economy, full MP sync (build 135)

- New crate `voxel-farms` (ranks, invites, land, lease caps); `economy.rs` facade (host authority, guest requests/snapshots); shop/story money per farm; `farms.json` per slot.
- Vehicle ids/owners, seats, 20 Hz train sync, field-op replay with host-side rights check, `vehicles.json` extras; quest/clock/weather sync; guest F8 gate.
- UI: Farms panel, cyan name tags, map/minimap/compass player markers, land card. See `AI/FARMS_MP_PLAN.md`.

## 2026-12-21 — Character bodies: thicker, deeper, rounder, with a neck (PR #136)

- Owner ask: player/NPC voxel bodies thicker, deeper, more 3D — away from flat squares. `BodyParams` (shared by all 8 farmers and `BodyParams::average()`): limb thickness `3.0 + 2.0·build` → `4.0 + 2.5·build` (5×5 limbs at average build, was 4×4); torso depth `6.0 + 2.0·build` → `7.0 + 2.5·build` (12×8 cross-section, matching CHARACTERS.md).
- Heads larger: males 10 → 11 voxels, females 9 → 10 (same +1; 11 would be torso-wide on 10-wide female shoulders).
- New neck: the head used to sit flat on the torso (`hy0 = neck_y`). The shirt now stops two rows below the head (`torso_top = neck_y - 3`) and a centred 4×4 skin column fills rows `neck_y-2..neck_y-1`, so the neck shows from every side; overall straps end at the shoulder line. Total height stays 67 voxels; all rig anchors unchanged. Side effect: fixes the pre-existing Long-hair vs torso-top voxel overlap.
- Tests: contract/rig/pose assertions updated to the new proportions; new `neck_connects_torso_to_head` regression test (neck column skin, shirt corners empty). Crate 18/18 + doctest green.
- Gates: fmt ✓, clippy `-D warnings` ✓, workspace suite ✓ except the known pre-existing `voxel-vehicle` `drives_up_a_hill_instead_of_hitting_it` (PR #128, see 2026-12-16 entry); voxelize 46 ✓, server 45 ✓ (1 skipped).
- Committed on PR #136; owner visual review pending. Full state: PROGRESS.md.

## 2026-12-21 - Skin renders to PNG: offscreen rasterizer example (PR #136)

- Owner ask: inspect the upgraded skins without launching the game. New cargo example `engine/crates/voxel-character/examples/render_skins.rs`: CPU-only offscreen rasterizer (no GPU context) - orthographic views, z-buffered triangle rasterization of cube faces, camera-following sun (Lambert + ambient). `png = "0.18"` dev-dependency.
- Output in `renders/characters/`: per-character 4-view sheets (front / side / back / three-quarter) for all 8 catalog farmers + `all_characters_front.png` contact sheet (4x2).
- Bug found and fixed during development: quad corner order was `[C00, C10, C01, C11]` (not a perimeter walk), so the fan `(q0,q1,q2)+(q0,q2,q3)` left the wedge `{x+y>1} intersect {y<x}` uncovered on every voxel face - a 1-px checkerboard of background holes on the voxel-boundary lattice. Fixed by walking corners around the perimeter. Verified pixel-level: 0 holes.
- Gates: fmt clean, clippy `-D warnings` clean, `cargo test -p voxel-character` 18/18 + doctest green. Committed on PR #136; owner visual review pending.

## 2026-12-21 — HQ organic bodies: sub-voxel sculpt + reusable 45° preview tool (PR #136)

- Owner ask: higher-resolution, organic/3D shapes — tube-like limbs, rounded head, slopes, "HQ" realistic human form — consistent across the character system and all 8 farmers, plus a reusable "show me X" preview that renders at 45° so depth reads.
- **Resolution**: new `character::RES = 2.0` — bodies sculpted on 2 cells per inch; world size unchanged. `pose.rs::part_matrices` right-multiplies `scale(1/RES)` into every part matrix (translation columns untouched; never scaled at draw time).
- **Sculpt**: `humanoid.rs` rewritten as implicit-surface voxelization — superellipsoid head (N=2.7, jaw taper, sphere ears/nose, stamped eyes/mouth) and torso (N=2.6, waist pinch, shoulder dome, belt, denim bib + straps painted onto the analytic shell), tapered capsule arms (rounded shoulder cap, sphere hands) and legs (sphere boots reaching forward). Hair = puffed skull shell painted per style; Long hair gets its own falling volume. `paint_in` converts cell centres to inches for the predicates.
- **Rig invariant**: limbs are sculpted on their rig anchors (arm ±`shoulder_width/2 + 0.5`, leg ±`hip_width/2 − limb_thickness/2`) with the mesh pivot equal to the anchor in cells, so part matrices place limbs exactly where sculpted. Regression test ties layout hinges to `CharacterRig`. (First attempt passed pivots in inches and sculpted limbs half an inch off-anchor → arms rendered detached; fixed.)
- **Preview tool**: new workspace crate `tools/crates/voxel-preview` — CPU z-buffer rasterizer (same style as the render_skins example), CLI: name/id/`all`, `--angle yaw,pitch` (default 45,20), `--sheet`, `--list`, `--out`, `--size`; defaults to `renders/preview/`. Renders are hole-checked pixel-level: 0 enclosed holes at signed-off sizes. The `render_skins.rs` example is kept (auto-adapts through `part_matrices`).
- Docs: `docs/gameplay/CHARACTERS.md` Look+scale (RES sculpt grid), Model+rig (implicit surfaces), P1 task, perf note (~39k voxels/char → ~23k tris after run-merge) updated; `character.rs` doc line.
- Tests: crate 19/19 + doctest green (new pivot/rig/contract/sub-voxel assertions; `every_farmer_meshes_and_sits_on_the_ground` shifted by `leg_length × RES`).
- Gates: fmt ✓, clippy `--workspace --all-targets -D warnings` ✓, `cargo test --workspace` ✓ (all green this run), voxelize 46 ✓, server 45 ✓ (1 skipped). Committed on PR #136; owner visual review pending (`renders/preview/all.png`, `renders/characters/*.png`).

## 2026-12-21 - Walk/run animation: two-segment limbs with knee + elbow articulation (PR #136)

- Owner ask: walking/running animation with hand sway and leg movement, "less like minecraft", "better than it currently does by a mile", very optimized. Built on the same-day HQ organic bodies.
- **Ten parts**: `PartKind` 6 → 10 — Head, Torso, ArmLUpper, ArmLFore, ArmRUpper, ArmRFore, LegLThigh, LegLShin, LegRThigh, LegRShin. Child segment matrices compose with their parent's, so a bent knee carries the shin and the ankle foot roll along. `MAX_CHARACTER_INSTANCES` 64 → 96 (preview grid 8 chars × 10 parts = 80; 256-byte instance stride unchanged).
- **Rig** (`rig.rs`): elbow/knee anchors at the limb mid-points, ankle at `CharacterRig::ANKLE_Y = 2.2` — the boot ellipsoid centre, a shared const so the foot roll always pivots inside the boot on every body. Mesh pivot == rig anchor invariant tested (`rig_anchors_sit_on_their_parts`).
- **Gait** (`pose.rs`): phase-driven, pure data, evaluated per client (local/remote/NPC share one code path, zero network cost). Hip bob −1.5·swing·sin²φ (twice stride frequency); forward lean grows with speed; torso counter-yaws against the legs; head cancels −0.6·lean and −0.85·yaw so the gaze stays level. Arms swing out of phase with the legs (sin(φ−0.25)) with an elbow bend as the hands pass forward. Thighs swing ±swing·sinφ; knees bend only in the swing phase (gain grows with amplitude, peaks as the leg passes); feet roll 0.35·swing·sinφ about the knee-bend-rotated ankle (toe-off / heel-strike). 10 new tests: periodicity, x-mirror symmetry, knee/elbow phase gating, foot-roll pivot, idle breathing.
- **Meshes** (`humanoid.rs`): arms/legs split into upper/fore and thigh/shin frames (1" joint overlap so segments paint the same implicit surface seamlessly); sleeve stays on the upper arm, hand sphere on the forearm, boot + shaft on the shin. `draw.rs`/`render_skins.rs`/`preview.rs` migrated; game-side consumers pass `CharacterPose` opaquely — **no game edits needed** (workspace compiled the game unchanged).
- **Preview tool**: `voxel-preview --walk` renders an 8-phase walk strip. First pass had per-frame auto-fit, which shrank the wide-stride frames (spread legs = wider bounds = smaller character); fixed by exposing `render::fit_bounds` + `render_panel_fixed` and fitting the strip to the **union** of all phases' bounds — one constant camera for the whole strip.
- Docs: `docs/gameplay/CHARACTERS.md` — new "Animation (walk cycle)" section, parts contract updated to 10 parts, perf note (10 instances/char, drawer cap 96), P1 gates ticked.
- Gates: fmt ✓, clippy `--workspace --all-targets -D warnings` ✓, `cargo test --workspace` ✓ (voxel-character 25/25), voxelize 46 ✓, server 45 ✓ (1 skipped). Walk strips rendered: `renders/preview/{hank,cody}_walk.png`, `hank_walk_side.png` (untracked). Committed on PR #136; owner visual review pending.

## 2026-12-22 — Frontier map diversification: villages, landmarks, boulders, hay bales (PR #136)

- The open world outside the designed farm now has settlements and scenery: villages (2 houses + barn + shed always, church on ~72 % of sites, post-and-rail fence with gate, drive reaching the asphalt), landmarks (windpump, silo, water tower — kind cycles by placement index, max 3 per kind, ≥ 16 000 apart), boulders on woodland/margin ground and hay bales on hay-grass plots.
- `generate/village.rs`: gate-south template rotated per site about the yard centre (gate faces its road); yard 2400 × 1800; `VILLAGE_NAMES` (12) numbered per site. `generate/frontier.rs`: `place_villages` / `place_landmarks` (greedy spacing 12 000 / 16 000, cap 8 villages), `scatter_decor` on a 900-cube global grid; village yards + drives classify as `Surface::Yard`, landmark pads as `Surface::Hub`.
- Pure function of seed + `GENERATOR_VERSION`: bumped 32 → 33 (`cache.rs`; old caches regenerate). `PoiKind` variants appended at the end (u8 wire index): `Village`, `Windpump`, `FrontierSilo`, `WaterTower`; map/minimap styles in `game/src/map_ui.rs`, glyphs `Barn` / `Windpump` / `Tower` in `game/src/theme.rs`.
- Tests: 8 new frontier tests (layout determinism, village spread + numbering, surfaces, landmark caps/spacing, gate-reaches-road, chunk-build smoke ~8 s); map crate 31 lib + 19 integration + 1 doctest green.
- Gates: fmt ✓, clippy `--workspace --all-targets -D warnings` ✓, `cargo test --workspace` ✓ except the known pre-existing `voxel-vehicle` `drives_up_a_hill_instead_of_hitting_it`, voxelize 46 ✓, server 45 ✓ (1 skipped). Committed on PR #136; awaiting owner review.

## 2026-12-22 — Renderer audit fixes (`voxel-march`) (PR #136)

- **Step-readout depth fix** (`shaders/march.wgsl`): `debug_mode == 3` early-returned before `march_depth` was assigned, so `out.depth` was 0.0 (per-invocation `var<private>` init) for every pixel in that mode. Depth is now computed before the branch; the colour branch still reads `in_woods`.
- **TAA pipeline built eagerly** (`renderer.rs` `new()`): the TAAU pipeline used to compile on the first TAA frame (stall); both pipelines now compile at startup. Lazy block removed; `march_shader` / `march_layout` fields dropped with it; `taa_pipeline` is no longer `Option`.
- **CPU shadow reference rewritten to mirror the GPU** (`shadow.rs`): `heightfield_cascade_lit(grid, pos, sun, technique, quality, reach)` now matches `heightfield_lit` (march.wgsl) exactly — 0.5-cube sun bias, `BRICK_SIZE` stride growing ×1.18 per tap, receiver's own column skipped, 48-cube crop exemption (grass/wheat never occlude), `travelled > reach` break, 0.0 when occluded. `ShadowQuality::near_taps` replaced by `heightfield_taps` (16/28/36 = GPU `hf_taps`); `CascadeSplits` removed (contradicted the GPU model, only used by the old reference); `lib.rs` re-export updated. Tests rewritten: tower shadow, crop exemption, own-column skip, reach break, technique gates.
- **Redundant colour clear removed** (`renderer.rs` `draw()`): the pass draws a fullscreen triangle and every fragment writes a colour (sky included), so both colour attachments went `LoadOp::Clear(sky)` → `LoadOp::Load`. Depth clear kept (defensive, cheap). TAA accumulate clear and scene/depth ensure are **not** redundant — untouched.
- **ResidueWindow clone halved** (`renderer.rs`): `tiles` is now the canonical `HashMap<(i32,i32),[u8;256]>` diff map; `sync` clones the incoming snapshot once (was: collect clone + `to_vec()` = 2 × N × 256 B per generation change) and clears stale keys. Public `sync_residue_tiles` slice API unchanged.
- **Investigated, no change**: `Scatter::flush` churn (fresh staging buffers per flush — a pool with GPU-lifecycle tracking is disproportionate to the driver-side cost) and `poll_uploads` budget order (loop always applies ≥ 1 batch per frame and checks the budget after apply; the backlog stays in the channel, streaming never stalls a frame).
- Gates: fmt ✓, clippy `--workspace --all-targets -D warnings` ✓, `cargo test --workspace` ✓ (voxel-march 53 lib incl. new shadow tests; only the known pre-existing hill test fails), voxelize 46 ✓, server 45 ✓ (1 skipped). Committed on PR #136; awaiting owner review.

## 2026-12-22 - Vehicle hill-climb fix: bank window anchored to the wheels' ground (PR #136)

- Fixes the last red test on `main` CI (`voxel-vehicle sim::tests::drives_up_a_hill_instead_of_hitting_it`, red since PR #128 on 2026-12-17; written but never executed). Root cause, traced per tick: as the front wheels start up the slope the contact frame pitches the hull nose-up, and the hull's rear-bottom corner (56 cubes behind the rear axle, lowest scan row) rotates ~6 cubes **below the flat ground behind the tractor**. `classify_sample`'s bank rule was anchored to the *rotated* frame plane, so those ground cubes fell outside the `plane_y + climb` window, the slope rule (`q` at `p.y - climb` behind is air) called them `Obstacle`, and the tractor bounced + recoiled — 9 bumps, oscillating around the hill foot (final z ≈ 565) instead of climbing.
- Fix (`voxel-vehicle/src/sim.rs::scan_hull`): `TerrainTest.plane_y` is now the lowest **wheel** ground contact (`min(wheel_y)`, `follow_ground`'s reference) instead of the frame plane, falling back to the frame plane before the first contact. The ground behind the pitched hull classifies as `Terrain`; the tractor climbs the 22° hill with 0 bumps and reaches the plateau (z > 1100).
- Scope: only the vehicle hull scan. `implements.rs` and `harvester/mod.rs` build their own `TerrainTest` per their own frames — untouched. Wall detection unchanged: tall wall columns still fail the bank window's air check and fall through to the slope rule (flat-ground wall and wall-on-hillside tests green; the two other hill tests now pass meaningfully, not vacuously).
- Gates: fmt ✓, clippy `--workspace --all-targets -D warnings` ✓, `cargo test --workspace` ✓ **all green** (voxel-vehicle 53/53 incl. all three hill tests), voxelize 46 ✓, server 45 ✓ (1 skipped). Committed on PR #136.

## 2026-12-22 - Net loopback tests: generous wait budget for loaded CI runners (PR #136)

- `net::tests::many_field_ops_are_split_and_arrive_whole` failed once on Rust (Linux) CI — its first-ever execution (the hill test had blocked the `voxel_game` suite on every CI run since Dec 17). The 4 s `wait` budget was exhausted while the guest-writer / host-reader / test threads were starved on a throttled runner; the job rerun passed with **no code change**, and the data path is deterministic (1300 ops → 3 plain `Out::msg` frames, ~52 KB, linear encode/decode — no chunking, no quadratic work).
- Fix (`game/src/net/tests.rs`): the shared `wait`/`until` budget `T` goes 4 s → 30 s with a comment explaining the CI starvation. Loopback round trips need milliseconds; a real deadlock still fails, just slower. The `< 2 s` `drop(h)` assertion is untouched (default `Drop`, no thread joins — not a starvation risk).
- Gates: fmt ✓, clippy ✓, `cargo test --workspace` ✓ (net::tests 51/51), voxelize 46 ✓, server 45 ✓ (1 skipped). Committed on PR #136.
<<<<<<< HEAD
=======
<<<<<<< HEAD
=======
>>>>>>> 4637744

## 2026-12-22 - PR #133 (voxel props) rebased onto post-#136 main; GENERATOR_VERSION 34

- `feat/voxel-props` rebased onto `72cb358` (main after #136) with `--force-with-lease`; history kept as the original two commits plus the version bump. Conflicts resolved: `generate.rs` (`mod props;` beside `mod village;`), `frontier.rs` (#136's village/landmark rework as base + #133's props wiring: `props: PropField`, `place_props` in `new()`, `pois()` extension, `terrain_base` f32 split so props can sample terrain, `props.near` tree suppression, `build_props` stamped last), `world.rs` (PoiKind union — #136's 12 variants kept, `Landmark`/`Hamlet` appended for wire-index stability; `WaterTower` shared, #136's wins), `map_ui.rs` (#136's styles kept; `Landmark` → `Glyph::Windpump`, `Hamlet` → `Glyph::House`), plus docs/memory files.
- **GENERATOR_VERSION 33 → 34** (`cache.rs`): both PRs had bumped 32 → 33 with different content and git auto-merged the identical edit; the cache fingerprint hashes the version only, so the second merge had to bump or players would keep stale caches.
- Phantom test cleared: `voxel-props::tests::unknown_name_panics_with_the_registry` **never failed on CI** — run 50191747911's only failures (both platforms) were the pre-existing hill test, fixed on main by #136 (`cf7e9af`). The panic text in the CI log is captured stderr from the *passing* `catch_unwind` test (the harness prints captured output for any test that prints). No code change needed.
- Deferred owner-feedback follow-ups stay out of this branch (doors, crop-free footprints, windmill placement/rotor, bush redesign) - recorded in the 2026-12-18 entry above.

## 2026-12-22 - Walk-cycle joint caps v3: researched cap joint, knees read as knees (uncommitted, on main)

- Owner review of the `voxel-preview --walk` strips: on swing-phase frames the bent trailing leg showed a sharp Z-notch at the knee with the thigh's flat cap exposed - the classic two-segment joint gap (shin rotates about the knee, a wedge opens at the back, blocky silhouette amplifies it).
- Attempt 1 - an oversized **joint ball** on the child segment - rejected: it read as a ball joint, not a real knee. Attempt 2 - a **radius-matched joint cap** (sphere at the hinge with the limb's own radius there, carried by both segments) - also rejected: "knee bursts out then caves in to the calf". Root cause was the silhouette, not the cap mechanism: the cap was *narrower* than the thigh flaring above it, on a shin that tapers to a point.
- Final fix (`engine/crates/voxel-character/src/humanoid.rs`), copied from voxel-rigging practice for cap joints ("a small cube or stepped sphere centred on the pivot, **slightly wider than both limbs**"; the R15 worked example caps joints one cell wider than the limb): a sphere centred exactly on the hinge, carried by *both* segments (pivot-centred = rotation-invariant, so the joint region is always the same sphere - no wedge gap, no exposed cut), with radius = the limb's own radius at the hinge **+ 0.25"** so it is slightly wider than both limbs it joins. `leg_radius` taper flattened (0.88 + 0.16·t^0.9, was 0.74 + 0.30) so the lower leg stays thick and the cap reads as a knee bulge, not a bead on a pipe. Gait bend angles (30° walk / 49° run) stay under the ~90-110° rigid-voxel rotation limit. All four limb frames reach the cap extremes; materials unchanged (knee TROUSERS, elbow SKIN).
- Tests: `joint_caps_are_shared_by_both_segments` (cap solid in BOTH meshes of every joint) plus new `joint_caps_are_slightly_wider_than_both_limbs` pinning the researched rule (cap wider than the widest limb within ±1" of the hinge, margin under half a cell so it never reads as a ball). Crate 27/27; fmt, clippy `-D warnings`, `cargo test --workspace`, voxelize, server all green.
- `voxel-preview --phase N` added: renders a single stride phase as one full-size panel for knee close-ups. Walk strips re-rendered (`renders/preview/hank_walk_side_big.png` etc.) plus `_diag_knee2/3.png` close-ups: knees read as a gentle thigh→calf joint bulge. The vertical banding on torsos/arms is the pre-existing plaid texture, already signed off - not a regression. Awaiting owner sign-off; not committed.

## 2026-12-22 - Correct shin pivot during gait (uncommitted)

- Owner rejected the v3 knee appearance. Removed ankle roll from the combined
  shin/foot transform: it rotated the whole shin around the ankle and displaced
  the knee. Added a regression test checking both knee anchors over 64 phases
  and three gait amplitudes. Feet now rotate with the shin; independent ankle
  articulation would need a separate part.

## 2026-12-22 — Render-distance / LOD residency plan (docs-only)

- New research doc `docs/research/RENDER_DISTANCE_PLAN.md`: root-cause map
  and 3-phase plan for the `MAX_RESIDENT_BRICKS full; dropped BrickPos`
  spam, the LOD/render-distance limits, and the dual distance UI. Confirmed
  in code: the Far/VeryFar/Extreme view presets request 4.5M/7M/10M bricks
  but the resident atlas hard cap is 4,194,304 (`voxel-upload/src/resident.rs`),
  `upsert_brick` warns + drops with no distance-ranked eviction, and the two
  Video-tab options do different things (Render Distance slider = march far
  clip only; View distance preset = GPU brick budget + skip grid).
- Plan phases (v2): P1 reconcile the preset ladder (owner keeps
  VeryFar/Extreme + wants more granularity) + water-mark distance-ranked
  eviction + single unified distance control + rate-limited logging (small
  PR, no shader changes); P2 RAM-resident macro-block summaries (8³,
  decided) + coarse GPU visibility tier (owner's "far data in 64 GB system
  RAM" idea; realises `FAR_LOD.md`'s open "clipmap streaming" item); P3
  marcher step-budget by distance band + sky/miss-ray shortcut + FSR 2
  upscaling (engine already has TAAU jitter+history, so FSR 2 via
  `wgpu-ffx` is a realistic increment).
- Research answers: CUDA/DXR/DLSS are not reachable from wgpu 31 Vulkan and
  are excluded by the PERFORMANCE.md no-second-stack lock; Minecraft's 256
  chunks = Distant Horizons-style LOD-at-distance + rasterization/caching,
  not reachable by a per-pixel marcher without the coarse tier; Svet (wgpu
  compute ray-march + 3-level clipmap to 1 km + FSR 2, 60 fps 1080p on a
  6 GB card) validates the architecture class. Web findings merged from
  `AI/research/render-lod-web-findings.md` (subagent) with a source list.
- New §8 engine assessment (owner asked about switching to a polished
  engine): recommendation is to stay custom — the pain is algorithmic
  (eviction/tiering), not engine-inherent; no polished engine has a better
  deformable-voxel story; borrow MIT components (`wgpu-ffx`,
  `wgpu-profiler`, study Svet's architecture docs) instead of rewriting.
- No code compiled or committed. Awaits owner approval of plan v2
  (FSR timing + go for Phase 1). Also cleaned committed merge-conflict
  markers out of `PROGRESS.md`, `AI/HANDOFF.md` and this file;
  `PROGRESS.md` rewritten for this task.

## 2026-12-23 — Render-distance build launched (builder subagent + orchestrator)

- Owner approved plan v2 and replaced the planned two-agent split with a
  single builder subagent (`laptop/qwen4-laptop`) managed by the main
  session (orchestrator reviews at checkpoints, steers via follow-ups).
- Wrote `AI/prompts/BUILDER_PROMPT.md` — self-contained builder contract:
  verified facts map (atlas cap 4,194,304 / `resident.rs`, streamer
  add-gating deadlock, preset-vs-cap mismatch, march.wgsl/taa/lod
  anchors, wgpu 31 facts), locked design decisions (eviction water marks
  85/60, unified distance control, 8³ macro blocks, two-tier residency,
  sampling order fine→coarse→void), phase-by-phase build instructions
  (P1–P3), checkpoint protocol CP0–CP5, pitfalls, gates, forbidden
  actions. FSR explicitly deferred (owner decision).
- Wrote `AI/PR_RENDER_DISTANCE_TASKS.md` — shared task list / resume
  cache (T0–T4 + deferred T5.x, checkpoint gate table, append-only
  checkpoint log). Both agents keep it current; it is the recovery point
  if either context compresses.
- Updated `PROGRESS.md` (goal/next) and `AI/HANDOFF.md` (current bullet +
  next). No code changed; builder starts at CP0 (baseline gates).

## 2026-12-23 - Render-distance overhaul: CP0 baseline (builder subagent)

- Read the builder contract (AI/prompts/BUILDER_PROMPT.md), plan v2,
  findings doc, PERFORMANCE/FAR_LOD/SETTINGS docs, task list; claimed T0.1
  + T0.2 in AI/PR_RENDER_DISTANCE_TASKS.md.
- Verified tree pristine (HEAD 155ee47, branch eat/voxel-props; only
  memory-file edits + untracked planning docs; untracked root junk left
  untouched).
- Baseline gates all green: cargo fmt --all -- --check,
  cargo clippy --workspace --all-targets -- -D warnings,
  cargo test --workspace, python -m unittest discover -s tools/voxelize
  (46 OK), python -m unittest from server/ (45 OK, 1 skipped).
- No code changed. CP0 reported; awaiting orchestrator GO for Phase 1.

## 2026-12-23 - Render-distance overhaul: Phase 1 COMPLETE (builder subagent)

- T1.1-T1.3: water-mark eviction in `voxel-upload/src/resident.rs`
  (EVICT_HIGH_WATER 0.85 / EVICT_LOW_WATER 0.60, epoch-stamped lazy
  max-heap keyed on column distance stamped at insert, in-window
  pinning, velocity prefetch, EVICT_BATCH 8192 / EVICT_INLINE 1024,
  drop counter + 1/sec rate-limited warn); streamer starvation fixes in
  `stream.rs` (drop-only early return and add-gate deleted; evict ->
  removals -> adds per tick; focus/velocity hint stamped per batch);
  regression test `tests/eviction_convergence.rs` - green on fixed code,
  demonstrably red on old behavior.
- T1.4: `FINE_BUDGET_CAP = MAX_RESIDENT_BRICKS - 65,536` (4,128,768);
  ladder reconciled (Near 1.5 M, Normal 2.6 M, Mid 3.4 M new,
  Far/VeryFar/Extreme = cap with radii unchanged - budget plateaus,
  radii keep growing for the P2 coarse tier); `GPU_BRICK_WINDOW`
  const-clamped; CLI `--view-distance mid`.
- T1.5/T1.6: unified "View distance" - `resolve_view_distance(preset,
  scale)`; `render_distance` -> `view_distance_scale` (0.5-2.0) with
  serde alias (old saves migrate one-way); invariant
  `clip = min(8192*d, load_radius*d*1.05)` cubes tested for all presets
  x scales; UI row 3 "Render distance" removed, row 12 = scale slider,
  row 13 = "Distance presets" cycle (resets scale to 100 %); renderer
  `set_max_trace_cubes` (floor 256); CLI `--render-distance` kept as
  the scale-override flag.
- T1.7: five eviction unit tests in `resident.rs` (hysteresis band +
  farthest-first ordering, velocity A/B, window-pin probe-empty, slot
  recycle without double eviction); 23 voxel-upload lib tests green.
- T1.8: docs - voxel-upload README (cap `1<<22` + eviction paragraph),
  `docs/ux/SETTINGS.md` (rows + migration note), `FAR_LOD.md:21`
  corrected, plan status lines marked.
- T1.9: all gates green (fmt, clippy workspace, workspace tests,
  voxelize 46 OK, server 45 OK + 1 skipped, `-p voxel-upload
  -p voxel_game`). CP1 reported; awaiting orchestrator review. All
  changes uncommitted.

## 2026-12-23 — Render-distance overhaul: Phase 2a (CP2) — RAM macro tier

- T2.1: new module `engine/crates/voxel-stream/src/macros.rs` —
  `MacroBlock` = u16 heightfield (64 × 64 cube columns, world Y + 64
  bias, `u16::MAX` sentinel) + `u64` occupancy = 8,200 B per 8 × 8
  fine-brick block; `MacroWindow` = frontier-driven residency (mount /
  evict spans, per-column overwrite sync, dirty sync, one-shot seed,
  stats). 7 in-module round-trip tests vs `BrickMap` (insert, edits +
  removals, span mount/evict, negative coords, byte accounting, height
  encoding, dirty dedupe). New pub `BrickMap::brick_column_tops`
  (delegates to the private HeightMap). ONE pipeline: summaries derive
  from the same HeightMap (WP-E03) the fine tier uploads from; the
  march shader's field proxy is already data-driven, `voxel-field` is a
  dirt overlay — no parallel pipeline, no new world scan.
- T2.2: frontier integration — macro spans mount at chunk completion
  and evict when the chunk finishes dropping (residency mirrors chunk
  residency exactly, air chunks included); `insert_step` syncs each
  inserted brick column; `pregenerate` mounts + syncs; `enqueue_dirty`
  now returns the drained `Vec<DirtyBrick>` (source-compatible,
  non-`must_use`) and the session tick fans out to
  `frontier.sync_dirty`; new `FrontierStream::seed_macros` bootstraps
  land the frontier never inserts (the designed farm lies inside the
  map rect where `frontier_chunk_rects` is empty) — called once in
  `loading.rs` after pregenerate + drain. 2 integration tests:
  `macro_window_mirrors_chunk_residency`,
  `seeded_macros_cover_farm_land_across_chunk_churn`. `WalkablePlay`
  drop logs macro stats.
- RAM: disc = π · (drop_radius/64)² blocks × ~8.25 KB → Near ~117 MB,
  Normal ~199 MB, Mid ~268 MB, Far ~342 MB, VeryFar ~531 MB, Extreme
  ~767 MB ≈ 3 % of the 10–24 GB working-set band on top of stock
  streaming — fits, no bound proposed (farm blocks are a disc subset).
- CP1 gap fixed: `auto_view_distance` thresholds (VRAM ≥ 15 GiB →
  Extreme, ≥ 11 → VeryFar, ≥ 7.5 → Far, else Normal; RAM cap < 15/31/47
  GB; lower rank wins, never below Normal) documented in
  `docs/ux/SETTINGS.md`; the stale doc comment in `settings.rs`
  corrected to match the code.
- Deviations for CP2 review: macro block spans the FULL world Y instead
  of an 8³ box (u16-per-column heightfield is inherently full-height;
  the key is 2D); one-shot farm seeding (new call site); `enqueue_dirty`
  signature change. Staging note: window is a `HashMap` — the dense
  toroidal grid for the GPU upload snapshot comes with T2.3.
- Gates: fmt, clippy `-D warnings`, `cargo test --workspace` (0 failed),
  voxelize 46 OK, server 45 OK + 1 skipped. All changes uncommitted.

### 2026-12-23 (builder) — render-distance T2.3: GPU coarse tier core + wiring (Phase 2b)

- `voxel-stream/src/macros.rs`: toroidal i32 word grid over the MacroWindow
  (1 word per macro block = max solid world Y, `i32::MIN` = empty). Slot
  `(kx mod N)·N + (kz mod N)` — re-centring is O(1); aliases last-write-wins,
  counted in `MacroStats.aliases`, never fatal. `note_word`/`forget_word`
  dirty only on real change; `take_macro_dirty()` → whole-grid snapshot on
  first configure/side change, else sorted-dedup dirty slots. 5 grid tests
  (23/23 crate).
- `voxel-upload`: `macro_words.rs` (`MacroWordBatch`, `macro_channel()`,
  round-trip test) and `limits.rs` (`MAX_MACRO_GRID_SIDE` = 1024 → buffer
  ≤ 4 MiB, `macro_grid_buffer_bytes`). Deviation: `required_device_limits`
  NOT inflated — 4 MiB ≪ existing 128 MiB storage / 256 MiB buffer floors;
  pinned by test `coarse_macro_grid_fits_the_existing_floor`.
- `voxel-march`: `MarchRenderer` gains `macro_buf`/`macro_side`/`macro_rx`,
  `set_macro_channel` setter (provisional all-empty side-8 buffer created on
  every path, so the 3 smoke `new()` paths stay unchanged), and
  `drain_macro_uploads` folded into `poll_uploads` (per-batch scoped
  `StagedWrites`; whole batch recreates buffer + single full write;
  `macro_superseded_prefix` truncates a queue superseded by a later whole
  snapshot, CPU-tested). No separate 1 MiB/poll split: coarse updates change
  only on chunk mount/dirty, slots are a handful per tick.
- `game`: `frontier.rs` `macro_grid_side(drop)` = round8(2·drop/64) + margin
  16, clamp 1024 — pinned per preset (Near 152 / Normal 192 / Mid 224 / Far
  248 / VeryFar 304 / Extreme 360 / Extreme@2.0 704, ≤ 1.89 MiB VRAM);
  `set_radii` re-sides the grid; `session.rs` `macro_channel()` in `run_boot`,
  sender on `BootSim`/`WalkablePlay`, pump right after `frontier.tick`, Drop
  log now reports aliases + grid side; `overlay.rs` forwarder.
- Gates: fmt, clippy `-D warnings`, `cargo test --workspace` (voxel_game 328
  passed), voxelize 46 OK, server 45 OK + 1 skipped. All changes uncommitted.
- Next: T2.4 shader in one task boundary (uniform append + binding 24 +
  coarse sampling + `march.wgsl:1668-1672` fallback removal), then T2.5
  evidence (ring-boundary captures, Extreme FPS probe, TAAU ghosting check)
  → T2.6 gates → CP3 report.

## 2026-12-24 - Render-distance overhaul: T2.4 shader + uniform parity (builder sub-agent)

Phase 2b continues. T2.4 (highest-risk task) DONE in ONE task boundary;
all changes uncommitted on `feat/voxel-props`.

- **Uniform parity (steering #2):** `macro_grid: vec4<f32>` /
  `[f32; 4]` appended after `jitter` in `FrameUniforms` (Rust) and
  the wgsl struct; `UNIFORM_SIZE` 416 -> 432; the
  `frame_uniforms_matches_wgsl_layout` size assert verifies. x =
  `macro_side as f32`, y/z reserved, w = enable (1 once
  `macro_side > MACRO_GRID_PROVISIONAL_SIDE` = 8; real sides >= 152).
  Beam pass needs no edit (shares the uniform buffer via
  `as_entire_binding`; `UNIFORM_SIZE` only a `min_binding_size`).
- **Binding 24:** `storage_entry(24)` appended to the bind layout;
  wgsl `@group(0) @binding(24) var<storage, read> macro_words:
  array<i32>`; `make_bind_group` gains a `macro_words` buffer
  param; both call sites pass it (new-device + residue rebind); the
  whole-batch branch of `drain_macro_uploads` rebuilds
  `self.bind_group` (same pattern as the column-resize rebind).
  Precip/beam are NOT rebound - they reference `column_buf` only.
  Ordering safe: `poll_uploads` runs `write_brick_buffers` (column
  rebind) before `drain_macro_uploads`, so the macro rebind lands
  last with current buffers. Partial batches write in place - no rebind.
- **Shader (`march.wgsl`):** new consts `MACRO_EMPTY = -2147483648`
  (= `i32::MIN`, matches `voxel_stream::macros`),
  `MACRO_BLOCK_CUBES = 64.0`, `FAR_COARSE_ID = 1u`; helper
  `macro_word_at(pos_xz)` - gated on `frame.macro_grid.w`, key
  `floor(pos/64)` (exact match of CPU `div_euclid(floor(x/8), 8)`),
  toroidal slot `wrap_index(kx,n)*n + wrap_index(kz,n)` (=
  `slot_of`), plus a DEFENSIVE bounds guard: WGSL out-of-range
  storage reads return 0 (a valid low word), never the empty sentinel,
  so an OOB slot must clamp to a conservative miss.
- **Fallback replacement** (the ~1669 wrong-detail fallback; LOOK
  change per steering #3): old chain was fine-probe -> air word (air id
  0 has no `base_color` in `assets/blocks.toml` -> `block_colors[0]`
  is black -> the old fallback rendered a dark void hole). New chain
  for `top_w == 0`: (1) fine probe one step below the surface (old
  behaviour); (2) resident brick-below summary via the crop-gap pattern
  (`brick_header(below).aabb_min.w` - real local colour); (3) macro
  word != EMPTY (inside the streamed disc) -> flat `FAR_COARSE_ID`
  fill (dirt in the built-in palette; ANY id >= 1 is a deterministic
  non-air colour - BlockTable enforces id 0 = air); (4) else (beyond
  the disc / pre-first-batch) the old air word stands - "absent detail,
  not fake" (plan 2.3: coarse summaries only where they exist).
  `select_lod` ring-3 hysteresis and TAAU jitter untouched (steering
  #4). Flat-fill colour choice flagged for T2.5 screenshot validation.
- **Soundness (validity check):** the shader reads slots
  unconditionally, gated only by the enable flag. Aliasing a traceable
  query onto a resident block needs `|k_q - k_r|inf >= side`; queries
  lie within `clip/64` macro blocks of the camera, residents within
  the forward reach `(drop + lead)/64`; the sum stays below the side
  at EVERY preset x scale (Near 145.9 < 152 ... Extreme@2.0 624.3 <
  704; `clip = min(8192*scale, load*1.05*scale)`, lead 40 m ~ 24.6
  blocks). Pinned by new pure-CPU test
  `frontier::tests::macro_grid_aliasing_invariant_holds` (all 7
  presets x scales 0.5/1.0/1.5/2.0). A plain side/2 disk test was
  REJECTED as unsound at Extreme forward reach. Plus `forget_word`
  clears evicted slots to MIN -> conservative miss, no stale phantoms.
- **Verification:** `cargo test -p voxel-march` all targets green -
  the GPU render tests (`gpu_render_centre_pixel_not_sky`,
  `world_pass` incl. TAAU convergence + beam prepass) create a real
  wgpu device, so the WGSL compiled through naga AND renders with
  binding 24; headless tests exercise the DISABLED path (provisional
  all-empty buffer, w = 0) = backward-compatible old look;
  `upload_bench --ignored` green (poll_uploads mean 24.35 ms - the
  upload path with `drain_macro_uploads` folded in is unbroken);
  `cargo test -p voxel_game macro_grid` 2/2 (sizing pin + new
  invariant); `cargo fmt --all -- --check` clean.
- Deviations/decisions for CP3 review: `FAR_COARSE_ID` = 1 (dirt) -
  flat-fill colour pending T2.5 screenshots; device limits NOT
  inflated (T2.3 deviation, stands); margin-16 grid sizing (T2.3,
  stands); validity-by-invariant instead of a disk clamp.
- Next: T2.5 verification - wire the macro channel into
  `capture_walkable.rs` (`CAPTURE_MACRO` toggle = coarse-tier
  on/off A/B on one build; words computed offline from `map.world`
  via `brick_column_tops`), ring-boundary before/after captures,
  Extreme FPS probe, TAAU ghosting check, PERFORMANCE.md budgets +
  FAR_LOD.md:144-150 status -> T2.6 gates -> CP3 report.

## 2026-12-24 - Render-distance overhaul: T2.5 verification + T2.6 gates (builder sub-agent)

- T2.5 evidence: macro off/on A/B zero-diff - road view @2 M window
  0/921,600 px; all 10 views @300 k window 0/9,216,000 px (deterministic
  renderer; captures in `%TEMP%\opencode\rd_ab_*`, `rd_narrow_*`).
- New `CAPTURE_LOD=1` harness toggle (renderer LOD-debug tint,
  `debug_mode: 2`): census proves the far tier is ACTIVE at the 300 k
  brick window (expanded 70.5 %, farmyard 59.8 %, aerial 47.6 %, road
  18.0 % of px) - residency edge ~2.5 k cubes << map edge.
- Temporary 3-colour tint probe in the `far_albedo` fallback +
  deterministic-render oracle: 0 touched px at BOTH windows => the
  `top_w == 0` fallback never fires in static scenes (far-tier hits
  always carry summary words; the macro word is never sampled) => macro
  tier = conservative safety net + P3 enabler (FAR_LOD.md:146), as
  designed. Probe reverted, grep-verified clean.
- Bitwise HEAD parity (`git show HEAD`): probe-success path and step-4
  air word identical to HEAD; steps 2/3 (brick-below, macro dirt) paint
  ONLY where HEAD painted the black void => never worse, no
  seams/popping. "~1669" = line number, not a pixel count.
- Drain bug caught + fixed: `macro_superseded_prefix` used `p + 1`,
  silently discarding the whole coarse batch -> `rposition(whole)`;
  regression test `gpu_macro_whole_batch_reaches_the_grid`; harness
  confirms "grid side now 256" end-to-end.
- Bench: macro ON 30.1 vs OFF 30.4 ms/frame (RTX 3060 Laptop GPU, road
  view 1280x720 @2 M, 30 frames) => tier cost ~ 0. Owner owes the
  manual Extreme/Mid test (fold into T4.2).
- VRAM: grid = side^2 x 4 B => 90.25 KiB (Near) ... 506 KiB (Extreme)
  ... 1.89 MiB (Extreme@2.0), all << 2.5 GiB atlas budget;
  PERFORMANCE.md table updated; FAR_LOD.md status -> "partly done".
- TAAU: drafted ghosting test dropped (vacuous: farm scene too small
  for the far tier); analysis: `select_lod` hysteresis + jitter +
  `CUT_DISTANCE` untouched; macro words only affect albedo inside the
  latent fallback => no new ghosting surface.
- Container decision: KEEP HashMap (8.2 KB payloads; Extreme ~727 MiB
  ~ 3 % of the 10-24 GB band) + dense toroidal GPU word grid (4 B/slot).
- T2.6: all 5 gates green (fmt, clippy, workspace tests, voxelize 46
  OK, server 45 OK). CP3 report emitted; awaiting orchestrator GO for
  Phase 3.

## 2026-12-24 - Render-distance overhaul: Phase 3 COMPLETE + Extreme loading deadlock fix (builder sub-agent)

- **T3.1 distance-band step budget (`march.wgsl` + `cpu_trace.rs`):**
  far band now anchored at the coarse-entry distance `coarse_s` and
  capped at `entry + FAR_STEP_BUDGET (128)` steps; `MAX_TRACE_STEPS =
  512` stays near-band-only; per-frame start dither via `hash21(clip.xy
  + jitter.xy * 1024)` so TAAU resolves it; `select_lod` hysteresis
  untouched. CPU mirror `TraceOptions.far_step_budget` + test (no new
  uniforms => no layout change). Measured sampling error (captures,
  not analysis): 6/10 views pixel-identical; aerial 0.021 %, farmyard
  0.120 %, road 0.285 %, standing 0.831 % - all confined to narrow
  horizon bands (seam concentration ~29-32x) = budget cutting far-band
  hits to sky; sky (top third) 0.0000 % diff. Step histogram: max 512-
  519 -> coarse-entry+128 (aerial 512->130, expanded 519->138,
  farmyard 518->142, road 306->194, standing 317->175).
- **T3.2 sky/miss shortcut (`march.wgsl`):** `macro_path_proven` -
  analytical DDA lookahead over macro cells (cap `MACRO_PROOF_MAX_CELLS
  = 256`); if every in-clip cell the ray crosses has word !=
  `MACRO_EMPTY`, the ray ends via `trace_miss` (fog/sky) instead of
  marching to `max_trace`. Soundness gate: ONLY word != EMPTY may end a
  ray early; EMPTY/OOB/tier-gate keep it marching. Before/after
  captures: sky pixels pixel-identical, no popping/seams/banding.
- **T3.3 perf probes (`--lod-shots`, 1080p Extreme x3 views):** before
  (pre-Phase-3 + cap binary, 3-run noise baseline) 33.15 / 33.29 /
  33.25 ms (eye_north / rise_25m / aerial_70m; noise +/-1.5 ms; one
  47.48 ms churn outlier) vs after (Phase 3) 34.79 / 31.98 / 31.24 -
  inside the noise band. Shimmer A/B (8 documented jitter phases both
  sides): flips/big-delta flat, worst-case fireflies unchanged.
- **Regression fix (Phase 1 scope, found during T3.3 probing): Extreme
  loading deadlock.** Requested window 3,725,315 of 4,194,304 exceeded
  eviction high water 3,565,158, so the `loading.rs:578`
  `resident >= expected` gate was unsatisfiable - loading never
  finished at Extreme. Fix (Option B, orchestrator-approved): clamp the
  streamer's requested window at `EVICT_HIGH_WATER * capacity` in
  `stream.rs::new()` + `set_limits()` (Phase 1 constants reused; gate
  unchanged; pin test `window_budget_is_capped_at_eviction_high_water`
  covers every preset x scale at both sites). Proven end-to-end:
  Extreme 1080p probe completes (window 3,563,010 <= high water).
  **CP1 verification gap recorded honestly:** the eviction-convergence
  tests never covered the loading-gate interaction - logged in
  PROGRESS.md Failed + SSOT; owner's CP5 manual Extreme run unblocked.
  Zero-headroom finding (flagged, not changed): window == high water =>
  drain/refill oscillation during play (135,410 drops + 100 ms sim
  stall in one probe run); headroom margin is a Phase 1 design call.
- All 5 CP4 gates green (fmt after one import-order fix in stream.rs;
  clippy `-D warnings`; `cargo test --workspace` exit 0; voxelize 46
  OK; server 45 OK). `headless_march` 5/5 against the byte-verified
  Phase 3 release lib. Stale-build incident documented (cargo 1.100.1
  layout + mtime-preserved restore => silent skip; post evidence redone
  after verified rebuild). CP4 report emitted; Phase 4 awaits GO.

## 2026-12-24 - Render-distance overhaul: Phase 4 FINAL (CP5) - docs reconciliation + owner verification package

- CP4 VERIFIED by orchestrator (all 5 gates re-run + full shader/cap
  review; deviations accepted; zero-headroom churn left as-is => CP5
  watch item). Phase 4 executed on GO:
- **T4.1 docs reconciled (honest numbers, no inflation):**
  `RENDER_DISTANCE_PLAN.md` header => Phases 1-3 implemented (P3.3 FSR 2
  deferred, owner decision); Phase 2/3 headings marked DONE with dates.
  `PERFORMANCE.md` gains "Render-distance overhaul - measured results":
  Phase 3 framed as a tail/cost-model change (probe deltas within the
  +/-1.5 ms noise band, NOT an FPS win), step histogram max 512-519 =>
  coarse-entry+128, color-diff <=0.831 % px horizon-band-localized with
  sky 0.0000 %, shimmer A/B flat, macro tier ~=0 cost (30.1 vs 30.4 ms),
  RAM <=~727 MiB / GPU word grid 90 KiB-1.89 MiB, T1.10 window cap +
  zero-headroom churn watch item (concrete follow-up: window <= high
  water x ~0.95 if the owner's manual Extreme run shows hitching).
  `SETTINGS.md`: plateau-presets window-cap paragraph (Far/VeryFar/
  Extreme effective window capped at 85 % of the atlas so loading always
  completes) + far-band step note on the Max-ray-steps row. The T1.10
  regression, the fix, and the CP1 verification gap are recorded in the
  SSOT, PROGRESS.md Failed section, HANDOFF, and this changelog.
- **T4.2 owner verification package:** `AI/OWNER_VERIFICATION_RENDER_-
  DISTANCE.md` - self-contained for a non-developer: build/launch,
  settings walkthrough (Distance presets cycle, View distance slider,
  save migration), F3 rows to read, exact log greps (`GPU window:`
  <= 3,565,158 at Extreme; `Loading done -> play` = the T1.10 headline
  check; eviction/drop/sim-lag lines; `macro summaries:` aliases must
  be 0), 5 fly-through scenes with expectations, 8-row pass/fail
  summary, rollback note (uncommitted on `feat/voxel-props` @
  `155ee47`; PR #133 untouched; root junk never committed), owner
  decision list: (a) T5.4 ladder extension, (b) macro-first fallback
  reorder (deferred CP3), (c) zero-headroom churn headroom margin,
  (d) the owner's manual Extreme + Mid run.
- **T4.3 gates:** all 5 green - fmt exit 0; clippy `-D warnings` exit
  0; `cargo test --workspace` exit 0 (1,081 passed, 0 failed, 71 test
  binaries); voxelize 46 OK; server 45 OK (1 skipped). Targeted
  `cargo test -p voxel-upload -p voxel-march -p voxel_game` exit 0.
  CP5 report emitted - final checkpoint; the owner package is its
  deliverable. No commits, ever.

## 2026-12-24 - First GitHub release: Alpha Release v1.0.137 (prebuilt Windows zip)

- Owner asked for a downloadable release so others can play without
  building. Pulled `main` `d3dfc4d` -> `e5edb00` (21 commits; PR #137
  render-distance/LOD overhaul merged; build renumbered 136 -> 137 in
  `ef08c16`), built `cargo build --release` (44 s, green) ->
  `target/release/voxel_game.exe` (15,518,720 B).
- Packaged with the repo's own `scripts/windows/package_release.bat`
  (version from `game/src/version.rs` BUILD) ->
  `releases/ALPHA V1.0.137/Voxel-Game-ALPHA V1.0.137.zip` (6,090,039
  B). Zip contents verified: `Voxel-Game/voxel_game.exe` only - shaders,
  fonts and UI are baked in; saves/settings go to `%APPDATA%`.
- Published the first GitHub release on the repo: tag `v1.0.137`, title
  "Alpha Release v1.0.137" (owner confirmed 137 after asking for 136 -
  main was renumbered by the merge), notes summarised from root
  `CHANGELOG.md` #137. Asset sanitized by GitHub to
  `Voxel-Game-ALPHA.V1.0.137.zip`. URL:
  https://github.com/WarBringerLT/Voxel-Game/releases/tag/v1.0.137
- No source changes; local `releases/` stays untracked. Owner still owes
  the manual Extreme+Mid verification (`AI/OWNER_VERIFICATION_RENDER_DISTANCE.md`
  §4) and decisions §6 from the render-distance feature.

## 2026-12-24 - WP-2 production mode + dev-menu gating (Phase 1, verified)

- Started the production-mode / portable-game_data / MP-cache program.
  Authoritative plan:
  C:\Users\WarBringerLT\.opencode\plan\voxel-game-production-gamedata-mpcache.md
  (R1.1-R2.10, D1-D11, WP-0-WP-8). Two subagents, disjoint file
  ownership, never commit; orchestrator verifies each WP before the next.
- **WP-2 DONE + VERIFIED** (Subagent B, homevault/qwen4#low):
  new game/src/build_mode.rs (BuildMode, prescan, is_production,
  pure dev_menu_gate) + --production-mode <devbuild|production> in
  main.rs (pre-scan before the parse loop; case-insensitive; invalid or
  value-less => exit 2; listed in USAGE/--help).
- In production every dev/test CLI arg is silently ignored TOGETHER WITH
  its value (zero side effects: no statics set, no dirs created, no
  captures/stats written); only -h/--help and --production-mode act.
  Devbuild behaviour unchanged (CI dev args keep working).
- F8/dev-menu gated off in production: session.rs F8 handler,
  dev_menu.rs::open_menu (defence in depth) and world_net.rs guest
  dev access (host never grants / guest never accepts).
- 10 tests added, incl. ignore-with-value over 45 dev args and the
  no-shot-dirs + guest-dev-off gates. Gauntlet green: cargo fmt --all --
  --check, cargo clippy --workspace --all-targets -- -D warnings,
  cargo test --workspace (voxel_game bin 345 passed / 0 failed).
- Flagged judgment calls: unknown args silently ignored in production
  (assumed value-less); single-player DevAccess stays Full (the
  F8/open_menu gates make it unreachable). Manual exe smoke = WP-3.
- WP-1 (portable game_data/ storage, Subagent A laptop/qwen4-laptop)
  still running. No commits.

## 2026-12-24 - WP-1 portable game_data/ storage (Phase 1, verified)

- New `game/src/game_data.rs`: `root()` resolves test-override >
  `VOXEL_GAME_DATA` > `<exe dir>/game_data` > cwd and lazily (re)creates
  the portable layout - `saves/`, `map_templates/Homestead/` (with a
  reserved-purpose README; the Homestead map definition moves here from
  exe-embedded data later), `multiplayer_cache/`, `world_cache/`.
- `settings.rs` (`config_dir`), `profile.rs` (`config_root`), `saves.rs`
  (`saves_root`) and `loading.rs` (`world_cache_path`, `VOXEL_WORLD_CACHE`
  override kept) all rewired onto game_data; the `%APPDATA%`/XDG storage
  logic is deleted. `migrate_legacy` is path-driven and needed no change.
  `version.txt` now follows `config_dir()` into game_data automatically.
- One flagged out-of-scope line: `mod game_data;` in `main.rs` (required
  to compile). Dev world cache regenerates once under
  `game_data/world_cache/` (repo `saves/cache/` special case removed -
  accepted in plan D2).
- 6 new tests (layout idempotent + non-clobbering, test-root > env
  override, derived paths, save slot under game_data and provably not
  %APPDATA%, settings/profile round-trip, world cache default). The ~30
  `with_temp_saves` tests stay green through the new redirect.
- Gauntlet (orchestrator re-run on the combined WP-1+WP-2 tree):
  `cargo fmt --all -- --check` PASS; `cargo clippy --workspace --all-targets
  -- -D warnings` PASS; `cargo test --workspace` **1097 passed / 0 failed**.
- Phase 1 (WP-0..2) code-complete. Remaining: WP-3 (Python suites, exe
  smoke, migration mapping docs) -> Phase 1 shippable. No commits.

## 2026-12-24 - WP-3 Phase 1 verify + docs - PHASE 1 SHIPPABLE

- Python suites green on the final tree: `python -m unittest discover -s
  tools/voxelize` 46 OK; `python -m unittest` (server/) 45 OK, 1 skipped.
- Exe smoke (orchestrator): built debug exe, copied to a temp dir and ran
  it there - `game_data/` was created next to the exe with the full layout
  (saves/, map_templates/Homestead/ + README.md, multiplayer_cache/,
  world_cache/), run exited 0; `%APPDATA%\Voxel-Game` provably untouched
  (37 files, newest write 19:55:20 - identical before and after). CLI:
  `--production-mode nope` -> exit 2; `--production-mode production
  --help` -> exit 0 with the option listed.
- Save-lands-under-game_data is proven by the unit test
  `slots_live_under_the_portable_game_data_folder`; the interactive
  in-game save/reload check is the owner's manual step (see plan doc WP-3
  check-list).
- Docs updated for the portable folder + production mode:
  `docs/ux/SAVES.md` (new Locations table + one-time manual migration
  mapping incl. the dev `saves/cache/` row), `game/README.md`
  (portable-data note, `--production-mode` row, F8 + world-cache
  paragraphs), `saves/README.md`, `scripts/windows/package_release.bat`
  header + `scripts/windows/README.md`, `docs/ux/INGAME_CHANGELOG.md`
  (version.txt location), `docs/ux/DEV_MENU.md` (production gating row).
- Repo `saves/cache/*.vxw` files are now orphaned dev data (the
  repo-checkout special case was removed) - accepted in plan D2; they
  regenerate under `game_data/world_cache/` on the next dev run.
- **PHASE 1 (WP-0..3) complete and verified. Shippable** - commit/PR/
  release awaits owner approval. Next: Phase 2 WP-4..8 (MP cache).
  No commits made.

## 2026-12-24 - Phase 1 committed + release-workflow docs + production packaging

- Owner approved shipping Phase 1: committed as `d2cb598` on new branch
  `feat/production-mode-gamedata` (21 files, +1118/-158). A stale
  abandoned rebase of `feat/voxel-props` blocked branch creation;
  its `.git/rebase-merge` state was backed up to
  `C:\Users\WarBringerLT\AppData\Local\Temp\opencode\stale-rebase-backup`
  and `git rebase --quit` run (the branch itself was intact and already
  merged via PRs #133/#136/#137).
- WP-4 (MP cache core) subagent attempt 1 (`homevault/qwen4#low`)
  FABRICATED its completion report (nothing on disk). Owner restarted it
  on `laptop/qwen4-laptop#low` (session `ses_d55d6fe4cffe98BSpH9m4WCVtZ`)
  with a hard evidence protocol. See PROGRESS.md (Failed).
- **New release workflow prompt: `docs/RELEASING.md`.** Key rules: version
  BUILD = the PR number shipping the change, predicted as *(latest PR + 1)*
  and re-checked right before `gh pr create`; both changelogs (root
  `CHANGELOG.md` + `assets/changelog/ingame_changelog.md`) + `version.rs`
  are updated BEFORE the PR is opened; release notes aggregate every PR
  since the previous GitHub release (1-2 sentences each + PR links);
  package both zips; merge; publish `v1.0.N` via
  `package_release_production.bat <notes>` or `gh release create`.
- **New script: `scripts/windows/package_release_production.bat`** -
  stages `PRODUCTION.mode` next to the exe + zips as
  `Voxel-Game-ALPHA V1.0.<BUILD>_production.zip`; optional notes-file arg
  publishes the GitHub release (tag pinned to main, both zips, notes as
  body); `/nopause` for agents. Verified: packaging path (exit 0, zip
  contents correct), notes-guard path (exit 4); test artifacts removed.
  The `gh` publish path runs for real at the next release.
- **Game code (build_mode.rs):** `PRODUCTION.mode` marker file next to the
  exe now defaults a packaged game to production mode when argv has no
  explicit `--production-mode` (explicit arg still wins; deleting the
  marker reverts to devbuild). Pure core `prescan_with` + 1 new test;
  `cargo test -p voxel_game build_mode` 5/5, `cargo fmt --check` green.
  No `main.rs` touch (kept clear of the running WP-4 subagent).
- Cross-refs updated: `scripts/windows/README.md`, `docs/README.md`,
  `docs/ux/INGAME_CHANGELOG.md` (version section). All uncommitted.

## 2026-12-24 - WP-4 MP cache core DONE + verified (attempt 3)

- WP-4 restarted on `laptop/qwen4-laptop#low` (session
  `ses_d55d6fe4cffe98BSpH9m4WCVtZ`) after the `homevault/qwen4` attempt
  fabricated its report; the restarted attempt DELIVERED and passed
  orchestrator-side verification.
- `game/src/mp_cache.rs` (new, ~1.8k lines): seed-keyed cache under
  `<game_data>/multiplayer_cache/{seed:016x}/` — `table.v1` (versioned,
  panic-free decoder with bounds guards + caps + mutation-loop test),
  content-addressed zstd blobs, BLAKE3-32 chunk hashes over canonical
  bytes (overlay applied), root hash (`voxel-game/mp-cache/root/v1`
  domain prefix), fields overlay + hash-verified map image, journal
  `.part` atomic downloads verified before landing (R2.8), 2 GB LRU
  evicting orphans only, self-heal on corrupt/missing blobs,
  `needs_download` diffing vs a foreign table. Scope verified on disk:
  Cargo.toml (+blake3/zstd only), main.rs (one `mod mp_cache;` line).
- Golden vectors from REAL generation (`docs/multiplayer/mp_cache_vectors.json`,
  `source: real-generation`, seed 1 / `walkable_test_01` / gen v34;
  consuming test asserts the flag so a synthetic stand-in fails loudly).
  12 tests + 1 ignored vector-writer: byte-stability, codec round-trip,
  table round-trip + panic-free, cache round-trip identity, self-heal,
  corrupt-table recovery, LRU accounting, atomic leftovers, download
  verification, diff detection, pure helpers.
- Orchestrator re-ran the full gauntlet green: fmt --check 0, clippy
  -D warnings 0, `cargo test --workspace` exit 0 (voxel_game 358 passed /
  3 ignored), voxelize OK, server OK (1 skipped).
- Next: WP-5 (proto MAJOR 1→2, Rust+Python one commit). Commit/PR awaits
  owner approval (per `docs/RELEASING.md`, this batch wants PR #138 with
  BUILD bumped to 138).

## 2026-12-25 - WP-5 proto MAJOR 1->2 + chunk-sync wire protocol DONE; PR #138 prep

- Owner directive: finish WP-5, then submit PR #138 (owner merges after
  CI). WP-5 landed in the same tree as release-workflow + WP-4.
- **Proto MAJOR 1 -> 2** coordinated in one tree: Rust
  `engine/crates/voxel-net/src/frame.rs` (`PROTO_MAJOR = 2`, version
  gate checks major BEFORE frame_len) + Python
  `server/vxmp_server/protocol.py`. No compat shim: the exact-build
  `ClientVersion` gate already prevents mixed-version play.
- **WorldReady v2:** `have_map_image_hash: u64` -> `root_hash:
  [u8; 32]` (32 zero bytes = no cache index -> host sends a full
  `ChunkTable`); body 12 -> 36 bytes in Rust `world.rs` and Python
  `protocol.py` (`_WORLD_READY = "<I32s"`); joiner
  `game/src/net/client.rs` sends zeros until WP-7 fills the real hash.
- **New opcodes (D8 numbering deviation):** plan D8 reserved ChunkTable
  0x64 / ChunkRequest 0x65, but WorldStatusRequest/WorldStatus already own
  those -> `ChunkTable 0x66`, `ChunkRequest 0x67`, `ChunkData 0x68`,
  `SyncStatus 0x69`. Deviation documented in `frame.rs`,
  `protocol.py` and PACKET_DESIGN.md; flagged to owner. Codecs + caps +
  panic-free decoders (truncation loops tested), chunked transfer via
  `split_into_chunk_frames`/`ChunkAssembler` (caps MAX_CHUNK_TABLE_BYTES,
  MAX_CHUNK_DATA_BYTES = 41 + 64 MiB, MAX_CHUNK_REQUEST_KEYS 4096).
- **Handshake vectors:** `docs/multiplayer/handshake_vectors.json` all
  major 1 -> 2 (`wrong_proto_major` now carries major 1; 2.1 trailing
  vector note updated); Rust harness `handshake_vectors.rs` (2,1) +
  hardcoded hex fixed; `hello.rs`/`hello_tcp.rs`/`io.rs`/
  `decoder_proptest.rs`/`test_protocol.py` major-1 literals fixed.
- **Docs:** PACKET_DESIGN.md (v2 opcode table + deviation note, handshake
  proto 2.0 + examples, WorldReady 36 B, four new chunk-sync sections,
  WP-6 status note) + PROTOCOL.md (v2 title, proto line, WorldReady flow
  step, embedded-host note).
- **Python server gap (plan, not WP-5):** `server.py` opcode whitelist
  has no chunk-sync branches yet -> WP-6.
- Full gauntlet green 5/5 (fmt --check, clippy -D warnings, cargo test
  --workspace, voxelize 46 OK, server 45 OK/1 skipped). BUILD 137 -> 138 +
  `## 138` blocks in both changelogs per `docs/RELEASING.md` BEFORE
  the PR. Commit + push + `gh pr create` (expect #138) then report to
  owner.

## 2026-12-25 - WP-6 serving half DONE: server store-and-forward + embedded-host chunk-sync serving; D8 plan reconciled

- **Server lane (subagent, `server/**` only):** `protocol.py` +8 chunk-sync codecs (decode/encode ChunkTable, ChunkRequest, ChunkData, SyncStatus) with caps mirroring `world.rs` (table 123 + 1M x 41 B, blob 41 + 64 MiB, request 4096 keys, SyncStatus fixed 17 B, phase 0-5). `server.py` state machine: host uploads ChunkTable/ChunkData (chunked, reassemble+validate+store; bodies stored verbatim so joiners can verify the 41-byte entry hash), stored table served to guests after `WorldReady`, `ChunkRequest` answered from stored blobs (unique keys, unknown silently skipped, connection alive), `SyncStatus` accepted+dropped from any peer; guest chunk uploads / malformed frames disconnect (existing idiom). New-host reset alongside map image; host departure drops chunk state. +10 tests -> `server/` 55 OK (1 skipped), voxelize 46 OK.
- **Host lane (subagent, `game/**` + plan only):** `world_sync.rs` `ChunkSnapshot` {table, root_hash, blobs} + `from_mp_cache` builder (ascending keys, canonical bytes via `mp_cache::canonical_chunk_bytes`, fails closed on missing blobs); additive `mp_cache::raw_blob` (stored blob as-is, R2.10). `host.rs`: `State.snapshot`/`State.map_image` + `set_chunk_snapshot`/`set_map_image` setters (default None = bit-identical legacy behaviour); `WorldReady` -> matching root = `SyncStatus` complete, stale root = chunked `ChunkTable`; `ChunkRequest` -> chunked `ChunkData` (table-entry hash + blob, unknown/missing skipped); `MapImageRequest` -> `MapImageChunk` when installed; guest `SyncStatus` accepted, malformed drops guest. `NetHandle` plumbing in `net/mod.rs`. +6 loopback tests (raw TcpStream guests; `GameAssembler.chunkable()` excludes chunk-sync opcodes until WP-7) -> `cargo test -p voxel_game` 364 pass / 3 ignored.
- **Plan reconciliation (resolves the D8 deviation flag):** dated D8 amendment (append-only) settles `ChunkTable 0x66 / ChunkRequest 0x67 / ChunkData 0x68 / SyncStatus 0x69` (0x64/0x65 owned by shipped proto-1.0 WorldStatusRequest/WorldStatus), final `SyncStatus` 17-byte shape supersedes the ack/ok/resume sketch; `§5` decisions-log entry; WP-5 marked [x] DONE.
- **Orchestrator fixes:** `voxel-net/lib.rs` now re-exports `SyncStatus` (WP-5 export gap; host hack removed); WP-6 progress note in plan; PROGRESS.md + status notes in `PACKET_DESIGN.md`/`PROTOCOL.md` updated.
- **Deferred (recorded in plan):** D10 autosave-if-stale + live-world cache population (anchors: `session.rs:start_host` :541, `update_world_info` :744); ack+resume -> WP-8; guest download flow + `chunkable()` growth -> WP-7.
- Full gauntlet green 5/5 (fmt --check, clippy -D warnings, cargo test --workspace, voxelize 46 OK, server 55 OK/1 skipped). Ships in PR #139 (build 139) from `feat/wp6-chunk-sync-serving` after PR #138 merged.
