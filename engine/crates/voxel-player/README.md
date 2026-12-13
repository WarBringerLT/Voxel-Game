# voxel-player (WP-P00)

First-person player controller: gravity, walk/sprint, jump (half the 1.7 m standing height, 0.85 m), auto-step one cube, swept upright AABB collision against `voxel-bricks` solids, and camera pose (eye + yaw + pitch in voxel units). One jump press launches once, and only while grounded.

## Integration

- **Spawn:** `PlayerController::snap_to_world(&BrickMap)` after construction so feet sit on solid and `grounded` is correct.
- **Fixed step:** `PlayerController::fixed_update(dt, &PlayerInput, &BrickMap)` at 60 Hz.
- **Render snapshot:** `PlayerController::camera_pose()` → `CameraPose { eye, yaw, pitch }` for `SimView` / E06.
- **Input:** Map `InputState` + `KeyCode` axes into [`PlayerInput`](src/input.rs); no winit dependency in this crate.
- **Collision:** Segmented swept upright AABB vs `is_solid_at` / `box_hits_solid`; last-safe binary search (no floor embed); penetration resolve; 1-cube auto-step.

See [PHYSICS.md](../../../docs/architecture/PHYSICS.md) and [ENGINE.md](../../../docs/architecture/ENGINE.md) § Heading and camera pose.