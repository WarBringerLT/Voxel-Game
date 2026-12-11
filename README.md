# Voxel-Game

Farming sim on a **custom cube-first** engine (**Rust + wgpu**) — inch cubes, **8³** bricks, LOD rings, leave-world debris, ground piles, **A★ lawnmower → bunker silo** loop, optional **4-player coop**.

Stage 1 (engine) is in progress. The repo root is a Cargo workspace; the first code is the engine GPU bring-up (WP-E01).

## Build

Needs Rust stable (1.87 or newer) and a Vulkan driver.

```
cargo build --release
cargo test --workspace
```

The game binary is `target/release/voxel_game` (`voxel_game.exe` on Windows). Default run opens a window, loads the walkable test map, and ray-marches it with first-person controls; see [game/README.md](game/README.md). On Windows use [scripts/windows/build_release.bat](scripts/windows/build_release.bat) then `voxel_game.exe --require-nvidia`.

## Locked highlights

| Topic | Lock |
|---|---|
| Stack | **Rust + wgpu** (engine we own) |
| Ref HW | **RTX 3060 6GB laptop + Ryzen 5600H**; game RAM **10–24 GB**; VRAM-conscious |
| A★ | House spawn, free **lawnmower**, **rake/collector**, dump at **bunker silo**, **liters** UI |
| Map | One stock map **`homestead_01`** (delta saves) |
| Shadows | **Cascaded heightfield/brick-mip** default |
| MP | ≤4, host-auth, Python **:43933**, **TCP only**, no auth yet |
| Silo | Visual fill; **£3000 once** at **≥80%** field objective dumped |
| Map envelope | **`homestead_01` 1280×1280 m** default |
| Stage 1 brief | [`AI/STAGE1_ASTAR_HANDOFF.md`](AI/STAGE1_ASTAR_HANDOFF.md) · [`docs/STAGE1_VERTICAL_SLICE.md`](docs/STAGE1_VERTICAL_SLICE.md) |

Windows helpers: [scripts/windows/README.md](scripts/windows/README.md).

## Navigate

| Doc | Why |
|---|---|
| [docs/VISION.md](docs/VISION.md) | All locks + remaining opens |
| [docs/ROADMAP.md](docs/ROADMAP.md) | Stages incl. 2b MP |
| [docs/WORK_PACKAGES.md](docs/WORK_PACKAGES.md) | Parallel lanes / WP-* |
| [docs/architecture/PERFORMANCE.md](docs/architecture/PERFORMANCE.md) | 3060 budgets |
| [docs/multiplayer/](docs/multiplayer/) | Coop architecture + protocol |
| [AI/](AI/) | Agent session cache |
| [docs/research/](docs/research/) | Voxel / FS / wgpu summaries |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Claim WP + update AI/ |

## Scaffolding

`engine/` and `game/` hold the first Rust crates; `server/vxmp_server/` is the Python MP hello server (WP-N01); `tools/voxelize/` and most of `assets/` are content/tooling. Layout and how to add a crate: [docs/architecture/REPO_LAYOUT.md](docs/architecture/REPO_LAYOUT.md). Implement only after claiming a package.

## Status

Stage 0 docs are complete; Stage 1 engine work is in progress. **WP-I01** walkable test build (window + `walkable_test_01` + player + marcher + F3 overlay) is on `main` when merged; Stage 1 exit (LOD, cascades, `homestead_01`, E11) remains in [docs/WORK_PACKAGES.md](docs/WORK_PACKAGES.md).
