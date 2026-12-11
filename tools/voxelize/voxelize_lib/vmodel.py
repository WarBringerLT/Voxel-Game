"""`.vmodel` format version 1: JSON text, sparse list of non-air voxels.

Byte-level contract: docs/architecture/DATA.md, "`.vmodel` v1 encoding".
Keep this module and that section in step.
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field
from pathlib import Path

FORMAT_VERSION = 1
I32_MIN, I32_MAX = -(2**31), 2**31 - 1
BLOCK_ID_MIN, BLOCK_ID_MAX = 1, 0xFFFF

IVec3 = tuple[int, int, int]

_TOP_KEYS = ("format_version", "size", "origin", "voxels")
_VOXEL_KEYS = {"p", "block_id"}


class VModelError(ValueError):
    pass


@dataclass(frozen=True)
class VModel:
    """A voxel model. `voxels` maps cube position (0 <= p < size) to block_id."""

    size: IVec3
    origin: IVec3
    voxels: dict[IVec3, int] = field(default_factory=dict)

    def __post_init__(self) -> None:
        _check_ivec3(self.size, "size")
        _check_ivec3(self.origin, "origin")
        if any(component < 1 for component in self.size):
            raise VModelError(f"size {list(self.size)} must be at least 1 on every axis")
        if not self.voxels:
            raise VModelError("voxels is empty; a model needs at least one voxel")
        for p, block_id in self.voxels.items():
            _check_ivec3(p, "p")
            if any(not 0 <= p[axis] < self.size[axis] for axis in range(3)):
                raise VModelError(f"voxel {list(p)} is outside size {list(self.size)}")
            _check_int(block_id, "block_id")
            if not BLOCK_ID_MIN <= block_id <= BLOCK_ID_MAX:
                raise VModelError(
                    f"voxel {list(p)}: block_id {block_id} is not in "
                    f"{BLOCK_ID_MIN}..{BLOCK_ID_MAX} (0 is air and is never stored)"
                )


def _check_int(value: object, what: str) -> None:
    if isinstance(value, bool) or not isinstance(value, int):
        raise VModelError(f"{what} must be an integer, got {value!r}")


def _check_ivec3(value: object, what: str) -> None:
    if not isinstance(value, (list, tuple)) or len(value) != 3:
        raise VModelError(f"{what} must be an array of 3 integers, got {value!r}")
    for component in value:
        _check_int(component, what)
        if not I32_MIN <= component <= I32_MAX:
            raise VModelError(f"{what} component {component} does not fit i32")


def sort_key(p: IVec3) -> IVec3:
    """Canonical voxel order: ascending y, then z, then x."""
    return (p[1], p[2], p[0])


def dumps(model: VModel) -> str:
    """Canonical text form: fixed key order, one voxel per line, LF, trailing newline."""
    lines = [
        "{",
        f'"format_version": {FORMAT_VERSION},',
        f'"size": {json.dumps(list(model.size))},',
        f'"origin": {json.dumps(list(model.origin))},',
        '"voxels": [',
    ]
    ordered = sorted(model.voxels, key=sort_key)
    for index, p in enumerate(ordered):
        comma = "," if index + 1 < len(ordered) else ""
        lines.append(f'{{"p": {json.dumps(list(p))}, "block_id": {model.voxels[p]}}}{comma}')
    lines += ["]", "}"]
    return "\n".join(lines) + "\n"


def _object_no_duplicates(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise VModelError(f"duplicate key {key!r}")
        result[key] = value
    return result


def _reject_constant(token: str) -> object:
    raise VModelError(f"{token} is not valid in a .vmodel file")


def loads(text: str) -> VModel:
    try:
        doc = json.loads(
            text, object_pairs_hook=_object_no_duplicates, parse_constant=_reject_constant
        )
    except json.JSONDecodeError as exc:
        raise VModelError(f"not valid JSON: {exc}") from exc
    if not isinstance(doc, dict):
        raise VModelError("top level must be a JSON object")
    if "format_version" not in doc:
        raise VModelError("missing key 'format_version'")
    version = doc["format_version"]
    _check_int(version, "format_version")
    if version != FORMAT_VERSION:
        raise VModelError(
            f"format_version {version} is not supported (this reader knows {FORMAT_VERSION})"
        )
    if "palette_override" in doc:
        raise VModelError(
            "palette_override has no defined encoding yet (see DATA.md); refusing to drop it"
        )
    for key in _TOP_KEYS:
        if key not in doc:
            raise VModelError(f"missing key {key!r}")
    unknown = sorted(set(doc) - set(_TOP_KEYS))
    if unknown:
        raise VModelError(f"unknown key(s) {unknown} in a format_version 1 file")
    _check_ivec3(doc["size"], "size")
    _check_ivec3(doc["origin"], "origin")
    if not isinstance(doc["voxels"], list):
        raise VModelError("voxels must be an array")
    voxels: dict[IVec3, int] = {}
    for index, entry in enumerate(doc["voxels"]):
        if not isinstance(entry, dict) or set(entry) != _VOXEL_KEYS:
            raise VModelError(f"voxels[{index}] must be an object with exactly 'p' and 'block_id'")
        _check_ivec3(entry["p"], f"voxels[{index}].p")
        p = tuple(entry["p"])
        if p in voxels:
            raise VModelError(f"voxels[{index}]: position {list(p)} appears twice")
        voxels[p] = entry["block_id"]
    return VModel(size=tuple(doc["size"]), origin=tuple(doc["origin"]), voxels=voxels)


def write(path: Path | str, model: VModel) -> None:
    Path(path).write_bytes(dumps(model).encode("utf-8"))


def read(path: Path | str) -> VModel:
    try:
        text = Path(path).read_bytes().decode("utf-8")
    except UnicodeDecodeError as exc:
        raise VModelError(f"not valid UTF-8: {exc}") from exc
    return loads(text)
