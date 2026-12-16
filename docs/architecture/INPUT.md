# Input implementation

On Windows `gilrs` polls controllers at the fixed simulation tick. A
DirectInput8 worker (`engine/crates/voxel-input/src/directinput_backend.rs`)
enumerates attached wheel candidates roughly every three seconds, polls
approximately every 16 ms, and publishes raw axes, buttons and POVs. Window
focus loss neutralizes the sim input. The UI/render/sim threads never execute
DirectInput discovery or reads.

DirectInput devices are identified by their HID interface path (instance GUID
fallback), with vendor/product IDs exposed when reported. A device must have
the driving type, or joystick type **and** a wheel-related product description.
XInput mirror paths (`IG_`) are excluded; name alone is not a dedup key. The
gilrs WGI API does not provide an equivalent unique HID path for all pads:
dual-exposed third-party devices remain a **hardware-verification risk**.
No physical G923, Moza or other wheel was tested on this branch. Axis layout
is deliberately not hardcoded by model.

`engine/crates/voxel-input/src/wheel.rs::map_wheel` shapes a chosen wheel's
steering and assigned pedal axes. Unassigned pedals read zero.
`game/src/settings_ui.rs` supports choosing a device, capturing axes by moving
them, binding wheel buttons/POV directions to gamepad-style actions by pressing
them, and a rest/press/release pedal calibration wizard. Travel (default 100%,
60% travel = full output at 60% press), deadzone and invert are per pedal;
capture measures rest and invert before connecting an axis to propulsion.
Settings persist in `settings.json`. The wheel input is merged with the
first gamepad and keyboard in `engine/src/app/sim_thread.rs`, with max
throttle/brake and clamped additive steering.

`game/src/drive.rs` feeds analog throttle without a held keyboard key and
proportional brake into `voxel-vehicle`; W/S/space behavior stays available.
Clutch is ignored unless the saved transmission mode is HShifter; **no
manual gearbox has been implemented**. Configured wheel buttons/POVs join
gamepad actions (face, shoulder, Start/Select and D-pad); unbound controls
remain inert.

Gamepad button remap: the Controller tab captures a physical pad button for
each of the 12 logical actions (`voxel_input::bindings::PadButtonBinding`,
identity by default). The sim thread remaps the pad snapshot with
`bindings::remap_pad_buttons` right after `controllers.primary()` and before
the wheel merge — wheel bindings are already logical and are not remapped.
Capture reads raw physical buttons published by the sim thread
(`Shared::pad_raw` → `AppHandle::pad_buttons()`), because `InputState` only
sees the remapped set; conflicts swap buttons so no action is left unbound.
Analog triggers and sticks stay fixed. **Known limitation:** pad actions fire
virtual keys hardcoded to the default keyboard bindings, so rebinding the
keyboard key for an action breaks that action on the pad too; a unified
keyboard-OR-pad-OR-wheel binding system is out of scope for this phase.

Force feedback: while driving, `game/src/session.rs` publishes one
`voxel_input::ffb::FfbCommand` per tick into a shared slot (`Shared::ffb`)
carrying the engine/rpm, plowing and collision signals plus the user's
`FfbSettings`. `ffb.rs::effect_plan` is a pure planner mapping those to
normalized effect magnitudes. The DirectInput worker consumes the slot and
`directinput_backend.rs::WheelEffects` drives the device: `DICONDITION`
effects for spring, damper and friction (with **negative coefficients**, the
documented convention so the wheel resists rather than accelerates its
steering), `DIPERIODIC` for idle rumble and plow shake, and `DICONSTANTFORCE`
for impact kicks, all scaled by `max_torque` and capability-checked with
`GetEffectInfo`. Effects stop on focus loss (the sim ANDs `active` with window
focus), device disconnect (`Device::drop`), and stale commands the simulation
stopped publishing (`ffb::STALE_AFTER`). The whole path is **pending physical
verification**, including the sign convention. Linux builds have neither gilrs
nor DirectInput backend to avoid libudev build requirements.

References: [Windows DirectInput](https://learn.microsoft.com/en-us/windows/win32/directx/directinput),
[windows-rs DirectInput8Create signature](https://microsoft.github.io/windows-docs-rs/doc/windows/Win32/Devices/HumanInterfaceDevice/fn.DirectInput8Create.html),
[gilrs Windows notes](https://docs.rs/gilrs/latest/gilrs/).
