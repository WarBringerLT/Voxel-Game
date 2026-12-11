"""Procedural OBJ test meshes. Nothing here comes from a third-party model."""

from __future__ import annotations

INCH = 0.0254


class ObjBuilder:
    def __init__(self, scale: float = 1.0, fmt: str = "{!r}") -> None:
        self.scale = scale
        self.fmt = fmt
        self.lines: list[str] = []
        self.count = 0

    def vertices(self, points) -> list[int]:
        """Add vertices; return their 1-based OBJ indices."""
        indices = []
        for point in points:
            coords = " ".join(self.fmt.format(component * self.scale) for component in point)
            self.lines.append(f"v {coords}")
            self.count += 1
            indices.append(self.count)
        return indices

    def material(self, name: str) -> None:
        self.lines.append(f"usemtl {name}")

    def face(self, indices) -> None:
        self.lines.append("f " + " ".join(str(index) for index in indices))

    def text(self) -> str:
        return "\n".join(self.lines) + "\n"

    def box(self, lo, hi, *, triangles: bool = False, flip_diagonal: bool = False, inward: bool = False):
        """Axis-aligned box from corner `lo` to corner `hi`."""
        (x0, y0, z0), (x1, y1, z1) = lo, hi
        v = self.vertices(
            [
                (x0, y0, z0), (x1, y0, z0), (x1, y1, z0), (x0, y1, z0),
                (x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1),
            ]
        )
        quads = [
            (0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4),
            (3, 7, 6, 2), (0, 4, 7, 3), (1, 2, 6, 5),
        ]
        for quad in quads:
            a, b, c, d = (v[index] for index in (reversed(quad) if inward else quad))
            if not triangles:
                self.face((a, b, c, d))
            elif flip_diagonal:
                self.face((a, b, d))
                self.face((b, c, d))
            else:
                self.face((a, b, c))
                self.face((a, c, d))

    def prism(self, outline, y0, y1) -> None:
        """Extrude an (x, z) outline along Y. Caps are single n-gons, so a
        concave outline exercises fan triangulation of concave faces."""
        n = len(outline)
        bottom = self.vertices([(x, y0, z) for x, z in outline])
        top = self.vertices([(x, y1, z) for x, z in outline])
        self.face(bottom)
        self.face(list(reversed(top)))
        for index in range(n):
            following = (index + 1) % n
            self.face((bottom[index], top[index], top[following], bottom[following]))

    def octahedron(self, centre, radius) -> None:
        cx, cy, cz = centre
        px, nx, py, ny, pz, nz = self.vertices(
            [
                (cx + radius, cy, cz), (cx - radius, cy, cz),
                (cx, cy + radius, cz), (cx, cy - radius, cz),
                (cx, cy, cz + radius), (cx, cy, cz - radius),
            ]
        )
        for a in (px, nx):
            for b in (py, ny):
                for c in (pz, nz):
                    self.face((a, b, c))
