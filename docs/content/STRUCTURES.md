# Structures and frontier props

The structure catalog lives in `engine/crates/voxel-props`. Models are authored
as shared `voxel_model::VoxelModel`s, with one inch per cell and a ground-centre
frame origin. `voxel-props` supplies palette assignment, quarter-turn
transforms, bounds, and brick stamping. The map generator owns all placement,
terrain shaping, deterministic selection, and POI output.

## Generation contract

- Placement is a pure function of the world seed and `GENERATOR_VERSION`.
  Candidate order, rotations, and model choice use the frontier seed mixer;
  chunk generation order must not affect the result.
- Every structure is stamped from its frame origin at the sampled terrain
  height. Quarter-turn rotation is applied during baking.
- Prop pads blend the natural terrain toward a flat floor at the site height.
  The pad influence is spatially indexed so normal per-column terrain sampling
  does not scan the complete structure catalog.
- Frontier structures must stay outside the designed farm's generation
  envelope. Frontier chunk workers clip every stamped cell to the requested
  map region.
- The farm's fixed props are built with the farmstead; frontier structures are
  built with their seeded frontier chunks. The same placement feeds the
  frontier overview POIs.

## Placement rules

- **Hamlets:** small seed-selected clusters on field land near dirt tracks,
  with houses, a brewery, a well, market stall, and lamp post.
- **Farmsteads:** barns, field sheds, silos, small windpumps, haystacks, and
  carts on field margins; retain separation from asphalt roads and the
  designed farm.
- **Landmarks:** large windmills only at seeded candidates that are local
  terrain highs. Water towers are selected near road intersections.
- **Field details:** scarecrows inside sufficiently large crop fields and
  log piles in sparse frontier locations.
- **Core farm:** fixed, reviewed positions for a small windmill, outhouse,
  well, tool shed, and two haystacks; avoid existing buildings, garden beds,
  parked machinery, and property boundaries.

POI markers include selected hamlets, large windmills, and water towers;
individual yard details do not become map icons. Add new POI kinds at the end
of `PoiKind::ALL` to preserve existing numeric encodings.

Candidate sites are seed-rolled per field and per 4.2k-cube grid cell. Barn
clusters and hamlets use a radial density falloff from the designed farm;
farmstead anchors reserve 1.2k cubes and hamlets 1.5k cubes around their
centres, so two clusters cannot overlap. Anchors are rejected unless they are
near dirt tracks and outside the asphalt clearance. Rotations and offsets are
hashed independently from the seed, and model bounds are kept inside the
world envelope.

## Maintenance

Any change to generated props, terrain pads, or POIs must bump
`voxel_walkable_map::GENERATOR_VERSION`, update the determinism/region tests,
and be visually checked in game. Keep this contract aligned with
`engine/crates/voxel-props/src/AUTHORING.md`; implementation details remain in
the crate rather than duplicated in the docs.
