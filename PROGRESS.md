# PROGRESS

## Goal
Tractor HUD Fuel row shows live L/km (as the old HUD and the harvester do), not km/L.

## Decisions
- `VehicleState::litres_per_km()` = fuel_lph / kmh, 0 when engine off or < 1 km/h; mirrors harvester `litres_per_km()`.

## Key code
- `engine/crates/voxel-vehicle/src/sim.rs`: `VehicleState::litres_per_km()`.
- `game/src/machinery.rs`: `status_stack` Fuel row.

## Done
- Branch `fix/tractor-hud-fuel-lpkm`.

## Failed
- (none)

## Next
- Owner pulls, builds, checks in game.
