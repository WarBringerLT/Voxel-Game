# tools/

Offline utilities for content pipeline. **No game runtime code.**

| Path | Purpose |
|---|---|
| `blender/` | Export / voxelize helpers from Blender |
| `voxelize/` | Mesh (OBJ) → `.vmodel` command line tool, Python (WP-T01) |

Primary contracts: [docs/architecture/DATA.md](../docs/architecture/DATA.md) (Blender → voxelize → `.vmodel`). Packages: `WP-T*`.
