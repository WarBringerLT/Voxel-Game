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

## Stack (**LOCKED**)

| Pick | Why |
|---|---|
| **Rust + wgpu** (Vulkan) | GPU-first brick buffers, compute flight plans, explicit uploads; agents implement docs contracts in our engine |
| **RTX 3060 6GB** reference | Budgets in [PERFORMANCE.md](../architecture/PERFORMANCE.md) |

Escape hatch (ash/raw Vulkan) only if wgpu blocks a critical path — do not dual-maintain early.

## Default graphics preset (reference laptop)

| Setting | Default |
|---|---|
| Resolution | 1920×1080 |
| Render scale | 100% |
| Render distance | Medium (LOD rings fit 3060) |
| Fog | Medium |
| **Shadow technique** | **Cascades** (heightfield/brick-mip) |
| Shadow quality | Medium |
| Sunbeams | Low |
| Clouds | Low |
| Debris quality | Medium |
| VSync | On |

Working-set / VRAM targets: PERFORMANCE.md (10–24 GB RAM game; 6 GB VRAM conscious).

## Settings → engine knobs

### Video

| Control | Type | Maps to |
|---|---|---|
| Resolution | dropdown | Swapchain |
| Fullscreen | dropdown | Window |
| VSync | toggle | Present |
| Render scale | slider 50–100% | Internal pixels |
| Render distance | slider/dropdown | LOD + stream radii |
| LOD bias | slider | Ring enter shift |
| Fog quality | Low/Med/High | March/noise |
| **Shadow technique** | Cascades / Ray taps / Off | PERFORMANCE shadow section |
| Shadow quality | Off/Low/Med/High | Cascade res or tap caps |
| Sunbeams | Off/Low/High | Sample budget |
| Clouds quality | Off/Low/Med/High | Sky budget |
| Max ray steps | advanced | Hard cap |
| Debris quality | dropdown | Crowd / GPU plan density |

### Audio / Gameplay / Controls / Accessibility / System

As before: volumes; invert Y, sensitivity, **capacity display liters (default) / show kg secondary**; rebinds; UI scale; English-only language; Show FPS; Quit Desktop.

### Profile

- Username (multiplayer): view/change — [../multiplayer/UX.md](../multiplayer/UX.md)

## Persistence

`settings.json` + `profile.json` (username) in OS config dir — not inside save slots.

## Related

- [PERFORMANCE.md](../architecture/PERFORMANCE.md) · [MENUS_AND_FLOW.md](MENUS_AND_FLOW.md) · [../multiplayer/UX.md](../multiplayer/UX.md)
