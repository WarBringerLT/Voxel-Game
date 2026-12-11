"""Command line: OBJ mesh -> `.vmodel`."""

from __future__ import annotations

import argparse
import sys
from collections import Counter
from pathlib import Path

from . import blocks, obj, solid, vmodel

# docs/architecture/ENGINE.md: one cube is 1 inch; world metres = cube * 0.0254.
METRES_PER_VOXEL = 0.0254
MESH_UNITS = {"m": METRES_PER_VOXEL, "voxel": 1.0}

DEFAULT_OUTPUT_DIR = blocks.REPO_ROOT / "assets" / "models"


def voxelize_obj(
    text: str,
    block_table: dict[str, int],
    *,
    mesh_unit: str = "m",
    default_block: str | None = None,
    max_size: int = solid.DEFAULT_MAX_SIZE,
) -> vmodel.VModel:
    """Voxelize OBJ text. Material names are block names; each material is one closed solid."""
    mesh = obj.parse_obj(text)
    unit = MESH_UNITS[mesh_unit]
    vertices = [(x / unit, y / unit, z / unit) for x, y, z in mesh.vertices]
    triangles_by_block: dict[int, list[solid.Triangle]] = {}
    for material, indices in mesh.faces:
        name = material if material is not None else default_block
        if name is None:
            raise blocks.BlockTableError(
                "mesh has faces with no material; name the block with --default-block"
            )
        block_id = blocks.resolve_block(block_table, name)
        triangles = triangles_by_block.setdefault(block_id, [])
        for n in range(1, len(indices) - 1):
            triangles.append((indices[0], indices[n], indices[n + 1]))
    return solid.voxelize(vertices, list(triangles_by_block.items()), max_size=max_size)


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="voxelize",
        description="Voxelize a closed OBJ mesh into a .vmodel (1 voxel = 1 inch).",
    )
    parser.add_argument("input", type=Path, help="OBJ mesh, +Y up; material names are block names")
    parser.add_argument(
        "-o", "--output", type=Path, help="output path (default: assets/models/<input name>.vmodel)"
    )
    parser.add_argument(
        "--blocks",
        type=Path,
        help="block table in the assets/blocks.toml format (default: assets/blocks.toml)",
    )
    parser.add_argument("--default-block", help="block name for faces that have no material")
    parser.add_argument(
        "--mesh-unit",
        choices=sorted(MESH_UNITS),
        default="m",
        help="unit of the mesh coordinates: m = metres (default), voxel = 1 unit per cube",
    )
    parser.add_argument(
        "--max-size",
        type=int,
        default=solid.DEFAULT_MAX_SIZE,
        help="refuse meshes wider than this many voxels on any axis (default: %(default)s)",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    args = _parser().parse_args(argv)
    output = args.output or DEFAULT_OUTPUT_DIR / (args.input.stem + ".vmodel")
    table_path = args.blocks or blocks.DEFAULT_BLOCK_TABLE
    try:
        table = blocks.load_block_table(table_path)
        text = args.input.read_text(encoding="utf-8")
        model = voxelize_obj(
            text,
            table,
            mesh_unit=args.mesh_unit,
            default_block=args.default_block,
            max_size=args.max_size,
        )
        vmodel.write(output, model)
    except (OSError, UnicodeDecodeError, ValueError) as exc:
        print(f"voxelize: error: {exc}", file=sys.stderr)
        return 1
    names = {block_id: name for name, block_id in table.items()}
    print(f"wrote {output}")
    print(f"blocks {table_path}")
    print(f"size {list(model.size)} origin {list(model.origin)} voxels {len(model.voxels)}")
    for block_id, count in sorted(Counter(model.voxels.values()).items()):
        print(f"  {block_id:>5} {names[block_id]}: {count}")
    return 0
