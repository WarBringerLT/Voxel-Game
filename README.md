# Voxel-Game

Farming sim on a **custom cube-first** engine (**Rust + wgpu**) — inch cubes, **8³** bricks, LOD rings, leave-world debris, ground piles, **A★ lawnmower → bunker silo** loop, optional **4-player coop**.

**This PR is documentation only** — no game/engine/server source yet.

## Locked highlights

| Topic | Lock |
|---|---|
| Stack | **Rust + wgpu** (engine we own) |
| Ref HW | **RTX 3060 6GB laptop + Ryzen 5600H**; game RAM **10–24 GB**; VRAM-conscious |
| A★ | House spawn, free **lawnmower**, **rake/collector**, dump at **bunker silo**, **liters** UI |
| Map | One stock map **`homestead_01`** (delta saves) |
| Shadows | **Cascaded heightfield/brick-mip** default |
| MP | ≤4, host-auth, Python server **:43933**, no auth yet |

## Navigate

| Doc | Why |
|---|---|
| [docs/VISION.md](docs/VISION.md) | All locks + remaining opens |
| [docs/ROADMAP.md](docs/ROADMAP.md) | Stages incl. 2b MP |
| [docs/WORK_PACKAGES.md](docs/WORK_PACKAGES.md) | Parallel lanes / WP-* |
| [docs/architecture/PERFORMANCE.md](docs/architecture/PERFORMANCE.md) | 3060 budgets |
| [docs/multiplayer/](docs/multiplayer/) | Coop architecture + protocol |
| [AI/](AI/) | Agent session cache |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Claim WP + update AI/ |

## Scaffolding

Empty `engine/`, `game/`, `server/`, `assets/` with READMEs for ownership. Implement only after claiming a package.

## Status

Stage 0 docs — see roadmap & work packages.
