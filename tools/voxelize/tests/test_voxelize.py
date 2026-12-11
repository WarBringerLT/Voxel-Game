"""Voxelization of procedural meshes whose exact voxel sets are known."""

from __future__ import annotations

import itertools
import math
import unittest

from voxelize_lib import blocks, solid, vmodel
from voxelize_lib.cli import voxelize_obj

from .meshgen import INCH, ObjBuilder

TABLE = blocks.load_block_table()


def cells(size):
    return set(itertools.product(range(size[0]), range(size[1]), range(size[2])))


def run(builder: ObjBuilder, **kwargs) -> vmodel.VModel:
    kwargs.setdefault("mesh_unit", "voxel")
    return voxelize_obj(builder.text(), TABLE, **kwargs)


class BoxTests(unittest.TestCase):
    def test_box_in_metres_is_one_voxel_per_inch(self):
        # 4 x 3 x 2 inches authored in metres -> exactly 4 x 3 x 2 cubes.
        builder = ObjBuilder(scale=INCH)
        builder.material("barn_plank")
        builder.box((0, 0, 0), (4, 3, 2))
        model = run(builder, mesh_unit="m")
        self.assertEqual(model.size, (4, 3, 2))
        self.assertEqual(model.origin, (0, 0, 0))
        self.assertEqual(set(model.voxels), cells((4, 3, 2)))
        self.assertEqual(set(model.voxels.values()), {TABLE["barn_plank"]})

    def test_six_decimal_export_precision_gives_the_same_box(self):
        builder = ObjBuilder(scale=INCH, fmt="{:.6f}")
        builder.material("barn_plank")
        builder.box((0, 0, 0), (4, 3, 2))
        self.assertEqual(set(run(builder, mesh_unit="m").voxels), cells((4, 3, 2)))

    def test_one_metre_is_39_voxels(self):
        # 1 m / 0.0254 = 39.37 cubes; centres 0.5 .. 38.5 are inside, 39.5 is not.
        builder = ObjBuilder()
        builder.material("stone")
        builder.box((0, 0, 0), (1.0, INCH, INCH))
        model = run(builder, mesh_unit="m")
        self.assertEqual(model.size, (39, 1, 1))
        self.assertEqual(len(model.voxels), 39)

    def test_origin_is_the_mesh_origin_in_cube_space(self):
        builder = ObjBuilder()
        builder.material("dirt")
        builder.box((-2, 0, -1), (2, 3, 1))
        model = run(builder)
        self.assertEqual(model.size, (4, 3, 2))
        self.assertEqual(model.origin, (2, 0, 1))
        self.assertEqual(set(model.voxels), cells((4, 3, 2)))

    def test_origin_may_lie_outside_the_bounds(self):
        builder = ObjBuilder()
        builder.material("dirt")
        builder.box((5, 7, -9), (6, 8, -8))
        model = run(builder)
        self.assertEqual(model.size, (1, 1, 1))
        self.assertEqual(model.origin, (-5, -7, 9))

    def test_centre_on_surface_is_inside_on_the_low_side_only(self):
        # Faces pass exactly through voxel centres at 0.5 and 2.5 on every axis:
        # centres 0.5 and 1.5 are in, 2.5 is out.
        builder = ObjBuilder()
        builder.material("dirt")
        builder.box((0.5, 0.5, 0.5), (2.5, 2.5, 2.5))
        model = run(builder)
        self.assertEqual(model.size, (2, 2, 2))
        self.assertEqual(model.origin, (0, 0, 0))
        self.assertEqual(set(model.voxels), cells((2, 2, 2)))

    def test_result_does_not_depend_on_triangulation_or_winding(self):
        # Square faces put the triangle diagonals exactly through voxel centres.
        expected = cells((4, 4, 4))
        for triangles, flip_diagonal, inward in itertools.product((False, True), repeat=3):
            builder = ObjBuilder()
            builder.material("dirt")
            builder.box((0, 0, 0), (4, 4, 4), triangles=triangles, flip_diagonal=flip_diagonal, inward=inward)
            with self.subTest(triangles=triangles, flip_diagonal=flip_diagonal, inward=inward):
                self.assertEqual(set(run(builder).voxels), expected)

    def test_box_thinner_than_a_voxel_between_centres_is_an_error(self):
        builder = ObjBuilder()
        builder.material("dirt")
        builder.box((0.6, 0.6, 0.6), (0.9, 0.9, 0.9))
        with self.assertRaisesRegex(solid.VoxelizeError, "no voxel centre"):
            run(builder)


class ShapeTests(unittest.TestCase):
    def test_octahedron_matches_its_formula(self):
        # Solid is |x| + |y| + |z| <= 4 around the origin. Centres are half
        # integers, so the sum is never exactly 4 and there are no ties.
        builder = ObjBuilder()
        builder.material("pumpkin_orange")
        builder.octahedron((0, 0, 0), 4)
        model = run(builder)
        expected = {
            (i + 4, j + 4, k + 4)
            for i, j, k in itertools.product(range(-4, 4), repeat=3)
            if abs(i + 0.5) + abs(j + 0.5) + abs(k + 0.5) < 4
        }
        self.assertEqual(model.size, (6, 6, 6))
        self.assertEqual(model.origin, (3, 3, 3))
        self.assertEqual({(x + 1, y + 1, z + 1) for x, y, z in model.voxels}, expected)
        self.assertEqual(len(model.voxels), 80)

    def test_rotated_box_matches_its_half_spaces(self):
        # A 7 x 5 x 3 box turned about two axes, so every face is sloped. A
        # centre is inside when it is within the half extents along each box
        # axis. Centres closer than 0.001 to a face are left out of the check
        # (vertex snapping moves faces by up to 1/65536).
        half = (3.5, 2.5, 1.5)
        for degrees in ((17, 31), (45, 45), (80, -23)):
            a, b = (math.radians(d) for d in degrees)
            axes = [
                (math.cos(a), math.sin(a), 0.0),
                (-math.sin(a) * math.cos(b), math.cos(a) * math.cos(b), math.sin(b)),
                (math.sin(a) * math.sin(b), -math.cos(a) * math.sin(b), math.cos(b)),
            ]
            corners = [
                tuple(sum(s * h * axis[n] for s, h, axis in zip(signs, half, axes)) for n in range(3))
                for signs in [
                    (-1, -1, -1), (1, -1, -1), (1, 1, -1), (-1, 1, -1),
                    (-1, -1, 1), (1, -1, 1), (1, 1, 1), (-1, 1, 1),
                ]
            ]
            builder = ObjBuilder()
            builder.material("stone")
            v = builder.vertices(corners)
            for quad in [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (3, 7, 6, 2), (0, 4, 7, 3), (1, 2, 6, 5)]:
                builder.face([v[index] for index in quad])
            model = run(builder)
            got = {tuple(p[n] - model.origin[n] for n in range(3)) for p in model.voxels}
            inside, checked = set(), set()
            for cell in itertools.product(range(-6, 6), repeat=3):
                margins = [
                    h - abs(sum((cell[n] + 0.5) * axis[n] for n in range(3)))
                    for h, axis in zip(half, axes)
                ]
                if min(abs(m) for m in margins) < 1e-3:
                    continue
                checked.add(cell)
                if min(margins) > 0:
                    inside.add(cell)
            with self.subTest(degrees=degrees):
                self.assertGreater(len(inside), 80)
                self.assertEqual(got & checked, inside)
                self.assertLessEqual(len(got - checked), 8)

    def test_concave_l_prism(self):
        # L outline: 4 x 4 square with the +x/+z 2 x 2 corner removed, 3 high.
        builder = ObjBuilder()
        builder.material("concrete_silo")
        builder.prism([(0, 0), (4, 0), (4, 2), (2, 2), (2, 4), (0, 4)], 0, 3)
        model = run(builder)
        expected = {p for p in cells((4, 3, 4)) if not (p[0] >= 2 and p[2] >= 2)}
        self.assertEqual(model.size, (4, 3, 4))
        self.assertEqual(set(model.voxels), expected)
        self.assertEqual(len(model.voxels), 36)

    def test_hollow_shell_keeps_its_cavity(self):
        # Inner box of the same material: even-odd fill leaves the cavity empty.
        builder = ObjBuilder()
        builder.material("metal_gray")
        builder.box((0, 0, 0), (5, 5, 5))
        builder.box((1, 1, 1), (4, 4, 4))
        model = run(builder)
        inner = {(x + 1, y + 1, z + 1) for x, y, z in cells((3, 3, 3))}
        self.assertEqual(set(model.voxels), cells((5, 5, 5)) - inner)
        self.assertEqual(len(model.voxels), 98)


class MaterialTests(unittest.TestCase):
    def test_each_material_is_its_own_solid(self):
        # Cream walls with a red roof slab on top, like the art-direction house.
        builder = ObjBuilder()
        builder.material("house_cream")
        builder.box((0, 0, 0), (4, 3, 4))
        builder.material("roof_tile_red")
        builder.box((0, 3, 0), (4, 4, 4))
        model = run(builder)
        self.assertEqual(model.size, (4, 4, 4))
        for p, block_id in model.voxels.items():
            expected = TABLE["roof_tile_red"] if p[1] == 3 else TABLE["house_cream"]
            self.assertEqual(block_id, expected, p)
        self.assertEqual(len(model.voxels), 64)

    def test_later_material_overwrites_where_solids_overlap(self):
        builder = ObjBuilder()
        builder.material("dirt")
        builder.box((0, 0, 0), (3, 1, 1))
        builder.material("stone")
        builder.box((2, 0, 0), (5, 1, 1))
        model = run(builder)
        dirt, stone = TABLE["dirt"], TABLE["stone"]
        self.assertEqual(
            model.voxels,
            {(0, 0, 0): dirt, (1, 0, 0): dirt, (2, 0, 0): stone, (3, 0, 0): stone, (4, 0, 0): stone},
        )

    def test_default_block_names_unlabelled_faces(self):
        builder = ObjBuilder()
        builder.box((0, 0, 0), (1, 1, 1))
        self.assertEqual(run(builder, default_block="tractor_red").voxels, {(0, 0, 0): TABLE["tractor_red"]})

    def test_unlabelled_faces_without_default_are_an_error(self):
        builder = ObjBuilder()
        builder.box((0, 0, 0), (1, 1, 1))
        with self.assertRaisesRegex(blocks.BlockTableError, "--default-block"):
            run(builder)

    def test_unknown_material_is_an_error(self):
        builder = ObjBuilder()
        builder.material("unobtainium")
        builder.box((0, 0, 0), (1, 1, 1))
        with self.assertRaisesRegex(blocks.BlockTableError, "unobtainium"):
            run(builder)

    def test_air_is_an_error(self):
        builder = ObjBuilder()
        builder.material("air")
        builder.box((0, 0, 0), (1, 1, 1))
        with self.assertRaisesRegex(blocks.BlockTableError, "air"):
            run(builder)


class GuardTests(unittest.TestCase):
    def test_open_surface_is_an_error(self):
        builder = ObjBuilder()
        builder.material("dirt")
        v = builder.vertices(
            [(0, 0, 0), (2, 0, 0), (2, 2, 0), (0, 2, 0), (0, 0, 2), (2, 0, 2), (2, 2, 2), (0, 2, 2)]
        )
        # A box with its top face (y = 2) left off.
        for quad in [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (0, 4, 7, 3), (1, 2, 6, 5)]:
            builder.face([v[index] for index in quad])
        with self.assertRaisesRegex(solid.VoxelizeError, "not closed"):
            run(builder)

    def test_oversized_mesh_is_refused(self):
        builder = ObjBuilder()
        builder.material("dirt")
        builder.box((0, 0, 0), (300, 1, 1))
        with self.assertRaisesRegex(solid.VoxelizeError, "300 voxels on x"):
            run(builder)
        self.assertEqual(run(builder, max_size=300).size, (300, 1, 1))


if __name__ == "__main__":
    unittest.main()
