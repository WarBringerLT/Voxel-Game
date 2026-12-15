# Controller

**Current Windows implementation (hardware verification pending):** connected
Xbox-style/Bluetooth/PlayStation-style controllers recognized by `gilrs`
can drive analog vehicle steering, right-trigger accelerator and left-trigger
proportional brake. Left stick moves on foot, right stick looks, A jumps,
X enters/exits vehicles, Y toggles the engine, LB hitches, RB changes camera,
D-pad navigates, A confirms, and B/Start goes back or pauses.

Keyboard and mouse still work alongside the pad. Open Settings → Controller
to adjust stick sensitivity. These default buttons are fixed today; controller
button/axis rebinding, rumble and non-Windows controller support are **not
implemented**. Behavior depends on the operating system and controller
driver; no physical Xbox, DualShock or DualSense has been verified on this
branch. See [implementation](../architecture/INPUT.md).
