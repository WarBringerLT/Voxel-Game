# PROGRESS

## Goal
Add Windows gamepad + steering-wheel support on `feat/input-gamepad-wheel`: analog input, wheel FFB, rebinding, calibration, FS22-style layouts, docs. Merged updated `origin/main` (PRs #115/#116/#117) into the branch (`091bf8b`); running the pre-push gate, then PR-ready.

## Decisions
- Hybrid backends in `engine/crates/voxel-input`: gilrs 0.11 (Xbox-style pads) + DirectInput 8 via `windows` 0.62 (`#[cfg(windows)]`) for wheels/FFB. All DirectInput COM on the dedicated `vx-wheel` worker (3 s hotplug, ~16 ms poll); sim/render/UI only clone snapshots. Linux compiles clean (cfg gates).
- FFB effects per wheel device: spring/damper/friction = `DICONDITION` with **negative coefficients** (MS convention: positive accelerates steering); idle rumble/plow shake = `DIPERIODIC`; impact = `DICONSTANTFORCE` (150 ms). Axis 0, `DIEFF_OBJECTOFFSETS`. Capability via `GetEffectInfo`; scale by `max_torque/100` × `DI_FFNOMINALMAX`.
- FFB lifecycle: sim publishes `FfbCommand` each tick into `Shared::ffb`; sim ANDs `active` with window focus; worker stops on mismatch/disconnect/drop and expires commands older than `ffb::STALE_AFTER` (250 ms).
- Pad remap: physical→logical in sim_thread right after `controllers.primary()`, **before** wheel merge (wheel bindings already logical). Capture reads raw buttons via `Shared::pad_raw` (InputState only sees remapped). Conflicts swap buttons (`rebind_pad_button`); empty binding list falls back to identity. Analog sticks/triggers stay fixed.
- Known limitation (documented): pad actions fire virtual keys hardcoded to default keyboard bindings; unified keyboard-OR-pad-OR-wheel system declined by owner.

## Key code
- `engine/crates/voxel-input/src/bindings.rs`: `PAD_ACTIONS`, `PadButtonBinding`, `default_pad_bindings()`, `remap_pad_buttons()`, `rebind_pad_button()` (swap + fill) + 4 tests.
- `engine/src/app/handle.rs`: `Shared::{pad_bindings, pad_raw}` + `AppHandle::{set_pad_bindings, pad_buttons}`. `sim_thread.rs`: publishes raw buttons, applies remap before wheel merge.
- `game/src/settings.rs`: `GameSettings.pad_bindings` (serde default, empty-list recovery in `clamp()`).
- `game/src/settings_ui.rs`: `PAD_ACTIONS` (renamed from WHEEL_ACTIONS), `capturing_pad`/`pad_baseline`/`pad_buttons`, capture block in `tick()`, `pad_action()` row dispatch, Controller row_count 14 + 28 px pitch + scroll; 2 new tests.
- `game/src/menu.rs`: `MenuSnapshot.pad_capture`, Controller tab binding rows + `pad_button_name()`; `game/src/session.rs`: pushes `set_pad_bindings` each tick.

## Done
- Commits `0c737c3` (gamepad analog driving + Controller tab), `483cc60` (DirectInput wheel input + calibration), `90e5b29` (wheel FFB), `1b03d52` (memory), `8abb4c8` (gamepad button → action remap + Controller tab capture).
- Full gate green after `8abb4c8`: fmt, clippy `-D warnings`, workspace tests (voxel-input 51, voxel_game 109), voxelize 46 OK, server 36 OK (1 skipped). Docs `CONTROLLER.md`, `INPUT.md`, `STEERING_WHEEL.md` (unchanged), AI/CHANGELOG + HANDOFF updated.
- Merged `origin/main` (`120c546`, PRs #115 leaves / #116 open-world vehicles / #117 condition HUD) into the branch as `091bf8b`. Resolved 3 conflicts: `engine/crates/voxel-vehicle/src/sim.rs` (combined analog-brake/forward logic with main's recoil branch), `docs/README.md` (kept both index rows), `AI/CHANGELOG.md` (kept both entries). fmt clean post-merge.

## Failed
- windows-rs 0.62 structs use PascalCase fields, not snake_case — fixed. Clippy OR-pattern `18 | 19 | 20` → `18..=20`. `for &x in [T; 12]` fails in edition 2021 (by-value iteration) — use `for x in`. `PadButton` has no `Ord` — test uniqueness via HashSet, not sort/dedup.

## Next
- Branch is PR-ready: merged `origin/main` (`091bf8b`), full gate green post-merge (fmt, clippy `-D warnings`, workspace tests, voxelize 46, server 45 OK/1 skipped). Owner to push + open the PR.
- After merge: hardware verification — FFB negative-coefficient sign + per-device torque need a physical wheel; pad remap needs a physical pad. Manual gearbox logic is a later phase (interface exists; do not claim functional manual shifting).
