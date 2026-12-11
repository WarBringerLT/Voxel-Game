# Engine architecture (cube-first)

Design contract for the custom voxel engine. **No implementation in Stage 0.**

## Design goals

- Authoritative world = voxel volume at ~**1 inch** cube edge (exact scale constant `CUBE_INCHES = 1.0`, world unit = 1 cube).
- Organize space into **bricks** (fixed-size blocks of cubes, default **16³** cubes per brick).
- **Ray march / brick-trace** primary visibility; optional mesh LOD for distant rings later.
- Scale outdoor farms via **LOD rings**, **height-map skips**, and **canopy skips**.
- Separate **world voxels** (settled, brick-backed) from **entity voxels** (debris, vehicles, held tools).

## Coordinate systems

| Space | Unit | Notes |
|---|---|---|
| Cube grid | 1 cube | Integer `(x,y,z)`; +Y up |
| Brick grid | 1 brick = 16 cubes | `brick = floor(cube / 16)` |
| World meters | `cube * 0.0254` | Only for UI / physics constants that think in SI |

**Open question:** confirm 16³ vs 32³ brick size for GPU cache and edit granularity (see PR open questions).

## Bricks

Each brick stores:

- Dense or sparse **palette indices** for 16³ cells (see [DATA.md](DATA.md))
- Dirty flag / revision counter for GPU upload
- Optional local AABB of non-air (for ray early-out)
- Neighbour occupancy hints (optional)

Empty bricks may be omitted from the sparse brick map entirely (`HashMap<BrickCoord, Brick>` or chunked page table).

### Brick lifecycle

1. **Allocate** on first solid write
2. **Edit** increments revision; marks dirty
3. **Upload** dirty bricks to GPU buffer (async, double-buffered)
4. **GC** empty bricks after settle (optional delayed)

## Ray tracing / marching

Primary path: camera ray → traverse brick grid → within brick, DDA or 3D Amanatides–Woo over cubes → shade on hit.

### Acceleration

1. **Brick empty skip** — missing brick ⇒ jump to next brick boundary.
2. **Height-map skip** — 2D max-occupied-Y per column (or per N×N column block). Rays above the height map advance to the max Y plane before cube DDA.
3. **Canopy skip** — secondary min/max Y band for sparse overhead foliage; rays that miss the band skip the canopy slab.
4. **LOD ring** — beyond ring N, march coarser virtual cubes (2×, 4×, …) or pre-collapsed brick mip.

### Hit result

```
Hit {
  cube: IVec3,
  normal: IVec3,      // face normal
  distance: f32,
  block_id: u16,      // via palette
  brick_rev: u32,
}
```

## LOD rings

| Ring | Range (cubes, indicative) | Representation |
|---|---|---|
| 0 | 0–128 | Full 1× cubes, full materials |
| 1 | 128–256 | 2× virtual cubes (majority / priority filter) |
| 2 | 256–512 | 4× or brick-mip colour |
| 3 | 512+ | Height-field / far impostor |

Hysteresis on ring boundaries to avoid pop. LOD is **view-dependent**; edits always apply at ring-0 resolution in the authoritative CPU/world store.

## Lighting, fog, shadows

**Stage 1 (minimum)**

- Single sun direction + sky colour gradient
- Distance fog (exponential) tied to LOD far ring
- Ambient + Lambert on face normal; material tint from palette

**Stage 1+ / 2**

- Brick-local ambient occlusion (face corners from neighbour solid tests) baked or screen-space approximate
- Cascaded shadow map **or** ray-marched soft shadow samples toward sun (budgeted; start with 1–4 taps)

**Non-goals early:** full GI, reflective water, volumetric clouds as gameplay blockers.

## Entity vs world voxels

| Kind | Storage | Rendering | Physics |
|---|---|---|---|
| World | Sparse bricks | Brick ray march | Static / terrain queries |
| Entity (debris, props) | Instance transform + small voxel model or single cube | Rasterized cubes or secondary ray list | Rigid / simplified |
| Vehicle | Articulated entities + optional voxel hull | Same as entity | Capsule/AABB vs world |

When debris **settles**, it **re-enters** the world: stamp palette indices into bricks, destroy entity (see [PHYSICS.md](PHYSICS.md)).

## GPU upload strategy

1. CPU owns authoritative bricks.
2. Dirty set queued each frame (cap uploads per frame, e.g. N bricks or M MB).
3. GPU buffer: structured brick atlas or bindless buffer of brick payloads + page table texture/buffer mapping `BrickCoord → gpu index`.
4. Double-buffer or persistent-map streaming to avoid stalls.
5. Materials/palette = small SSBO/UBO updated rarely.
6. Entity debris: instance buffer; when count > **crowd threshold** (default 2k–8k TBD), switch to **GPU-planned flight** (precomputed parabola / noise curl in compute, no per-cube CPU integration).

### Upload priorities

1. Bricks in ring 0 frustum
2. Bricks recently edited
3. Prefetch ring 1 around camera
4. Background mips for far rings

## Streaming & world size

Starter map can be a fixed brick region (e.g. 64×16×64 bricks). Streaming pages are Stage 3+; design bricks so regions can unload without rewriting the tracer.

## Debug requirements (Stage 1)

- Toggle: brick bounds, LOD ring tint, height-map viz, upload budget HUD, ray cost heatmap

## Related packages

WP-E01 … WP-E08 in [../WORK_PACKAGES.md](../WORK_PACKAGES.md).
