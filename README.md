# Voxel-Game

A **farming-sim** on a custom **cube-first** voxel engine — **1-inch** cubes, **8³** bricks, ray marching, LOD rings, leave-world debris, and **ground piles** as bulk crop truth.

**Design and documentation only** in this PR — no game/engine source.

## Pitch (A★ loop)

**Cut/harvest → piles on the ground → collect → sell → buy the next machine.**  
Deep FS 25/26 systems (cultivate, fertilize, limestone, …) are intentional later stages — see [docs/gameplay/FARMING_SIM_LOOP.md](docs/gameplay/FARMING_SIM_LOOP.md).

## Locked decisions (Stage 0)

| Topic | Lock |
|---|---|
| Brick size | **8³** (brickmap / video-style LOD) |
| UI language | **English** |
| Mass-cut surplus | **Ground piles** (inventory secondary) |
| Boot | **In-process splash**; multi-threaded; NVIDIA day one; rich graphics settings |
| Player scale | **Realistic** |

**Stack recommendation:** Rust + wgpu (Vulkan), NVIDIA reference — confirm in review ([docs/VISION.md](docs/VISION.md)).

## Navigate docs

| Doc | Purpose |
|---|---|
| [docs/VISION.md](docs/VISION.md) | Identity + locks + remaining opens |
| [docs/ROADMAP.md](docs/ROADMAP.md) | Stages 0–6 |
| [docs/WORK_PACKAGES.md](docs/WORK_PACKAGES.md) | Claimable WP-* |
| [docs/architecture/ENGINE.md](docs/architecture/ENGINE.md) | Bricks / rays / LOD |
| [docs/architecture/PERFORMANCE.md](docs/architecture/PERFORMANCE.md) | Perf bible (ray steps, debris, budgets) |
| [docs/architecture/STREAMING.md](docs/architecture/STREAMING.md) | Chunks / residency |
| [docs/architecture/WORLD_AND_SAVES.md](docs/architecture/WORLD_AND_SAVES.md) | Stock maps + delta saves |
| [docs/architecture/PHYSICS.md](docs/architecture/PHYSICS.md) | Piles, leave-world debris |
| [docs/ux/SETTINGS.md](docs/ux/SETTINGS.md) | Splash, threads, settings knobs |
| [docs/ux/MENUS_AND_FLOW.md](docs/ux/MENUS_AND_FLOW.md) | Menus / pause |
| [docs/ux/SAVES.md](docs/ux/SAVES.md) | Slots / Continue |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Claiming packages |

Full index: [docs/README.md](docs/README.md).

## Scaffolding: empty `engine/` + `game/`

Present now for ownership paths matching [REPO_LAYOUT.md](docs/architecture/REPO_LAYOUT.md). Implementation only after a claimed work package.

## Status

**Stage 0 — documentation.** Implementation after design acceptance + [WORK_PACKAGES.md](docs/WORK_PACKAGES.md).
