"""Minimal Wavefront OBJ reader: vertices, faces, and `usemtl` material names.

Everything else (normals, UVs, groups, smoothing, mtllib, lines) is ignored.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field

Vec3 = tuple[float, float, float]


class ObjError(ValueError):
    pass


@dataclass
class ObjMesh:
    vertices: list[Vec3] = field(default_factory=list)
    # (material name or None, vertex indices into `vertices`), in file order.
    faces: list[tuple[str | None, tuple[int, ...]]] = field(default_factory=list)


def parse_obj(text: str) -> ObjMesh:
    mesh = ObjMesh()
    material: str | None = None
    for line_no, raw in enumerate(text.splitlines(), start=1):
        line = raw.split("#", 1)[0].strip()
        if not line:
            continue
        keyword, _, rest = line.partition(" ")
        args = rest.split()
        if keyword == "v":
            if len(args) < 3:
                raise ObjError(f"line {line_no}: vertex needs 3 coordinates")
            try:
                vertex = (float(args[0]), float(args[1]), float(args[2]))
            except ValueError:
                raise ObjError(f"line {line_no}: vertex coordinate is not a number") from None
            if not all(math.isfinite(component) for component in vertex):
                raise ObjError(f"line {line_no}: vertex coordinate is not finite")
            mesh.vertices.append(vertex)
        elif keyword == "usemtl":
            if not rest.strip():
                raise ObjError(f"line {line_no}: usemtl needs a material name")
            material = rest.strip()
        elif keyword == "f":
            if len(args) < 3:
                raise ObjError(f"line {line_no}: face needs at least 3 vertices")
            indices = []
            for arg in args:
                token = arg.split("/", 1)[0]
                try:
                    number = int(token)
                except ValueError:
                    raise ObjError(f"line {line_no}: bad face index {arg!r}") from None
                index = number - 1 if number > 0 else len(mesh.vertices) + number
                if number == 0 or not 0 <= index < len(mesh.vertices):
                    raise ObjError(f"line {line_no}: face index {number} is out of range")
                indices.append(index)
            mesh.faces.append((material, tuple(indices)))
    if not mesh.faces:
        raise ObjError("no faces found")
    return mesh
