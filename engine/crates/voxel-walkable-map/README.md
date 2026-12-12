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
// I01: upload `world` (BrickMap) with `batch_all_bricks`, spawn from `meta.spawn`.
```

`cargo run --release -p voxel-walkable-map --example map_stats` prints build time, brick count and checks for holes. The farm holds more bricks than the GPU atlas, so play uploads the bricks nearest the player (`batch_bricks_near`) and streams as the player walks.

## Layout (designed; mood from `docs/art/refs/07-homestead-map-v1.png`)

Map **18432 × 12288** cubes ≈ **468 × 312 m**, origin at the centre, +Z north. Everything is real scale (1 cube = 1 inch):

| Feature | Size / notes |
|---|---|
| Main roads (E–W + north branch) | asphalt **5 m** (200 cubes) + gravel verge, dashed centre line, gentle curves |
| Farm driveway | asphalt **4 m** from the main road into the yard |
| Dirt farm tracks (4) | **3.5 m**: grassy crown, two wheel ruts sunk **3 cubes**, packed shoulders |
| Plots | carrots, wheat, potatoes, hay grass, sugarcane, sunflowers; each plot gets a random crop and growing stage; wildflower margins |
| Woodland belt | ~5.5 m round the edge (birch / oak / conifer) |
| Birch avenue | both sides of the main E–W road |
| Farmyard (SE) | two-storey farmhouse, plank barn (tractor-width doors), open machine shed, red tractor |

Terrain: long, low swells (walkable everywhere); flattened under roads and the yard.

Flora (grass tufts, flowers, crops, leaves) is **not solid for movement** (the map's `SolidTable` clears those ids) — the player walks through wheat and long grass; ground, trunks and buildings are solid.

## Spawn

In the farmyard just north of the farmhouse, feet on the gravel (`meta.spawn`), yaw `0` (facing the road and fields). `meta.landmarks.spawn_air` is air with solid `spawn_solid_under`.

## Landmarks

`Landmarks` carries probe cubes for tests: `house_wall`, `barn_wall`, `tractor_body`, `road_surface`, `track_rut`, `tree_trunk`.

## Timing / residency

Release: ~5 s and ~0.9 M bricks (≈ 0.55 GB of GPU atlas). The generator and `voxel-bricks` build with `opt-level = 3` even in dev profiles (root `Cargo.toml`) so `cargo test` stays quick. The ground is written through `BrickMap::insert_brick_cells` (bulk path); props use normal fills.
