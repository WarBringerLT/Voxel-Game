# Input implementation (current branch)

`engine/crates/voxel-input` holds controller polling and pure input shaping.
On Windows, `gilrs` is polled in `engine/src/app/sim_thread.rs` once per fixed
tick; the engine attaches a neutral snapshot if the window has lost focus.
The poller reads connected pads, two analog triggers (`LeftTrigger2` and
`RightTrigger2`) and sticks. Disconnect yields neutral input. Keyboard/mouse
remain independent in `engine/src/input.rs`; controller menu edges are kept
separate from physical keyboard edges. Windows hardware testing is pending.

`game/src/drive.rs::drive_input` feeds analog throttle/steering/braking into
`voxel-vehicle`. W/S retain their original digital behavior. Analog throttle
alone accelerates forward; a partial brake scales deceleration; space remains
the full-strength brake. Physics tests cover the analog effect. The snapshot
currently selects the first connected pad, not multiple devices.

On-foot left stick moves and right stick looks. A jumps; X interacts; Y
toggles vehicle engine; LB handles hitch, RB camera. Start/B return/back;
D-pad navigates menus; A confirms. The existing keyboard bind remains
functional. Controller buttons are currently a fixed layout, **not**
rebindable. The wheel settings UI persists values but the wheel has **no
hardware backend**: no wheel or shifter enumeration, pedal binding, calibration
wizard UI, force output, device deduplication or hotplug for wheels. The
Linux build uses a no-controller stub to avoid libudev build requirements.

Do not expose FFB as working: `voxel-input/src/ffb.rs` only calculates a
hardware-free effect plan; no device is opened and no torque is issued.
`presets.rs` is an unused, tentative lookup table and cannot establish
compatibility. Transmission selection is stored only; there is no manual
gearbox. Further implementation must check device capabilities, safely stop
all effects on focus loss/disconnect/exit, and test on actual devices.

References: [gilrs Windows/platform and polling docs](https://docs.rs/gilrs/latest/gilrs/);
[Microsoft DirectInput overview](https://learn.microsoft.com/en-us/windows/win32/directx/directinput);
[Logitech G923 product](https://www.logitechg.com/en-us/products/driving/g923-trueforce-sim-racing-wheel.html).
