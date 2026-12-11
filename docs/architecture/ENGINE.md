# Engine architecture (cube-first)

Design contract for the custom voxel engine. **No implementation in Stage 0.**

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

| Space | Unit | Notes |
|---|---|---|
| Cube grid | 1 cube | Integer `(x,y,z)`; +Y up |
| Brick grid | 1 brick = **8** cubes | `brick = floor(cube / 8)` |
| World meters | `cube * 0.0254` | UI / physics SI helpers |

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

## Window, threads and frame hooks (WP-E04)

The game starts with `voxel_engine::app::run(config, simulation, make_renderer)`.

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
| Ray marcher (WP-E06) | `Renderer` + `Frame` / `RenderTarget` | Factory runs on the render thread with `SurfaceInfo` (device, queue, format, size). Each frame: record into `frame.target.encoder` drawing to `frame.target.view`; do **not** present. Use `SimView` (`previous`/`current`/`alpha`) for camera interpolation. |
| Player controller (WP-P00) | `Simulation::fixed_update` + `StepContext` | `step.dt` is `1/60` s; `step.input` is that tick's `InputState` (held keys, edges, mouse delta while captured). Prefer taking `&InputState` + `dt` in gameplay functions so they test without a window. |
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
