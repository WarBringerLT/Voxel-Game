# Voxel-Game

A **farming-sim** built on a custom **cube-first voxel engine** — inch-scale cubes, brick-based ray marching, LOD rings, and debris that can leave the world while flying.

This repository is currently **design and documentation only**. There is **no game or engine implementation** in this PR (and none should land until Stage 0 docs are agreed and Stage 1 work packages are claimed).

## Pitch

You start with a cut / gather / sell / buy-tractor loop on a destructible voxel world, then grow into broader farming-sim systems (fields, seasons, economy, skills) as stages unlock. The renderer treats the world as dense cubes at ~1 inch scale, marched through sparse bricks, with height/canopy ray skips and GPU-planned debris flight when crowds are huge.

## How to navigate docs

| Start here | Purpose |
|---|---|
| [docs/VISION.md](docs/VISION.md) | What the game is, tone, why a custom engine |
| [docs/ROADMAP.md](docs/ROADMAP.md) | Staged delivery: docs → engine slice → farm loop → … |
| [docs/WORK_PACKAGES.md](docs/WORK_PACKAGES.md) | Bite-sized packages later agents claim and stack |
| [docs/architecture/REPO_LAYOUT.md](docs/architecture/REPO_LAYOUT.md) | Full intended tree and ownership boundaries |
| [docs/architecture/ENGINE.md](docs/architecture/ENGINE.md) | Bricks, rays, LOD, lighting, skips, GPU upload |
| [docs/architecture/DATA.md](docs/architecture/DATA.md) | Block IDs, palette, voxel model storage |
| [docs/architecture/PHYSICS.md](docs/architecture/PHYSICS.md) | Player, vehicles, cut debris, re-entry |
| [docs/ux/MENUS_AND_FLOW.md](docs/ux/MENUS_AND_FLOW.md) | Launcher, main menu, ESC pause, settings |
| [docs/ux/SAVES.md](docs/ux/SAVES.md) | Versioned save contract and slots |
| [docs/gameplay/FARMING_SIM_LOOP.md](docs/gameplay/FARMING_SIM_LOOP.md) | Core FS loop expanding over stages |
| [docs/content/BLOCKS.md](docs/content/BLOCKS.md) | Starter block palette and materials |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Docs conventions and how to claim a work package |

Index of all docs: [docs/README.md](docs/README.md).

## Scaffolding choice: `engine/` and `game/` present but empty

We keep **`engine/`** and **`game/`** as empty scaffolding with READMEs that say *implementation later*, rather than omitting them until code lands.

**Why:** later agents need stable ownership paths and a tree that matches [REPO_LAYOUT.md](docs/architecture/REPO_LAYOUT.md). Empty dirs + README contracts are cheaper than re-deciding layout mid-implementation. No source files beyond placeholders belong here until a claimed work package says otherwise.

## What belongs in this repo now

- Markdown under `docs/`
- Placeholder READMEs / `.gitkeep` under `assets/`, `engine/`, `game/`, `tools/`
- `saves/` folder that documents location policy and **does not** commit real save data

## What does **not** belong yet

- Rust / C++ / C# / shader / game logic implementation
- Third-party binary assets or licensed packs (placeholders only; note license when real assets arrive)
- Secrets, API keys, or personal save files

## Status

**Stage 0 — documentation.** See [docs/ROADMAP.md](docs/ROADMAP.md). Implementation starts only after design review and claiming packages from [docs/WORK_PACKAGES.md](docs/WORK_PACKAGES.md).
