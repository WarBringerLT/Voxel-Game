# Architecture docs

Contracts for the custom cube-first engine, data formats, physics, and repository ownership.

| Doc | Covers |
|---|---|
| [ENGINE.md](ENGINE.md) | Bricks, ray tracing, LOD rings, lighting/fog/shadows, height/canopy skips, entity vs world voxels, GPU upload |
| [DATA.md](DATA.md) | Block IDs, materials, palette, sparse brick storage, RLE, Blender → voxelize pipeline |
| [PHYSICS.md](PHYSICS.md) | Player, vehicles, cut debris, mass-cut fallback, re-entry into the world |
| [REPO_LAYOUT.md](REPO_LAYOUT.md) | Full intended tree and agent ownership boundaries |

**Rule:** implementers treat these as APIs. Changing a contract requires a docs PR before code that depends on it.
