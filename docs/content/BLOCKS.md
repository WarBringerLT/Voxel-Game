# Starter block palette

Machine-facing table. Colours align with [../art/ART_DIRECTION.md](../art/ART_DIRECTION.md). Flags match [DATA.md](../architecture/DATA.md). Prices are placeholders.

**License:** colours/names are original placeholders — not copied from third-party packs. Ref images are look-targets only.

## Legend

- **S** SOLID · **C** CUTTABLE · **G** GATHERABLE · **P** PILEABLE · **R** REPLACEABLE

Gatherable A★ materials should also be **P**. Every row that is both **C** and **G** is. `gravel` (7) is **G** without **C** or **P** and stays that way (D34): it is not cut, so it never enters the cut-to-pile path. The loader does not enforce the rule.

Bit values of the flags, and what counts as solid for collision: [DATA.md](../architecture/DATA.md) "Flag bits" and "Occupancy and solidity".

## Palette (IDs stable — append only)

| ID | Name | Colour | Flags | Mass g | Sell | Notes |
|---:|---|---|---|---:|---:|---|
| 0 | air | — | — | 0 | 0 | Implicit empty |
| 1 | dirt | `#6B4423` | S R | 1200 | 0 | Ground |
| 2 | grass_top | `#3F7D3A` | S C G P R | 200 | 1 | Meadow / early field |
| 3 | scrub | `#4B631C` | S C G P | 250 | 2 | Wild brush |
| 4 | wood_log | `#8B5A2B` | S C G P | 800 | 4 | Trunks |
| 5 | leaves | `#8DA135` | C G P | 80 | 1 | Canopy / willow; walk-through |
| 6 | stone | `#7A7A7A` | S | 2000 | 0 | Non-cuttable early |
| 7 | gravel | `#9A9080` | S R G | 1400 | 0 | Path bed |
| 8 | sand | `#C2B280` | S R | 1300 | 0 | Optional banks |
| 9 | bedrock | `#2A2A32` | S | 9999 | 0 | World floor |
| 10 | barn_plank | `#6B4423` | S | 900 | 0 | Barn planks (art lock) |
| 11 | metal_gray | `#8C9299` | S | 2200 | 0 | Pads / silo accents |
| 12 | crop_wheat_young | `#A3C96B` | S C G P | 100 | 0 | Stage 5 |
| 13 | crop_wheat_ripe | `#F2D45C` | S C G P | 120 | 5 | Gold carpet ripe |
| 14 | soil_tilled | `#5A3A22` | S R | 1200 | 0 | Pumpkin patch soil |
| 15 | marker_yellow | `#E0C040` | S | 100 | 0 | Tutorial/debug |
| 16 | dirt_track | `#6B5A45` | S R | 1300 | 0 | Double-rut dirt |
| 17 | house_cream | `#F0E6D4` | S | 900 | 0 | Farmhouse walls |
| 18 | roof_tile_red | `#C43C2C` | S | 1100 | 0 | House/barn roofs |
| 19 | tractor_red | `#D10000` | S | 2000 | 0 | Vehicle hull voxels |
| 20 | crop_gold | `#EBB400` | S C G P | 120 | 3 | Dense wheat/canola field |
| 21 | flower_red | `#E02020` | S C G P | 40 | 1 | Wildflower |
| 22 | flower_blue | `#3A6FDB` | S C G P | 40 | 1 | Wildflower |
| 23 | pumpkin_orange | `#E07020` | S C G P | 400 | 4 | Multi-cube pumpkins |
| 24 | vine_green | `#4E6B32` | S C G P | 60 | 0 | Pumpkin vines/leaves |
| 25 | birch_bark | `#E8E4DC` | S | 800 | 0 | Landmark trunks |
| 26 | fence_wood | `#5A4030` | S | 700 | 0 | Decorative only — **not** plot borders (plots have no fences) |
| 27 | asphalt | `#3A3A40` | S R | 1600 | 0 | Shop spine / yards |
| 28 | concrete_silo | `#B0B0B0` | S | 1800 | 0 | Bunker silo shell |
| 29 | metal_store | `#6A7A8A` | S | 2000 | 0 | Store / mechanic accents |
| 30 | soil_ploughed | `#3A2416` | S R | 1250 | 0 | Fresh plough: raised, dark, uneven |
| 31 | soil_harrowed | `#6B4A32` | S R | 1180 | 0 | Harrowed seedbed: smoother than plough |
| 32 | soil_mud | `#3D2E22` | S R | 1400 | 0 | Wet field mud; tyres sink |
| 33 | crop_carrot_leaf | `#3F8A3A` | C G P | 40 | 1 | Carrot tops; walk-through |
| 34 | crop_carrot | `#E07020` | S C G P | 80 | 3 | Carrot crown |
| 35 | crop_potato_leaf | `#4B7A32` | C G P | 40 | 1 | Potato haulm; walk-through |
| 36 | crop_potato | `#C2A36B` | S C G P | 90 | 3 | Potato hill |
| 37 | crop_hay | `#6B8F3A` | S C G P | 50 | 1 | Hay grass |
| 38 | crop_hay_ripe | `#C4B15A` | S C G P | 60 | 2 | Dry hay grass |
| 39 | crop_cane | `#5E8A38` | S C G P | 70 | 1 | Sugarcane stalk |
| 40 | crop_cane_ripe | `#D8C878` | S C G P | 90 | 4 | Ripe cane |
| 41 | crop_sunflower_stem | `#4E7A32` | S C G P | 60 | 1 | Sunflower stalk |
| 42 | crop_sunflower_head | `#E8C43A` | S C G P | 50 | 4 | Sunflower head |
| 43 | bush_leaf | `#3A6B32` | C G P | 70 | 1 | Walk-through bush |
| 44 | silo_grate | `#5A6168` | S | 2400 | 0 | Silo dump grate |
| 45 | soil_sown | `#6A4C34` | S R | 1150 | 0 | Sown seedbed (fine, raked) |
| 46 | soil_seed_row | `#40291A` | S R | 1150 | 0 | Drilled seed row |
| 47 | soil_fertilized | `#2F2318` | S R | 1200 | 0 | Fertilized soil (moist, dark) |
| 48 | fertilizer_granule | `#E2DED0` | S R | 1000 | 0 | Fertilizer granules on soil |
| 49 | flower_yellow | `#E8C43A` | S C G P | 40 | 1 | Wildflower bloom |
| 50 | flower_white | `#F4F0E4` | S C G P | 40 | 1 | Wildflower bloom / pale center |
| 51 | crop_sunflower_center | `#5A3418` | S C G P | 50 | 4 | Sunflower seed disk |
| 52 | field_residue | `#C4B15A` | — | 40 | 0 | Crop residue slab (walk-through; height from the residue amount) |
| 53 | crop_cane_leaf | `#86B83C` | C G P | 30 | 1 | Sugarcane blade; walk-through |
| 54 | crop_cane_joint | `#7C5A38` | S C G P | 70 | 1 | Cane joint ring |
| 55 | barn_red | `#94302A` | S | 900 | 0 | Painted red boards |
| 56 | paint_white | `#E4DFD4` | S | 900 | 0 | White trim |
| 57 | roof_slate | `#363C48` | S | 1100 | 0 | Dark slate roof |
| 58 | roof_zinc | `#8E9396` | S | 1100 | 0 | Weathered metal roof |
| 59 | brick_red | `#87473A` | S | 1700 | 0 | Brick base and chimney |
| 60 | window_glass | `#2B3D52` | S | 800 | 0 | Window pane |
| 61 | wood_light | `#B48456` | S | 700 | 0 | Fresh timber |
| 62 | straw_bale | `#C9A650` | S | 200 | 0 | Straw bale |

IDs 53–255 free for Stage 2–4; 256+ per DATA.md. Fog tint `#D6C78F` is a **lighting** constant, not a block.

## Material guidance

- Flat palette; golden-hour warmth from **lighting/fog** ([ART_DIRECTION](../art/ART_DIRECTION.md)).
- Dense `crop_gold` / grass = look target; cut via leave-world debris.
- Buildings/tractor = multi-cube models referencing these IDs.

## Depot / sellables (Stage 2)

`grass_top`, `scrub`, `crop_gold`, `wood_log`, `leaves`, flowers; wheat/pumpkins when unlocked.

## Authoring note

Machine table since WP-C01: [`assets/blocks.toml`](../../assets/blocks.toml), loaded by the `voxel-blocks` crate (`engine/crates/voxel-blocks/`). It is the source of truth for code and tools and must keep **IDs identical** to this table. Change both together: `cargo test --manifest-path engine/crates/voxel-blocks/Cargo.toml` fails if they differ.

## File format (`assets/blocks.toml`)

TOML 1.0, readable by any TOML parser (Python `tomllib` included). Key names are the row fields in [DATA.md](../architecture/DATA.md).

Top level:

| Key | Type | Notes |
|---|---|---|
| `content_version` | integer | Content table version; bump when a shipped row changes meaning |
| `blocks` | array of tables | One table per block, written in ascending `id` order |

Each table in `blocks`:

| Key | Type | Required | Notes |
|---|---|---|---|
| `id` | integer, 0–65535 | yes | Unique; append-only |
| `name` | string | yes | snake_case; unique |
| `base_color` | string | yes, except air | sRGB `"#RRGGBB"` (alpha 255) or `"#RRGGBBAA"`; air (`id = 0`) omits it |
| `flags` | array of strings | yes | Any of `SOLID`, `CUTTABLE`, `GATHERABLE`, `PILEABLE`, `REPLACEABLE`, `FLUID`; may be empty |
| `mass_g` | integer, 0–65535 | yes | Grams per cube |
| `sell_price` | integer (32-bit signed) | yes | 0 = not sellable |
| `roughness` | integer, 0–255 | no | Default 255 |
| `metalness` | integer, 0–255 | no | Default 0 |

The Rust loader rejects unknown keys, duplicate `id` or `name`, and unknown flag names. `voxel_model` (DATA.md) is not a key yet.

```toml
content_version = 1

blocks = [
  { id = 0, name = "air", flags = [], mass_g = 0, sell_price = 0 },
  { id = 1, name = "dirt", base_color = "#6B4423", flags = ["SOLID", "REPLACEABLE"], mass_g = 1200, sell_price = 0 },
  { id = 2, name = "grass_top", base_color = "#3F7D3A", flags = ["SOLID", "CUTTABLE", "GATHERABLE", "PILEABLE", "REPLACEABLE"], mass_g = 200, sell_price = 1 },
]
```

Colour does not identify a block (`dirt` and `barn_plank` share `#6B4423`); tools map by `name` or `id`.
