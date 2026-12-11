# Data architecture

How blocks, materials, and voxel models are identified and stored. Implementers should treat IDs and on-disk layouts as versioned contracts.

## Block IDs

- `block_id: u16` — stable identifier in saves and content tables.
- `0` = Air (implicit empty; may be omitted in sparse encodings).
- IDs `1..255` reserved for **starter palette** (see [../content/BLOCKS.md](../content/BLOCKS.md)).
- IDs `256..1023` reserved for Stage 5 crops / soil variants.
- IDs `1024+` free for mods / future DLC (not in scope early).

Never renumber shipped IDs; deprecate with a tombstone row instead.

## Materials and colours

Each block row:

| Field | Type | Notes |
|---|---|---|
| `id` | u16 | Stable |
| `name` | string | snake_case key |
| `base_color` | RGBA8 sRGB | Display / albedo tint |
| `roughness` | u8 | 0–255 |
| `metalness` | u8 | usually 0 for organic |
| `flags` | bitfield | `SOLID`, `CUTTABLE`, `GATHERABLE`, `PILEABLE`, `REPLACEABLE`, `FLUID` (future) |
| `mass_g` | u16 | per cube, for debris / piles |
| `sell_price` | i32 | Stage 2+; 0 = not sellable |
| `voxel_model` | optional ref | multi-cube prop; most terrain blocks are single-cube |

**Palette texture / buffer:** GPU gets an array indexed by `block_id` (or by compact palette index inside a brick — see below).

## Brick payload encodings

Choose encoding per brick based on occupancy (encoder picks; decoder accepts all versioned forms).

### A — Dense palette indices (good for mixed terrain)

- **8³ = 512 cells** (LOCKED brick size — see [ENGINE.md](ENGINE.md))
- Occupancy: **512-bit** bitmask recommended beside indices
- Each cell: `u8` **local palette index** (0..15) **or** `u16` raw `block_id` if local palette overflows
- Local palette header: up to 16 × `u16` block_ids

**Default Stage 1:** dense `u8` local indices + 16-entry palette (air included) + occupancy mask. Overflow brick upgrades to raw `u16` cells.

### B — Sparse run-length (RLE) (good for mostly-air or layered soil)

- List of runs: `(start_morton or y-major index, length, block_id)`
- Use when solid count < ~25% or when a brick is stratified (soil layers)

### C — Constant brick

- Single `block_id` for all cells (bedrock slab, water later)

On disk / network: wrap with `encoding: u8` + `revision: u32`.

## Sparse world map

```
World {
  brick_size: 8,
  bricks: Map<BrickCoord, BrickPayload>,
  height_map: HeightMap,      // max solid Y per column block
  canopy_map: optional MinMaxY,
}
```

Streaming groups bricks into **chunks** (16³ bricks); see [STREAMING.md](STREAMING.md). Saves store **deltas** atop stock maps; see [WORLD_AND_SAVES.md](WORLD_AND_SAVES.md).

Height map resolution: 1 sample per 1×1 cube column for starter; may downsample to 2×2 for huge maps later (document mip rule before changing).

## Voxel models (props, tools, vehicle hulls)

### Authoring pipeline

```
Blender mesh / volume  →  tools/blender voxelize  →  .voxbrick (or .vmodel)
         ↑                        ↓
  assets/voxel-sources/    assets/models/*.vmodel
```

### On-disk model format (contract v1 — text/JSON or binary later)

Logical fields:

| Field | Meaning |
|---|---|
| `format_version` | int, start at 1 |
| `size` | IVec3 bounding cubes |
| `origin` | pivot in cube space |
| `voxels[]` | list of `{p: IVec3, block_id: u16}` **or** sparse bricks of the same encodings as world |
| `palette_override` | optional local colours for art-only variants |

**Smartest default for small props:** sparse list of non-air voxels (RLE optional). For large buildings: reuse world brick encodings.

Do **not** store dense 128³ empty air. Prefer sparse.

### Runtime

- Models load into CPU sparse form; GPU gets instance mesh of cubes or a tiny brick atlas for complex props.
- Cutting a model stamps world edits or spawns debris entities with the same `block_id`s.

## Colour workflow

1. Artists pick colours in the shared palette table ([../content/BLOCKS.md](../content/BLOCKS.md)).
2. Avoid unique per-voxel RGB in world data — always **indices into palette / block_id**.
3. Vertex colours only as a bake of palette for mesh LOD fallbacks.

## Asset placeholders

Real `.blend` / textures are **not** committed until licensed. Paths under `assets/` hold README + `.gitkeep` only for now. Note `placeholder — license TBD` on any future import.

## Versioning

- Content tables: `content_version` in save header.
- Migrations: map old block IDs forward; never silently drop unknown IDs (keep as “mystery solid” stub).

## Related

- Blocks table: [../content/BLOCKS.md](../content/BLOCKS.md)
- Physics mass / debris: [PHYSICS.md](PHYSICS.md)
- Tools README: [../../tools/README.md](../../tools/README.md)
