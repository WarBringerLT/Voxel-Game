# PROGRESS

## Goal
Finish a focused Windows DirectInput wheel vertical slice on `feat/input-gamepad-wheel`, preserving gamepad/keyboard and no fake FFB claims.

## Decisions
- `windows` crate 0.62 DirectInput8 on a dedicated `vx-wheel` thread. Only the worker enumerates/opens/polls devices, every ~3 seconds for hotplug and ~16 ms for readings. The sim consumes short snapshots; no DirectInput calls on render/sim/UI.
- Stable HID path (fallback instance GUID), VID/PID from DirectInput product GUID, wheel classification by device type (and joystick class plus wheel-related name), XInput mirror path `IG_` excluded; no name-only pad dedup. Other WGI duplicate paths cannot yet be proved identical to gilrs and require hardware verification.
- Unknown wheel pedal axes default unbound, never assume G923 X/Y/Z. Bind each from movement relative to rest; capture computes invert/rest before enabling vehicle propulsion. Pure mapping uses per-pedal shaping, steering offset/sensitivity, clutch only with H-shifter mode. FFB and manual gearbox remain absent.

## Key code
- `engine/crates/voxel-input/src/directinput_backend.rs`: worker, DirectInput8 enumeration, device path, data format, axes/buttons/POVs, live polling.
- `engine/crates/voxel-input/src/wheel.rs`: pure profile and selected-wheel shaping.
- `engine/src/app/sim_thread.rs`: merges pad + wheel + keyboard snapshot, neutral on focus loss.
- `game/src/settings_ui.rs` and `game/src/menu.rs`: Wheel tab live device/axis selection, capture and pedal wizard UI.
- `game/src/settings.rs::WheelSettings::profile`: persistent assignments and shaping config.

## Done
- Audited prior slice 0c737c3; Context7 Windows DirectInput and winit docs consulted before API edits; verified installed windows-rs signatures and GLFW zlib reference for optional data format.
- Windows `cargo check --workspace`, `cargo test --workspace`, fmt and clippy passed; Python voxelize (46) and server (36, one skipped) passed. Later focused wheel and UI tests and final fmt/clippy passed.
- Added selected-wheel button/POV capture to gamepad-style actions, with persistence and a scroll-hit test; docs and AI memory updated. Unrelated pre-existing untracked artifacts untouched.
- Committed this Windows wheel-input phase on `feat/input-gamepad-wheel`; no push or PR.

## Failed
- First full Rust run failed one float-exact test (`0.9999999` vs `1.0`), fixed with tolerance. Clippy flagged a POV sentinel initializer, fixed. No physical wheel test yet.

## Next
- Test with a real wheel (axis order, optional DIJOYSTATE2 objects, acquire/hotplug and WGI aliases). FFB, manual shifting and verified hardware-specific profiles remain later work; Linux target was not installed locally.
