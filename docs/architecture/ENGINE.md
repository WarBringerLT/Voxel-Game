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

One convention for the engine, the game, map data and tools (decisions D28 to D30 in [`AI/DECISIONS.md`](../../AI/DECISIONS.md)). **Canonical place for every axis assumption** — change here and in `voxel_bricks::coords` once.

| Space | Unit | Notes |
|---|---|---|
| Cube / voxel grid | 1 cube | Integer `(x,y,z)`; cell fills `[x,x+1)` on each axis |
| Brick grid | 1 brick = **8** cubes | `brick = floor(cube / 8)` toward −∞ |
| Chunk grid | 1 chunk = **16** bricks = 128 cubes | Streaming grain ([STREAMING.md](STREAMING.md)) |
| World (continuous) | 1.0 = one cube | Physics / camera; **not** metres |
| World metres | `cube * 0.0254` | UI / authored map data only |

### World axes

| Axis | Points |
|---|---|
| +X | East |
| +Y | Up |
| +Z | North |

- **Handedness: left-handed.** With +X east and +Y up, a right-handed frame would put +Z south; here +Z is north. Use left-handed view and projection maths (in `glam` terms `look_to_lh` and `perspective_lh`, never the `_rh` forms). A camera that looks north with no roll sees +X to its right and +Y up, which is also wgpu clip space (+X right, +Y up, depth 0 near to 1 far), so no axis is flipped between world and screen.
- **Primary march NDC:** the fullscreen triangle builds UV from clip xy (`uv = pos·0.5 + 0.5`, Y-up). Reconstruct rays with `ndc = uv·2 − 1` — do **not** apply a top-left `1 − uv.y·2` flip. Negative pitch (looking down) must put ground in the **lower** half of the frame.
- **Origin.** For `homestead_01`, `X = 0, Z = 0` is the centre of the 1280 m envelope, so the map spans ±640 m on X and Z and half of all coordinates are negative. What sits at `Y = 0` is stated per map.
- **Negative coordinates are normal.** Floor means toward minus infinity: `brick = cube.div_euclid(8)`, cell in brick `= cube.rem_euclid(8)`, chunk `= brick.div_euclid(16)`. Rust `/` and `%` truncate toward zero and put cube −1 in brick 0, which is wrong.
- **Linear memory order** (voxel indices in a brick, brick indices in a chunk, dense `read_box` / `write_box` buffers): **X fastest, then Z, then Y.** One brick occupancy word is one XZ layer (`index = x + 8·z + 64·y`).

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
- Occupancy bitmask (512 bits) — bit set ⇔ cell is non-air
- Revision counter for GPU upload; dirty set on the world map
- Optional neighbour hints (not in WP-E02)

Empty bricks omitted from the sparse map.

### Brick lifecycle

1. **Allocate** on first solid write  
2. **Edit** increments revision; marks dirty  
3. **Upload** dirty bricks via budgeted queue ([PERFORMANCE.md](PERFORMANCE.md))  
4. **GC** empty bricks after settle (delayed OK) — WP-E02 drops them from the map immediately when the last non-air cell clears

### Brick map API (crate `voxel-bricks`, WP-E02 + WP-E03)

CPU-only leaf crate: `engine/crates/voxel-bricks`. No GPU dependency. Callers depend on it directly (or via a later `voxel_engine` re-export).

| Caller | Use |
|---|---|
| Renderer / GPU upload (E05, E06) | `BrickMap::brick`, `is_brick_empty`, `drain_dirty`, `Brick::{revision,mask,encoding,copy_cells,palette,cells_u8,cells_u16}` |
| Height-map skip (E07) / queries | `BrickMap::max_solid_y`, `max_solid_y_at`, `height_map` |
| Player / gravity | `BrickMap::is_solid_at`, `box_hits_solid` (world AABB in cube units) |
| Test map generator (C02) | `BrickMap::{set,fill,write_box,read_box}` |

Key types (cube = voxel = one inch):

| Type | Role |
|---|---|
| `VoxelPos` / `BrickPos` / `ChunkPos` | Integer grid positions |
| `ColumnPos` | World XZ of one 1×1 cube column |
| `VoxelBox` | Half-open voxel AABB (`min` inclusive, `max` exclusive) |
| `Aabb` | Continuous world box in cube units |
| `Brick` | One 8³ payload + mask + revision |
| `BrickMap` | Sparse `HashMap<BrickPos, Brick>` + dirty set + `SolidTable` + `HeightMap` |
| `HeightMap` | Sparse max solid Y per column (1 sample / 1×1 cube); updated on edits |
| `DirtyBrick { pos, revision }` | `revision == 0` means the brick was removed |
| `SolidTable` | Per-`block_id` collision solidity (from `SOLID` flags, or “all non-air”) |
| `BlockId` / `AIR` | Re-exported from `voxel-blocks` |

Encodings (payload heap bytes; empty bricks are absent):

| Encoding | When | Payload |
|---|---|---|
| Constant | Uniform non-air | **0 B** |
| Palette | ≤ 16 distinct ids (air included) | **544 B** |
| Raw | Palette overflow | **1024 B** |

Occupancy mask: 512 bits, word `y` = XZ layer at local height `y`, bit `index & 63` inside the word (`index = x + 8z + 64y`).

**Measured** (release, CI Linux VM, `cargo bench -p voxel-bricks --bench bricks`):

| Op | Result |
|---|---|
| Fill 64³ uniform | ~0.07 ms; 512 constant bricks; **0 B** payload |
| Fill 256×1×256 slab | ~1.3 ms; 1024 bricks |
| `write_box` 32×16×32 mixed | ~0.09 ms |
| Hot single-voxel edit | ~33 ns |
| `is_solid_at` hit+miss pair | ~9 ns |
| Player-sized `box_hits_solid` | ~50 ns |

Working-set sketch for a 1280×1280 m map at inch scale: ~50 400² surface columns. A 1-brick-thick constant dirt skin is ~4×10⁷ bricks × ~24 B header ≈ **~1 GB** of map overhead with **0 B** cell payload; mixed Palette terrain is the driver (544 B/brick). Stay inside the 10–24 GB band by streaming cold chunks (WP-S01) — do not keep the whole fine volume resident.

**Height map (WP-E03):** `BrickMap` keeps a sparse `HeightMap` — one max solid Y per 1×1 column (`ColumnPos`), stored in 8×8 brick-XZ tiles. `set` / `fill` / `write_box` update it; `max_solid_y(x,z)` returns `None` for empty columns. Changing the `SolidTable` rebuilds samples (`set_solid_table`). Canopy min/max and streaming mips are not in this package. E07/E10 may still sample an interim resident column grid until they wire to this API.

Seams left for later packages (not built here): save deltas / stock I/O, RLE brick encoding (DATA “B”), neighbour hints, local solid AABB cache. Chunk residency: WP-S01 (`voxel-stream`). Budgeted GPU upload + page table: WP-E05 (`voxel-upload`). Leave-world debris: WP-E09 / `voxel-debris` (see entity table below).

## Ray tracing / marching

Camera ray → brick-grid DDA → within brick, masked cube DDA → shade on hit.

Acceleration (mandatory for Stage 1+ benchmarks): empty-brick skip, height-map skip, canopy skip, LOD rings, hard step caps. Full budgets in PERFORMANCE.md.

**WP-E07** wires the first three into `voxel-march` (GPU `march.wgsl` + CPU `trace_brick_map_stats`). Authoritative per-column max solid Y lives on `BrickMap::height_map` (WP-E03); the GPU path samples a dense resident brick-column min/max grid. Above-max / empty columns **XZ-macro-jump** (sky rays must not crawl empty Y); looking down jumps onto `max_y+1`. F4 enables the ray-step heatmap debug view.

**WP-E08** adds LOD rings: ring 1 = 2× and ring 2 = 4× (derived `2×` enter/exit) with hysteresis. Defaults favour outdoor pads (96 / 72).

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

### WP-E08 LOD rings (`voxel-march`)

- Near rays sample **1×** cubes; beyond `LodConfig::ring1_enter` promote to **2×**; beyond `2×` enter promote to **4×** (derived radii).
- Hysteresis: demote only when distance falls below the matching exit (`exit < enter`) so ring edges do not thrash.
- Defaults: enter/exit **384 / 288** (~10 m of fine cubes; owner 2026-12-11). LOD cells are coverage-tested (a coarse cell stands on a layer ≥ ¼ solid) and clipped to the true top; shading uses the fine cube under the hit, so ring edges don't show.
- Defaults: enter **256** / exit **192** cubes (~6.5 m / ~4.9 m); `LodConfig::OFF` or `lod_enter ≤ 0` disables.
- Rings 2–3 (4× / heightfield) and optional LOD tint / blend are out of scope for E08.

## Lighting, fog, shadows

**Stage 1 (minimum):** sun + sky gradient, distance fog, Lambert, palette tint.

**WP-E10 (cascades default):** primary marcher samples **cascaded heightfield / brick-mip** sun visibility from the interim column max-Y grid (near/mid/far strides). Settings technique enum: `Cascades` | `Ray taps` (stub) | `Off` — selectable via `MarchRenderer` / `--shadow` / F5 until WP-U02. Quality scales tap count. Not uncapped cube shadow rays.

**Later / settings-gated:** AO, real budgeted ray taps, sunbeams, clouds — each with quality dropdowns that cut **step counts**, not “cube totals.”

## Entity vs world voxels

| Kind | Storage | Rendering | Physics |
|---|---|---|---|
| World | Sparse bricks | Brick ray march | Static queries |
| Debris (flying) | Entity / GPU plan — **not** world cells | Instances / compute draw | Simplified / visual-only at crowd |
| Settled piles | World bricks or pile records | World | Static |
| Vehicle | Entity + optional voxel hull | Entity path | OBB/capsule vs world |

### Leave-world debris API (WP-E09)

Crate [`voxel-debris`](../../engine/crates/voxel-debris): flying cut material must not rewrite bricks every frame.

| Type / fn | Role |
|---|---|
| `DebrisStore` | Dense leave-world cubes (`block_id`, `pos`, `vel`, `Flying` / `Settling` / `Planned`) |
| `CutQuery` / `cut_and_leave` | Enumerate cuttable solids → **one** batched remove → spawn entities |
| `DebrisStore::fixed_update` | Gravity + solid reads only; **never** `BrickMap::set` while flying |
| `DebrisInstance` / `instances()` | Snapshot for the draw path |
| `DebrisDrawer` | Instanced unit cubes into `RenderTarget` after the E06 marcher |

Settle → pile stamp is **WP-P01**. Acceptance: `E09_AIRBORNE_ACCEPTANCE` (1000) airborne with `dirty_count == 0` after the cut drain.

## GPU upload strategy

1. CPU (sim) owns authoritative bricks + delta layer.  
2. Dirty set capped per frame (bricks and MB).  
3. Page table + brick atlas/buffer on GPU.  
4. Double-buffer / async; never stall render on whole-world sync.  
5. Crowd debris → GPU flight plans (PERFORMANCE / PHYSICS).

### Budgeted upload API (crate `voxel-upload`, WP-E05)

| Type | Role |
|---|---|
| `UploadBudget { max_bricks, max_bytes }` | Per-frame caps (default 256 bricks **or** 1 MiB) |
| `UploadQueue` | `enqueue_dirty(&mut BrickMap)` then `take_budgeted()` → `BrickUploadBatch` |
| `UploadCounters` | `dirty_pending`, last-frame bricks/bytes, lifetime totals |
| `ResidentBricks` | CPU mirror of GPU atlas slots; upsert reuses; remove frees |
| `DeviceLimitRequest` / `required_device_limits()` | Floors merged into `GpuContext` wgpu limits |
| `batch_all_bricks` / `upload_channel` | Uncapped bootstrap + sim→render channel (walkable path) |

`voxel-march` re-exports these for I01. The atlas grows on demand (page table from `65536`, doubling; ceiling `MAX_RESIDENT_BRICKS` = 1 M bricks). Cells are 8-bit block ids in four 128 MiB storage bindings (`ATLAS_PART_BRICKS`); the shader's page-probe cap (64) matches `MAX_PAGE_PROBES`. The walkable farm map is ~0.9 M bricks.

## Streaming & world size

Stock maps + chunk residency: [STREAMING.md](STREAMING.md), [WORLD_AND_SAVES.md](WORLD_AND_SAVES.md). Stage 1 may fully resident a small region while APIs are stubbed.

## Debug requirements (Stage 1)

Brick bounds, LOD tint, height-map viz, upload HUD, **ray-step heatmap**, debris mode.

## Window, threads and frame hooks (WP-E04)

The game starts with `voxel_engine::app::run(config, simulation, make_renderer)`.

**One EventLoop per process (LOCKED for boot UX):** winit allows only one `EventLoop` per process. `app::run` creates it; calling `app::run` again after return fails with `EventLoop can't be recreated`. Default boot (`game/src/session.rs`) keeps splash → Main Menu → New Game / Continue walkable inside **one** `app::run` via mode switch. `--walkable` / smoke flags also call `app::run` only once. Future ESC pause → Quit to Main Menu must stay in that same loop.

| Thread | Name | Role |
|---|---|---|
| Main | (OS main) | Window, winit event loop, input, mouse capture / fullscreen |
| Render | `vx-render` | Surface acquire → [`Renderer::render`] → submit → present |
| Sim | `vx-sim` | Fixed-step [`Simulation::fixed_update`] at **60 Hz** |
| Stream | `vx-stream-N` | Worker pool (jobs later; WP-S*) |
| Asset | `vx-asset` | Worker pool (decode later) |
| Net | — | Not started here (WP-N03) |

One `GpuContext` per process, shared (`Send + Sync`). Surface and device come from the same Vulkan instance via `GpuContext::new_for_window` (adapters that cannot present are dropped before NVIDIA-first ranking). Bring-up is serialised — see `engine/README.md`.

### Hooks for parallel packages

| Caller | Trait / type | Contract |
|---|---|---|
| Ray marcher (WP-E06) | `Renderer` + `Frame` / `RenderTarget` | Factory runs on the render thread with `SurfaceInfo` (device, queue, format, size). Each frame: record into `frame.target.encoder` drawing to `frame.target.view`; do **not** present. Use `SimView` (`previous`/`current`/`alpha`) for camera interpolation. Crate **`voxel-march`**: [`CameraSnapshot`] + [`MarchView`]; sim sends [`BrickUploadBatch`](../../engine/crates/voxel-march/README.md) via channel; [`MarchRenderer`] implements `Renderer`. I01 maps P00 [`CameraPose`](../../engine/crates/voxel-player/README.md) → `CameraSnapshot` (same eye/yaw/pitch contract). |
| Player controller (WP-P00) | Crate `voxel-player`: `PlayerController::fixed_update` + `CameraPose` snapshot | Wire from `Simulation::fixed_update` (`step.dt` = `1/60` s). Map `InputState` → `PlayerInput`; pass `&BrickMap` as `SolidWorld`. Renderer reads pose via `MarchView` (eye in cubes + yaw + pitch). |
| Game exe / overlay (WP-E12, WP-I01) | `app::run`, `AppHandle`, `ClearRenderer` | Wire sim + renderer; `AppHandle` for capture/exit/vsync/fullscreen; F3 is `KeyCode::F3` on `InputState`. Until E06, `ClearRenderer` proves present. |

Unattended runs: `--frames` / `--seconds`, optional `--demo-input`, `--capture` (PPM of a presented frame), `--stats` (frame-time summary). Scripted input shares the same `InputCollector` as the window.

### Settings → present (defaults)

| Setting | Default | Engine |
|---|---|---|
| Resolution | 1920×1080 | Window inner size / surface |
| VSync | On | `PresentMode::Fifo` (off → Mailbox, else Immediate, else Fifo) |
| Fullscreen | Off | Borderless on current monitor |

## Related packages

`WP-E*` / `WP-S*` in [../WORK_PACKAGES.md](../WORK_PACKAGES.md).
