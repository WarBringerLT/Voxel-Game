# Controller

**Current Windows implementation (hardware verification pending):** connected
Xbox-style/Bluetooth/PlayStation-style controllers recognized by `gilrs`
can drive analog vehicle steering, right-trigger accelerator and left-trigger
proportional brake. Left stick moves on foot, right stick looks, A jumps,
X enters/exits vehicles, Y toggles the engine, LB hitches, RB changes camera,
D-pad navigates, A confirms, and B/Start goes back or pauses.

Keyboard and mouse still work alongside the pad. Open Settings → Controller
to adjust stick sensitivity and to **rebind the 12 button actions**: click a
row (or press Enter on it), then press the physical pad button you want for
that action. Pressing a button another action already uses swaps the two
bindings, so no action is left unbound. Escape cancels a capture. Bindings
persist in `settings.json` and fall back to the stock mapping if the file is
missing or empty.

Analog channels (left stick, right stick, triggers) are fixed and are not
rebindable. Rumble and non-Windows controller support are **not implemented**.
Behavior depends on the operating system and controller driver; no physical
Xbox, DualShock or DualSense has been verified on this branch.

**Known limitation:** pad actions fire the same virtual keys as the keyboard,
which are bound to the default keyboard layout. Rebinding a keyboard key in
Settings → Controls therefore also changes what that pad action does. A
unified keyboard-OR-pad-OR-wheel binding system is out of scope for this
phase. See [implementation](../architecture/INPUT.md).
