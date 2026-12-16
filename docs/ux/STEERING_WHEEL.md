# Steering Wheel

On Windows, Settings → Steering Wheel lists DirectInput wheels and live axis
values. Choose the device, then select Steering, Accelerator, Brake or Clutch
axis and move that physical control to bind it. Unbound pedals stay at zero.
Capture records the axis rest and inversion to prevent uncommanded throttle.
Each pedal has separate max-travel, invert and deadzone settings; default
100% travel is linear, while 60% maps a 60% press to full effect. A bound
brake supplies proportional deceleration to vehicle physics.

After binding accelerator and brake, choose **Calibrate pedals**. Hold the
pedals still during Rest, then press and release each as prompted. Clutch is
included only if a clutch axis was assigned. Esc cancels capture or calibration.
Choose the selected device again if unplugged/replaced; a selected device
does not silently switch to another wheel.

Scroll to the Wheel action rows, click an action and press a physical wheel
button or move a POV direction to bind it. Press Backspace during capture to
clear the mapping; Esc cancels. Bound controls share the corresponding gamepad
menu/driving action. Assignments apply only to the selected wheel.

## Force feedback

When a wheel with force-feedback effects is selected and you are driving, the
game publishes a force-feedback intent every tick and the DirectInput worker
applies it. The Wheel tab exposes the controls:

- **FFB enabled** — master switch.
- **FFB strength** — overall scale for every effect.
- **FFB stiffness** — centering spring; resists turning away from centre.
- **FFB damping** — resists fast steering motion.
- **FFB max torque** — device torque scale (`%` of the wheel's nominal range).
- **Idle rumble** — engine-on vibration that grows with engine speed.
- **Plow shake** — shake plus a little drag while an attached tool works the
  field and the tractor moves.
- **Impact kick** — a brief constant-force jolt on collisions.

Effects are capability-detected: a wheel that cannot create an effect simply
reports no force feedback and nothing is sent. Force feedback stops whenever
the window loses focus, the player leaves the vehicle, the device is
unplugged, or the simulation stops publishing (for example after returning to
the menu), so no force can linger. Spring, damper and friction use DirectInput
condition effects with **negative coefficients** — the documented convention
for a wheel that should resist rather than accelerate its steering — while
rumble and impact use periodic and constant-force effects. This sign choice
and the per-device torque scaling are **pending physical verification**.

**Hardware verification pending:** actual axes, button layouts, effect support
and driver behaviour vary. Neither G923 edition nor Moza nor generic
third-party wheels have been physically tested with this build, including the
force-feedback path. Gear paddles and H-shifters cannot change gears.
Transmission mode persists but there is no manual gearbox. Consult the
device's driver documentation; do not assume support from a USB product name.
Logitech lists separate [G923 platform editions](https://www.logitechg.com/en-us/products/driving/g923-trueforce-sim-racing-wheel.html).

See [implementation and limitations](../architecture/INPUT.md).
