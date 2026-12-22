# Handoff

## Current

<<<<<<< HEAD
=======
<<<<<<< HEAD
- **PR #136, branch `feat/hq-bodies-frontier-renderer-audit` (2026-12-22): frontier map diversification + renderer audit fixes** (+ the 2026-12-21 animation work, same PR). Villages (houses/barn/shed + ~72 % church, fence/gate/drive), landmarks (windpump/silo/water tower, caps + spacing), boulders + hay bales outside the designed farm — all seed-deterministic, `GENERATOR_VERSION` 33, `PoiKind` appended. Renderer fixes in `voxel-march`: step-readout depth write before the `debug_mode == 3` early return (march.wgsl), eager TAA pipeline, CPU shadow reference rewritten to mirror GPU `heightfield_lit` (`CascadeSplits` removed, `heightfield_taps` 16/28/36), colour `LoadOp::Load` (fullscreen triangle writes every pixel; depth clear kept), `ResidueWindow` single-clone sync. Items 3 (Scatter::flush churn) and 5 (poll_uploads budget) investigated — no bug, no change. **Also fixes the pre-existing red hill test** (`drives_up_a_hill_instead_of_hitting_it`, red on `main` CI since PR #128): the hull scan's bank window now anchors to the wheels' ground contact instead of the rotated frame plane (`voxel-vehicle/src/sim.rs::scan_hull`). **And hardens the net loopback tests** (`game/src/net/tests.rs`): `wait`/`until` budget 4 s → 30 s after `many_field_ops_are_split_and_arrive_whole` flaked on its first-ever CI run (thread starvation on a throttled Linux runner; rerun passed untouched). All gates green; CI green on both platforms (rerun of run 50999180376). Awaiting owner review (animation visual review + frontier drive-by). Details: PROGRESS.md, AI/CHANGELOG.md (2026-12-22 entries).
=======
>>>>>>> 4637744
- **Knee alignment follow-up:** owner rejected v3 appearance. `pose.rs` applied
  ankle roll to the whole shin/foot mesh, displacing the knee. Removed roll;
  added 64-phase knee alignment regression test at walk/run amplitudes. Foot
  follows shin until separately modelled. Review `renders/preview/hank_knee_connected.png`;
  prior v3 approval claims below are superseded. No commit without approval.
<<<<<<< HEAD
=======

- **Walk-cycle knee fix v3 — UNCOMMITTED on `main` (`3d4fd2e`), 2026-12-22: awaiting owner visual sign-off.** The two-segment walk/run animation + HQ organic bodies are already on main (merged via PR #136 `72cb358`, commit `4f06e35`). Owner rejected v1 (oversized ball = ball joint) and v2 (radius-matched cap: "knee bursts out, caves in to the calf") — both were silhouette/taper problems, not cap-mechanism problems. v3 copies the researched voxel-rigging **cap joint**: sphere centred on the hinge, carried by *both* segments (rotation-invariant), radius = limb radius at the hinge **+ 0.25"** ("slightly wider than both limbs"; R15 practice), plus a flattened `leg_radius` taper (0.88+0.16·t^0.9) so the lower leg stays thick and the cap reads as a knee, not a bead on a pipe. Tests: `joint_caps_are_shared_by_both_segments` + new `joint_caps_are_slightly_wider_than_both_limbs`. Also `voxel-preview --phase N` (single stride phase, full panel) for close-ups. Uncommitted: `humanoid.rs`, `voxel-preview/src/main.rs`, + 3 memory files. voxel-character 27/27, all gates green; renders in `renders/preview/` (`*_walk_side_big.png`, `_diag_knee2/3.png`). Do NOT commit without owner approval.

- **PR #133, branch `feat/voxel-props` (2026-12-22): voxel structures + seeded frontier placement — REBASED onto post-#136 `main` (`72cb358`), ready for owner merge.** ~35 structures authored as `VoxelModel`s (`voxel-props` crate, shared leaf crate `voxel-model`), baked into the brick world by `stamp.rs`; `voxel-walkable-map/src/generate/props.rs` owns deterministic placement (field margins, road intersections, hilltops), terrain pads, clipped stamping, tree suppression, core-farm additions and `Landmark`/`Hamlet`/`WaterTower` POIs. Rebase kept #136's village/landmark system as the base and re-applied the props wiring; `PoiKind` union (14 variants, appended for wire safety); `GENERATOR_VERSION` **34** (both PRs had bumped 32→33 with different content — the fingerprint hashes the version only). Phantom CI failure cleared: `unknown_name_panics_with_the_registry` never failed (the panic text in run 50191747911 is captured stderr from the passing `catch_unwind` test); the only real failure was the hill test, fixed on main by #136. Deferred owner-feedback follow-ups stay out of this branch (doors, crop-free footprints, windmill placement/rotor, bush redesign). Details: PROGRESS.md, AI/CHANGELOG.md (2026-12-22 entry).
>>>>>>> 61c8a95 (Fix shin/foot pivot during walk: foot roll no longer displaces the knee)
>>>>>>> 4637744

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

1. **Story & progression docs (WP-D02, branch `docs/story-progression`):**
   `docs/gameplay/STORY_AND_PROGRESSION.md` written + locked docs reconciled
   (VISION rows 8/12/21, FARMING_SIM_LOOP sell economy, ROADMAP, SHOPS lease model,
   DECISIONS D12/D46/D47, USER_REQUIREMENTS). Owner-approved 2026-12-14. **Not pushed.**
   Next: owner review → implementation WPs (quest engine, lease, selling, harvester,
   sleep/time-skip, grass regrowth, fuel cost, enlarged starter fields).
1. **WP-CH player characters (P0–P4 + owner fixes complete, PR #99 updated,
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
1. FPS drops: streaming hitches optimised 2026-12-13; owner to re-check the F3 table. Known next: column-grid re-lay when driving into new ground (re-sends the whole grid + residue, `ColumnSkipGrid::ensure_contains`); world pass 23 ms at 2560×1369.
1. On the owner PC: first New Game (generate + store) and second (cache load) times; FPS while running / driving (no restream hitch expected); try Render Scale 75 %; drive the tractor round the farm (collisions, slopes, fuel); `voxel_game --play-shots shots/` for a quick visual check.
1. Re-verify 3060 farm FPS after #60/#61.  
2. **E11** 3060 acceptance.  
3. S02 after S01; MP: N01b session crypto (N03 Hello client is on `main`).

## Claims

| Agent / human | WP | Notes |
|---|---|---|
<<<<<<< HEAD
| OpenCode session `qwen4` | Frontier diversification + renderer audit fixes | **PR #136** (branch `feat/hq-bodies-frontier-renderer-audit`, 2026-12-22, merged): villages/landmarks/boulders/hay bales (`voxel-walkable-map/src/generate/{village,frontier}.rs`, `GENERATOR_VERSION` 33, `PoiKind` appended, map UI in `game/src/{map_ui,theme}.rs`) + `voxel-march` renderer fixes (march.wgsl depth-before-debug-branch, eager TAA pipeline, shadow.rs GPU-faithful rewrite, colour `LoadOp::Load`, ResidueWindow single-clone sync) + hill-climb vehicle test fix (`voxel-vehicle/src/sim.rs::scan_hull` bank window anchored to wheel ground). All gates green, zero failures. See PROGRESS.md |
| OpenCode session `qwen4` | WP-CH body proportions + HQ sculpt + walk animation | **PR #136** (branch `feat/hq-bodies-frontier-renderer-audit`, 2026-12-21 work, merged): thicker limbs (5×5 avg), deeper torso (12×8), heads 11 (male)/10 (female), centred neck column; organic re-sculpt: implicit surfaces at `RES = 2` cells/inch, scale baked in `pose.rs`, limbs on rig anchors; then two-segment limbs (10 parts) with knee/elbow/ankle articulation — gait in `pose.rs`, `ANKLE_Y` in `rig.rs`, split frames in `humanoid.rs`, drawer cap 96. `voxel-preview --walk` strips. Knee fix v3 2026-12-22: researched cap joint — pivot-centred sphere cap carried by both limb segments, radius = limb radius at the hinge + 0.25" ("slightly wider than both limbs"), flattened leg taper (`joint_cap`, `knee_joint_r`, `elbow_joint_r`, `leg_radius`/`arm_radius` in `humanoid.rs`). Crate 27/27, fmt/clippy/workspace green. Files: `voxel-character/src/{character,characters,humanoid,rig,pose,draw}.rs`, `tools/crates/voxel-preview/` |
| OpenCode session `qwen4` | Voxel structures library | **PR #133 open** (branch `feat/voxel-props`, rebased onto post-#136 `main` 2026-12-22); owner approval pending. Stages 0–2 complete; Stage 3 integrated. Shared `voxel-model` leaf crate removes the vehicle/field/map cycle; map generator owns seeded frontier/core props, terrain pads and POIs. Owner-approved to PR as-is; follow-up notes in `PROGRESS.md`: operable barn doors, clear structure footprints, context-driven corner placement, no field trees, remove/redesign bush, improve functional windmill rotor. Frontier visual review remains. Plan: `C:\Users\WarBringerLT\.opencode\plan\voxel-structures-plan.md` |
=======
<<<<<<< HEAD
| OpenCode session `qwen4` | Frontier diversification + renderer audit fixes | **PR #136** (branch `feat/hq-bodies-frontier-renderer-audit`, 2026-12-22): villages/landmarks/boulders/hay bales (`voxel-walkable-map/src/generate/{village,frontier}.rs`, `GENERATOR_VERSION` 33, `PoiKind` appended, map UI in `game/src/{map_ui,theme}.rs`) + `voxel-march` renderer fixes (march.wgsl depth-before-debug-branch, eager TAA pipeline, shadow.rs GPU-faithful rewrite, colour `LoadOp::Load`, ResidueWindow single-clone sync) + hill-climb vehicle test fix (`voxel-vehicle/src/sim.rs::scan_hull` bank window anchored to wheel ground). All gates green, zero failures. Owner review pending. See PROGRESS.md |
| OpenCode session `qwen4` | WP-CH body proportions + HQ sculpt + walk animation | **PR #136** (branch `feat/hq-bodies-frontier-renderer-audit`, 2026-12-21 work): thicker limbs (5×5 avg), deeper torso (12×8), heads 11 (male)/10 (female), centred neck column; organic re-sculpt: implicit surfaces at `RES = 2` cells/inch, scale baked in `pose.rs`, limbs on rig anchors; then two-segment limbs (10 parts) with knee/elbow/ankle articulation — gait in `pose.rs`, `ANKLE_Y` in `rig.rs`, split frames in `humanoid.rs`, drawer cap 96. `voxel-preview --walk` strips. Crate 25/25, fmt/clippy/workspace green. Owner visual review pending. Files: `voxel-character/src/{character,characters,humanoid,rig,pose,draw}.rs`, `tools/crates/voxel-preview/`. See PROGRESS.md |
=======
| OpenCode session `qwen4` | Frontier diversification + renderer audit fixes | **PR #136** (branch `feat/hq-bodies-frontier-renderer-audit`, 2026-12-22, merged): villages/landmarks/boulders/hay bales (`voxel-walkable-map/src/generate/{village,frontier}.rs`, `GENERATOR_VERSION` 33, `PoiKind` appended, map UI in `game/src/{map_ui,theme}.rs`) + `voxel-march` renderer fixes (march.wgsl depth-before-debug-branch, eager TAA pipeline, shadow.rs GPU-faithful rewrite, colour `LoadOp::Load`, ResidueWindow single-clone sync) + hill-climb vehicle test fix (`voxel-vehicle/src/sim.rs::scan_hull` bank window anchored to wheel ground). All gates green, zero failures. See PROGRESS.md |
| OpenCode session `qwen4` | WP-CH body proportions + HQ sculpt + walk animation | **PR #136** (branch `feat/hq-bodies-frontier-renderer-audit`, 2026-12-21 work, merged): thicker limbs (5×5 avg), deeper torso (12×8), heads 11 (male)/10 (female), centred neck column; organic re-sculpt: implicit surfaces at `RES = 2` cells/inch, scale baked in `pose.rs`, limbs on rig anchors; then two-segment limbs (10 parts) with knee/elbow/ankle articulation — gait in `pose.rs`, `ANKLE_Y` in `rig.rs`, split frames in `humanoid.rs`, drawer cap 96. `voxel-preview --walk` strips. Knee fix v3 2026-12-22: researched cap joint — pivot-centred sphere cap carried by both limb segments, radius = limb radius at the hinge + 0.25" ("slightly wider than both limbs"), flattened leg taper (`joint_cap`, `knee_joint_r`, `elbow_joint_r`, `leg_radius`/`arm_radius` in `humanoid.rs`). Crate 27/27, fmt/clippy/workspace green. Files: `voxel-character/src/{character,characters,humanoid,rig,pose,draw}.rs`, `tools/crates/voxel-preview/` |
| OpenCode session `qwen4` | Voxel structures library | **PR #133 open** (branch `feat/voxel-props`, rebased onto post-#136 `main` 2026-12-22); owner approval pending. Stages 0–2 complete; Stage 3 integrated. Shared `voxel-model` leaf crate removes the vehicle/field/map cycle; map generator owns seeded frontier/core props, terrain pads and POIs. Owner-approved to PR as-is; follow-up notes in `PROGRESS.md`: operable barn doors, clear structure footprints, context-driven corner placement, no field trees, remove/redesign bush, improve functional windmill rotor. Frontier visual review remains. Plan: `C:\Users\WarBringerLT\.opencode\plan\voxel-structures-plan.md` |
>>>>>>> 61c8a95 (Fix shin/foot pivot during walk: foot roll no longer displaces the knee)
>>>>>>> 4637744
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
