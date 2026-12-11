# voxel-walkable-map (WP-C06 / VG-47)

Procedural **walkable test** volume for Stage 1 integration (WP-I01). This is **not** stock map `homestead_01` (full 1280² lives in `voxel-homestead`).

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

Optional seed offsets the dirt track / gravel pad (terrain landmarks stay fixed).

## Spawn (I01 / WP-P00)

| Field | Voxel units | Metres (× [`VOXEL_SIZE_M`]) |
|---|---|---|
| Feet / capsule origin | `(0.0, 1.0, -20.0)` | `(0, ~0.025, ~-0.51)` |
| Yaw | `0` rad | Faces **+Z north** |

The spawn voxel `(0, 1, -20)` is **air** with **solid** `(0, 0, -20)` underfoot (`grass_top` on a thin dirt crust). Flat beginner pad around spawn; soft hills rise outside it.

## Axis-aligned bounds (voxels)

Inclusive min, exclusive max — same convention as [`VoxelBox`](../../voxel-bricks/src/coords.rs).

| Axis | Min | Max | Span | ≈ metres |
|---|---|---|---|---|
| X (east) | `-384` | `384` | `768` | `19.5` |
| Y (up) | `-2` | `80` | `82` | `2.08` |
| Z (north) | `-384` | `384` | `768` | `19.5` |

Horizontal area is **~4×** the original C06 pad (`192² → 384²` half-extents). Map origin `(0, 0, 0)` is the **centre** of the playfield (not the 1280 m homestead envelope).

## Landmarks (voxel coords)

| Feature | Location (approx.) |
|---|---|
| Flat spawn pad | near `(0, −20)`, surface `y = 0` |
| Soft hills | metre-scale mounds (peaks ≈36–56); crest ahead ≈ `(40, 48, 160)` |
| Dirt track | double-rut gravel following surface height |
| 1-cube steps | `x ≈ −120`, rising toward `+Z` |
| Stone wall | `x ≈ 200`, ~40 voxels tall (~1 m) |
| Overhang / cave lip | `x ≈ −240`, `z ≈ 160`, ceiling `y ≈ 40` |

Block ids come from `assets/blocks.toml` via `voxel-blocks` (`dirt`, `grass_top`, `stone`, `gravel`, `marker_yellow`).

## Timing / residency

Release Linux VM: full `build_walkable_map(0)` is typically **&lt; 80 ms**. Debug builds must stay under **2000 ms** (unit test; ~4× area + metre-scale hills; CI headroom). Brick count must fit `voxel-upload::MAX_RESIDENT_BRICKS` (16 384 after the 4× enlarge).

```bash
cargo test -p voxel-walkable-map
cargo test -p voxel-walkable-map --release build_under_time_budget
```
