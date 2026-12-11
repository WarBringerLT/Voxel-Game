# voxel-perf-hud

In-game **performance overlay** for Voxel-Game (Stage 1 debug / acceptance HUD).

Owner request: FPS, low avg, high avg, GPU %, CPU %, RAM MB (%), toggled with **F3** (on by default). This crate is the stats collector + panel renderer; **`voxel_game` wires F3 / draw after WP-E04**.

## Metric definitions

| Line | Meaning |
|---|---|
| **FPS** | Frames in the last **1.0 s** ÷ window span. |
| **Low (1% avg)** | Mean of the slowest `ceil(n×1%)` frame times in the window, as FPS. |
| **High (99% avg)** | Mean of the fastest `ceil(n×1%)` frame times in the window, as FPS. |
| **Frame** | Mean frame time (ms) in the window. |
| **CPU process** | This process, **% of all logical CPUs**. |
| **CPU system** | Whole machine busy % (`100 − idle`). |
| **RAM process** | This process RSS / working set in **MiB**, and **% of physical system RAM** (denominator shown). |
| **GPU util / VRAM** | NVML when `nvml.dll` / `libnvidia-ml.so` loads; otherwise **n/a**. |
| **GPU adapter** | wgpu adapter name supplied by the game. |
| **Res** | Backbuffer size supplied by the game. |
| **Overlay** | CPU time of the last overlay text+encode call (µs→ms). |

Wrong or missing sources show **n/a**. Sampling of CPU/RAM/GPU runs on a **background thread**.

## Text / UI choice

Docs did not pick a UI stack. This crate uses an **embedded 5×7 bitmap font** + one WGSL pass (cheap, no shaping crate). Menus (WP-U01) should reuse this drawer (or extract it) rather than invent a second text path.

## Build / test

From the repo root:

```bash
cargo test -p voxel-perf-hud --locked
# GPU panel PNG (needs Vulkan; lavapipe is enough):
VOXEL_REQUIRE_GPU=1 cargo test -p voxel-perf-hud --locked --test headless_panel -- --nocapture
```

PNG default path: Project store `media/perf-overlay/panel-headless.png`, overridable with `VOXEL_PERF_HUD_PNG`.

Vulkan devices must be created only through `voxel_engine::gpu`.

## Window integration

`voxel_game` owns the frame loop: `push_frame_time`, `set_display_info`, `draw` after the clear / scene pass, **F3** flips a shared `AtomicBool` (enabled by default).
