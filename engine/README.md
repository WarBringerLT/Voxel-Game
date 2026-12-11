# engine/

Crate `voxel_engine`: the cube-first voxel engine (8³ bricks, ray marcher, LOD, streaming hooks, GPU upload, collision queries).

**LOCKED stack:** Rust + `wgpu` (Vulkan). Reference GPU: RTX 3060 6GB laptop — see `docs/ux/SETTINGS.md` and `docs/architecture/PERFORMANCE.md`.

Contracts: `docs/architecture/{ENGINE,PERFORMANCE,STREAMING,DATA,PHYSICS}.md`. Packages: `WP-E*`, `WP-S*` (engine side). `engine` must not depend on `game`.

## Build, test, run

From the repo root (Rust stable, 1.87 or newer):

```
cargo build --release
cargo test --workspace
cargo run --release -p voxel_game -- --require-nvidia
```

Unattended / CI (virtual display on Linux):

```
xvfb-run -a cargo run --release -p voxel_game -- --frames 60 --stats /tmp/stats.txt --capture /tmp/frame.ppm
```

On Windows, `scripts\windows\build_release.bat` runs the release build and prints the path of `voxel_game.exe`.

## What exists (WP-E01 + WP-E04)

| Item | Where |
|---|---|
| Vulkan-only wgpu instance, device and queue | `src/gpu/mod.rs` (`GpuContext`) |
| Adapter selection: discrete NVIDIA first; with a window, only surface-capable adapters | `src/gpu/adapter.rs`, `src/gpu/surface.rs` |
| Headless self-test: clear an offscreen texture and read it back | `src/gpu/self_test.rs` |
| Process-wide bring-up lock | `src/gpu/mod.rs` (`BRING_UP`) |
| Window, present, fixed-step sim, input, worker pools | `src/app/`, `src/input.rs`, `src/threads.rs` |
| Clear-colour presenter until the marcher lands | `src/app/clear.rs` |
| Tests | Unit tests beside the code; GPU tests in `tests/gpu_smoke.rs` |

Every enumerated adapter and the selected one are logged at `info`. A selection that is not a discrete NVIDIA GPU logs a warning; `AdapterPolicy::require_nvidia_discrete` (the game's `--require-nvidia`) turns that into an error.

Only the Vulkan backend is compiled in (`wgpu` features in `Cargo.toml`), so there is no DX12 or OpenGL fallback.

## Rule: one Vulkan bring-up at a time

**Create and enumerate Vulkan only through `voxel_engine::gpu`.** Do not call `wgpu::Instance::new`, `enumerate_adapters` or `request_adapter` anywhere else in the engine, the game or a tool that links the engine.

`GpuContext::new`, `GpuContext::new_for_window` and `gpu::list_adapters` hold one process-wide lock from instance creation to device creation (including surface create + presentability filter), so two bring-ups never overlap. The lock is not re-entrant: do not call those functions from code that is already inside one of them.

Reason, measured on the reference laptop (RTX 3060 + Radeon iGPU, NVIDIA driver 621.47, AMD driver 26.5.2, 2026-12-11): when two threads brought Vulkan up at the same moment, one of them saw no adapters in roughly one run in three. One bring-up at a time never failed there. The game needs one `GpuContext` per process; share it (it is `Send + Sync`) instead of creating another.

## Frame hooks (callers)

See rustdoc on `voxel_engine::app` and `docs/architecture/ENGINE.md` § Window, threads and frame hooks.

- **WP-E06** implements `Renderer` (draw into `Frame.target`).
- **WP-P00** implements / drives `Simulation::fixed_update` with `StepContext.input`.
- **WP-E12** reads `KeyCode::F3` and draws into `RenderTarget` after the marcher.
- **WP-I01** wires them in `voxel_game` and drives unattended `--seconds` / `--capture` runs.

## GPU tests

`tests/gpu_smoke.rs` needs a Vulkan adapter. A software one is enough (on Ubuntu: `mesa-vulkan-drivers`, which provides lavapipe). With no usable Vulkan the tests print `SKIPPED` and pass; set `VOXEL_REQUIRE_GPU=1` to make that a failure.

The GPU tests run in parallel on purpose, and `contexts_open_from_several_threads_at_once` starts four bring-ups at the same instant. Together they check the rule above, so do not run them with `--test-threads=1` to get a pass. A failing GPU test prints wgpu's own debug log, which is where wgpu reports why a Vulkan instance could not be created.

## Not here yet

Bricks (WP-E02), GPU upload (WP-E05), ray marcher (WP-E06) and later packages.

Leaf crates live in [`crates/`](crates/README.md).
