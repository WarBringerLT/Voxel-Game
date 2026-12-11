# voxel-homestead (WP-C02)

Stage 1 **stock fixture** for locked map id `homestead_01`. Authors a SE + north campus window inside the **1280×1280 m** envelope; full-map density and plot data are out of scope.

## Stock id

| Field | Value |
|---|---|
| `stock_map_id` | `homestead_01` |
| `content_version` | `1` |
| Envelope | ±640 m on X/Z (1280 m span, D14) |
| Stage 1 residency | SE campus window (~115×125 m metadata AABB) |

## Load

```rust
use voxel_homestead::{HomesteadMap, STOCK_MAP_ID, load_stock_map};

let HomesteadMap { world, meta } = load_stock_map(STOCK_MAP_ID).unwrap();
assert_eq!(meta.stock_map_id, STOCK_MAP_ID);
// Upload `world` when E05/E06/I01 (or New Game) want pixels; spawn from `meta.spawn`.
```

Unknown ids return `StockMapError::UnknownStockMap`.

## Landmarks (metres, origin = map centre)

| Feature | Approx. placement |
|---|---|
| Cream house + red roof | SE yard ~`(507, −523)` |
| One barn | East of house |
| Lawnmower pad | `metal_gray` west of house |
| Grass field objective | Flat, north of yard |
| Bunker silo + dump apron | North of field; south face open |
| Asphalt stub | Yard → southwest |
| Gentle hills | North of silo (starter yard stays flat) |

Block ids come from `assets/blocks.toml` via `voxel-blocks`.

## Spawn

Feet north of the house door, facing **+Z** (field / silo). Voxel probes: `meta.landmarks.spawn_air` / `spawn_solid_under`.

## Tests

```bash
cargo test -p voxel-homestead
cargo test -p voxel-homestead --release -- --ignored
```

## Related

[WORLD_AND_SAVES.md](../../../docs/architecture/WORLD_AND_SAVES.md) · [STAGE1_ASTAR_HANDOFF.md](../../../AI/STAGE1_ASTAR_HANDOFF.md) §4 · art ref `docs/art/refs/07-homestead-map-v1.png`
