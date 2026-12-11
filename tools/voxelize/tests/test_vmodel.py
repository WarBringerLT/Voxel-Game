"""`.vmodel` v1 encoding: canonical bytes, round trip, and what the reader rejects."""

from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

from voxelize_lib import blocks, vmodel
from voxelize_lib.cli import voxelize_obj

from .meshgen import ObjBuilder

MODEL = vmodel.VModel(
    size=(2, 2, 1),
    origin=(1, 0, 0),
    voxels={(1, 1, 0): 18, (0, 0, 0): 17, (1, 0, 0): 17},
)

CANONICAL = (
    "{\n"
    '"format_version": 1,\n'
    '"size": [2, 2, 1],\n'
    '"origin": [1, 0, 0],\n'
    '"voxels": [\n'
    '{"p": [0, 0, 0], "block_id": 17},\n'
    '{"p": [1, 0, 0], "block_id": 17},\n'
    '{"p": [1, 1, 0], "block_id": 18}\n'
    "]\n"
    "}\n"
)


def document(**changes) -> str:
    doc = json.loads(CANONICAL)
    for key, value in changes.items():
        if value is None:
            del doc[key]
        else:
            doc[key] = value
    return json.dumps(doc)


class EncodingTests(unittest.TestCase):
    def test_canonical_bytes(self):
        self.assertEqual(vmodel.dumps(MODEL), CANONICAL)

    def test_example_in_data_md_is_the_canonical_form(self):
        doc = (blocks.REPO_ROOT / "docs" / "architecture" / "DATA.md").read_text(encoding="utf-8")
        section = doc.split("### `.vmodel` v1 encoding", 1)[1]
        example = section.split("```json\n", 1)[1].split("```", 1)[0]
        self.assertEqual(example, CANONICAL)

    def test_file_is_utf8_with_lf_line_ends(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "m.vmodel"
            vmodel.write(path, MODEL)
            self.assertEqual(path.read_bytes(), CANONICAL.encode("utf-8"))
            self.assertEqual(vmodel.read(path), MODEL)

    def test_voxels_are_sorted_by_y_then_z_then_x(self):
        positions = [(1, 0, 0), (0, 0, 1), (0, 1, 0), (0, 0, 0)]
        model = vmodel.VModel(size=(2, 2, 2), origin=(0, 0, 0), voxels={p: 1 for p in positions})
        written = [tuple(entry["p"]) for entry in json.loads(vmodel.dumps(model))["voxels"]]
        self.assertEqual(written, [(0, 0, 0), (1, 0, 0), (0, 0, 1), (0, 1, 0)])

    def test_round_trip(self):
        self.assertEqual(vmodel.loads(vmodel.dumps(MODEL)), MODEL)
        self.assertEqual(vmodel.dumps(vmodel.loads(CANONICAL)), CANONICAL)

    def test_reader_accepts_any_whitespace_key_order_and_voxel_order(self):
        doc = json.loads(CANONICAL)
        shuffled = {
            "voxels": [dict(reversed(list(entry.items()))) for entry in reversed(doc["voxels"])],
            "origin": doc["origin"],
            "size": doc["size"],
            "format_version": 1,
        }
        self.assertEqual(vmodel.loads(json.dumps(shuffled, indent=4)), MODEL)
        self.assertEqual(vmodel.loads(json.dumps(shuffled, separators=(",", ":"))), MODEL)

    def test_voxelized_mesh_round_trips_through_a_file(self):
        table = blocks.load_block_table()
        builder = ObjBuilder()
        builder.material("house_cream")
        builder.box((-2, 0, -2), (2, 3, 2))
        builder.material("roof_tile_red")
        builder.octahedron((0, 3, 0), 2)
        model = voxelize_obj(builder.text(), table, mesh_unit="voxel")
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "house.vmodel"
            vmodel.write(path, model)
            first = path.read_bytes()
            loaded = vmodel.read(path)
            self.assertEqual(loaded, model)
            vmodel.write(path, loaded)
            self.assertEqual(path.read_bytes(), first)
        self.assertEqual(set(model.voxels.values()), {table["house_cream"], table["roof_tile_red"]})


class RejectionTests(unittest.TestCase):
    def assert_rejected(self, text: str, pattern: str):
        with self.assertRaisesRegex(vmodel.VModelError, pattern):
            vmodel.loads(text)

    def test_not_json(self):
        self.assert_rejected("VMODEL", "not valid JSON")
        self.assert_rejected("\ufeff" + CANONICAL, "not valid JSON")
        self.assert_rejected("[]", "top level")

    def test_format_version(self):
        self.assert_rejected(document(format_version=2), "format_version 2 is not supported")
        self.assert_rejected(document(format_version=None), "missing key 'format_version'")
        self.assert_rejected(document(format_version="1"), "must be an integer")
        self.assert_rejected(document(format_version=1.0), "must be an integer")
        self.assert_rejected(document(format_version=True), "must be an integer")

    def test_missing_and_unknown_keys(self):
        for key in ("size", "origin", "voxels"):
            self.assert_rejected(document(**{key: None}), f"missing key '{key}'")
        self.assert_rejected(document(author="x"), "unknown key")
        self.assert_rejected(document(palette_override={}), "palette_override")
        self.assert_rejected(CANONICAL.replace('"size"', '"origin"', 1), "duplicate key")

    def test_vectors_must_be_three_i32_integers(self):
        self.assert_rejected(document(size=[2, 2]), "array of 3")
        self.assert_rejected(document(size=[2.0, 2, 1]), "must be an integer")
        self.assert_rejected(document(origin=[2**31, 0, 0]), "does not fit i32")
        self.assert_rejected(document(size=[0, 2, 1]), "at least 1")

    def test_voxels(self):
        self.assert_rejected(document(voxels=[]), "at least one voxel")
        self.assert_rejected(document(voxels=[{"p": [0, 0, 0]}]), "exactly 'p' and 'block_id'")
        self.assert_rejected(
            document(voxels=[{"p": [0, 0, 0], "block_id": 1, "c": 1}]), "exactly 'p' and 'block_id'"
        )
        self.assert_rejected(document(voxels=[[0, 0, 0, 1]]), "exactly 'p' and 'block_id'")
        self.assert_rejected(document(voxels=[{"p": [2, 0, 0], "block_id": 1}]), "outside size")
        self.assert_rejected(document(voxels=[{"p": [0, -1, 0], "block_id": 1}]), "outside size")
        self.assert_rejected(document(voxels=[{"p": [0, 0, 0], "block_id": 0}]), "0 is air")
        self.assert_rejected(document(voxels=[{"p": [0, 0, 0], "block_id": 65536}]), "block_id 65536")
        self.assert_rejected(document(voxels=[{"p": [0, 0, 0], "block_id": "dirt"}]), "must be an integer")
        twice = [{"p": [0, 0, 0], "block_id": 1}, {"p": [0, 0, 0], "block_id": 2}]
        self.assert_rejected(document(voxels=twice), "appears twice")

    def test_file_must_be_utf8(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "bad.vmodel"
            path.write_bytes(CANONICAL.encode("utf-16"))
            with self.assertRaisesRegex(vmodel.VModelError, "UTF-8"):
                vmodel.read(path)


if __name__ == "__main__":
    unittest.main()
