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

**Hardware verification pending:** actual axes, button layouts and driver
support vary. Neither G923 edition nor Moza nor generic third-party wheels
have been physically tested with this build. Gear paddles and H-shifters
cannot change gears.
Transmission mode persists but there is no manual gearbox. FFB strength is
saved only: **no force, vibration or torque is sent** (including TRUEFORCE).
Consult the device's driver documentation; do not assume support from a USB
product name. Logitech lists separate [G923 platform editions](https://www.logitechg.com/en-us/products/driving/g923-trueforce-sim-racing-wheel.html).

See [implementation and limitations](../architecture/INPUT.md).
