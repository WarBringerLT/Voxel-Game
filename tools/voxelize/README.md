# tools/voxelize/

WP-T01 stub. Turns a closed mesh (Wavefront OBJ) into a `.vmodel`: a sparse list of inch cubes with block IDs. The file format is specified in [docs/architecture/DATA.md](../../docs/architecture/DATA.md) under "`.vmodel` v1 encoding".

Python 3.11 or newer, standard library only. Tested on Python 3.12.

## Use

From the repo root:

```
python tools/voxelize/voxelize.py MESH.obj -o MODEL.vmodel
```

| Option | Meaning |
|---|---|
| `-o PATH` | Output file. Default: `assets/models/<mesh name>.vmodel` |
| `--mesh-unit m\|voxel` | Unit of the mesh coordinates. `m` (default): metres, so 0.0254 m is one cube. `voxel`: one mesh unit is one cube |
| `--default-block NAME` | Block for faces that have no material |
| `--blocks PATH` | Block table to read instead of `assets/blocks.toml` (same format) |
| `--max-size N` | Refuse a mesh wider than N cubes on any axis. Default 256 |

Exit code 0 on success, 1 on a bad input (message on stderr, no file written), 2 on bad arguments.

## Input rules

- **Scale:** one cube is one inch (`cube * 0.0254` m, [ENGINE.md](../../docs/architecture/ENGINE.md)). The scale is fixed; `--mesh-unit` only says how to read the mesh numbers.
- **Axes:** the mesh must already be in engine axes: +X east/right, +Y up, +Z north/forward, left-handed ([ENGINE.md](../../docs/architecture/ENGINE.md) "Coordinate systems"). X, Y and Z pass through unchanged. Blender's OBJ exporter writes +Y up by default, but its default (Forward −Z, Up Y) mirrors the model north to south in these axes, and no Forward/Up setting fixes that. From Blender use `(x, y, z) → (x, z, y)`; see "From Blender" in ENGINE.md.
- **Blocks:** each OBJ material name (`usemtl`) must be a block `name` in [`assets/blocks.toml`](../../assets/blocks.toml), for example `barn_plank`. Unknown names and `air` are errors. The tool never makes up an ID and never matches by colour (`dirt` and `barn_plank` share one).
- **Solids:** the faces of each material must form a closed surface on their own. That surface is filled solid with the material's block. Where two materials overlap, the one that appears later in the file wins. Normals and winding do not matter.
- **Pivot:** the mesh origin becomes the model's `origin`.
- The OBJ reader uses `v`, `f` and `usemtl` only. Faces with more than three vertices are split as a fan and must be planar.

## Voxelization rule

A cube is solid when its centre is inside the surface, counting surface crossings along Y (even-odd). Vertices are snapped to 1/65536 of a cube and every test is integer arithmetic, so the output is exact and the same on every machine.

A centre exactly on the surface counts as inside when the solid is on its +X, +Y or +Z side. So a box from `a` to `b` on an axis fills the cubes whose centre `c` has `a <= c < b`. A mesh modelled on the inch grid gives exactly the cubes it covers.

## Limits (stub)

- Output is the sparse voxel list only. The brick-encoded form and `palette_override` in DATA.md are not written.
- Fill is solid, about 37 bytes of JSON per cube, so a 100 × 100 × 100 solid is over 30 MB. Large buildings need the brick or binary form first.
- Same-material shells that overlap cancel out where they overlap (even-odd). A shell inside another of the same material is a cavity.
- An open surface is reported when a column has an odd number of crossings; a surface with two holes in line may pass unnoticed.
- No Blender code here. WP-T02 can export OBJ and call this script, or import `voxelize_lib` inside Blender (map Blender `(x, y, z)` to `(x, z, y)` first) and call `solid.voxelize` and `vmodel.write`.

## Layout

| Path | Purpose |
|---|---|
| `voxelize.py` | Command line entry |
| `voxelize_lib/blocks.py` | Block name to ID from `assets/blocks.toml`; the only place IDs are read |
| `voxelize_lib/obj.py` | OBJ subset reader |
| `voxelize_lib/solid.py` | Centre-sample solid fill |
| `voxelize_lib/vmodel.py` | `.vmodel` v1 reader and writer |
| `tests/` | Tests on procedural meshes; no model files are committed |

## Tests

```
python -m unittest discover -s tools/voxelize
```
