# PROGRESS

## Goal
Implement controller and steering-wheel input on `feat/input-gamepad-wheel`; keep keyboard behavior and report hardware limitations honestly.

## Decisions
- Audited cancelled agent's untracked `engine/crates/voxel-input/` and `Cargo.lock`; retained pure shaping/calibration/FFB-plan tests and Windows gilrs backend. Removed missing DirectInput/FFB implementation references and unwarranted claims. Linux keeps a stub to avoid libudev build dependency.
- Windows gamepad polling runs on the simulation thread at fixed ticks; unfocused input is neutral. Analog accelerator without keys drives forward; W/S retain full-travel behavior.
- Wheel enumeration, FFB effects, H-shifter and settings tabs are not wired; do not claim hardware support until implemented.

## Key code
- `engine/crates/voxel-input/src/gilrs_backend.rs::read_gamepad`: normalized axes; analog triggers use Trigger2.
- `engine/src/app/sim_thread.rs::SimThread::run_loop`: poll gamepads and attach snapshot to tick.
- `game/src/drive.rs::drive_input`: merge controller and keyboard.
- `engine/crates/voxel-vehicle/src/sim.rs::VehicleState::step_towing`: analog acceleration and brake.

## Done
- Read repo contracts and audited uncommitted work before edits. `cargo check --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` passed on Windows (before latest unit tests).
- Added controller virtual menu buttons, on-foot stick movement/look, standalone controller and wheel preference tabs, persistence tests, and truthful documentation at `docs/architecture/INPUT.md`, `docs/ux/CONTROLLER.md`, `docs/ux/STEERING_WHEEL.md`.
- `cargo test --workspace` passed, including new analog physics and `voxel-input` pure tests. Follow-up focused tests for pad edges/focus and settings persistence passed. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` passed. Python suites: voxelize 46 pass; server 36 pass (1 skipped).

## Failed
- Original partial `voxel-input` did not compile (missing DirectInput module and calibration `map` signature).

## Next
- Commit this verified incremental slice; parent/polish agent: implement wheel backend, rebinding, device list and real calibration UI, FFB with safe lifecycle, and transmission gearbox separately. Windows hardware verification pending.
