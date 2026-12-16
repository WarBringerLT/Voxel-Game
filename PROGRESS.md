# PROGRESS

## Goal
Windows Raw Input/HID fallback backend so PS5 DualShock/DualSense pads work over Bluetooth (gilrs sees them as "completely not recognized"). Branch `feat/rawinput-bt-fallback` off origin/main @ 6e14ba3. Always-on worker thread; consulted only when gilrs reports no connected pad. Diagnostics: device arrival/removal VID/PID + unknown-report logging. Owner verifies BT fix on real hardware.

## Decisions
- No new deps: existing `windows` 0.62 crate; features added: Win32_UI_Input, Win32_UI_WindowsAndMessaging, Win32_Graphics_Gdi.
- Report layouts VERIFIED (gimx/psdevwiki/dsremap): DualSense USB report 0x01 len 64 (sticks [1-4], hat+face [8], shoulders [9], L2[5]/R2[6]); DualSense-BT + DS4 len 10 (sticks [1-4], hat+face [5], shoulders [6], L2[8]/R2[9]). Disambiguated by length (64=USB, 10=BT/DS4); VID/PID only for diagnostics.
- Sign convention matches gilrs WGI (verified gilrs-core source + gimx "0=up"): walk_forward=(128-rawLY)/128, look_y=(128-rawRY)/128, look_x=(rawRX-128)/128, steer=(rawLX-128)/128, triggers raw/255.
- Worker thread `vx-rawinput`, message-only window (HWND_MESSAGE), RIDEV_INPUTSINK|RIDEV_DEVNOTIFY, usage page 0x01 usage 0x05+0x04. PeekMessageW polling loop (4ms sleep) so Drop's join() never hangs on idle.
- Mirrors directinput_backend worker pattern (Arc<Mutex> snapshot, AtomicBool stop, Drop join). Parser accepts only Sony layouts → never conflicts with gilrs-recognized pads.
- Unrelated fix in voxel-upload: rustc 1.100 deprecated `fetch_update`→`try_update`, but try_update > MSRV 1.87 → kept old name + `#[allow(deprecated)]`.

## Key code
- `engine/crates/voxel-input/src/rawinput_backend.rs` (new): RawInputPad, RawInputBackend, worker, rawinput_wnd_proc, read_raw_input, parse_report/parse_face_dpad/parse_shoulders, log_device_change, encode_wide.
- `engine/crates/voxel-input/src/lib.rs`: InputManager.rawinput field; primary() falls back to rawinput.snapshot() when no connected gilrs pad.
- `engine/crates/voxel-input/Cargo.toml`: windows features.

## Done
- Backend written + compiled; all API facts verified against vendored windows-0.62.2 source.
- Full pre-push gate GREEN: fmt --check, clippy --workspace -D warnings, cargo test --workspace, python tools/voxelize (46 ok), python server (45 ok, 1 skipped).

## Failed
- windows 0.62: `Error::from_win32()` gone (windows-result 0.4.1) → use `Error::from_hresult(HRESULT(GetLastError().0 as i32))`. GetRawInputDeviceInfoW cbSize param is `*mut u32`. GCN_ARRIVAL/GCN_REMOVE not exported → re-enumerate on WM_INPUT_DEVICE_CHANGE.

## Next
- PR #127 opened (https://github.com/WarBringerLT/Voxel-Game/pull/127). Owner tests BT pad on real hardware.
- Deferred after: controller menu navigation (menu.rs, settings_ui.rs, pause.rs, shop.rs, character_select.rs).
