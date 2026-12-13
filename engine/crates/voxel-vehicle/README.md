# voxel-vehicle

Drivable vehicles for the walkable farm.

| Module | What |
|---|---|
| `model` | `VoxelModel`: dense voxel grid + material palette (colour, glass, lamp) |
| `mesh` | Face-culled mesh with per-vertex ambient occlusion; opaque + glass index ranges |
| `tractor` | The farm tractor model (~4.9 × 3.1 × 3.3 m) and its drive spec |
| `tractors` | Catalog: utility, mower and field tractors in the same look, plus front and rear hitch points |
| `implements` | Towed and front-mounted tools, including the tutorial mower, collector, and trailer |
| `sim` | Kinematic bicycle drive on the brick world: wheel ground contacts, pitch/roll, collisions, engine, fuel |
| `collide` | `SolidWorld` wrapper so the player collides with (and stands on) vehicles |
| `draw` | Raster pass after the marcher, depth-tested against the march's reverse-Z depth |

Vehicles are **not** baked into the brick world: they move every tick without
re-uploading bricks.

## Hitch contract

Every catalog tractor publishes a front hitch and a rear hitch in vehicle
space: origin at the rear-axle centre on the ground, `+x` right, `+y` up,
`+z` forward, units cubes (1 inch). An attachment meets a hitch by putting
its mating pin on that point, with its forward axis along the tractor's
forward axis.

| Hitch | Mount | Who uses it |
|---|---|---|
| Rear | `HitchMount::RearDrawbar` | Trailed tools. On the mid tractor this is `tractor_hitch()`. |
| Front | `HitchMount::FrontThreePoint` | Front tools. |

The mid tractor keeps its current bumper; `tractor_front_hitch()` is the
bumper centre so a front tool still has a defined pin. Catalog tractors have
either a weight block with a pin or a front three-point (two lower arms, a
top link and a centre pin) ahead of the nose; any front tool can use either.

### Catalog (`tractors.rs`)

| Kind | Id | Look | Handling vs mid |
|---|---|---|---|
| `Mid` | `mid` | hand-authored red glass cab (`tractor.rs`) | baseline |
| `MidCompact` | `mid_compact` | mid look, smaller | faster, quicker pull, tighter turn, stops sooner; light, so loads slow it more |
| `MidPro` | `mid_pro` | mid look, bigger, front weights | faster, more pull, stronger brakes |
| `Classic` | `classic` | green open station, ROPS canopy, front three-point | a bit faster, most nimble |
| `Titan` | `titan_4wd` | blue 4WD, near-equal wheels, rear duals | fastest, most pull, best brakes, heavy |

Every tractor is drivable: walking up to a parked one and pressing F makes
it the active tractor (`Machinery::take_parked`); the previous one parks
where it stands and implements are unhitched.

**Adding a tractor:** add a `TractorKind` variant (and to `ALL` / `NEW`)
and one `Look` arm in `look()` (id, name, blurb, price, geometry, `Cab`,
`FrontEnd`, `Paint`, `Tuning`). Shop stock, the F8 spawn row, renderer
meshes, collision, hitch points and driving all read the catalog.
