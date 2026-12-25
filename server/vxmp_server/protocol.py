"""VXMP wire format: framing and the cleartext Hello handshake (WP-N01).

Byte-level contract: docs/multiplayer/PACKET_DESIGN.md. Pure functions, no I/O,
so later packages (session crypto, transfers) can layer on the same framing.
"""

from __future__ import annotations

import enum
import math
import struct
from dataclasses import dataclass

MAGIC = b"VXMP"
# Proto 2.0: WorldReady carries the BLAKE3 world root hash and the chunk-sync
# opcodes 0x0066-0x0069 join the world sync block. MAJOR bump: mixed-version
# peers can never connect.
PROTO_MAJOR = 2
PROTO_MINOR = 0

DEFAULT_PORT = 43933
MAX_PLAYERS = 4

# magic, proto_major, proto_minor, frame_len
_PREFIX = struct.Struct("<4sHHI")
# opcode, flags, session_id, seq
_HEADER = struct.Struct("<HHQI")
PREFIX_LEN = _PREFIX.size
HEADER_LEN = _HEADER.size
assert PREFIX_LEN == 12 and HEADER_LEN == 16

# Bounds on the frame_len field itself (bytes following it), both inclusive.
MIN_FRAME_LEN = HEADER_LEN
MAX_FRAME_LEN = 256 * 1024

FLAG_ZSTD = 0x0001
FLAG_LZ4 = 0x0002
FLAG_ENCRYPTED = 0x0004
FLAG_CHUNK = 0x0008
_KNOWN_FLAGS = FLAG_ZSTD | FLAG_LZ4 | FLAG_ENCRYPTED | FLAG_CHUNK

USERNAME_MIN_LEN = 4
USERNAME_MAX_LEN = 16
_USERNAME_BYTES = frozenset(
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"
)


class Opcode(enum.IntEnum):
    HELLO = 0x0001
    HELLO_ACK = 0x0002
    HELLO_REJECT = 0x0003
    # World sync (open world); see PACKET_DESIGN.md "World sync (open world)".
    WORLD_INFO = 0x0060
    WORLD_READY = 0x0061
    MAP_IMAGE_REQUEST = 0x0062
    MAP_IMAGE_CHUNK = 0x0063
    WORLD_STATUS_REQUEST = 0x0064
    WORLD_STATUS = 0x0065
    # Chunk sync (seed-keyed multiplayer cache, proto 2.0). The plan drafted
    # these at 0x0064-0x0067, but 0x0064/0x0065 are taken by
    # WORLD_STATUS_REQUEST/WORLD_STATUS, so the block starts at 0x0066.
    CHUNK_TABLE = 0x0066
    CHUNK_REQUEST = 0x0067
    CHUNK_DATA = 0x0068
    SYNC_STATUS = 0x0069


class RejectReason(enum.IntEnum):
    """HelloReject payload codes."""

    VERSION_MISMATCH = 1
    SERVER_FULL = 2
    BAD_USERNAME = 3
    MALFORMED = 4
    FRAME_TOO_LARGE = 5
    UNEXPECTED_OPCODE = 6
    USERNAME_TAKEN = 7


class BadMagic(Exception):
    """The peer is not speaking VXMP; it gets no reply."""


class ProtocolError(Exception):
    """A VXMP peer broke the contract; `reason` is what HelloReject reports."""

    def __init__(self, reason: RejectReason, detail: str) -> None:
        super().__init__(f"{reason.name}: {detail}")
        self.reason = reason
        self.detail = detail


@dataclass(frozen=True)
class Prefix:
    proto_major: int
    proto_minor: int
    frame_len: int


@dataclass(frozen=True)
class Frame:
    opcode: int
    payload: bytes = b""
    flags: int = 0
    session_id: int = 0
    seq: int = 0
    proto_major: int = PROTO_MAJOR
    proto_minor: int = PROTO_MINOR

    def encode(self) -> bytes:
        frame_len = HEADER_LEN + len(self.payload)
        if frame_len > MAX_FRAME_LEN:
            raise ValueError(f"frame_len {frame_len} exceeds {MAX_FRAME_LEN}")
        return (
            _PREFIX.pack(MAGIC, self.proto_major, self.proto_minor, frame_len)
            + _HEADER.pack(self.opcode, self.flags, self.session_id, self.seq)
            + self.payload
        )


def parse_prefix(data: bytes) -> Prefix:
    """Validate the first 12 bytes of a frame before any of its body is read."""
    magic, major, minor, frame_len = _PREFIX.unpack(data)
    if magic != MAGIC:
        raise BadMagic(f"bad magic {magic!r}")
    # Checked before frame_len: another major may lay out the rest differently.
    if major != PROTO_MAJOR:
        raise ProtocolError(
            RejectReason.VERSION_MISMATCH,
            f"peer speaks proto {major}.{minor}, server speaks "
            f"{PROTO_MAJOR}.{PROTO_MINOR}",
        )
    if frame_len < MIN_FRAME_LEN:
        raise ProtocolError(
            RejectReason.MALFORMED, f"frame_len {frame_len} < {MIN_FRAME_LEN}"
        )
    if frame_len > MAX_FRAME_LEN:
        raise ProtocolError(
            RejectReason.FRAME_TOO_LARGE, f"frame_len {frame_len} > {MAX_FRAME_LEN}"
        )
    return Prefix(major, minor, frame_len)


def parse_frame(prefix: Prefix, body: bytes) -> Frame:
    """Parse the `frame_len` bytes that follow a validated prefix."""
    if len(body) != prefix.frame_len:
        raise ValueError("body length does not match frame_len")
    opcode, flags, session_id, seq = _HEADER.unpack_from(body)
    if flags & ~_KNOWN_FLAGS:
        raise ProtocolError(
            RejectReason.MALFORMED, f"reserved flag bits set: {flags:#06x}"
        )
    if flags & FLAG_ZSTD and flags & FLAG_LZ4:
        raise ProtocolError(RejectReason.MALFORMED, "both ZSTD and LZ4 flags set")
    return Frame(
        opcode=opcode,
        payload=body[HEADER_LEN:],
        flags=flags,
        session_id=session_id,
        seq=seq,
        proto_major=prefix.proto_major,
        proto_minor=prefix.proto_minor,
    )


def is_valid_username(raw: bytes) -> bool:
    """4-16 bytes of ASCII [A-Za-z0-9], checked per byte.

    Deliberately not a str regex: `$` would accept a trailing newline and
    `str.isalnum` accepts non-ASCII letters and digits.
    """
    return USERNAME_MIN_LEN <= len(raw) <= USERNAME_MAX_LEN and all(
        byte in _USERNAME_BYTES for byte in raw
    )


def decode_hello(frame: Frame) -> str:
    """Validate a connection's first frame as a Hello and return the username."""
    if frame.opcode != Opcode.HELLO:
        raise ProtocolError(
            RejectReason.UNEXPECTED_OPCODE,
            f"expected Hello, got opcode {frame.opcode:#06x}",
        )
    if frame.flags or frame.session_id or frame.seq:
        raise ProtocolError(
            RejectReason.MALFORMED, "Hello must have flags, session_id and seq of 0"
        )
    payload = frame.payload
    if not payload:
        raise ProtocolError(RejectReason.MALFORMED, "empty Hello payload")
    username_len = payload[0]
    end = 1 + username_len
    if len(payload) < end:
        raise ProtocolError(RejectReason.MALFORMED, "Hello payload truncated")
    # Later minors extend payloads by appending, so only a newer peer may send
    # bytes this version does not know.
    if len(payload) > end and frame.proto_minor <= PROTO_MINOR:
        raise ProtocolError(RejectReason.MALFORMED, "trailing bytes after username")
    raw = payload[1:end]
    if not is_valid_username(raw):
        raise ProtocolError(RejectReason.BAD_USERNAME, f"invalid username {raw!r}")
    return raw.decode("ascii")


def encode_hello_ack(peer_id: int, session_id: int) -> bytes:
    """HelloAck assigns the session: it is the first server frame with seq 1."""
    return Frame(
        Opcode.HELLO_ACK, bytes([peer_id]), session_id=session_id, seq=1
    ).encode()


def encode_hello_reject(reason: RejectReason) -> bytes:
    return Frame(Opcode.HELLO_REJECT, struct.pack("<H", reason)).encode()


# --- World sync (open world) -------------------------------------------------

FIELD_STATUS_LEN = 29
_FIELD_STATUS = struct.Struct("<I4B2d2HB")
assert _FIELD_STATUS.size == FIELD_STATUS_LEN

WORLD_INFO_LEN = 64
WORLD_READY_LEN = 36
CHUNK_HEADER_LEN = 8
CHUNK_DATA_MAX = 128 * 1024
MAX_MAP_IMAGE_BYTES = 16 * 1024 * 1024
MAX_WORLD_STATUS_BYTES = 48 * 1024 * 1024
MAX_LAYOUT_BYTES = 16 * 1024 * 1024
MAX_FIELDS = 1_000_000

# Chunk sync (proto 2.0); caps mirror engine/crates/voxel-net/src/world.rs.
MAX_CHUNK_TABLE_ENTRIES = 1_000_000
CHUNK_TABLE_FORMAT_VERSION = 1
MAX_MAP_LEVEL_LEN = 64
SYNC_STATUS_MAX_PHASE = 5
# One ChunkTable row: x i32 + z i32 + hash[32] + flags u8 (mp_cache::TABLE_ENTRY_LEN)
CHUNK_TABLE_ENTRY_LEN = 41
# Largest ChunkTable header: format_version u16 + seed u64 + map_level (1..=64)
# + generator_version u32 + fields_overlay_hash[32] + map_image_hash u64 + count u32
CHUNK_TABLE_HEADER_MAX = 2 + 8 + 1 + MAX_MAP_LEVEL_LEN + 4 + 32 + 8 + 4
MAX_CHUNK_TABLE_BYTES = (
    CHUNK_TABLE_HEADER_MAX + MAX_CHUNK_TABLE_ENTRIES * CHUNK_TABLE_ENTRY_LEN
)
MAX_CHUNK_BLOB_BYTES = 64 * 1024 * 1024
CHUNK_DATA_HEADER_LEN = CHUNK_TABLE_ENTRY_LEN
MAX_CHUNK_DATA_BYTES = CHUNK_DATA_HEADER_LEN + MAX_CHUNK_BLOB_BYTES
MAX_CHUNK_REQUEST_KEYS = 4_096
SYNC_STATUS_LEN = 17

# seed, generator_version, bounds x4, spawn x3, pregen, map_len, map_hash, game_seconds
_WORLD_INFO = struct.Struct("<QI4i3fIIQd")
# generated_radius_cubes, root_hash (BLAKE3 world root; 32 zero bytes = none)
_WORLD_READY = struct.Struct("<I32s")
_CHUNK_HEADER = struct.Struct("<II")
assert _WORLD_INFO.size == WORLD_INFO_LEN and _WORLD_READY.size == WORLD_READY_LEN


class WorldMsgError(Exception):
    """A world-sync message body or chunk broke the contract."""


@dataclass(frozen=True)
class WorldInfo:
    seed: int
    generator_version: int
    world_bounds: tuple
    spawn: tuple
    pregen_radius_cubes: int
    map_image_len: int
    map_image_hash: int
    game_seconds: float

    def encode(self) -> bytes:
        return _WORLD_INFO.pack(
            self.seed,
            self.generator_version,
            *self.world_bounds,
            *self.spawn,
            self.pregen_radius_cubes,
            self.map_image_len,
            self.map_image_hash,
            self.game_seconds,
        )


def decode_world_info(body: bytes) -> WorldInfo:
    """Longer bodies (newer proto minor) are accepted; extra bytes are ignored."""
    if len(body) < WORLD_INFO_LEN:
        raise WorldMsgError("WorldInfo truncated")
    v = _WORLD_INFO.unpack_from(body)
    info = WorldInfo(v[0], v[1], tuple(v[2:6]), tuple(v[6:9]), v[9], v[10], v[11], v[12])
    if info.map_image_len > MAX_MAP_IMAGE_BYTES:
        raise WorldMsgError("map_image_len exceeds the cap")
    if not all(math.isfinite(x) for x in info.spawn):
        raise WorldMsgError("spawn is not finite")
    return info


@dataclass(frozen=True)
class WorldReady:
    generated_radius_cubes: int
    # BLAKE3 world root hash of the local table.v1 index; 32 zero bytes = none.
    root_hash: bytes

    def encode(self) -> bytes:
        return _WORLD_READY.pack(self.generated_radius_cubes, self.root_hash)


def decode_world_ready(body: bytes) -> WorldReady:
    if len(body) < WORLD_READY_LEN:
        raise WorldMsgError("WorldReady truncated")
    return WorldReady(*_WORLD_READY.unpack_from(body))


def split_into_chunk_frames(
    opcode: int, body: bytes, session_id: int, first_seq: int
) -> list:
    """Encoded FLAG_CHUNK frames for `body`; an empty body is one empty chunk."""
    total = len(body)
    frames = []
    offset = 0
    seq = first_seq
    while True:
        end = min(offset + CHUNK_DATA_MAX, total)
        payload = _CHUNK_HEADER.pack(offset, total) + body[offset:end]
        frames.append(
            Frame(
                opcode, payload, flags=FLAG_CHUNK, session_id=session_id,
                seq=seq & 0xFFFFFFFF,
            ).encode()
        )
        seq += 1
        offset = end
        if offset >= total:
            return frames


class ChunkAssembler:
    """Collects in-order chunks of one transfer; memory is bounded by `max_total`."""

    def __init__(self, max_total: int) -> None:
        self.max_total = max_total
        self.reset()

    def reset(self) -> None:
        self._total = None
        self._buf = bytearray()

    def push(self, payload: bytes):
        """Return the full body when the last chunk arrives, else None. Resets on error."""
        try:
            return self._push(payload)
        except WorldMsgError:
            self.reset()
            raise

    def _push(self, payload: bytes):
        if len(payload) < CHUNK_HEADER_LEN:
            raise WorldMsgError("chunk truncated")
        offset, total = _CHUNK_HEADER.unpack_from(payload)
        data = payload[CHUNK_HEADER_LEN:]
        if total > self.max_total:
            raise WorldMsgError(f"chunk total {total} exceeds cap {self.max_total}")
        if offset == 0:
            self.reset()
            self._total = total
        elif self._total != total:
            raise WorldMsgError("total changed or no transfer started")
        elif offset != len(self._buf):
            raise WorldMsgError("chunk out of order")
        if len(data) > CHUNK_DATA_MAX:
            raise WorldMsgError("chunk data too large")
        if len(self._buf) + len(data) > total:
            raise WorldMsgError("chunk data exceeds total")
        if not data and total:
            raise WorldMsgError("empty chunk")
        self._buf += data
        if len(self._buf) == total:
            body = bytes(self._buf)
            self.reset()
            return body
        return None


def validate_world_status(body: bytes) -> float:
    """Structurally validate a WorldStatus body (same rules as the Rust decoder).

    Returns game_seconds. The server only stores and relays the blob.
    """
    n = len(body)
    if n < 12:
        raise WorldMsgError("WorldStatus truncated")
    game_seconds, count = struct.unpack_from("<dI", body)
    pos = 12
    if count > MAX_FIELDS or count * FIELD_STATUS_LEN > n - pos:
        raise WorldMsgError("field count exceeds the body")
    for _ in range(count):
        fid, _crop, cover, _st, _tot, _sown, _ripe, seeded, fert, _own = (
            _FIELD_STATUS.unpack_from(body, pos)
        )
        if fid == 0 or cover > 7 or seeded > 1000 or fert > 1000:
            raise WorldMsgError("invalid field value")
        pos += FIELD_STATUS_LEN
    if n - pos < 4:
        raise WorldMsgError("WorldStatus truncated")
    (m,) = struct.unpack_from("<I", body, pos)
    pos += 4
    if m > MAX_FIELDS or m * 4 > n - pos:
        raise WorldMsgError("layout_fields count exceeds the body")
    pos += m * 4
    if n - pos < 4:
        raise WorldMsgError("WorldStatus truncated")
    (blob,) = struct.unpack_from("<I", body, pos)
    pos += 4
    if blob > MAX_LAYOUT_BYTES or blob != n - pos:
        raise WorldMsgError("layout length does not match the body")
    return game_seconds


# --- Chunk sync (seed-keyed multiplayer cache, proto 2.0) --------------------
# Layouts mirror engine/crates/voxel-net/src/world.rs; see PACKET_DESIGN.md
# "World sync (open world)". Decoders are bounds-checked before any allocation.

# ChunkTable row / ChunkData header: x i32, z i32, hash[32], flags u8.
_CHUNK_TABLE_ENTRY = struct.Struct("<ii32sB")
# phase u8, chunks_done u32, chunks_total u32, last_key (i32, i32).
_SYNC_STATUS = struct.Struct("<BIIii")
assert _CHUNK_TABLE_ENTRY.size == CHUNK_TABLE_ENTRY_LEN
assert _SYNC_STATUS.size == SYNC_STATUS_LEN


@dataclass(frozen=True)
class ChunkTableEntry:
    x: int
    z: int
    hash: bytes
    flags: int


@dataclass(frozen=True)
class ChunkTable:
    format_version: int
    seed: int
    map_level: str
    generator_version: int
    # BLAKE3-32 of the canonical fields overlay; 32 zero bytes = none yet.
    fields_overlay_hash: bytes
    # FNV-1a of the map image; 0 = none.
    map_image_hash: int
    # ChunkTableEntry rows in strictly ascending (x, z) order.
    entries: tuple


@dataclass(frozen=True)
class ChunkRequest:
    # (x, z) keys; duplicates allowed, the host answers each unique key once.
    keys: tuple


@dataclass(frozen=True)
class ChunkData:
    x: int
    z: int
    hash: bytes
    flags: int
    blob: bytes


@dataclass(frozen=True)
class SyncStatus:
    # 0 idle, 1 table, 2 request, 3 transfer, 4 complete, 5 failed.
    phase: int
    chunks_done: int
    chunks_total: int
    last_key: tuple


def encode_chunk_table(table: ChunkTable) -> bytes:
    """Body of `ChunkTable` (0x0066) before chunking; validates like the decoder."""
    if table.format_version != CHUNK_TABLE_FORMAT_VERSION:
        raise WorldMsgError("unsupported chunk table format version")
    map_level = table.map_level.encode("utf-8")
    if not map_level or len(map_level) > MAX_MAP_LEVEL_LEN:
        raise WorldMsgError("map_level length out of range")
    entries = tuple(table.entries)
    if len(entries) > MAX_CHUNK_TABLE_ENTRIES:
        raise WorldMsgError("chunk table entry count exceeds the cap")
    for a, b in zip(entries, entries[1:]):
        if (a.x, a.z) >= (b.x, b.z):
            raise WorldMsgError("chunk table entries not in canonical key order")
    out = struct.pack("<HQ", table.format_version, table.seed)
    out += bytes([len(map_level)]) + map_level
    out += struct.pack("<I", table.generator_version)
    out += table.fields_overlay_hash
    out += struct.pack("<Q", table.map_image_hash)
    out += struct.pack("<I", len(entries))
    for e in entries:
        out += _CHUNK_TABLE_ENTRY.pack(e.x, e.z, e.hash, e.flags)
    return out


def decode_chunk_table(body: bytes) -> ChunkTable:
    """Decode a reassembled `ChunkTable`; entry count checked against the cap
    and the bytes available before anything is allocated. Trailing bytes reject."""
    n = len(body)
    pos = 0

    def take(count: int) -> bytes:
        nonlocal pos
        if pos + count > n:
            raise WorldMsgError("ChunkTable truncated")
        out = body[pos:pos + count]
        pos += count
        return out

    (format_version,) = struct.unpack_from("<H", take(2))
    if format_version != CHUNK_TABLE_FORMAT_VERSION:
        raise WorldMsgError("unsupported chunk table format version")
    (seed,) = struct.unpack_from("<Q", take(8))
    map_len = take(1)[0]
    if map_len == 0 or map_len > MAX_MAP_LEVEL_LEN:
        raise WorldMsgError("map_level length out of range")
    try:
        map_level = take(map_len).decode("utf-8")
    except UnicodeDecodeError:
        raise WorldMsgError("map_level not utf8") from None
    (generator_version,) = struct.unpack_from("<I", take(4))
    fields_overlay_hash = take(32)
    (map_image_hash,) = struct.unpack_from("<Q", take(8))
    (count,) = struct.unpack_from("<I", take(4))
    if count > MAX_CHUNK_TABLE_ENTRIES or count * CHUNK_TABLE_ENTRY_LEN > n - pos:
        raise WorldMsgError("chunk table entry count exceeds the body")
    entries = []
    prev = None
    for _ in range(count):
        x, z, h, flags = _CHUNK_TABLE_ENTRY.unpack(take(CHUNK_TABLE_ENTRY_LEN))
        if prev is not None and prev >= (x, z):
            raise WorldMsgError("chunk table entries not in canonical key order")
        prev = (x, z)
        entries.append(ChunkTableEntry(x, z, h, flags))
    if pos != n:
        raise WorldMsgError(f"{n - pos} trailing bytes after the ChunkTable body")
    return ChunkTable(
        format_version, seed, map_level, generator_version,
        fields_overlay_hash, map_image_hash, tuple(entries),
    )


def encode_chunk_request(req: ChunkRequest) -> bytes:
    """Body of `ChunkRequest` (0x0067), unchunked."""
    keys = tuple(req.keys)
    if len(keys) > MAX_CHUNK_REQUEST_KEYS:
        raise WorldMsgError("chunk request count exceeds the cap")
    out = struct.pack("<I", len(keys))
    for x, z in keys:
        out += struct.pack("<ii", x, z)
    return out


def decode_chunk_request(body: bytes) -> ChunkRequest:
    n = len(body)
    if n < 4:
        raise WorldMsgError("ChunkRequest truncated")
    (count,) = struct.unpack_from("<I", body)
    if count > MAX_CHUNK_REQUEST_KEYS or count * 8 > n - 4:
        raise WorldMsgError("chunk request count exceeds the body")
    if n != 4 + count * 8:
        raise WorldMsgError(
            f"{n - 4 - count * 8} trailing bytes after the ChunkRequest body"
        )
    return ChunkRequest(tuple(struct.iter_unpack("<ii", body[4:])))


def encode_chunk_data(data: ChunkData) -> bytes:
    """Body of `ChunkData` (0x0068) before chunking: entry header + blob."""
    if len(data.blob) > MAX_CHUNK_BLOB_BYTES:
        raise WorldMsgError("chunk blob exceeds the cap")
    return _CHUNK_TABLE_ENTRY.pack(data.x, data.z, data.hash, data.flags) + data.blob


def decode_chunk_data(body: bytes) -> ChunkData:
    if len(body) < CHUNK_DATA_HEADER_LEN:
        raise WorldMsgError("ChunkData truncated")
    if len(body) > MAX_CHUNK_DATA_BYTES:
        raise WorldMsgError("chunk blob exceeds the cap")
    x, z, h, flags = _CHUNK_TABLE_ENTRY.unpack_from(body)
    return ChunkData(x, z, h, flags, body[CHUNK_DATA_HEADER_LEN:])


def encode_sync_status(status: SyncStatus) -> bytes:
    """Body of `SyncStatus` (0x0069); fixed length, never chunked."""
    return _SYNC_STATUS.pack(
        status.phase, status.chunks_done, status.chunks_total, *status.last_key
    )


def decode_sync_status(body: bytes) -> SyncStatus:
    if len(body) != SYNC_STATUS_LEN:
        raise WorldMsgError(f"SyncStatus must be {SYNC_STATUS_LEN} bytes")
    phase, chunks_done, chunks_total, last_x, last_z = _SYNC_STATUS.unpack(body)
    if phase > SYNC_STATUS_MAX_PHASE:
        raise WorldMsgError("sync status phase out of range")
    return SyncStatus(phase, chunks_done, chunks_total, (last_x, last_z))
