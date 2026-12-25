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
