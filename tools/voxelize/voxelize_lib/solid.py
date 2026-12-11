"""Solid voxelization by sampling voxel centres against closed surfaces.

Rule: a voxel is solid when its centre is inside the surface (even-odd count of
surface crossings along the Y axis). Vertices are snapped to 1/65536 of a voxel
and all tests use integer arithmetic, so results are exact and identical on
every machine. A centre lying exactly on the surface is inside when the solid
is on its +X/+Y/+Z side: an axis-aligned box covering [a, b] on an axis fills
the voxels whose centre c satisfies a <= c < b.
"""

from __future__ import annotations

from typing import Iterable, Sequence

from .vmodel import IVec3, VModel

SUB = 1 << 16
HALF = SUB >> 1
DEFAULT_MAX_SIZE = 256

Triangle = tuple[int, int, int]


class VoxelizeError(ValueError):
    pass


def _first_centre_at_or_after(q: int) -> int:
    """Smallest voxel index whose centre is >= q (q in 1/SUB voxel units)."""
    return -((HALF - q) // SUB)


def _last_centre_at_or_before(q: int) -> int:
    return (q - HALF) // SUB


def _owns_edge(dx: int, dz: int) -> bool:
    # Tie-break for a centre exactly on a projected edge, for a triangle wound
    # counter-clockwise in (x, z). Equivalent to nudging the centre toward +x,
    # then +z, so two triangles sharing an edge never both claim it or both miss it.
    return dz < 0 or (dz == 0 and dx > 0)


def _crossings(
    vertices: Sequence[IVec3], triangles: Iterable[Triangle]
) -> dict[tuple[int, int], list[int]]:
    """For each (x, z) column, the voxel index at which each surface crossing takes effect."""
    columns: dict[tuple[int, int], list[int]] = {}
    for ia, ib, ic in triangles:
        ax, ay, az = vertices[ia]
        bx, by, bz = vertices[ib]
        cx, cy, cz = vertices[ic]
        area = (bx - ax) * (cz - az) - (bz - az) * (cx - ax)
        if area == 0:
            continue  # edge-on to the Y axis: no crossing
        if area < 0:
            bx, by, bz, cx, cy, cz = cx, cy, cz, bx, by, bz
            area = -area
        own_ab = _owns_edge(bx - ax, bz - az)
        own_bc = _owns_edge(cx - bx, cz - bz)
        own_ca = _owns_edge(ax - cx, az - cz)
        i_lo = _first_centre_at_or_after(min(ax, bx, cx))
        i_hi = _last_centre_at_or_before(max(ax, bx, cx))
        k_lo = _first_centre_at_or_after(min(az, bz, cz))
        k_hi = _last_centre_at_or_before(max(az, bz, cz))
        for k in range(k_lo, k_hi + 1):
            pz = k * SUB + HALF
            for i in range(i_lo, i_hi + 1):
                px = i * SUB + HALF
                w_c = (bx - ax) * (pz - az) - (bz - az) * (px - ax)
                if w_c < 0 or (w_c == 0 and not own_ab):
                    continue
                w_a = (cx - bx) * (pz - bz) - (cz - bz) * (px - bx)
                if w_a < 0 or (w_a == 0 and not own_bc):
                    continue
                w_b = (ax - cx) * (pz - cz) - (az - cz) * (px - cx)
                if w_b < 0 or (w_b == 0 and not own_ca):
                    continue
                # Surface height here is y_num / area; voxel j is above the
                # crossing when its centre is at or past that height.
                y_num = w_a * ay + w_b * by + w_c * cy
                j = -((HALF * area - y_num) // (SUB * area))
                columns.setdefault((i, k), []).append(j)
    return columns


def fill_closed_surface(vertices: Sequence[IVec3], triangles: Iterable[Triangle]) -> set[IVec3]:
    """Voxels whose centre is inside the surface. `vertices` are in 1/SUB voxel units."""
    filled: set[IVec3] = set()
    for (i, k), starts in _crossings(vertices, triangles).items():
        if len(starts) % 2:
            raise VoxelizeError(
                f"surface is not closed: odd number of crossings in column x={i}, z={k}"
            )
        starts.sort()
        for lo, hi in zip(starts[0::2], starts[1::2]):
            for j in range(lo, hi):
                filled.add((i, j, k))
    return filled


def voxelize(
    vertices: Sequence[Sequence[float]],
    groups: Sequence[tuple[int, Sequence[Triangle]]],
    *,
    max_size: int = DEFAULT_MAX_SIZE,
) -> VModel:
    """Voxelize closed surfaces into a model.

    `vertices` are in voxel units (1.0 = one cube edge), +Y up. Each group is
    `(block_id, triangles)` and must be a closed surface on its own; it is
    filled solid with that block. Later groups overwrite earlier ones where
    they overlap. The model's `origin` is where the mesh origin lands in the
    model's cube space, so the mesh origin is the pivot.
    """
    snapped = [(round(v[0] * SUB), round(v[1] * SUB), round(v[2] * SUB)) for v in vertices]
    used = sorted({index for _, triangles in groups for triangle in triangles for index in triangle})
    if not used:
        raise VoxelizeError("mesh has no faces")
    for axis, name in enumerate("xyz"):
        coords = [snapped[index][axis] for index in used]
        extent = _last_centre_at_or_before(max(coords)) - _first_centre_at_or_after(min(coords)) + 1
        if extent > max_size:
            raise VoxelizeError(
                f"mesh spans {extent} voxels on {name}, over the limit of {max_size}; "
                "check the mesh units (1 voxel = 1 inch) or raise --max-size"
            )
    voxels: dict[IVec3, int] = {}
    for block_id, triangles in groups:
        for p in fill_closed_surface(snapped, triangles):
            voxels[p] = block_id
    if not voxels:
        raise VoxelizeError("mesh contains no voxel centre; nothing to write")
    lo = tuple(min(p[axis] for p in voxels) for axis in range(3))
    hi = tuple(max(p[axis] for p in voxels) for axis in range(3))
    return VModel(
        size=tuple(hi[axis] - lo[axis] + 1 for axis in range(3)),
        origin=tuple(-lo[axis] for axis in range(3)),
        voxels={(p[0] - lo[0], p[1] - lo[1], p[2] - lo[2]): b for p, b in voxels.items()},
    )
