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
remain inert. `ffb.rs` is a pure effect planner; no
hardware FFB, vibration or torque is produced. Linux builds have neither
gilrs nor DirectInput backend to avoid libudev build requirements.

References: [Windows DirectInput](https://learn.microsoft.com/en-us/windows/win32/directx/directinput),
[windows-rs DirectInput8Create signature](https://microsoft.github.io/windows-docs-rs/doc/windows/Win32/Devices/HumanInterfaceDevice/fn.DirectInput8Create.html),
[gilrs Windows notes](https://docs.rs/gilrs/latest/gilrs/).
