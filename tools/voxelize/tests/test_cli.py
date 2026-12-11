"""End to end through the command line, plus the OBJ reader."""

from __future__ import annotations

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from voxelize_lib import blocks, obj, vmodel

from .meshgen import INCH, ObjBuilder

SCRIPT = Path(__file__).resolve().parents[1] / "voxelize.py"


def run_cli(*args):
    return subprocess.run(
        [sys.executable, str(SCRIPT), *map(str, args)], capture_output=True, text=True, check=False
    )


class CliTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.tmp = Path(self._tmp.name)

    def write_obj(self, builder: ObjBuilder, name: str = "prop.obj") -> Path:
        path = self.tmp / name
        path.write_text(builder.text(), encoding="utf-8")
        return path

    def test_obj_in_metres_to_vmodel(self):
        builder = ObjBuilder(scale=INCH, fmt="{:.6f}")
        builder.material("tractor_red")
        builder.box((-1, 0, -1), (1, 2, 1))
        source = self.write_obj(builder)
        out = self.tmp / "prop.vmodel"
        result = run_cli(source, "-o", out)
        self.assertEqual(result.returncode, 0, result.stderr)
        red = blocks.load_block_table()["tractor_red"]
        expected = vmodel.VModel(
            size=(2, 2, 2),
            origin=(1, 0, 1),
            voxels={(x, y, z): red for x in range(2) for y in range(2) for z in range(2)},
        )
        self.assertEqual(vmodel.read(out), expected)
        self.assertEqual(out.read_text(encoding="utf-8"), vmodel.dumps(expected))
        self.assertIn("size [2, 2, 2] origin [1, 0, 1] voxels 8", result.stdout)
        self.assertIn("tractor_red: 8", result.stdout)
        self.assertEqual(result.stderr, "")

    def test_output_is_deterministic(self):
        builder = ObjBuilder()
        builder.material("pumpkin_orange")
        builder.octahedron((0, 0, 0), 5)
        source = self.write_obj(builder)
        first, second = self.tmp / "a.vmodel", self.tmp / "b.vmodel"
        for out in (first, second):
            self.assertEqual(run_cli(source, "-o", out, "--mesh-unit", "voxel").returncode, 0)
        self.assertEqual(first.read_bytes(), second.read_bytes())

    def test_custom_block_table_and_default_block(self):
        table = self.tmp / "blocks.toml"
        table.write_text(
            'content_version = 1\nblocks = [\n  { id = 0, name = "air" },\n'
            '  { id = 500, name = "test_block" },\n]\n',
            encoding="utf-8",
        )
        builder = ObjBuilder()
        builder.box((0, 0, 0), (1, 1, 1))
        out = self.tmp / "one.vmodel"
        result = run_cli(
            self.write_obj(builder), "-o", out, "--mesh-unit", "voxel",
            "--blocks", table, "--default-block", "test_block",
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(vmodel.read(out).voxels, {(0, 0, 0): 500})

    def test_errors_exit_1_and_write_nothing(self):
        builder = ObjBuilder()
        builder.material("not_a_block")
        builder.box((0, 0, 0), (1, 1, 1))
        out = self.tmp / "bad.vmodel"
        result = run_cli(self.write_obj(builder), "-o", out, "--mesh-unit", "voxel")
        self.assertEqual(result.returncode, 1)
        self.assertIn("unknown block 'not_a_block'", result.stderr)
        self.assertFalse(out.exists())

        result = run_cli(self.tmp / "missing.obj", "-o", out)
        self.assertEqual(result.returncode, 1)
        self.assertFalse(out.exists())


class ObjReaderTests(unittest.TestCase):
    def test_index_forms_and_ignored_statements(self):
        mesh = obj.parse_obj(
            "# comment\n"
            "mtllib prop.mtl\n"
            "o Prop\n"
            "v 0 0 0\nv 1 0 0\nv 1 1 0 1.0\nv 0 1 0\n"
            "vt 0 0\nvn 0 0 1\n"
            "s off\n"
            "f 1 2 3\n"
            "usemtl dirt\n"
            "f 1/1 2/1 3/1 4/1  # trailing comment\n"
            "f 1//1 2//1 3//1\n"
            "f 1/1/1 2/1/1 4/1/1\n"
            "f -4 -3 -1\n"
        )
        self.assertEqual(len(mesh.vertices), 4)
        self.assertEqual(
            mesh.faces,
            [
                (None, (0, 1, 2)),
                ("dirt", (0, 1, 2, 3)),
                ("dirt", (0, 1, 2)),
                ("dirt", (0, 1, 3)),
                ("dirt", (0, 1, 3)),
            ],
        )

    def test_rejects_malformed_input(self):
        cases = {
            "no faces": "v 0 0 0\n",
            "needs 3 coordinates": "v 0 0\n",
            "not a number": "v 0 0 x\n",
            "not finite": "v 0 0 nan\n",
            "at least 3 vertices": "v 0 0 0\nv 1 0 0\nf 1 2\n",
            "out of range": "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 4\n",
            "index 0 is out of range": "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 0 1 2\n",
            "bad face index": "v 0 0 0\nv 1 0 0\nv 0 1 0\nf a b c\n",
        }
        for pattern, text in cases.items():
            with self.subTest(pattern), self.assertRaisesRegex(obj.ObjError, pattern):
                obj.parse_obj(text)


if __name__ == "__main__":
    unittest.main()
