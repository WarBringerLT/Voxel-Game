# Starter block palette

Machine-facing table for Stage 1–2. Colours are sRGB hex; flags match [DATA.md](../architecture/DATA.md). Prices are placeholders for the Stage 2 sell loop.

**License:** colours and names are original placeholders — not copied from third-party packs.

## Legend

- **S** SOLID · **C** CUTTABLE · **G** GATHERABLE · **P** PILEABLE (bulk ground piles) · **R** REPLACEABLE (terraforming later)

Gatherable materials that participate in A★ bulk flow should also be **P**. Carry inventory is temporary; piles are field truth.

## Palette

| ID | Name | Colour | Flags | Mass g | Sell | Notes |
|---:|---|---|---|---:|---:|---|
| 0 | air | — | — | 0 | 0 | Implicit empty |
| 1 | dirt | `#6B4423` | S R | 1200 | 0 | Starter ground |
| 2 | grass_top | `#3F7D3A` | S C G P R | 200 | 1 | Thin scrub/grass cube |
| 3 | scrub | `#4E6B32` | S C G P | 250 | 2 | Wild brush clumps |
| 4 | wood_log | `#8B5A2B` | S C G P | 800 | 4 | Cuttable trunks |
| 5 | leaves | `#2F6B3C` | S C G P | 80 | 1 | Canopy; soft |
| 6 | stone | `#7A7A7A` | S | 2000 | 0 | Non-cuttable early |
| 7 | gravel | `#9A9080` | S R G | 1400 | 0 | Path material |
| 8 | sand | `#C2B280` | S R | 1300 | 0 | Optional banks |
| 9 | bedrock | `#2A2A32` | S | 9999 | 0 | World floor; uncuttable |
| 10 | barn_plank | `#A67C52` | S | 900 | 0 | Prop / building |
| 11 | metal_gray | `#8C9299` | S | 2200 | 0 | Depot / machine pads |
| 12 | crop_wheat_young | `#A3C96B` | S C G P | 100 | 0 | Stage 5; reserved |
| 13 | crop_wheat_ripe | `#D4B85A` | S C G P | 120 | 5 | Stage 5; reserved |
| 14 | soil_tilled | `#5A3A22` | S R | 1200 | 0 | Stage 5 |
| 15 | marker_yellow | `#E0C040` | S | 100 | 0 | Tutorial/debug markers |

IDs 16–255: free for Stage 2–4 additions (fuels crates, fence, etc.) without colliding with crop band 256+.

## Material guidance

- Prefer **readable flat colours** over noisy textures in Stage 1–2.
- Leaves/scrub slightly higher value-noise in shader later; data stays flat `base_color`.
- `grass_top` may sit as a single cube layer above `dirt` on the starter heightmap.

## Depot / sellables (Stage 2)

Sellable gatherables: `grass_top`, `scrub`, `wood_log`, `leaves` (and ripe crops when Stage 5 lands).

## Authoring note

When exporting to a future `blocks.toml`, keep **IDs identical** to this table. Docs remain source of truth until the first content package generates the machine file (WP-C01).
