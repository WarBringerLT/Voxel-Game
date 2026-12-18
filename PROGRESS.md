# PROGRESS

## Goal
Voxel structures/props library (`engine/crates/voxel-props`): author ~35 structures (windmills, brewery, houses, outhouses, fences, tools…) as `VoxelModel`s, visually review them, then integrate into the map generator (core farm + seeded frontier placement). Plan: `C:\Users\WarBringerLT\.opencode\plan\voxel-structures-plan.md`.

## Decisions
- Author as `VoxelModel` (voxel-vehicle), **bake into bricks** via `stamp.rs` — collision/LOD/shadows/streaming work for free. Windmill blades static in stage 1.
- Tools = world props first (stuck-in-ground, head-down poses, origin at ground centre); hand-item use is future.
- **Scale: 1 cell = 1 inch; real feet ×12.** Game buildings are hundreds of cells (barn eave y+271). `AUTHORING.md` has the size table. Shared `VoxelModel`/material types now live in `engine/crates/voxel-model`; `voxel-vehicle` re-exports them.
- Roof pattern (from outhouse + farmstead `Roof`): gable triangle fills wall layers *below* the roof slab; slab (4–6 cells) sits on top; never overwrite slab.
- Subagents proved unreliable (repeated infra timeouts); orchestrator authored the remaining models directly.
- Placement: core farm additions + frontier placement system (hamlets, farmsteads, landmarks, field details).
- **Rotation (implemented)**: `stamp_rotated(world, model, at, turns)` in stamp.rs rotates at bake time (no materialization — windmill_big frame ~153M cells); `rotate_quarter(model, turns) -> VoxelModel` in `voxel-props/src/transforms.rs` as a tested public primitive; both share `pub(crate) rotate_point(x,y,z,turns)`. Quarter-turn map `(x,y,z)→(z,y,−x)`; rot 0 faces +Z, 1→+X, 2→−Z, 3→−X. `stamped_bounds_rotated` rotates content-box corners for tight bounds.
- **Stage 3 design/implementation**: `generate/props.rs` owns deterministic placement, spatially indexed terrain pads, chunk baking, core farm additions, and landmark/hamlet POIs. `voxel-model` breaks the prior `walkable-map → props → vehicle → field → walkable-map` cycle. Prop stamps use `region::set` so chunk/region clipping applies per voxel. Haystacks sit one voxel above their support because CropHay is walk-through flora.

## Key code
- `engine/crates/voxel-props/src/blocks.rs` — `Block` enum ↔ blocks.toml (62 blocks, `mat()` = index+1). **No `WoodPlank`** — use `BarnPlank` etc.
- `.../palette.rs` — `standard_palette()` installs one material per block.
- `.../checks.rs` — `assert_grounded` (6-connected flood from y=0 layer), `assert_symmetric_x`, `assert_valid_palette`.
- `.../stamp.rs` — `stamp(world, model, at) -> u64`, `stamped_bounds`, `stamp_rotated(world, model, at, turns)`, `stamped_bounds_rotated`.
- `.../transforms.rs` — `rotate_point(x,y,z,turns)` + `rotate_quarter(model, turns)` (tested).
- `.../preview.rs` + `src/bin/props_preview.rs` — software rasterizer → 6-view PNG contact sheet (front, back, west, east, top, iso).
- `.../structures/outhouse.rs` — reference structure (48×48 footprint, 84 walls, 114 ridge).
- `.../AUTHORING.md` — scale table, API cheat sheet, roof pattern, palette, test/verify loop.
- `engine/crates/voxel-model/src/lib.rs` — shared `VoxelModel` API; re-exported by `voxel-vehicle`.
- `engine/crates/voxel-walkable-map/src/generate/props.rs` — seeded prop layout, pads, POIs and clipped stamping.
- `engine/crates/voxel-walkable-map/src/generate/frontier.rs` — `mix` (60, private), `FrontierLayout` (127), `new` (233), `number_fields` (415), `station_near` (462), `place_stations` (535), `roads_raw` (589, private), `terrain` (651), `sample` (669), `classify` (680), `LayoutCache` (772), `build_frontier_chunk` (863, station stamp 898–903), `plant_frontier_trees` (915, tree check 944–947).
- `engine/crates/voxel-walkable-map/src/generate.rs` — `Palette` (119–225), `Surface` (375), `Yard` (405), `HOME` (431), `FARMSTEAD` (443), `HOME_FIELDS` (454), `swell` (1064), `smoothstep` (1074), `build_region` (2603, farmstead::build at 2622).
- `engine/crates/voxel-walkable-map/src/generate/farmstead.rs` — core-farm buildings; GRAVEL (20–25), FOOTPRINTS (28–34).
- `engine/crates/voxel-walkable-map/src/generate/petrol.rs` — POI template (build_petrol_station, ClipGuard-no-write pattern).
- `engine/crates/voxel-walkable-map/src/cache.rs` — `GENERATOR_VERSION = 33`.
- `engine/crates/voxel-walkable-map/src/region.rs` — `touches` (163, `pub(crate)`), `world_rects`, `ClipGuard`.
- `engine/crates/voxel-walkable-map/tests/build_map.rs` — `build_under_time_budget` (60 s gate); `full_farm` is `#[ignore]`.
- `engine/crates/voxel-walkable-map/Cargo.toml` — map depends on `voxel-model` and `voxel-props` to own placement and stamping.

## Done
- Stage 0 scaffold: crate + blocks/palette/checks/stamp/preview + registry (35 names) + stubs; outhouse reference at real scale; preview rasterizer fixed; all tests green; outhouse sheet verified by eye.
- Stage 1 authoring complete (all 35 models): subagents delivered well, 5 houses/stall/lamp, 4 fences + hedge/stone_wall/gate, 7 tools + log_pile, barn; orchestrator wrote brewery, windmill_big/small, water_tower, silo, field_shed, tool_shed, chicken_coop, haystack, round_bales, scarecrow, trough, cart (+ fixed market_stall compile error).
- Stage 1 test fixes applied, **78/78 green**: test expectations corrected for mirror-plane cells (fence_post_rail, gate), frame clipping widened (stone_wall y→37, both windmills z), roof-height truncation (house_long 245, house_two_story 317), fence_wire frame ±3; market_stall stripes phase-shifted +6 and produce/legs rebuilt as mirror pairs; windmill_small tail boom `line()`→box (x −1..0 centred on mirror plane) and fan diagonals `line()`→tip-to-tip 2×2 box chains (step 1, exact mirror pairs); windmill_big horizontal spars extended to hub (x ±3..±619, 617-cell mirror spans) fixing 24 384 floating cells.
- **Stage 2 complete**: all 35 six-view sheets rendered (`props-preview --cell 200`) and visually verified (windmill_small re-checked at cell 400 — tail only visible from sides, correct); fmt clean; clippy workspace clean (manual_range_contains → `Range::contains`/`RangeInclusive::contains` rewrites in 14 structure files); `cargo test --workspace` green except documented pre-existing `voxel-vehicle` hill test (AI/CHANGELOG.md:824); python suites 46 + 45 OK.
- AI/CHANGELOG.md stage-0 + stage-1/2 entries appended; AI/HANDOFF.md claim updated.
- Stage 3 exploration complete: frontier terrain/chunk generation, farmyard layout, and region clipping points mapped. Frontier layout is built by the game and shared with chunk workers; placement remains seeded in map crate.
- Stage 3 rotation primitives complete: `transforms.rs` (rotate_point + rotate_quarter, 5 tests); `stamp_rotated` + `stamped_bounds_rotated` in stamp.rs (1 test). **84/84 voxel-props tests green**. Fixed `Block::WoodPlank` → `Block::BarnPlank` in tests. Diagnostic test `diagnostic_model_sizes` added (#[ignore], prints frame size + cell count per model).
- Dependency cycle resolved with new leaf crate `voxel-model`; map generation now owns frontier structures, terrain pads, tree suppression, core farm props and POIs. Added `stamp_rotated_with` for clip-respecting writes and `docs/content/STRUCTURES.md`.
- `cargo check -p voxel-walkable-map -p voxel_game` passed. Map tests now cover terrain pads, seeded POIs and a real clipped frontier building chunk; map integration build passed 19 tests (1 ignored).
- Final gates: `cargo fmt --all -- --check`, workspace clippy, and `git diff --check` pass. `cargo test -p voxel-walkable-map` passes (29 unit, 19 integration; 1 ignored). Full workspace tests pass except the documented `voxel-vehicle::sim::tests::drives_up_a_hill_instead_of_hitting_it`; Python suites pass (46 voxelize; 45 server, 1 skipped).
- Core placements: windmill 2700,−1950; outhouse 2950,−1730; well 3400,−1400; tool shed 3750,−1250; haystacks 3900,−1450 and 3500,−1150 (kept clear of spawn, tutorial bay, and nearby buildings).
- In-game `--test-map --play-shots` completed on the RTX 3060 and produced captures under `%TEMP%\\opencode\\voxel-props-shots`; reviewed the spawn shot and moved haystacks away from the tutorial/spawn sightline. A five-frame walkable smoke also completed. Frontier settlement-specific visual review remains.

## Failed
- Stage 3 initially hit a Cargo cycle through `voxel-vehicle`/`voxel-field`; resolved by extracting `voxel-model`.
- First outhouse was toy scale + overwrote roof slopes — fixed.
- Preview rasterizer winding bug — fixed.
- Subagent transport: 8 of 9 agent runs died with "Timed out waiting for response headers"; only fences/tools/barn/outbuildings survived. Remaining models authored directly.
- Ramp steps (chicken_coop) only touch diagonally → fail assert_grounded; fixed as solid wedge.
- Haystack taper loop left a floating cap; patch loop used wrong radius + asymmetric condition; fixed.
- Scarecrow hand tuft mirror mismatch ([26,31] vs [25,30]); fixed.
- `line()` rasterizer is never mirror-symmetric (floor rounding; 7-cell ball excludes corners) — use boxes/box chains for anything that must pass assert_symmetric_x.
- `set()`/`fill()` silently clip to the declared `framed()` box; `frame_bounds()` reports content bounds — declared frames must be ≥ content.

## Owner feedback — follow-up fixes (2026-12-18)
- Buildings such as barns need openable/closeable doors.
- Suppress crops beneath buildings and silos; props need an actual cleared footprint.
- Windmills should not be scattered in field centres: place them contextually near a barn, within the same farm plot. Rework the windmill cap/blade assembly so the intended spinning part looks integrated and can spin.
- Dock farm properties/buildings into plot corners where practical to preserve cultivable area and avoid awkward layouts. Trees must not appear randomly in fields.
- The generated bush/shrub looks poor; redesign it or remove it until it fits the art direction.
- Screenshot supplied with owner feedback shows the current awkward farmyard/crop-overlap presentation. Owner explicitly wants this PR opened as-is for now; defer fixes until after their other update is rolled out.

## Next
1. Open the current structures work as a PR without attempting this follow-up redesign.
2. After the owner's other update, address the feedback list above; also capture and inspect a frontier settlement/landmark chunk.
