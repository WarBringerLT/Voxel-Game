# Engine architecture (cube-first)

Design contract for the custom voxel engine. Implementation started with Stage 1; what exists is listed in [`engine/README.md`](../../engine/README.md).

Performance detail, streaming, and save/world layering live in sibling docs — keep this file as the structural contract.

| Sibling | Topic |
|---|---|
| [PERFORMANCE.md](PERFORMANCE.md) | Ray-step budgets, video pain → fixes, profiling, ≥60 FPS targets |
| [STREAMING.md](STREAMING.md) | Chunks, residency rings, async I/O, hysteresis |
| [WORLD_AND_SAVES.md](WORLD_AND_SAVES.md) | Stock maps + delta saves |
| [PHYSICS.md](PHYSICS.md) | Debris leave-world, piles, vehicles |

## Design goals

- Authoritative world = voxel volume at ~**1 inch** cube edge (`CUBE_INCHES = 1.0`, world unit = 1 cube).
- Organize space into **bricks** of **8³** cubes (**LOCKED** — see below).
- **Ray march / brick-trace** primary visibility.
- Scale outdoor farms via **LOD rings**, **height-map skips**, and **canopy skips**.
- Separate **world voxels** (settled, brick-backed) from **entity / GPU debris** (never animate by rewriting world cells every frame).
- **Stack LOCKED: Rust + wgpu** (Vulkan); custom engine we own; agents implement docs contracts ([../ux/SETTINGS.md](../ux/SETTINGS.md)).
- **Reference HW:** RTX 3060 6GB laptop — budgets in [PERFORMANCE.md](PERFORMANCE.md).
- **Multi-threaded** from the start (render / sim / stream / net workers).
- **Shadows default:** cascaded heightfield/brick-mip maps (ray taps optional).

## Locked: brick size 8³

| | |
|---|---|
| **Decision** | `BRICK_SIZE = 8` |
| **Why** | Matches sparse brickmap layouts used by fine-voxel ray engines with distance LOD rings (the reference video’s visual approach: near cubes stay sharp; far rings coarsen when a cube ≈ one pixel). 8³ keeps thin grass from poisoning huge bricks for empty-skip, fits a 512-bit occupancy mask, and limits dirty upload bytes per edit vs 16³/32³. |
| **Chunk** | Streaming chunk = 16³ bricks (see STREAMING.md) |

## Coordinate systems

One convention for the engine, the game, map data and tools (decisions D28 to D30 in [`AI/DECISIONS.md`](../../AI/DECISIONS.md)).

| Space | Unit | Notes |
|---|---|---|
| Cube grid | 1 cube | Integer `(x,y,z)`; +Y up |
| Brick grid | 1 brick = **8** cubes | `brick = floor(cube / 8)` |
| World meters | `cube * 0.0254` | UI / physics SI helpers |

### World axes

| Axis | Points |
|---|---|
| +X | East |
| +Y | Up |
| +Z | North |

- **Handedness: left-handed.** With +X east and +Y up, a right-handed frame would put +Z south; here +Z is north. Use left-handed view and projection maths (in `glam` terms `look_to_lh` and `perspective_lh`, never the `_rh` forms). A camera that looks north with no roll sees +X to its right and +Y up, which is also wgpu clip space (+X right, +Y up, depth 0 near to 1 far), so no axis is flipped between world and screen.
- **Origin.** For `homestead_01`, `X = 0, Z = 0` is the centre of the 1280 m envelope, so the map spans ±640 m on X and Z and half of all coordinates are negative. What sits at `Y = 0` is stated per map.
- **Negative coordinates are normal.** Floor means toward minus infinity: `brick = cube.div_euclid(8)`, cell in brick `= cube.rem_euclid(8)`, chunk `= brick.div_euclid(16)`. Rust `/` and `%` truncate toward zero and put cube −1 in brick 0, which is wrong.

### Units

- One world unit is one cube, one inch, exactly 0.0254 m. Positions, sizes, speeds (cubes/s) and accelerations inside the engine are in cubes. Meters appear only at the edges: UI, authored map data, and tuning values quoted from design docs. `cubes = meters / 0.0254` (1 m ≈ 39.37 cubes); round to the nearest cube where a whole cube is needed.
- Integer cube `(x, y, z)` is the cell that fills `[x, x+1)` on each axis. The cube that contains a float point `p` is `floor(p)` per axis. A float coordinate with a whole value lies on a cube face, not at a cube centre.
- Float positions are `f32` cubes. At the edge of `homestead_01` (±25,200 cubes) the spacing between adjacent `f32` values is 1/512 cube (0.05 mm).
- Angles are radians.

### Heading and camera pose

- **Yaw** is a compass bearing: 0 faces north (+Z), π/2 faces east (+X). It increases clockwise seen from above. **Pitch** is 0 when level and positive looking up. There is no roll.
- `forward = (sin yaw · cos pitch, sin pitch, cos yaw · cos pitch)` and `right = (cos yaw, 0, −sin yaw)`. At yaw 0, forward is +Z and right is +X.
- A camera pose is an eye position in cubes plus yaw and pitch. Packages that hand a camera to each other pass exactly these values.

### Model space and map data

- **Models** (`.vmodel`, [DATA.md](DATA.md)) use the same axes: +X right, +Y up, +Z forward. A model placed with yaw 0 faces north.
- **Map data in meters** (plots, POIs) is `(x_m, z_m)` with +X east, +Z north and the origin at the map centre. A polygon is counter-clockwise ([PLOTS.md](../gameplay/PLOTS.md) `boundary`) when it runs counter-clockwise on a north-up map, which is a positive shoelace sum `Σ (x_i · z_{i+1} − x_{i+1} · z_i)`.

### From Blender

Blender is right-handed and Z-up, and its default unit is the meter.

```
engine (X, Y, Z) = (blender x, blender z, blender y) / 0.0254
```

- Blender's top view is then the map: Blender +X is east, Blender +Y is north, Blender +Z is up. Model a vehicle with its nose toward Blender +Y.
- The swap changes handedness, so triangle winding reverses. [`tools/voxelize`](../../tools/voxelize/README.md) ignores winding.
- No Forward/Up setting of Blender's OBJ exporter produces this mapping, because every setting is a rotation and this is not. The exporter's default (Forward −Z, Up Y) writes `(x, z, −y)`, which mirrors the model north to south. WP-T02 applies the swap itself; `tools/voxelize` passes mesh X, Y, Z through unchanged.

## Bricks

Each brick stores:

- Dense or sparse **palette indices** for 8³ cells (see [DATA.md](DATA.md))
- Occupancy bitmask (512 bits) and/or local solid AABB
- Dirty flag / revision counter for GPU upload
- Optional neighbour hints

Empty bricks omitted from the sparse map.

### Brick lifecycle

1. **Allocate** on first solid write  
2. **Edit** increments revision; marks dirty  
3. **Upload** dirty bricks via budgeted queue ([PERFORMANCE.md](PERFORMANCE.md))  
4. **GC** empty bricks after settle (delayed OK)

## Ray tracing / marching

Camera ray → brick-grid DDA → within brick, masked cube DDA → shade on hit.

Acceleration (mandatory for Stage 1+ benchmarks): empty-brick skip, height-map skip, canopy skip, LOD rings, hard step caps. Full budgets in PERFORMANCE.md.

### Hit result

```
Hit {
  cube: IVec3,
  normal: IVec3,
  distance: f32,
  block_id: u16,
  brick_rev: u32,
}
```

## LOD rings

View-dependent; authoritative world always fine.

| Ring | Virtual cube | Role |
|---|---|---|
| 0 | 1× | Near / gameplay |
| 1 | 2× | Mid |
| 2 | 4× | Far |
| 3 | 8× / heightfield | Horizon |

Radii from **render distance** setting; hysteresis + optional blend to avoid video-style pop/giant cubes. Promote coarser ring when fine cube subtends ≈ **one pixel**.

## Lighting, fog, shadows

**Stage 1 (minimum):** sun + sky gradient, distance fog, Lambert, palette tint.

**Later / settings-gated:** AO, budgeted shadow rays or cascades, sunbeams, clouds — each with quality dropdowns that cut **step counts**, not “cube totals.”

## Entity vs world voxels

| Kind | Storage | Rendering | Physics |
|---|---|---|---|
| World | Sparse bricks | Brick ray march | Static queries |
| Debris (flying) | Entity / GPU plan — **not** world cells | Instances / compute draw | Simplified / visual-only at crowd |
| Settled piles | World bricks or pile records | World | Static |
| Vehicle | Entity + optional voxel hull | Entity path | OBB/capsule vs world |

## GPU upload strategy

1. CPU (sim) owns authoritative bricks + delta layer.  
2. Dirty set capped per frame (bricks and MB).  
3. Page table + brick atlas/buffer on GPU.  
4. Double-buffer / async; never stall render on whole-world sync.  
5. Crowd debris → GPU flight plans (PERFORMANCE / PHYSICS).

## Streaming & world size

Stock maps + chunk residency: [STREAMING.md](STREAMING.md), [WORLD_AND_SAVES.md](WORLD_AND_SAVES.md). Stage 1 may fully resident a small region while APIs are stubbed.

## Debug requirements (Stage 1)

Brick bounds, LOD tint, height-map viz, upload HUD, **ray-step heatmap**, debris mode.

## Related packages

`WP-E*` / `WP-S*` in [../WORK_PACKAGES.md](../WORK_PACKAGES.md).
