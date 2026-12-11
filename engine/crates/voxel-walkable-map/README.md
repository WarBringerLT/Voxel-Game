# voxel-walkable-map (WP-C06)

Procedural **walkable test** volume for Stage 1 integration (WP-I01). This is **not** stock map `homestead_01`.

## Stock id

| Field | Value |
|---|---|
| `stock_map_id` | `walkable_test_01` |

## Generate

```rust
use voxel_walkable_map::{build_walkable_map, WalkableMap, STOCK_MAP_ID};

let WalkableMap { world, meta } = build_walkable_map(0);
assert_eq!(meta.stock_map_id, STOCK_MAP_ID);
// I01: upload `world` (BrickMap), spawn from `meta.spawn`.
```

Optional seed changes only decorative gravel patches (terrain landmarks stay fixed).

## Spawn (I01 / WP-P00)

| Field | Voxel units | Metres (× [`VOXEL_SIZE_M`]) |
|---|---|---|
| Feet / capsule origin | `(0.0, 1.0, -20.0)` | `(0, ~0.025, ~-0.51)` |
| Yaw | `0` rad | Faces **+Z north** |

The spawn voxel `(0, 1, -20)` is **air** with **solid** `(0, 0, -20)` underfoot (`grass_top` on `dirt`).

## Axis-aligned bounds (voxels)

Inclusive min, exclusive max — same convention as [`VoxelBox`](../../voxel-bricks/src/coords.rs).

| Axis | Min | Max | Span | ≈ metres |
|---|---|---|---|---|
| X (east) | `-192` | `192` | `384` | `9.75` |
| Y (up) | `-8` | `24` | `32` | `0.81` |
| Z (north) | `-192` | `192` | `384` | `9.75` |

Map origin `(0, 0, 0)` is the **centre** of the horizontal playfield (D28-style local frame, not the 1280 m homestead envelope).

## Landmarks (voxel coords)

| Feature | Location (approx.) |
|---|---|
| Flat spawn pad | `x,z ∈ [-40, 40]`, surface `y = 0` |
| Terraced hill | `+X` / `+Z` quadrant, up to `y ≈ 12` |
| 1-cube steps | `x ≈ -60`, rising toward `+Z` |
| Stone wall | `x ≈ 100`, `z ∈ [-80, 80]`, height `8` |
| Overhang / cave lip | `x ≈ -120`, `z ≈ 80`, ceiling `y = 10` |
| Yellow markers | Spawn, stair top, hill crest |

Block ids come from `assets/blocks.toml` via `voxel-blocks` (`dirt`, `grass_top`, `stone`, `gravel`, `marker_yellow`).

## Timing

Release Linux VM (Ryzen-class): full `build_walkable_map(0)` is typically **&lt; 50 ms** (ground fills dominate). Debug builds must stay under **200 ms** (enforced in unit tests).

```bash
cargo test -p voxel-walkable-map
cargo test -p voxel-walkable-map --release build_under_time_budget
```