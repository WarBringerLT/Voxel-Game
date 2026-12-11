"""Block table lookup from assets/blocks.toml (WP-C01)."""

from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from voxelize_lib import blocks

# Same layout as assets/blocks.toml: inline tables in one `blocks` array.
SAMPLE = """\
content_version = 1

blocks = [
  { id = 0, name = "air", flags = [], mass_g = 0, sell_price = 0 },
  { id = 7, name = "gravel", base_color = "#9A9080", flags = ["SOLID", "REPLACEABLE"], mass_g = 1400, sell_price = 0 },
  { id = 300, name = "late_block", base_color = "#FFFFFF80", flags = [], mass_g = 1, sell_price = 0, roughness = 10 },
]
"""

EXPECTED = {"air": 0, "gravel": 7, "late_block": 300}


def rows(*pairs) -> str:
    return "blocks = [\n" + "".join(f"  {{ id = {i}, name = {n} }},\n" for i, n in pairs) + "]\n"


class RepoTableTests(unittest.TestCase):
    def test_default_table_is_assets_blocks_toml(self):
        self.assertEqual(blocks.DEFAULT_BLOCK_TABLE, blocks.REPO_ROOT / "assets" / "blocks.toml")

    def test_repo_table_has_the_documented_ids(self):
        # docs/content/BLOCKS.md: IDs are append-only and never renumbered.
        table = blocks.load_block_table()
        self.assertEqual(table["air"], 0)
        self.assertEqual(table["dirt"], 1)
        self.assertEqual(table["barn_plank"], 10)
        self.assertEqual(table["tractor_red"], 19)
        self.assertEqual(table["metal_store"], 29)


class ParserTests(unittest.TestCase):
    def test_reads_id_and_name_and_ignores_the_rest(self):
        self.assertEqual(blocks.parse_blocks_toml(SAMPLE), EXPECTED)

    def test_array_of_tables_syntax_reads_the_same(self):
        text = '[[blocks]]\nid = 0\nname = "air"\n[[blocks]]\nid = 7\nname = "gravel"\n'
        self.assertEqual(blocks.parse_blocks_toml(text), {"air": 0, "gravel": 7})

    def test_rejects_bad_tables(self):
        cases = {
            "not valid TOML": "blocks = [\n",
            "top-level array 'blocks'": "content_version = 1\n",
            "non-empty": "blocks = []\n",
            "table with 'id' and 'name'": 'blocks = [ { id = 1 } ]\n',
            "is not an integer": rows(('"1"', '"dirt"')),
            "does not fit u16": rows((65536, '"dirt"')),
            "is not snake_case": rows((1, '"Dirt Block"')),
            "duplicate block name": rows((1, '"dirt"'), (2, '"dirt"')),
            "used by": rows((1, '"dirt"'), (1, '"soil"')),
        }
        for pattern, text in cases.items():
            with self.subTest(pattern), self.assertRaisesRegex(blocks.BlockTableError, pattern):
                blocks.parse_blocks_toml(text)

    def test_load_from_path(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "blocks.toml"
            path.write_text(SAMPLE, encoding="utf-8")
            self.assertEqual(blocks.load_block_table(path), EXPECTED)
            with self.assertRaisesRegex(blocks.BlockTableError, "cannot read"):
                blocks.load_block_table(Path(tmp) / "missing.toml")

    def test_resolve(self):
        self.assertEqual(blocks.resolve_block(EXPECTED, "gravel"), 7)
        with self.assertRaisesRegex(blocks.BlockTableError, "unknown block"):
            blocks.resolve_block(EXPECTED, "Gravel")
        with self.assertRaisesRegex(blocks.BlockTableError, "air"):
            blocks.resolve_block(EXPECTED, "air")


if __name__ == "__main__":
    unittest.main()
