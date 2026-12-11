# Settings & boot threading

English UI copy only (**LOCKED**). Controls are real widgets (sliders, dropdowns, buttons, toggles) — not placeholders forever.

## Boot: in-process splash (**LOCKED**)

```
Process start
  → splash / init (same process)
  → worker threads + NVIDIA GPU device
  → Main Menu
```

**Not** a separate launcher executable. Splash shows while: Vulkan/wgpu device create, pipeline warm, audio init, settings load, stock-map catalog scan.

Crash recovery notice (if last session failed mid-save) appears before Main Menu when needed — see [MENUS_AND_FLOW.md](MENUS_AND_FLOW.md).

## Thread model (**LOCKED**: multi-threaded from day one)

| Thread | Responsibility | Must not |
|---|---|---|
| **Main / UI** | Menus, input pump, swapchain present coordination | Heavy I/O |
| **Render** | Frame graph, ray march dispatch, upload submit | Block on disk |
| **Sim** | Player, vehicles, cuts, pile stamps (fixed or capped dt) | GPU waits |
| **Stream workers** | Chunk read, delta apply prep | Touch live GPU memory |
| **Asset** | Texture/audio decode (later) | Sim mutations |

Synchronization: lock-free queues for residency desires, dirty bricks, flight plans; single-owner publish for world mounts ([STREAMING.md](../architecture/STREAMING.md)).

## Graphics API / GPU (**recommendation → treat as Stage 1 default**)

| Pick | Rationale |
|---|---|
| **Rust + `wgpu`** (Vulkan backend on Windows/Linux) | GPU-first; portable shader story; explicit control for brick buffers & compute flight plans |
| **NVIDIA from day one** | Reference target for profiling, vendor tools, and driver quality on compute + large buffers |

Open if the user later overrides language — but docs **recommend Rust/wgpu** unless redirected. Direct Vulkan (ash) is an escape hatch if wgpu limits appear; do not dual-maintain early.

## Settings categories → engine knobs

Shared Main Menu ↔ Pause Options ([MENUS_AND_FLOW.md](MENUS_AND_FLOW.md)).

### Video / graphics

| Control | Type | Maps to |
|---|---|---|
| Resolution | dropdown | Swapchain |
| Fullscreen | dropdown | Window mode |
| VSync | toggle | Present mode |
| Render scale | slider 50–100% | Internal pixel count (ray cost) |
| **Render distance** | slider / dropdown | LOD ring radii + stream hot/warm radii |
| LOD bias | slider | Shift ring enter distances |
| Fog quality | dropdown Low/Med/High | Fog march length, noise samples |
| Shadow quality | dropdown Off/Low/Med/High | Shadow rays, step caps, grass self-shadow |
| Sunbeams | dropdown Off/Low/High | Godray sample count / res |
| Clouds quality | dropdown Off/Low/Med/High | Sky/cloud ray or impostor budget |
| Max ray steps | advanced slider | `max_primary_steps` hard cap |
| Debris quality | dropdown | Crowd threshold / GPU plan visual density |

### Audio

Master / SFX / Music sliders.

### Gameplay

Invert Y, sensitivity, gather magnet (if unlocked), units (metric display; world still inch cubes).

### Controls

Rebind keyboard/gamepad.

### Accessibility

UI scale, flash reduction, subtitles (future).

### System

Language: **English only** for now (control hidden or disabled). Show FPS. Quit Desktop.

## Persistence

`settings.json` in OS config dir (not inside save slots). Safe defaults on first run for NVIDIA mid-range.

## Related

- Performance budgets: [../architecture/PERFORMANCE.md](../architecture/PERFORMANCE.md)
- Streaming radii: [../architecture/STREAMING.md](../architecture/STREAMING.md)
