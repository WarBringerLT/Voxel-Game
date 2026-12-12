# voxel-vehicle

Drivable vehicles for the walkable farm.

| Module | What |
|---|---|
| `model` | `VoxelModel`: dense voxel grid + material palette (colour, glass, lamp) |
| `mesh` | Face-culled mesh with per-vertex ambient occlusion; opaque + glass index ranges |
| `tractor` | The farm tractor model (~4.9 × 3.1 × 3.3 m) and its drive spec |
| `sim` | Kinematic bicycle drive on the brick world: wheel ground contacts, pitch/roll, collisions, engine, fuel |
| `collide` | `SolidWorld` wrapper so the player collides with (and stands on) vehicles |
| `draw` | Raster pass after the marcher, depth-tested against the march's reverse-Z depth |

Vehicles are **not** baked into the brick world: they move every tick without
re-uploading bricks.
