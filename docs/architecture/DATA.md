# Data architecture

How blocks, materials, and voxel models are identified and stored. Implementers should treat IDs and on-disk layouts as versioned contracts.

## Block IDs

- `block_id: u16` — stable identifier in saves and content tables.
- `0` = Air (implicit empty; may be omitted in sparse encodings).
- IDs `1..255` reserved for **starter palette** (see [../content/BLOCKS.md](../content/BLOCKS.md)).
- IDs `256..1023` reserved for Stage 5 crops / soil variants.
- IDs `1024+` free for mods / future DLC (not in scope early).

Never renumber shipped IDs; deprecate with a tombstone row instead.

**Open point: tombstone row format.** No doc defines it and the `voxel-blocks` loader rejects unknown keys, so a tombstone cannot be written today. No Stage 1 package retires a block. Recommended when one does: keep the row with its `id` and `name`, and add `deprecated = true` plus an optional `replaced_by = <id>` that loaders use to map old cells forward. Adding a tombstone bumps `content_version`.

## Materials and colours

Each block row:

| Field | Type | Notes |
|---|---|---|
| `id` | u16 | Stable |
| `name` | string | snake_case key |
| `base_color` | RGBA8 sRGB | Display / albedo tint |
| `roughness` | u8 | 0–255. Optional in `blocks.toml`; default 255 (D33) |
| `metalness` | u8 | usually 0 for organic. Optional in `blocks.toml`; default 0 (D33) |
| `flags` | u8 bitfield | `SOLID`, `CUTTABLE`, `GATHERABLE`, `PILEABLE`, `REPLACEABLE`, `FLUID` (future). Bit positions below |
| `mass_g` | u16 | per cube, for debris / piles |
| `sell_price` | i32 | Stage 2+; 0 = not sellable |
| `voxel_model` | optional ref | multi-cube prop; most terrain blocks are single-cube. Not a `blocks.toml` key yet (open point below) |

The file form of a row is in [BLOCKS.md](../content/BLOCKS.md) under "File format".

### Flag bits (D31)

`blocks.toml` stores flags by name. Wherever flags are stored as a number (GPU palette buffer, binary tables, network), they are one `u8` with these bits:

| Bit | Value | Flag |
|---:|---:|---|
| 0 | `0x01` | `SOLID` |
| 1 | `0x02` | `CUTTABLE` |
| 2 | `0x04` | `GATHERABLE` |
| 3 | `0x08` | `PILEABLE` |
| 4 | `0x10` | `REPLACEABLE` |
| 5 | `0x20` | `FLUID` (reserved; no starter block uses it) |
| 6–7 | | Reserved, written as 0. A reader ignores them |

These are the values `voxel_blocks::BlockFlags::bits()` already returns. A seventh flag takes bit 6; a ninth needs a wider type and a `content_version` bump. Bricks and saves store `block_id` only, never flags; flags always come from the table.

### Occupancy and solidity (D36)

- A cell is **occupied** when its `block_id` is not 0. The 512-bit brick mask and the ray marcher use occupancy.
- A cell is **solid for collision** when its block has `SOLID`.
- Every non-air starter block (IDs 1–29) has `SOLID`, so in Stage 1 the two sets are the same and collision may test occupancy. The package that adds the first occupied block without `SOLID` must switch collision queries to the flag in the same PR.
- `voxel-bricks::BrickMap` defaults to “all non-air are solid” and switches to flag checks via `SolidTable::from_block_table` when a non-solid occupied block appears.

**Open point: `voxel_model` reference.** DATA lists the field but no doc says what the reference is, and no starter block has one. Recommended: a model name string, resolved to `assets/models/<name>.vmodel`; add the key to `blocks.toml` and the loader together when the first block needs it.

**Palette texture / buffer:** GPU gets an array indexed by `block_id` (or by compact palette index inside a brick — see below).

## Brick payload encodings

Choose encoding per brick based on occupancy (encoder picks; decoder accepts all versioned forms).

### A — Dense palette indices (good for mixed terrain)

- **8³ = 512 cells** (LOCKED brick size — see [ENGINE.md](ENGINE.md))
- Occupancy: **512-bit** bitmask recommended beside indices
- Each cell: `u8` **local palette index** (0..15) **or** `u16` raw `block_id` if local palette overflows
- Local palette header: up to 16 × `u16` block_ids
- **Cell index order:** `index = x + 8·z + 64·y` (X fastest, then Z, then Y) — same order as [ENGINE.md](ENGINE.md) “Linear memory order”

**Default Stage 1 (implemented in `voxel-bricks`):** dense `u8` local indices + 16-entry palette (air included) + occupancy mask. Overflow brick upgrades to raw `u16` cells.

### B — Sparse run-length (RLE) (good for mostly-air or layered soil)

- List of runs: `(start_morton or y-major index, length, block_id)`
- Use when solid count < ~25% or when a brick is stratified (soil layers)
- **Not implemented in WP-E02.** The runtime encoder picks Constant / Palette / Raw only. RLE remains a disk/network option for a later package; the in-memory API does not require it.

### C — Constant brick

- Single `block_id` for all cells (bedrock slab, water later)
- **Implemented:** uniform non-air bricks store no cell buffer (0 B heap payload)

On disk / network: wrap with `encoding: u8` + `revision: u32`. Runtime revisions live on `Brick::revision`; empty bricks are omitted from the map rather than encoded as constant air.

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

**Runtime (WP-E03):** `voxel_bricks::BrickMap` owns a sparse `HeightMap` of max **solid** Y per column (solidity from `SolidTable`). Empty columns are omitted. Edits (`set` / `fill` / `write_box`) keep samples current; canopy min/max is a separate optional map (not implemented).

## Voxel models (props, tools, vehicle hulls)

### Authoring pipeline

```
Blender mesh / volume  →  tools/blender  →  tools/voxelize  →  .vmodel
         ↑                                         ↓
  assets/voxel-sources/                 assets/models/*.vmodel
```

Axes, units and the Blender-to-engine mapping are in [ENGINE.md](ENGINE.md) under "Coordinate systems". `tools/voxelize` does no axis conversion; the mesh it reads must already be in engine axes.

The extension is `.vmodel`. `.voxbrick` (named in an earlier draft of this diagram) is not used.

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

### `.vmodel` v1 encoding (WP-T01)

What [`tools/voxelize`](../../tools/voxelize/README.md) writes and what a loader must read. The table above is the logical contract; this section fixes the bytes.

**File:** one JSON object (RFC 8259), UTF-8, no BOM, extension `.vmodel`. There is no binary form yet. A binary or brick-encoded form must use a new `format_version`.

**Keys:** exactly these four, all required.

| Key | JSON value | Rules |
|---|---|---|
| `format_version` | integer | `1`. A reader rejects any other value |
| `size` | `[x, y, z]` | Each ≥ 1. Every voxel has `0 <= p < size` on each axis. The tool writes the tight bounds of the voxels; a reader must not assume they are tight |
| `origin` | `[x, y, z]` | The pivot: a cube-corner point in the same space as `p`. May lie outside `0..size`. A model placed with its pivot at world cube `W` puts voxel `p` in world cube `W + p - origin` |
| `voxels` | array, at least one entry | Each entry is `{"p": [x, y, z], "block_id": n}` with exactly those two keys. `block_id` is 1..65535; air (0) is never stored. Each `p` appears at most once |

- **Numbers:** JSON integers only, no fraction and no exponent (`2.0` and `2e0` are invalid). `size`, `origin` and `p` components fit i32; `block_id` fits u16.
- **Space:** model space of [ENGINE.md](ENGINE.md) "Coordinate systems": one cube = 1 inch, +X right, +Y up, +Z forward, left-handed. Voxel `p` fills the cube from `p` to `p + 1` on each axis. The tool passes X, Y and Z through from the mesh unchanged.
- **Blocks:** `block_id` values come from [`assets/blocks.toml`](../../assets/blocks.toml). The file carries no block names, colours or `content_version`. A loader that meets an ID it does not know follows the rule under Versioning below.
- **`palette_override`:** has no encoding yet. v1 files do not carry it, and an absent key means no override. Define its encoding here before any tool writes it.
- **Strictness:** any other key, a duplicate key, a duplicate `p`, or a value outside the rules above makes the file invalid. Readers reject invalid files; they do not repair them.
- **Order:** a reader accepts any key order, any JSON whitespace and any voxel order. The tool writes one canonical form so rebuilds are byte-identical: keys in the table's order, voxels sorted by `y`, then `z`, then `x`, one voxel per line, `", "` and `": "` separators, LF line ends, one trailing newline.

```json
{
"format_version": 1,
"size": [2, 2, 1],
"origin": [1, 0, 0],
"voxels": [
{"p": [0, 0, 0], "block_id": 17},
{"p": [1, 0, 0], "block_id": 17},
{"p": [1, 1, 0], "block_id": 18}
]
}
```

Reference reader and writer: `tools/voxelize/voxelize_lib/vmodel.py`. The text form costs about 37 bytes per voxel, so it suits small props; large solid models need the brick or binary form.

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
- **Where `content_version` lives (D32).** The block table owns it: the top-level integer key `content_version` in [`assets/blocks.toml`](../../assets/blocks.toml), read through `BlockTable::content_version()`. A save copies the value it was written with into `meta.json` as `content_version` ([SAVES.md](../ux/SAVES.md)); `stock_map_content_version` in the same file is the stock map's own version, a different number. `.vmodel` v1 files do not carry it.
- Bump it when a shipped row changes meaning or is tombstoned. Appending a row does not need a bump: a build that does not know the new ID handles it by the rule below.
- Migrations: map old block IDs forward; never silently drop unknown IDs (keep as “mystery solid” stub).

## Related

- Blocks table: [../content/BLOCKS.md](../content/BLOCKS.md)
- Physics mass / debris: [PHYSICS.md](PHYSICS.md)
- Tools README: [../../tools/README.md](../../tools/README.md)
