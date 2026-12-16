# PROGRESS

## Goal
Restore the fuel-efficiency suffix on the tractor HUD ("Fuel … L (X km/L)"), lost when the per-vehicle status HUD landed. RPM/load-based like the harvester's L/km readout.

## Decisions
- Mirror the harvester pattern: store game-scale `fuel_lph` on `VehicleState` (0 when engine off), expose `km_per_litre()` = kmh / fuel_lph, 0 when engine off or < 1 km/h.
- Tractor line format `"{:.0} / {:.0} L  ({:.1} km/L)"` in `machinery.rs::status_stack`.
- No MP/save impact: all `VehicleState` literals use `..clone()` except `parked`; net snapshots use separate `VehicleHud`.

## Key code
- `engine/crates/voxel-vehicle/src/sim.rs`: `VehicleState.fuel_lph` field; set in `step_towing` engine+fuel block; `VehicleState::km_per_litre()`.
- `game/src/machinery.rs`: `status_stack` Fuel row now has the km/L suffix.
- Reference: harvester `litres_per_km()` in `engine/crates/voxel-vehicle/src/harvester/mod.rs`.

## Done
- Edits in place; `cargo fmt --check` + `cargo clippy -D warnings` clean.
- `cargo test -p voxel-vehicle --lib`: 47/49 pass. The 2 failures (`drives_off_a_ledge_falls_and_lands`, `drives_up_a_hill_instead_of_hitting_it`) reproduce on the clean tree (git stash) → pre-existing, unrelated to fuel change.

## Failed
- History check: tractor HUD never had a km/L suffix (added bare in 690b302); only the harvester got one in 71db192.
- Pre-existing test failures above (terrain physics, branch 919a8b4) — not fixed here, out of scope.

## Next
- Await full `cargo test --workspace`; then commit the fuel HUD fix.