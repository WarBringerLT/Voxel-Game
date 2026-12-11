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

On Windows, `scripts\windows\build_release.bat` runs the release build and prints the path of `voxel_game.exe`.

## What exists (WP-E01)

| Item | Where |
|---|---|
| Vulkan-only wgpu instance, device and queue, no window | `src/gpu/mod.rs` (`GpuContext`) |
| Adapter selection: discrete NVIDIA, then other discrete, integrated, virtual, unknown, software | `src/gpu/adapter.rs` (`select_adapter`) |
| Headless self-test: clear an offscreen texture and read it back | `src/gpu/self_test.rs` |
| Tests | Unit tests beside the code; GPU tests in `tests/gpu_smoke.rs` |

Every enumerated adapter and the selected one are logged at `info`. A selection that is not a discrete NVIDIA GPU logs a warning; `AdapterPolicy::require_nvidia_discrete` (the game's `--require-nvidia`) turns that into an error.

Only the Vulkan backend is compiled in (`wgpu` features in `Cargo.toml`), so there is no DX12 or OpenGL fallback.

## GPU tests

`tests/gpu_smoke.rs` needs a Vulkan adapter. A software one is enough (on Ubuntu: `mesa-vulkan-drivers`, which provides lavapipe). With no adapter the tests print `SKIPPED` and pass; set `VOXEL_REQUIRE_GPU=1` to make that a failure.

## Not here yet

Bricks (WP-E02), window and thread model (WP-E04), GPU upload (WP-E05), ray marcher (WP-E06) and later packages. `GpuContext` has no surface; WP-E04 should drop adapters that fail `Adapter::is_surface_supported` before ranking.

Leaf crates live in [`crates/`](crates/README.md).
