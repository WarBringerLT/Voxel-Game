# Architecture docs

| Doc | Covers |
|---|---|
| [ENGINE.md](ENGINE.md) | 8³ bricks, rays, LOD, entity vs world, GPU upload |
| [PERFORMANCE.md](PERFORMANCE.md) | Ray-step budgets, video pain → fixes, profiling, FPS targets |
| [STREAMING.md](STREAMING.md) | Chunks, residency rings, async I/O, hysteresis |
| [WORLD_AND_SAVES.md](WORLD_AND_SAVES.md) | Stock maps, delta-only saves, force-settle |
| [DATA.md](DATA.md) | Block IDs, palette, encodings, model pipeline |
| [PHYSICS.md](PHYSICS.md) | Player, vehicles, leave-world debris, piles |
| [REPO_LAYOUT.md](REPO_LAYOUT.md) | Tree + ownership |

**Rule:** treat these as APIs. Contract changes need a docs PR first.
