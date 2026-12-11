"""VXMP wire format: framing and the cleartext Hello handshake (WP-N01).

Byte-level contract: docs/multiplayer/PACKET_DESIGN.md. Pure functions, no I/O,
so later packages (session crypto, transfers) can layer on the same framing.
"""

from __future__ import annotations

import enum
import struct
from dataclasses import dataclass

MAGIC = b"VXMP"
PROTO_MAJOR = 1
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
