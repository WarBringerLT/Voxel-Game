"""Test helpers: a real server on a background thread and a raw-socket client.

The client side builds and parses frames with its own `struct` code instead of
importing `vxmp_server.protocol`, so a mistake in the server's codec cannot
cancel itself out in the tests.
"""

from __future__ import annotations

import asyncio
import json
import socket
import struct
import threading
import time
from pathlib import Path
from typing import NamedTuple, Optional

from vxmp_server.server import VxmpServer

REPO_ROOT = Path(__file__).resolve().parents[2]
MULTIPLAYER_DOCS = REPO_ROOT / "docs" / "multiplayer"
VECTORS = json.loads(
    (MULTIPLAYER_DOCS / "handshake_vectors.json").read_text(encoding="utf-8")
)
VECTOR_SESSION_ID = int(VECTORS["session_id"], 16)

MAX_FRAME_LEN = 262144
OP_HELLO, OP_HELLO_ACK, OP_HELLO_REJECT = 1, 2, 3
VERSION_MISMATCH, SERVER_FULL, BAD_USERNAME = 1, 2, 3
MALFORMED, FRAME_TOO_LARGE, UNEXPECTED_OPCODE = 4, 5, 6
USERNAME_TAKEN = 7

IO_TIMEOUT = 5.0


class ServerThread:
    """Runs a VxmpServer on 127.0.0.1 with an OS-assigned port."""

    def __init__(self, **server_kwargs) -> None:
        self._kwargs = server_kwargs
        self._ready = threading.Event()
        self._error: Optional[BaseException] = None
        self._thread = threading.Thread(target=self._main, daemon=True)
        self.port = 0

    def __enter__(self) -> "ServerThread":
        self._thread.start()
        if not self._ready.wait(IO_TIMEOUT):
            raise RuntimeError("server did not start")
        if self._error is not None:
            raise self._error
        return self

    def __exit__(self, *exc_info) -> None:
        self._loop.call_soon_threadsafe(self._stop.set)
        self._thread.join(IO_TIMEOUT)
        if self._thread.is_alive():
            raise RuntimeError("server did not shut down")

    def _main(self) -> None:
        asyncio.run(self._serve())

    async def _serve(self) -> None:
        self._loop = asyncio.get_running_loop()
        self._stop = asyncio.Event()
        server = VxmpServer("127.0.0.1", 0, **self._kwargs)
        try:
            await server.start()
        except BaseException as exc:
            self._error = exc
            self._ready.set()
            return
        self.port = server.port
        self._ready.set()
        await self._stop.wait()
        await server.close()


class Reply(NamedTuple):
    proto_major: int
    proto_minor: int
    opcode: int
    flags: int
    session_id: int
    seq: int
    payload: bytes


def frame(
    opcode: int,
    payload: bytes = b"",
    *,
    flags: int = 0,
    session_id: int = 0,
    seq: int = 0,
    major: int = 1,
    minor: int = 0,
    frame_len: Optional[int] = None,
) -> bytes:
    if frame_len is None:
        frame_len = 16 + len(payload)
    return (
        b"VXMP"
        + struct.pack("<HHI", major, minor, frame_len)
        + struct.pack("<HHQI", opcode, flags, session_id, seq)
        + payload
    )


def hello(username: str) -> bytes:
    raw = username.encode("ascii")
    return frame(OP_HELLO, bytes([len(raw)]) + raw)


def connect(port: int) -> socket.socket:
    sock = socket.create_connection(("127.0.0.1", port), timeout=IO_TIMEOUT)
    sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    return sock


def recv_exact(sock: socket.socket, count: int) -> bytes:
    data = b""
    while len(data) < count:
        chunk = sock.recv(count - len(data))
        if not chunk:
            raise AssertionError(f"connection closed after {len(data)}/{count} bytes")
        data += chunk
    return data


def read_reply(sock: socket.socket) -> Reply:
    magic, major, minor, frame_len = struct.unpack("<4sHHI", recv_exact(sock, 12))
    assert magic == b"VXMP", magic
    assert 16 <= frame_len <= MAX_FRAME_LEN, frame_len
    body = recv_exact(sock, frame_len)
    opcode, flags, session_id, seq = struct.unpack_from("<HHQI", body)
    return Reply(major, minor, opcode, flags, session_id, seq, body[16:])


def read_until_closed(sock: socket.socket) -> bytes:
    """Everything the server sent before closing; fails if it stays open.

    A reset counts as closed: the server may drop a peer that is not speaking
    the protocol without reading the rest of what it sent.
    """
    data = b""
    try:
        while True:
            chunk = sock.recv(65536)
            if not chunk:
                return data
            data += chunk
    except ConnectionError:
        return data
    except socket.timeout:
        raise AssertionError(f"server kept the connection open; got {data.hex()}")


def is_open(sock: socket.socket, wait: float = 0.2) -> bool:
    """True if the server neither closed nor sent anything within `wait`."""
    sock.settimeout(wait)
    try:
        data = sock.recv(1)
    except socket.timeout:
        return True
    except ConnectionError:
        return False
    finally:
        sock.settimeout(IO_TIMEOUT)
    if data:
        raise AssertionError(f"unexpected byte from server: {data.hex()}")
    return False


def join(port: int, username: str) -> "tuple[socket.socket, Reply]":
    sock = connect(port)
    sock.sendall(hello(username))
    return sock, read_reply(sock)


def join_when_slot_free(port: int, username: str) -> "tuple[socket.socket, Reply]":
    """Join, retrying while the server is still releasing a closed connection."""
    deadline = time.monotonic() + IO_TIMEOUT
    while True:
        sock = connect(port)
        sock.sendall(hello(username))
        try:
            reply = read_reply(sock)
        except (AssertionError, ConnectionError):
            reply = None
        if reply is not None and reply.opcode == OP_HELLO_ACK:
            return sock, reply
        sock.close()
        if time.monotonic() > deadline:
            raise AssertionError(f"no free slot; last reply {reply}")
        time.sleep(0.02)
