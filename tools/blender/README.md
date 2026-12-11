# tools/blender/

Future Blender scripts for voxel export.

Planned flow:

1. Author mesh or volume in Blender (sources under `assets/voxel-sources/`).
2. Run voxelize operator / script → sparse cube list.
3. Emit `.vmodel` into `assets/models/` via the CLI in WP-T01 ([`../voxelize/`](../voxelize/README.md): takes an OBJ export, or import `voxelize_lib` from Blender's Python).

No scripts committed yet (WP-T02). Do not bundle Blender itself.
