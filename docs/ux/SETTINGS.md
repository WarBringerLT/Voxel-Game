# Settings & boot threading

English UI (**LOCKED**). Real widgets: sliders, dropdowns, buttons, toggles.

## Boot: in-process splash (**LOCKED**)

```
Process start → splash (same process) → threads + wgpu/NVIDIA device → Main Menu
```

Warm: pipelines, audio, settings, stock map catalog, optional username load.

## Thread model (**LOCKED**)

| Thread | Work | Must not |
|---|---|---|
| Main / UI | Menus, input, present coord | Heavy I/O |
| Render | Ray march, uploads, cascades | Block on disk |
| Sim | Player, vehicles, cuts, piles | GPU waits |
| Stream workers | Chunk + delta prep | Touch live GPU mem |
| Asset | Decode later | Sim mutations |
| Net (coop) | Client socket I/O | Own voxel truth |

**Simulation rate (WP-E04):** fixed **60 Hz** (`1/60` s per tick). Render presents as fast as the swapchain allows; camera/motion interpolate between the last two sim snapshots. See [ENGINE.md](../architecture/ENGINE.md) “Window, threads and frame hooks”.

## Stack (**LOCKED**)

| Pick | Why |
|---|---|
| **Rust + wgpu** (Vulkan) | GPU-first brick buffers, compute flight plans, explicit uploads; agents implement docs contracts in our engine |
| **RTX 3060 6GB** reference | Budgets in [PERFORMANCE.md](../architecture/PERFORMANCE.md) |

Escape hatch (ash/raw Vulkan) only if wgpu blocks a critical path — do not dual-maintain early.

**v1 backend behaviour (D35, as built by WP-E01):**

- Only the Vulkan backend is compiled in. There is no DX12, OpenGL or Metal fallback; a machine without a Vulkan driver gets a clear start-up error. Adding a fallback backend is a new decision.
- Adapter choice: discrete NVIDIA first, then other discrete, integrated, virtual, software. An adapter that is not a discrete NVIDIA GPU is accepted with a logged warning; `voxel_game --require-nvidia` turns that into an error. Performance budgets apply to the reference GPU only.
- Verified on the reference PC on 2026-12-11: the RTX 3060 Laptop GPU was selected over the integrated Radeon.

## Default graphics preset (reference laptop + art direction)

Defaults bias **golden-hour pastoral** look ([../art/ART_DIRECTION.md](../art/ART_DIRECTION.md)).

| Setting | Default | Art intent |
|---|---|---|
| Resolution | 1920×1080 | |
| Render scale | 100% | |
| View distance | Normal preset · 100 % scale (LOD rings fit 3060) | Haze owns far hills |
| Fog quality | **High** (warm gold/cream tint `#D6C78F`) | Volumetric haze |
| Fog colour bias | Golden-hour warm | Not cool grey |
| **Shadow technique** | **Cascades** | Long readable shadows |
| Shadow quality | Medium | Soft length without 3060 melt |
| Sunbeams | **Medium** | Godrays through haze |
| Clouds | Low | Soft wisps when sky clear |
| Time-of-day bias | Golden-hour default | Optional midday later |
| Debris quality | Medium | Dense crop cuts |
| VSync | On | |

Working-set / VRAM targets: PERFORMANCE.md (10–24 GB RAM game; 6 GB VRAM conscious).

## Settings → engine knobs

### Video

| Control | Type | Maps to |
|---|---|---|
| Resolution | dropdown | Swapchain |
| Fullscreen | dropdown | Window |
| VSync | toggle | Present |
| Render scale | slider 50–100% | Internal pixels |
| View distance | slider 50–200 %, step 5 % | `view_distance_scale`: budget ∝ scale², radii/grid/clip ∝ scale (`resolve_view_distance`) |
| Distance presets | cycle button | Near → Mid → Normal → Far → VeryFar → Extreme; jumps the scale to 100 % and sets budget + radii together |
| Shadow Distance | slider 50–200% | Cascade reach; default keeps shadows readable farther than the old medium cap |
| HQ close shadow render distance | slider 0–16, step 1, default 1 | Fine silhouette range near the player; 0 turns the close band off |
| LOD bias | slider | Ring enter shift |

### LOD (far LOD tab — [FAR_LOD.md](../research/FAR_LOD.md))

| Control | Type | Maps to |
|---|---|---|
| Far Brick LOD (8× boxes) | toggle, default On | Ring 3: far bricks drawn as one box |
| Far Field Proxy | toggle, default On | Heightfield-safe far columns drawn as one prism |
| Far LOD Distance | slider 50–200 %, default 100 % | Scales both far LOD starts (pixel-footprint based) |
| LOD Debug Tint | toggle, default Off | Blue 2×, green 4×, orange boxes, magenta proxy |

View distance (Video) goes up to 200 % (Extreme at 200 % traces 16384 cubes ≈ 416 m). Presets set the streaming budget (plateaus at the fine-atlas cap — the far presets keep wider radii for the Phase 2 coarse tier); the scale multiplies it, and the trace clip is tied to the streamed land radius (`clip = min(8192·scale, load_radius·1.05)` cubes) so the clip never runs past the streamed window. At the plateau presets (Far / VeryFar / Extreme) the effective resident window is additionally capped at the eviction high water — 85 % of the 4,194,304-brick atlas, ≈ 3.57 M bricks — so the loading screen always completes; before this cap (2026-12-24 fix) Extreme could request more bricks than eviction could keep resident, and the load hung.

**Auto view distance** (hardware detection, `settings::auto_view_distance`): by VRAM — ≥ 15 GiB → Extreme, ≥ 11 GiB → VeryFar, ≥ 7.5 GiB → Far, below that or unknown → Normal; capped by system RAM — < 15 GB → Normal, < 31 GB → Far, < 47 GB → VeryFar, else Extreme. The effective preset is the **lower rank** of the two, and never below Normal. The reference laptop (RTX 3060 6 GiB / 32 GB RAM) detects Normal.
| Fog quality | Low/Med/High | Warm haze density / noise |
| Fog tint | advanced / preset | Golden `#D6C78F` default vs neutral |
| **Shadow technique** | Cascades / Ray taps / Off | PERFORMANCE shadow section |
| Shadow quality | Off/Low/Med/High | Cascade res; long-shadow read |
| Sunbeams | Off/Low/Med/High | Godray budget through haze |
| Time of day | slider/preset | Golden-hour default |
| Clouds quality | Off/Low/Med/High | Sky budget |
| Max ray steps | advanced | Hard cap; the far band beyond the LOD rings is internally capped at 128 further steps and macro-proven sky rays end early (2026-12-24) |
| Debris quality | dropdown | Crowd / GPU plan density |

### Audio / Gameplay / Controls / Accessibility / System

As before: volumes; invert Y, sensitivity, **capacity display liters (default) / show kg secondary**; rebinds; UI scale; English-only language; **Show FPS / perf overlay** (default **on**; **F3** toggles — see `engine/crates/voxel-perf-hud`); Quit Desktop.

### Profile

Controller and Steering Wheel are separate settings tabs. The Controller tab
provides stick sensitivity; the Steering Wheel tab persists pedal ranges,
deadzone/invert, steering and transmission/FFB preferences **without wheel
hardware integration**. See [CONTROLLER.md](CONTROLLER.md),
[STEERING_WHEEL.md](STEERING_WHEEL.md) and
[../architecture/INPUT.md](../architecture/INPUT.md) for supported behavior
and limitations.

- Username (multiplayer): view/change — [../multiplayer/UX.md](../multiplayer/UX.md)

## Persistence

`settings.json` + `profile.json` (username) in OS config dir — not inside save slots.

**Migration:** saves written before the render-distance overhaul carry a
`render_distance` slider value; it loads as the new `view_distance_scale`
via a serde alias (one-way, no data loss). The old "Render distance" row is
gone — the "View distance" slider and "Distance presets" row replace it.

## Related

- [PERFORMANCE.md](../architecture/PERFORMANCE.md) · [MENUS_AND_FLOW.md](MENUS_AND_FLOW.md) · [../multiplayer/UX.md](../multiplayer/UX.md)
