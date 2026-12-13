# voxel-walkable-map (WP-C06 → farm map)

The **walkable farm map** loaded by New Game / `--walkable` (WP-I01). This is **not** stock map `homestead_01` (the full 1280² envelope lives in `voxel-homestead`).

## Stock id

| Field | Value |
|---|---|
| `stock_map_id` | `walkable_test_01` |

## Generate

```rust
use voxel_walkable_map::{build_walkable_map, WalkableMap, STOCK_MAP_ID};

let WalkableMap { world, meta } = build_walkable_map(0);
assert_eq!(meta.stock_map_id, STOCK_MAP_ID);
// I01: stream `world` to the GPU with `BrickStreamer`, spawn from `meta.spawn`.
```

The full farm (about 304 × 203 m, a 30% increase from 234 × 156 m) is several million bricks and needs **several GB of RAM** to build; generation is multithreaded (distance fields, ground bricks, plot raster, overview image) and the game stores the result (`load_world_cache` / `save_world_cache`, `saves/cache/`). To build part of it, use a `MapRegion`: the layout (roads, plots, crop rolls, buildings, tree placement) is decided for the whole map, but only cubes inside the region's rectangles are written, and every one of them matches the full build.

```rust
use voxel_walkable_map::{build_walkable_map_region, MapRegion};

// Farmyard, garage, silo and a stretch of main road (~0.3 M bricks, ~1.5 GB peak).
let map = build_walkable_map_region(0, MapRegion::landmarks());
// Or any squares: MapRegion::around(x, z, half).with(MapRegion::around(...)).
```

Tests use regions; `tests/build_map.rs::full_farm` checks the whole map and is `#[ignore]`d — run it on a 16 GB+ machine with `cargo test -p voxel-walkable-map --release -- --ignored full_farm`. `cargo run --release -p voxel-walkable-map --example map_stats` prints build time, brick count and checks for holes (full map). Stills: `CAPTURE_REGION='landmarks;2000,800,600' cargo run --release -p voxel-march --example capture_walkable -- out 640 360`.

The farm holds more bricks than the GPU atlas, so play streams a window of ~2 M bricks round the player (`voxel_upload::BrickStreamer`): the window is recomputed every ~10 m walked, removals go out at once and adds are spread over ticks.

## Layout (designed; mood from `docs/art/refs/07-homestead-map-v1.png`)

Map **11968 × 8000** cubes ≈ **304 × 203 m**, origin at the centre, +Z north. Everything is real scale (1 cube = 1 inch). The starter farmyard stays where it was; the extra size is outer land, and road curves keep their world positions:

| Feature | Size / notes |
|---|---|
| Main roads (E–W + north branch) | asphalt **5 m** (200 cubes) + gravel verge, dashed centre line, gentle curves |
| Farm driveway | asphalt **4 m** from the main road into the yard |
| Dirt farm tracks (4) | **3.5 m**: grassy crown, two wheel ruts sunk **3 cubes**, packed shoulders |
| Plots | carrots, wheat, potatoes, hay grass, sugarcane, sunflowers; each plot gets a random crop and growing stage; wildflower margins with stemmed blooms, a center, and leaves |
| Woodland belt | ~5.5 m round the edge (birch / oak / conifer) |
| Birch avenue | both sides of the main E–W road |
| Farmyard (SE) | two-storey farmhouse, deep plank barn with open west gates, open machine shed, red tractor. Tutorial mower / collector / trailer bays sit inside the barn (`meta.tutorial_attachment_spawns`). Plough, drill and sprayer park west of the house. Two ripe hay-grass fields sit north of the house for the mow tutorial. |
| Plot buildings | barns and field sheds on some plots away from the starter fields; no plot fences or labels |
| Silo (NW pad) | concrete tank with a floor dump grate (`silo_grate`) on the paved pad south of it (`landmarks.silo_grate`) |
| Mechanic garage (SW pad) | sectional shutter: `apply_garage_door(world, meta.garage_door, open)` runs the door up the opening and back under the ceiling, torsion spring above; `spring_step` eases `open` toward 0 / 1 |
| Seeds and fertilizer shop | cream hall on an asphalt pad north of the main road, spur from that road |
| Tractor shop | long metal hall on the west road, north of the mechanic pad |
| Attachment shop | plank warehouse further north on the west road |
| Bushes | sparse walk-through `bush_leaf` clumps on margins, verges and woodland edges |

Terrain: long, low swells and dips (walkable everywhere); flattened under roads, the yard, the pads and the starter fields.

Crops: `CropKind` × `GrowthStage` (`crops.rs`). `assign_plot(plot_id, seed)` gives each plot a crop and stage; New Game uses a clock seed, Continue seed 0. `meta.plot_crops` lists every plot's roll. Each plant is a `PlantRecipe`: spaced sites, a stem, and the leaves, head or root that make the crop readable. Soil stays visible between plants. The field overlay (`voxel-field`) reads the crop back from the cubes.

Flora (grass tufts, flowers, crops, leaves) is **not solid for movement** (the map's `SolidTable` clears those ids) — the player walks through wheat and long grass; ground, trunks and buildings are solid.

## Spawn

In the farmyard just north of the farmhouse, feet on the gravel (`meta.spawn`), yaw `0` (facing the road and fields). `meta.landmarks.spawn_air` is air with solid `spawn_solid_under`.

## Landmarks

`Landmarks` carries probe cubes for tests: `house_wall`, `barn_wall`, `tractor_body`, `road_surface`, `track_rut`, `tree_trunk`, `silo_grate`, `garage_shutter`, `crop_sample`. In a region build, `track_rut`, `tree_trunk` and `crop_sample` are searched inside the region when it holds one.

## Timing / residency

Full farm: **3,870,056 bricks**, ~3.8 GB RSS, ~25 s on 4 cores. The 2.6 M brick GPU window streams around the player so the RTX 3060 atlas stays near the previous ~1.6 GB (nearest 1.5 M bricks reach about 106 m from spawn; 3.5 M reach about 222 m). The landmarks region stays a fraction of the full farm. The generator and `voxel-bricks` build with `opt-level = 3` even in dev profiles (root `Cargo.toml`). The ground is written through `BrickMap::insert_brick_cells` (bulk path); props use normal fills.

## Overview map and plots

`meta.plots` (`PlotLayout`) numbers every physically bounded field (reading order, north-west first) with its area in m² / a / ha and a label pixel; `render_overview(&world)` draws the hill-shaded, shadow-cast top-down image (4 cubes per pixel, north-up). The game's map screen (`M`) and minimap draw both. `examples/overview_dump.rs` writes them to disk for eyeballing.

## Tractor

The tractor is no longer baked into the bricks: `meta.tractor_spawn` says where it parks, and `voxel-vehicle` drives and draws it.
