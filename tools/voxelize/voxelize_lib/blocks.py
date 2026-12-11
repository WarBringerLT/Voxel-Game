"""Block name -> block_id lookup from WP-C01's table, `assets/blocks.toml`.

This module is the only place the tool learns block IDs. The file format is
documented in docs/content/BLOCKS.md; only `id` and `name` are read here.
"""

from __future__ import annotations

import re
import tomllib
from pathlib import Path

AIR_ID = 0
MAX_BLOCK_ID = 0xFFFF

REPO_ROOT = Path(__file__).resolve().parents[3]
DEFAULT_BLOCK_TABLE = REPO_ROOT / "assets" / "blocks.toml"

_NAME_RE = re.compile(r"[a-z][a-z0-9_]*\Z")


class BlockTableError(ValueError):
    pass


def parse_blocks_toml(text: str) -> dict[str, int]:
    """Return {name: id} from the `blocks` array. Other keys and fields are ignored."""
    try:
        doc = tomllib.loads(text)
    except tomllib.TOMLDecodeError as exc:
        raise BlockTableError(f"not valid TOML: {exc}") from exc
    rows = doc.get("blocks")
    if not isinstance(rows, list) or not rows:
        raise BlockTableError("expected a non-empty top-level array 'blocks'")
    table: dict[str, int] = {}
    names_by_id: dict[int, str] = {}
    for index, row in enumerate(rows):
        where = f"blocks[{index}]"
        if not isinstance(row, dict) or "id" not in row or "name" not in row:
            raise BlockTableError(f"{where}: expected a table with 'id' and 'name'")
        block_id, name = row["id"], row["name"]
        if isinstance(block_id, bool) or not isinstance(block_id, int):
            raise BlockTableError(f"{where}: block id {block_id!r} is not an integer")
        if not 0 <= block_id <= MAX_BLOCK_ID:
            raise BlockTableError(f"{where}: block id {block_id} does not fit u16")
        if not isinstance(name, str) or not _NAME_RE.match(name):
            raise BlockTableError(f"{where}: block name {name!r} is not snake_case")
        if name in table:
            raise BlockTableError(f"{where}: duplicate block name {name!r}")
        if block_id in names_by_id:
            raise BlockTableError(
                f"{where}: block id {block_id} used by {names_by_id[block_id]!r} and {name!r}"
            )
        table[name] = block_id
        names_by_id[block_id] = name
    return table


def load_block_table(path: Path | str | None = None) -> dict[str, int]:
    """Return {block name: block_id} from the TOML table at `path` (default: assets/blocks.toml)."""
    path = Path(path) if path is not None else DEFAULT_BLOCK_TABLE
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as exc:
        raise BlockTableError(f"{path}: cannot read block table: {exc}") from exc
    try:
        return parse_blocks_toml(text)
    except BlockTableError as exc:
        raise BlockTableError(f"{path}: {exc}") from exc


def resolve_block(table: dict[str, int], name: str) -> int:
    """Map a block name to its id. Air and unknown names are errors, never guesses."""
    if name not in table:
        raise BlockTableError(f"unknown block {name!r} (not in the block table)")
    block_id = table[name]
    if block_id == AIR_ID:
        raise BlockTableError(f"block {name!r} is air (id 0) and cannot be voxelized")
    return block_id
