# Steering Wheel

Settings → Steering Wheel stores accelerator, brake and clutch max travel,
invert and deadzone; steering angle/sensitivity; transmission choice; and an
FFB strength preference. **These controls are not connected to wheel hardware
yet.** There is no wheel/pedal/shifter enumeration, calibration wizard UI,
FFB transmission, torque or shifting implementation. Logitech G923 (Xbox and
PlayStation), Moza and third-party compatibility is **not established**.

The tested pure shaping function maps `60%` max travel to full output at 60%
physical press; `100%` defaults to linear. Each pedal's rest position,
invert and deadzone can be represented independently. A pure calibration
wizard state machine exists, but cannot be started from the UI. Clutch has
no effect on automatic/sequential driving, and manual gears do not exist.
The physics engine does support proportional analog braking, but wheel
pedals do not yet supply that input. The stored FFB controls do not drive a
wheel motor (including TRUEFORCE).

Consult your device maker for driver setup; do not assume support based
on USB name or vendor alone. Logitech lists separate [G923 platform
editions](https://www.logitechg.com/en-us/products/driving/g923-trueforce-sim-racing-wheel.html);
its product features do not imply this game has integrated them. See
[implementation and remaining work](../architecture/INPUT.md).
