# Handoff

## Current

- **Production-mode + game_data + MP-cache program (started 2026-12-24,
  orchestrator + two subagents).** Authoritative plan:
  `C:\Users\WarBringerLT\.opencode\plan\voxel-game-production-gamedata-mpcache.md`
  (R1.1–R2.10, D1–D11, WP-0–WP-8). Phase 1 = `--production-mode
  <devbuild|production>` + portable `game_data/` next to the exe + docs;
  Phase 2 = seed-keyed MP chunk cache (hash table + root hash + diff-only
  sync, BLAKE3+zstd, proto MAJOR 1→2). Two subagents only, disjoint file
  ownership, never commit; orchestrator verifies each WP (full gauntlet)
  before the next.
  **WP-2 VERIFIED 2026-12-24** (Subagent B `homevault/qwen4#low`):
  `game/src/build_mode.rs` (new; prescan + `is_production()` + pure
  `dev_menu_gate`) + `--production-mode` in `main.rs` (prescan before
  parse; case-insensitive; invalid → exit 2; production silently ignores
  every dev arg WITH its value, zero side effects) + F8 gate
  (`session.rs:1239`) + `open_menu` guard (`dev_menu.rs:825`) +
  guest-dev-off (`world_net.rs:609` + 3 read sites). 10 tests incl.
  ignore-with-value over 45 args. Gauntlet green: fmt --check, clippy
  -D warnings, `cargo test --workspace` (voxel_game 345 passed).
  Judgment calls flagged for review: unknown args silently ignored in
  production (assumed valueless); single-player `DevAccess` stays `Full`
  (unreachable via the F8/open_menu gates). Manual exe smoke = WP-3.
  **WP-1 VERIFIED 2026-12-24** (Subagent A `laptop/qwen4-laptop#low`):
  `game/src/game_data.rs` (new; `root()` = test-override >
  `VOXEL_GAME_DATA` > `<exe dir>/game_data` > cwd; lazy idempotent
  `ensure_layout()` writing `map_templates/Homestead/README.md`) +
  settings/profile/saves/loading rewired; %APPDATA% storage logic deleted
  (residue = doc comments + negative test assertions); `migrate_legacy`
  path-driven, untouched. One flagged out-of-scope line: `mod game_data;`
  in main.rs (required to compile). 6 new tests. Combined-tree gauntlet
  re-run by orchestrator: fmt/clippy green, `cargo test --workspace`
  **1097 passed / 0 failed**.
  **Next: WP-3 DONE 2026-12-24 (orchestrator) — PHASE 1 SHIPPABLE.**
  Python suites green (voxelize 46 OK; server 45 OK, 1 skipped). Exe smoke
  from a temp dir: `game_data/` created next to the exe with the full
  layout (saves/, map_templates/Homestead/README.md, multiplayer_cache/,
  world_cache/), exit 0; `%APPDATA%\Voxel-Game` provably untouched (37
  files, newest 19:55:20 before and after); `--production-mode nope` →
  exit 2; `production --help` → exit 0. Docs updated: docs/ux/SAVES.md
  (Locations + one-time manual migration mapping), game/README.md,
  saves/README.md, scripts/windows/package_release.bat + README.md,
  docs/ux/INGAME_CHANGELOG.md, docs/ux/DEV_MENU.md. Repo `saves/cache/
  *.vxw` now orphaned dev data (accepted, D2). Commit/PR/release awaits
  owner approval. Then Phase 2: WP-4..8 (MP cache program).

- **GitHub release v1.0.137 published 2026-12-24 — first prebuilt
  release.** `main` @ `e5edb00` (PR #137 merged; build renumbered 136
  → 137) → `cargo build --release` (green, 44 s) →
  `scripts/windows/package_release.bat` →
  `releases/ALPHA V1.0.137/Voxel-Game-ALPHA V1.0.137.zip` (6,090,039
  B; contains `Voxel-Game/voxel_game.exe` only) → GitHub release
  `v1.0.137` "Alpha Release v1.0.137" (name owner-confirmed; asked
  136). Players unzip and run `Voxel-Game\voxel_game.exe`. No source
  changes; `releases/` stays untracked.

- **Render-distance overhaul — BUILD IN FLIGHT (2026-12-23):** owner
  approved plan v2 and switched from a two-agent split to a single builder
  subagent (`laptop/qwen4-laptop`) with the main session orchestrating
  (review/steer at checkpoints). Builder contract:
  `AI/prompts/BUILDER_PROMPT.md` (self-contained; phases P1–P3 of
  `docs/research/RENDER_DISTANCE_PLAN.md`, FSR deferred). Shared progress
  cache + task list: `AI/PR_RENDER_DISTANCE_TASKS.md` (tasks T0–T4,
  checkpoint gates CP0–CP5; resume protocol inside). Builder ends its turn
  at each CP; orchestrator reviews the tree, runs gates, sends steering
  follow-ups. All work stays uncommitted (owner handles git).
  **CP0 verified + GO for Phase 1; CP1 reported 2026-12-23:** Phase 1
  (T1.1–T1.9) complete — water-mark eviction + streamer starvation fixes +
  convergence test, `FINE_BUDGET_CAP` ladder + new Mid preset, unified
  View distance control with save migration, 13+ new tests, docs
  reconciled; all gates green. All changes uncommitted.
  **CP1 VERIFIED 2026-12-23:** orchestrator independently re-ran
  fmt/clippy/workspace tests (all green) and reviewed eviction core,
  streamer fix, ladder + resolve invariant; deviations accepted.
  **Phase 2 GO sent** with steering (module choice + rationale, single
  summary pipeline, RAM math vs PERFORMANCE.md budget, upload/shader
  discipline) + one gap: document `auto_view_distance` retune in
  SETTINGS.md and list it as a CP2 deviation.
  **CP2 reported 2026-12-23:** Phase 2a (T2.1-T2.2) complete —
  `voxel-stream::macros` (u16 heightfield + occupancy per 64×64-cube
  block, 8,200 B; 7 round-trip tests) derived from the existing
  HeightMap (one pipeline, no new scan); frontier integration mirrors
  chunk residency (span mount/evict, per-column sync, farm seeding via
  `seed_macros`, dirty fan-out through the now-`Vec`-returning
  `enqueue_dirty`; 2 integration tests). RAM: full discs ≤ Extreme
  ~767 MB ≈ 3 % of the 10-24 GB band — fits, no bound proposed. CP1 gap
  fixed (SETTINGS.md thresholds + stale settings.rs doc comment). All
  5 gates green. New deviations for review: full-height block (plan says
  8³), one-shot farm seed, `enqueue_dirty` signature change.
  **CP2 VERIFIED 2026-12-23:** orchestrator re-ran all gates + full code
  review (macros.rs, frontier mirror residency, farm churn, hint
  mechanism, auto-preset docs); deviations accepted; RAM math sanity-
  checked. **Phase 2b GO sent** (GPU coarse tier + shader, highest-risk):
  steering = VRAM math per preset, uniform parity in one task, ring-
  boundary capture evidence, TAAU ghosting check, dense toroidal grid
  upload, T5.4 ladder proposal.
  **T2.3 DONE 2026-12-23 (all gates green):** GPU coarse tier core +
  wiring. `voxel-stream::macros` toroidal i32 word grid (dirty on real
  change only, aliases counted never fatal); `voxel-upload`
  `MacroWordBatch`/`macro_channel()`/`MAX_MACRO_GRID_SIDE` 1024 (limits
  NOT inflated — deviation: 4 MiB ≪ 128 MiB floors, test-pinned);
  `voxel-march` renderer buffer + `set_macro_channel` setter (provisional
  all-empty side-8 buffer on every path, 3 smoke paths untouched) +
  drain folded into `poll_uploads`; `game` frontier sizing
  (`macro_grid_side`: Near 152 … Extreme@2.0 704, ≤1.9 MiB VRAM),
  session pump after `frontier.tick`, overlay forwarder, Drop log now
  reports aliases + grid side. Tests: voxel-stream 23, voxel-upload 25,
  frontier sizing pin, renderer drain plan.
  **T2.4 DONE 2026-12-24 (shader + uniform parity, one boundary):**
  `macro_grid [f32; 4]` uniform appended after `jitter` both sides
  (UNIFORM_SIZE 416→432, size assert green; w = enable once a real
  batch configures the grid); binding 24 `macro_words: array<i32>` in
  layout + `make_bind_group` (both call sites; whole-batch drain
  rebuilds the bind group — columns rebind runs first in
  `poll_uploads`, so the macro rebind lands last); wgsl
  `macro_word_at` (gate on w, toroidal slot via `wrap_index`,
  defensive OOB guard — WGSL OOB reads return 0, not the empty
  sentinel); old fine-probe→air-word fallback replaced by: fine probe
  → resident brick-below (crop-gap, real local colour) → macro word ≠
  EMPTY → flat `FAR_COARSE_ID` = 1 (dirt; air id 0 is black = void
  hole) → old air word beyond the disc. `select_lod` hysteresis + TAAU
  jitter untouched. Soundness pinned by new CPU test
  `macro_grid_aliasing_invariant_holds` (clip/64 + (drop+lead)/64 <
  side, all presets × scales). Verified: `cargo test -p voxel-march`
  all green (GPU render tests = real device ⇒ WGSL compiles + renders
  with binding 24; headless = disabled path, backward-compatible),
  `upload_bench --ignored` green (24.35 ms mean), `voxel_game
  macro_grid` 2/2, fmt clean. Drain bug caught + fixed afterwards
  (`macro_superseded_prefix`: `p + 1` silently discarded the whole
  coarse batch → `rposition(whole)`; regression test
  `gpu_macro_whole_batch_reaches_the_grid`).
  **T2.5 + T2.6 DONE 2026-12-24 (verification + gates):** macro off/on
  zero-diff (road view @2 M 0/921,600; all 10 views @300 k
  0/9,216,000); new `CAPTURE_LOD` census proves the far tier active
  @300 k (up to 70 % of px); temporary tint-probe oracle (deterministic
  diff, reverted + verified) = 0 touched px ⇒ the `top_w == 0` fallback
  never fires in static scenes ⇒ macro tier = conservative safety net +
  P3 enabler; bitwise HEAD parity (probe-success + step-4 identical);
  bench 30.1 vs 30.4 ms/frame (RTX 3060 Laptop) ⇒ tier free; VRAM
  90 KiB…1.89 MiB per preset; TAAU drafted test dropped (vacuous) —
  analysis conclusion in SSOT T2.5; all 5 gates green. **CP3 report
  emitted 2026-12-24.**
  **CP3 VERIFIED 2026-12-24:** orchestrator re-ran all 5 gates
  independently (all green) + full review (uniform parity 432, fallback
  chain order + gating, supersede fix + regression test, grid design,
  VRAM/RAM math, zero-diff + oracle evidence). Decisions: (1) keep
  conservative fallback chain — no macro-first reorder until P3 proves
  a need (T3.2 = first real consumer of macro occupancy); (2) owner
  manual Extreme/Mid run stays in the CP5 package; (3) T5.4 ladder =
  owner decision at CP5. **Phase 3 GO sent** (T3.1-T3.3). **Next:**
  await CP4 report; Phase 4 only after my CP4 review.
  **Builder session swap 2026-12-24:** original builder session
  (`ses_d5fa53677ffe…`) hard-failed with "image input is not
  supported" (text-only backend; image content in session history —
  likely a PNG `read` during CP3 evidence work). No partial Phase 3
  work existed (T3.x all TODO, lod.rs untouched). Fresh builder
  (`ses_d5987080affec…`) resumed from disk state (SSOT + HANDOFF +
  PROGRESS + BUILDER_PROMPT) with the same CP3 steering plus a hard
  constraint: NEVER `read` image files — visual evidence via
  Python pixel-diff scripts (`rd_dir_diff.py` pattern) only.
  **CP4 reported 2026-12-24:** Phase 3 (T3.1–T3.3) complete +
  orchestrator-approved Option B regression fix (T1.10). T3.1 far-band
  step budget (`FAR_STEP_BUDGET` 128 anchored at coarse entry, dither
  via `hash21(clip.xy + jitter.xy·1024)`, hysteresis kept) — measured
  sampling error: 6/10 views pixel-identical, 4 views ≤0.831 % px all
  horizon-band-localized, sky 0.0000 % diff; step max 512→entry+128.
  T3.2 `macro_path_proven` sky shortcut (≤256-cell DDA lookahead; ONLY
  word ≠ EMPTY ends a ray early) — sky pixels pixel-identical, no
  seams/popping. T3.3 probes @1080p Extreme ×3 views: before 33.15/
  33.29/33.25 ms (±1.5 noise; one 47.48 churn outlier) vs after 34.79/
  31.98/31.24 — inside noise band. **T1.10 (Phase 1 scope, found in
  T3.3 probing):** Extreme loading deadlock — requested window
  3,725,315 > high water 3,565,158 ⇒ `loading.rs:578` gate
  unsatisfiable; fixed by capping the streamer window at
  `EVICT_HIGH_WATER × capacity` at both `stream.rs` sites (Phase 1
  constants reused, gate unchanged, pin test every preset × scale);
  proven end-to-end (probe completes, window 3,563,010). **CP1
  verification gap recorded honestly** (PROGRESS.md Failed + SSOT
  T1.10/CP4): convergence tests never covered the loading-gate
  interaction; owner's CP5 manual Extreme run unblocked. Zero-headroom
  finding: window == high water ⇒ drain/refill churn during play
  (135 k drops + 100 ms sim stall in one run) — Phase 1 design
  decision, flagged not changed. **Stale-build incident:** post
  evidence up to 14:53 ran against a stale pre-Phase-3 lib (cargo
  1.100.1 layout + mtime-preserved restore); all post evidence redone
  after byte-verified Phase 3 build; interim probes kept as noise
  baseline. All 5 gates green; `headless_march` 5/5 on the verified
  lib. Evidence: `%TEMP%\opencode\t3_evidence\{before,after}\`,
  `t3_backup\{pre,pre_plus_cap,post}\`. **Next:** await orchestrator
  CP4 review; Phase 4 only after GO.
  **CP4 VERIFIED 2026-12-24:** orchestrator re-ran all 5 gates
  independently (all green) + full review (macro_path_proven
  conservatism, T3.1 budget/dither/truncation, cap sites + pin test,
  loading gate unchanged). Accepted: T3.2 whole-path reformulation,
  trace_miss fog/sky reuse, partial CPU mirror, stale-build redo.
  Zero-headroom churn LEFT AS-IS → CP5 watch item + owner decision.
  **Phase 4 GO sent** (T4.1-T4.3: docs reconciliation, owner
  verification package, gates → CP5). **Next:** await CP5 report.
   **CP5 reported 2026-12-24 — FINAL PHASE complete (T4.1–T4.3).**
   T4.1: `RENDER_DISTANCE_PLAN.md` header → Phases 1–3 implemented
   (P3.3 FSR 2 deferred); `PERFORMANCE.md` new "Render-distance
   overhaul — measured results" section — Phase 3 framed honestly as
   tail truncation within ±1.5 ms noise (NOT an FPS win), step max
   512→entry+128, color-diff ≤0.831 % horizon-localized, sky 0.0000 %,
   macro tier ≈0 cost, RAM ≤~727 MiB, T1.10 cap + zero-headroom churn
   watch item (follow-up = window ≤ high water × ~0.95 if the owner
   sees hitching); `SETTINGS.md` plateau window-cap paragraph +
   far-band step note; T1.10 regression + CP1 verification gap recorded
   in SSOT / PROGRESS Failed / HANDOFF / CHANGELOG. T4.2: owner package
   **`AI/OWNER_VERIFICATION_RENDER_DISTANCE.md`** — self-contained for
   a non-developer (build/launch, settings walkthrough + save
   migration, F3 rows, exact log greps incl. `GPU window:` ≤ 3,565,158
   and `Loading done → play` as the T1.10 headline check, 5 fly-through
   scenes, 8-row pass/fail, rollback note, owner decision list (a) T5.4
   ladder / (b) macro-first reorder / (c) churn headroom margin / (d)
   manual Extreme+Mid run, evidence paths). T4.3: all 5 gates green —
   fmt 0; clippy 0; `cargo test --workspace` exit 0 (1,081 passed, 0
   failed, 71 binaries); voxelize 46 OK; server 45 OK (1 skipped);
   targeted `-p voxel-upload -p voxel-march -p voxel_game` exit 0.
   No commits; tree uncommitted on `feat/voxel-props` @ `155ee47`;
   PR #133 untouched. **Next:** await orchestrator CP5 review → hand
   owner the package.
  **CP5 VERIFIED 2026-12-24 — RENDER-DISTANCE OVERHAUL COMPLETE.**
   Orchestrator re-ran all 5 gates independently (fmt 0, clippy 0,
   workspace tests 0, voxelize 46 OK, server 45 OK) and verified every
   owner-package log-grep string against source (loading.rs:478,
   resident.rs:338/409, sim_thread.rs:164, session.rs:261/956; grid
   sides 192/360 pinned frontier.rs:1880-1884). Package handed to
   owner. Owner owes: manual Extreme+Mid run (package §4), decisions
   §6 (T5.4 ladder / macro-first reorder / headroom margin). No
   further builder work on this feature.
  **Git state (2026-12-24):** branch `feat/render-distance-lod`
   created from `feat/voxel-props` @ `155ee47`; feature committed as
   `c676d1d` (46 files, +5,997/-407). **Pushed; PR #137 opened
   (main ← feat/render-distance-lod); build number aligned 136 →
   137** (in-game changelog row + `version.rs` BUILD + root
   `CHANGELOG.md`), PR #133 untouched; root junk untracked.

- **Render-distance / LOD residency plan (2026-12-22, docs-only, no code, v2):**
  research + phased plan in `docs/research/RENDER_DISTANCE_PLAN.md` for the
  `MAX_RESIDENT_BRICKS full; dropped BrickPos` spam, the LOD/render-distance
  limits, and the dual distance UI. Root causes mapped in code: presets
  Far/VeryFar/Extreme (4.5M/7M/10M bricks) exceed the 4,194,304-brick atlas
  cap (`voxel-upload/src/resident.rs:20`; a SOFTWARE cap — 16 × 128 MiB
  storage-buffer parts, `renderer.rs:414`); `upsert_brick` warns + drops
  with NO eviction; the "Render Distance" slider (march clip only) and
  "View distance" preset (brick budget/grid) are orthogonal but labelled
  confusingly. **v2:** owner answers folded in (keep VeryFar/Extreme + more
  granularity; macro granularity decided 8³; FSR explained, decision
  deferred); subagent web research merged from
  `AI/research/render-lod-web-findings.md` (GigaVoxels eviction design;
  Svet/Distant Horizons validate the architecture at 6 GB/1080p; wgpu 31
  has no sparse residency; CUDA dead end; TAAU + jitter already exist, so
  FSR 2 via `wgpu-ffx` is a realistic increment); new §8 engine assessment
  (owner asked about switching to a polished engine — recommendation: stay
  custom, the pain is algorithmic not engine-inherent; borrow MIT
  components). Phases: P1 reconcile preset ladder + water-mark eviction +
  unified distance UI; P2 RAM macro summaries + coarse GPU tier; P3 step
  budget + sky shortcut + FSR 2. Awaits owner approval of plan v2. No
  commit without approval. Details: PROGRESS.md, AI/CHANGELOG.md.

- **Knee alignment follow-up:** owner rejected v3 appearance. `pose.rs` applied
  ankle roll to the whole shin/foot mesh, displacing the knee. Removed roll;
  added 64-phase knee alignment regression test at walk/run amplitudes. Foot
  follows shin until separately modelled. Review `renders/preview/hank_knee_connected.png`;
  prior v3 approval claims below are superseded. No commit without approval.

- **Walk-cycle knee fix v3 — UNCOMMITTED on `main` (`3d4fd2e`), 2026-12-22: awaiting owner visual sign-off.** The two-segment walk/run animation + HQ organic bodies are already on main (merged via PR #136 `72cb358`, commit `4f06e35`). Owner rejected v1 (oversized ball = ball joint) and v2 (radius-matched cap: "knee bursts out, caves in to the calf") — both were silhouette/taper problems, not cap-mechanism problems. v3 copies the researched voxel-rigging **cap joint**: sphere centred on the hinge, carried by *both* segments (rotation-invariant), radius = limb radius at the hinge **+ 0.25"** ("slightly wider than both limbs"; R15 practice), plus a flattened `leg_radius` taper (0.88+0.16·t^0.9) so the lower leg stays thick and the cap reads as a knee, not a bead on a pipe. Tests: `joint_caps_are_shared_by_both_segments` + new `joint_caps_are_slightly_wider_than_both_limbs`. Also `voxel-preview --phase N` (single stride phase, full panel) for close-ups. Uncommitted: `humanoid.rs`, `voxel-preview/src/main.rs`, + 3 memory files. voxel-character 27/27, all gates green; renders in `renders/preview/` (`*_walk_side_big.png`, `_diag_knee2/3.png`). Do NOT commit without owner approval.

- **PR #133, branch `feat/voxel-props` (2026-12-22): voxel structures + seeded frontier placement — REBASED onto post-#136 `main` (`72cb358`), ready for owner merge.** ~35 structures authored as `VoxelModel`s (`voxel-props` crate, shared leaf crate `voxel-model`), baked into the brick world by `stamp.rs`; `voxel-walkable-map/src/generate/props.rs` owns deterministic placement (field margins, road intersections, hilltops), terrain pads, clipped stamping, tree suppression, core-farm additions and `Landmark`/`Hamlet`/`WaterTower` POIs. Rebase kept #136's village/landmark system as the base and re-applied the props wiring; `PoiKind` union (14 variants, appended for wire safety); `GENERATOR_VERSION` **34** (both PRs had bumped 32→33 with different content — the fingerprint hashes the version only). Phantom CI failure cleared: `unknown_name_panics_with_the_registry` never failed (the panic text in run 50191747911 is captured stderr from the passing `catch_unwind` test); the only real failure was the hill test, fixed on main by #136. Deferred owner-feedback follow-ups stay out of this branch (doors, crop-free footprints, windmill placement/rotor, bush redesign). Details: PROGRESS.md, AI/CHANGELOG.md (2026-12-22 entry).

- **PR #136 MERGED 2026-12-22T10:14:45Z (`72cb358`):** frontier map diversification (villages, landmarks, boulders, hay bales; `GENERATOR_VERSION` 33) + `voxel-march` renderer audit fixes + walk/run animation + HQ organic bodies + hill-climb test fix + net loopback timeout hardening. CI green on both platforms. Owner in-game review of frontier + animation still pending. Details: AI/CHANGELOG.md (2026-12-21/22 entries).

- **Branch `feat/farms-mp-sync` (2026-12-18, build 135):** farms/companies (`voxel-farms`), per-farm economy (`game/src/economy.rs`), vehicle + field-work sync (`vehicle_net.rs`), MP dispatch (`session/world_net.rs`), Farms panel, name tags, player markers, land card, guest F8 permission, quest/clock/weather sync. Plan: [FARMS_MP_PLAN.md](FARMS_MP_PLAN.md). Not play-tested.

- **Branch `feat/menus-saves-multiplayer` (2026-12-17, build 133):** main menu redesign, save slots (`game/src/saves.rs`, `saves/slot_NN/`, legacy files migrate to slot 1), Load Save panel (`menu_saves.rs`), Multiplayer host/join menus (`menu_mp.rs`), pause "Invite a player" (`invite_ui.rs`), invite codes (`voxel_net::invite`), public IP lookup (`net/public_ip.rs`), embedded host + join client (`game/src/net/`, gameplay opcodes 0x0070–0x0084 in `voxel_net::game_msg`). Plan and contracts: [MENUS_MP_PLAN.md](MENUS_MP_PLAN.md). Not play-tested; two-PC join untested. Python relay does not know the new opcodes yet. Known follow-ups: vehicle/field live sync (`DeltaLive`), shared wallet, encryption.

- **Branch `fix/tractor-hud-fuel-lpkm` (2026-12-16):** tractor HUD Fuel row shows live `(X L/km)` like the harvester (was km/L in #129) — `VehicleState::litres_per_km()` in `voxel-vehicle/src/sim.rs`, suffix in `game/src/machinery.rs::status_stack`.

- **Input branch `feat/input-gamepad-wheel` → PR #118 (opened, conflict-free, awaiting owner review/merge):** `0c737c3` (gamepad analog driving, Controller tab); `483cc60` (DirectInput8 wheel worker: hotplug, axes/buttons/POVs, capture, per-pedal shaping, live UI, calibration wizard); `90e5b29` (wheel **force feedback**: `ffb.rs` planner, `WheelEffects` DICONDITION/DIPERIODIC/DICONSTANTFORCE, focus-gated per-tick publish, Wheel tab FFB rows 17–24); `8abb4c8` (**gamepad button → action remap**: `voxel_input::bindings::{PadButtonBinding, default_pad_bindings, remap_pad_buttons, rebind_pad_button}` (swap-on-conflict), sim-thread remap before wheel merge, `Shared::{pad_bindings, pad_raw}` + `AppHandle::{set_pad_bindings, pad_buttons}`, Controller tab capture rows (14 rows, Esc cancels), `GameSettings.pad_bindings` (serde default + empty-list recovery)). **Merged updated `origin/main` (`120c546`: PRs #115 leaves / #116 open-world vehicles / #117 condition HUD) as `091bf8b`** — resolved `voxel-vehicle/src/sim.rs` (analog-brake/forward logic combined with main's recoil branch), `docs/README.md`, `AI/CHANGELOG.md`. fmt/clippy/workspace tests green post-merge. Claims: `engine/crates/voxel-input/`, `engine/src/app/{handle,sim_thread}.rs`, `game/src/{machinery,session,settings,settings_ui,menu}.rs`, `docs/{architecture/INPUT,ux/STEERING_WHEEL,ux/CONTROLLER}.md`. Windows fmt/clippy/workspace tests green; Linux CI and physical wheel/pad not tested locally. **FFB sign convention + torque scaling pending physical verification.** Manual shifting **not implemented**; known limitation: pad actions fire virtual keys hardcoded to default keyboard bindings (unified system declined); see `docs/architecture/INPUT.md`.

- **`feat/story-progression`: NOT compiled or tested.** Harvester, sleep / wait-until-ripe, Farm panel, grandpa and seed-bag drill are written (`game/src/combine.rs`, `farm.rs`). Next: `cargo build`, `cargo test`, clippy, then an in-game pass (harvester delivery spot, porch and grandpa positions, header/auger/unload, Controls tab layout).
- **`main`** tip includes wider sunflower heads and solid field stalks (#82). This branch tilts grown sunflower heads 45 degrees toward the sunrise, thickens the seed center, and makes the heads a little smaller. Barn size, farm envelope, shop buying, jump, and the compass stay as on `main`.
- **Memory rule:** the full farm needs several GB of RAM. Tests and captures still use `MapRegion` (`build_walkable_map_region`); `full_farm` stays `#[ignore]`. The 2.6 M brick GPU window streams; the larger farm does not stay fully resident on the RTX 3060.
- **World cache:** bump `voxel_walkable_map::GENERATOR_VERSION` whenever generation output changes, or players keep the old stored farm. Current generator version is **34** (frontier villages/landmarks from #136, stamped frontier props and POIs from #133).

## Read first (new agents)

1. [STAGE1_ASTAR_HANDOFF.md](STAGE1_ASTAR_HANDOFF.md)  
2. [../docs/STAGE1_VERTICAL_SLICE.md](../docs/STAGE1_VERTICAL_SLICE.md)  
3. [USER_REQUIREMENTS.md](USER_REQUIREMENTS.md) · [DECISIONS.md](DECISIONS.md)  
4. Claim a WP in the table below before coding.

## Next

1. **Render-distance overhaul — DONE, merged (PR #137 `e5edb00`) and
   shipped in GitHub release v1.0.137.** No further builder work. Owner
   owes the manual Extreme+Mid run per
   `AI/OWNER_VERIFICATION_RENDER_DISTANCE.md` §4 and decisions §6 (T5.4
   ladder, macro-first reorder, churn headroom); FSR 2 (T5.1) stays
   deferred.
2. **Story & progression docs (WP-D02, branch `docs/story-progression`):**
   `docs/gameplay/STORY_AND_PROGRESSION.md` written + locked docs reconciled
   (VISION rows 8/12/21, FARMING_SIM_LOOP sell economy, ROADMAP, SHOPS lease model,
   DECISIONS D12/D46/D47, USER_REQUIREMENTS). Owner-approved 2026-12-14. **Not pushed.**
   Next: owner review → implementation WPs (quest engine, lease, selling, harvester,
   sleep/time-skip, grass regrowth, fuel cost, enlarged starter fields).
3. **WP-CH player characters (P0–P4 + owner fixes complete, PR #99 updated,
   awaiting owner visual re-verify):**
   branch `feat/wp-ch-player-characters` — crate (7b37e5c, 5371c28, b99cdb1)
   + P3 first-person body (8932a58) + P4 select screen & persistence
   (3c9df27) + owner-feedback fixes: chest tip (374f144) + select-screen
   depth clear (04879c7). PR #99 updated 2026-12-14; fmt/clippy/workspace
   suite green (orchestrator-verified). Owner to re-verify in-game: looking
   down shows the chest (standing / walking / backwards), feet stay planted,
   select-screen previews render fully while rotating; `CHEST_TIP = 0.45`
   is the tunable. Next: subagent C (P5 accessories + P6 polish) awaits
   owner go-ahead. Full state: PROGRESS.md.
4. FPS drops: streaming hitches optimised 2026-12-13; owner to re-check the F3 table. Known next: column-grid re-lay when driving into new ground (re-sends the whole grid + residue, `ColumnSkipGrid::ensure_contains`); world pass 23 ms at 2560×1369. See also the render-distance plan above (residency spam is the current top FPS/UX issue).
5. On the owner PC: first New Game (generate + store) and second (cache load) times; FPS while running / driving (no restream hitch expected); try Render Scale 75 %; drive the tractor round the farm (collisions, slopes, fuel); `voxel_game --play-shots shots/` for a quick visual check.
6. Re-verify 3060 farm FPS after #60/#61.  
7. **E11** 3060 acceptance.  
8. S02 after S01; MP: N01b session crypto (N03 Hello client is on `main`).

## Claims

| Agent / human | WP | Notes |
|---|---|---|
| OpenCode session `qwen4` | Render-distance / LOD residency plan | **Docs-only, 2026-12-22, v2:** `docs/research/RENDER_DISTANCE_PLAN.md` — research + 3-phase plan for the `MAX_RESIDENT_BRICKS` drop-spam, LOD/distance limits and the dual distance UI (reconciled preset ladder w/ water-mark eviction + unified distance control; RAM macro summaries + coarse GPU tier; march step-budget + sky shortcut + FSR 2). Owner answers folded in; subagent web research merged (`AI/research/render-lod-web-findings.md`); §8 engine assessment added. No code yet; awaits owner approval. No commit without approval |
| OpenCode session `qwen4` | Frontier diversification + renderer audit fixes | **PR #136** (branch `feat/hq-bodies-frontier-renderer-audit`, 2026-12-22, merged): villages/landmarks/boulders/hay bales (`voxel-walkable-map/src/generate/{village,frontier}.rs`, `GENERATOR_VERSION` 33, `PoiKind` appended, map UI in `game/src/{map_ui,theme}.rs`) + `voxel-march` renderer fixes (march.wgsl depth-before-debug-branch, eager TAA pipeline, shadow.rs GPU-faithful rewrite, colour `LoadOp::Load`, ResidueWindow single-clone sync) + hill-climb vehicle test fix (`voxel-vehicle/src/sim.rs::scan_hull` bank window anchored to wheel ground). All gates green, zero failures. See PROGRESS.md |
| OpenCode session `qwen4` | WP-CH body proportions + HQ sculpt + walk animation | **PR #136** (branch `feat/hq-bodies-frontier-renderer-audit`, 2026-12-21 work, merged): thicker limbs (5×5 avg), deeper torso (12×8), heads 11 (male)/10 (female), centred neck column; organic re-sculpt: implicit surfaces at `RES = 2` cells/inch, scale baked in `pose.rs`, limbs on rig anchors; then two-segment limbs (10 parts) with knee/elbow/ankle articulation — gait in `pose.rs`, `ANKLE_Y` in `rig.rs`, split frames in `humanoid.rs`, drawer cap 96. `voxel-preview --walk` strips. Knee fix v3 2026-12-22: researched cap joint — pivot-centred sphere cap carried by both limb segments, radius = limb radius at the hinge + 0.25" ("slightly wider than both limbs"), flattened leg taper (`joint_cap`, `knee_joint_r`, `elbow_joint_r`, `leg_radius`/`arm_radius` in `humanoid.rs`). Crate 27/27, fmt/clippy/workspace green. Files: `voxel-character/src/{character,characters,humanoid,rig,pose,draw}.rs`, `tools/crates/voxel-preview/` |
| OpenCode session `qwen4` | Voxel structures library | **PR #133 open** (branch `feat/voxel-props`, rebased onto post-#136 `main` 2026-12-22); owner approval pending. Stages 0–2 complete; Stage 3 integrated. Shared `voxel-model` leaf crate removes the vehicle/field/map cycle; map generator owns seeded frontier/core props, terrain pads and POIs. Owner-approved to PR as-is; follow-up notes in `PROGRESS.md`: operable barn doors, clear structure footprints, context-driven corner placement, no field trees, remove/redesign bush, improve functional windmill rotor. Frontier visual review remains. Plan: `C:\Users\WarBringerLT\.opencode\plan\voxel-structures-plan.md` |
| OpenCode session `qwen4` | Raw Input BT pad fallback | **PR #127** (branch `feat/rawinput-bt-fallback` off `origin/main` `6e14ba3`): `engine/crates/voxel-input/src/rawinput_backend.rs` — Windows Raw Input worker reads Sony HID reports (DualSense USB 64B / BT+DS4 10B) when gilrs sees no pad; diagnostics + PeekMessageW loop. Suite green; owner verifies BT pad on real hardware |
| OpenCode session `qwen4` | In-game changelog panel upgrade | Branch `feat/changelog-panel-upgrade` (off `origin/main` `ba6cd05`; base feature merged as #119): scissor clipping via `UiDraw::begin_clip`, smooth scroll, accordion, lime glow on latest entry, 1px row borders, taller panel. Gate green except pre-existing `voxel-vehicle` hill test; merged as #132 |
| OpenCode session `qwen4` | First-person body camera offset | **PR #108** (branch `fix/playback-camera-offset` off `origin/main` `488ccea`): drawn first-person body pulled back along its facing (`FP_BODY_BACK` = 4 voxels, `game/src/overlay.rs` `body_world_matrix`) so a downward look frames the chest; NPC not offset. Suite green; owner in-game check pending |
| OpenCode session `qwen4` | F3 gated collection | **Merged** via PR #101 (`53570f`): timing collection (prof markers, GPU stamps, sampler, spike log) gated on F3 visibility; full suite green; owner in-game check pending |
| OpenCode session `qwen4` | WP-D02 story & progression docs | **Merged** via PR #100 (`94af3a9`): `docs/gameplay/STORY_AND_PROGRESSION.md` + locked-doc reconciliation (owner-approved 2026-12-14) |
| OpenCode session `qwen4` | WP-CH01..04 (P0–P4) | **Merged** via PR #99 (`140386b`); owner-feedback fixes (374f144 chest tip, 04879c7 select-preview depth clear) live on origin/feat/wp-ch-player-characters — follow-up PR pending owner decision |
| Cloud agent `0723` | VG-67 shop buying screens | branch `cursor/shop-buy-screens-0723` — buy catalogs at the three roadside shops; confirm spends the wallet |
| Cloud agent `5287` | VG-63 more tractor models | branch `cursor/more-tractor-models-5287` — utility, mower and field tractors in the current look; front and rear hitch points; map, barn and shops untouched |
| Cloud agent `0eaa` | VG-50 marcher skip wins | **Merged** #60 (`97eff82`) — up-facing heightfield early, off-map jump, far macro-AO skip |
| Cloud agent `6883` | birch redesign (#61) | **Merged** #61 (`681f203`) — junopii-style forks + cut-in clumps; SolidCrownSpec clippy |
| Cloud agent `6883` | birch/oak bubble fix | **Merged** #59 (`11c3564`) — original puffs ~12% tighter; spruce untouched |
| Cloud agent `6883` | VG-49 canopy + wheat hollow | **Merged** #58 (`204d74f`) |
| Claude session `018Y` | farm map v2 + atlas scale-up | branch `claude/bigger-farm-map` — designed 117 × 78 m farm, slope walking, 4× fine LOD, growable atlas; **needs 3060 perf + load-time check** |
| Claude session `018Y` | rendering overhaul ("looks flat") | **Merged** #51 |
| Cloud agent `56d0` | farm height / sawtooth fix | follow-up — peaks ≈1–1.4 m; dial back flatten/sun/fog |
| Cloud agent `56d0` | walkable farm look | **Merged** #49 (`616e0c3`) — VG-47 4× pad (peaks too short) |
| Cloud agent `0860` | marcher sky/height skips | **Merged** #48 (`6fb76c1`) — VG-46 XZ sky skips + LOD ring2 |
| Cloud agent `3ecf` | menu → walkable EventLoop | **Merged** #47 (`9894cf6`) — VG-45 single `app::run` |
| Cloud agent `bae9` / `f504` | horizon FP framing | **Merged** #46 (`98acdd3`) — VG-44 cam basis rays |
| Cloud agent `bae9` / `f504` | standing eye + grass look | **Merged** #45 (`9de3cf1`) — VG-43 |
| Cloud agent `cd6a` | WP-E03 | **Merged** #25 (`ea0b86f`) — height map in `voxel-bricks` |
| Cloud agent `ae43` | WP-C02 | **Merged** #29 (`686d93a`) — `voxel-homestead` / `homestead_01` SE campus fixture |
| Cloud agent `623a` / `ad98` | player ground collision | **Merged** #40 (`e267a5f`) — VG-41 fall-through fix |
| Cloud agent `e9c1` | WP-E09 | **Merged** #39 (`d762c2c`) — leave-world entity cubes; VG-34 |
| Cloud agent `7e6a` | WP-E10 | **Merged** #35 (`82a2f83`) — cascades default; Ray taps/Off stubs |
| Cloud agent `3439` | FP orientation / NDC Y | **Merged** #37 (`854c458`) — VG-40; march NDC Y only |
| Cloud agent `8acc` | WP-E08 | **Merged** #36 (`e5ecd03`) — LOD ring 1 (2×/1× + hysteresis) |
| Cloud agent `bad4` | WP-E05 (full) | **Merged** #32 (`e6c72bf`) — `engine/crates/voxel-upload` |
| Cloud agent `1af5` | walkable camera miss | **Merged** #34 (`232573f`) — demo off-map + look-down; VG-38 |
| Cloud agent `814b` | WP-E07 | **Merged** #28 |
| Cloud agent `a314` | blank walkable render | **Merged** #30 (`8ca7e9ef`) — page-table hash + far-plane fog |
| Cloud agent `9acf` | WP-S01 | **Merged** #24 (`6fea59b`, `voxel-stream`) |
| Cloud agent `6fba` | WP-U01 | **Merged** #26 (`0e6e772`) |
| Cloud agent `ae23` | WP-E12 (crate first) | `engine/crates/voxel-perf-hud`; PR #17. F3/window wire blocked on WP-E04 |
| Cloud agent `198d` | WP-E02 | **Merged** `ab00185` (`voxel-bricks`) |
| Cloud agent `d5f2` | WP-E01 | **Merged** `edc3cc5`; bring-up lock **merged** #11 |
| Cloud agent `a0ba` | WP-C01 | **Merged** `b1a0fa4` |
| Cloud agent `18b3` | WP-T01 | **Merged** `fac0f62` |
| Cloud agent `1fc1` | WP-N01 | **Merged** `8d31a9e`; next N01b |
| Cloud agent `6f8d` | WP-N03 | **Merged** #14 (`voxel-net` Hello client) |
| Cloud agent `8464` | CI | **Merged** `b87f2b4` |
| _(PR #12)_ | D27 unique usernames | **Merged** `a534597` |
| Cloud agent `7095` | WP-I01 | **Merged** #23 (`004907f`) |

## Index briefing (pass verbatim to WP-CH subagents)

Use the codebase-memory index for structural exploration instead of reading
whole files. Call via `execute` in Code Mode. Project ID:
`D-Programming-Voxel-Game` (pass this exact string as `project`). The index
is git-watched (5s poll) — it auto-refreshes after edits/commits.

- `tools["codebase-memory"].search_graph({ project, name_pattern: "^Name$", label: "Class" })`
  — find a symbol's qualified name, file, line range WITHOUT reading the file.
- `tools["codebase-memory"].get_file_outline({ project, file_path })` — cheap
  declaration map of big files (session.rs, menu.rs ~1,100 lines each;
  overlay.rs ~700). Navigate with this instead of full reads.
- `tools["codebase-memory"].get_code_snippet({ project, qualified_name, source_mode: "auto" })`
  — auto-outlines 200+ line containers; `source_mode: "full"` + `start_line`/
  `max_lines` only when the body is truly needed. Never full-read a 30KB+
  file when a snippet answers the question.
- `tools["codebase-memory"].trace_path({ project, function_name, direction: "inbound"|"outbound", depth })`
  — who calls what; map New Game → play flow instead of grepping call sites.
- `tools["codebase-memory"].search_code({ project, pattern, mode: "compact" })`
  — literal text (strings, comments, JSON keys) with graph ranking. Use grep
  only for non-code files (docs, wgsl, json).

Caveats: the graph has no edges for stdlib/wgpu method calls (receiver types
unresolved — `unwrap_or`, `lock`, `create_shader_module` show as unresolved;
normal). Verify call semantics with `get_code_snippet` on the caller. Don't
re-read files already in context; a targeted snippet beats a re-read.

P3 starting points: `trace_path` on `MarchOverlayRenderer.render` (outbound)
for the draw pipeline order; snippets for `MarchOverlayRenderer.new`/`render`.
P4: `get_file_outline` on `game/src/menu.rs`; snippets for `MenuSim.activate`,
`MenuSim.request_play`, `MenuRenderer.render`; `search_code` for
`profile.json` / `meta.json` / `player_summary`.

## Do not

- Start G* before E06 + C02 + U01 (walkable I01 is allowed first without C02/U01)  
- Shrink `homestead_01` envelope below **1280²**  
- Introduce Bevy/Unity as the product stack  
- Edit `.github/` unless you own the CI package  