# PROGRESS

## Goal
Add Windows gamepad + steering-wheel support on `feat/input-gamepad-wheel`: analog input, wheel FFB, rebinding, calibration, FS22-style layouts, docs. FFB phase wiring is done; hardware verification pending.

## Decisions
- Hybrid backends in `engine/crates/voxel-input`: gilrs 0.11 (Xbox-style pads) + DirectInput 8 via `windows` 0.62 (`#[cfg(windows)]`) for wheels/FFB. All DirectInput COM on the dedicated `vx-wheel` worker (3 s hotplug, ~16 ms poll); sim/render/UI only clone snapshots. Linux compiles clean (cfg gates).
- FFB effects per wheel device: spring/damper/friction = `DICONDITION` with **negative coefficients** (MS convention: positive accelerates steering); idle rumble/plow shake = `DIPERIODIC`; impact = `DICONSTANTFORCE` (150 ms). Axis 0, `DIEFF_OBJECTOFFSETS`. Capability via `GetEffectInfo`; scale by `max_torque/100` × `DI_FFNOMINALMAX`.
- FFB lifecycle: sim publishes `FfbCommand` each tick into `Shared::ffb`; sim ANDs `active` with window focus; worker stops on mismatch/disconnect/drop and expires commands older than `ffb::STALE_AFTER` (250 ms) so a stale `active` can't run in menus.
- Pedals default unbound; capture records rest/invert before propulsion. No name-only dedup (`IG_` XInput mirrors excluded).

## Key code
- `engine/crates/voxel-input/src/ffb.rs`: `FfbCommand`/`FfbSlot`/`FfbState`/`FfbSettings`/`EffectPlan`/`effect_plan`/`STALE_AFTER` (pure, unit-tested).
- `engine/crates/voxel-input/src/directinput_backend.rs`: `WheelEffects` engine (setup/update/stop_all, impact edge latch), worker consumes ffb slot, `open_device` creates effects, `read_device` sets `ffb` capability.
- `engine/src/app/handle.rs`: `Shared::ffb` + `AppHandle::set_ffb`. `sim_thread.rs`: passes slot, focus-gates `active`.
- `game/src/machinery.rs`: `driven_rpm_frac()`, `working_active()`. `game/src/session.rs`: publishes `FfbCommand` each tick in the play branch.
- `game/src/settings_ui.rs` + `menu.rs`: Wheel tab FFB rows (enabled/strength/stiffness/damping/max torque/idle rumble/plow shake/impact kick); rows 17–24, calibrate 25, actions 26–37.

## Done
- Commits `0c737c3` (gamepad analog driving + Controller tab), `483cc60` (DirectInput wheel input + calibration), `90e5b29` (wheel force feedback).
- Gate green: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace` (incl. new `ffb_rows_round_trip_and_toggles_have_no_slider`). Docs `STEERING_WHEEL.md` + `INPUT.md` updated.

## Failed
- windows-rs 0.62 structs use PascalCase fields (`lPositiveCoefficient`, `dwMagnitude`), not snake_case — fixed. Clippy flagged consecutive OR pattern `18 | 19 | 20` → range `18..=20`.

## Next
- Controller rebinding phase (remap gamepad buttons/axes for on-foot + driving actions). Then polish: hotplug edge cases, hardware verification notes, full pre-push gate incl. Python suites. Negative-coefficient sign + per-device torque need physical wheel verification.
