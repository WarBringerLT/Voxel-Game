"""World sync (open world): codec unit tests and a host + joiner TCP flow."""

from __future__ import annotations

import math
import struct
import time
import unittest

from vxmp_server import protocol as p

from .support import ServerThread, frame, join, read_reply, is_open


def make_info(map_len: int = 0) -> p.WorldInfo:
    return p.WorldInfo(
        seed=0x0123456789ABCDEF,
        generator_version=3,
        world_bounds=(-100, -200, 300, 400),
        spawn=(1.5, 2.0, -3.25),
        pregen_radius_cubes=8,
        map_image_len=map_len,
        map_image_hash=99,
        game_seconds=1234.5,
    )


def make_status(layout: bytes = b"\x01\x02\x03\x04", cover: int = 1) -> bytes:
    field = struct.pack("<I4B2d2HB", 1, 2, cover, 3, 5, 10.0, math.nan, 1000, 250, 1)
    return (
        struct.pack("<dI", 99.0, 1)
        + field
        + struct.pack("<II", 1, 1)
        + struct.pack("<I", len(layout))
        + layout
    )


class CodecTests(unittest.TestCase):
    def test_world_info_round_trip(self) -> None:
        info = make_info(12345)
        raw = info.encode()
        self.assertEqual(len(raw), p.WORLD_INFO_LEN)
        self.assertEqual(p.decode_world_info(raw), info)
        self.assertEqual(p.decode_world_info(raw + b"x"), info)

    def test_world_info_malformed(self) -> None:
        raw = make_info().encode()
        with self.assertRaises(p.WorldMsgError):
            p.decode_world_info(raw[:-1])
        with self.assertRaises(p.WorldMsgError):
            p.decode_world_info(make_info(p.MAX_MAP_IMAGE_BYTES + 1).encode())
        bad = p.WorldInfo(1, 1, (0, 0, 1, 1), (math.nan, 0.0, 0.0), 1, 0, 0, 0.0)
        with self.assertRaises(p.WorldMsgError):
            p.decode_world_info(bad.encode())

    def test_world_ready(self) -> None:
        raw = p.WorldReady(12, bytes([7] * 32)).encode()
        self.assertEqual(len(raw), p.WORLD_READY_LEN)
        self.assertEqual(
            p.decode_world_ready(raw), p.WorldReady(12, bytes([7] * 32))
        )
        with self.assertRaises(p.WorldMsgError):
            p.decode_world_ready(raw[:-1])
        # 32 zero bytes = no cache index yet
        none = p.WorldReady(0, bytes(32))
        self.assertEqual(p.decode_world_ready(none.encode()), none)

    def test_status_validation(self) -> None:
        body = make_status()
        self.assertEqual(p.validate_world_status(body), 99.0)
        for n in range(len(body)):
            with self.assertRaises(p.WorldMsgError, msg=n):
                p.validate_world_status(body[:n])
        with self.assertRaises(p.WorldMsgError):
            p.validate_world_status(body + b"\0")
        with self.assertRaises(p.WorldMsgError):
            p.validate_world_status(make_status(cover=9))
        huge = struct.pack("<dI", 0.0, 0xFFFFFFFF)
        with self.assertRaises(p.WorldMsgError):
            p.validate_world_status(huge)

    def test_chunk_round_trip(self) -> None:
        body = bytes(i % 251 for i in range(p.CHUNK_DATA_MAX * 2 + 17))
        frames = p.split_into_chunk_frames(p.Opcode.MAP_IMAGE_CHUNK, body, 7, 5)
        self.assertEqual(len(frames), 3)
        asm = p.ChunkAssembler(len(body))
        out = None
        for i, raw in enumerate(frames):
            fr = p.parse_frame(p.parse_prefix(raw[:12]), raw[12:])
            self.assertEqual(fr.flags, p.FLAG_CHUNK)
            self.assertEqual((fr.seq, fr.session_id), (5 + i, 7))
            out = asm.push(fr.payload)
        self.assertEqual(out, body)

    def test_empty_body_one_chunk(self) -> None:
        frames = p.split_into_chunk_frames(p.Opcode.WORLD_STATUS, b"", 1, 1)
        self.assertEqual(len(frames), 1)
        asm = p.ChunkAssembler(10)
        self.assertEqual(asm.push(frames[0][28:]), b"")

    def test_assembler_rejects(self) -> None:
        def chunk(off: int, total: int, data: bytes = b"") -> bytes:
            return struct.pack("<II", off, total) + data

        asm = p.ChunkAssembler(100)
        for bad in (b"\0\0", chunk(0, 101, b"x"), chunk(5, 10, b"x")):
            with self.assertRaises(p.WorldMsgError):
                asm.push(bad)
        self.assertIsNone(asm.push(chunk(0, 10, b"abc")))
        with self.assertRaises(p.WorldMsgError):
            asm.push(chunk(4, 10, b"x"))  # out of order
        self.assertIsNone(asm.push(chunk(0, 4, b"abc")))
        with self.assertRaises(p.WorldMsgError):
            asm.push(chunk(3, 4, b"xy"))  # exceeds total
        self.assertIsNone(asm.push(chunk(0, 6, b"abc")))
        with self.assertRaises(p.WorldMsgError):
            asm.push(chunk(3, 7, b"d"))  # total changed
        with self.assertRaises(p.WorldMsgError):
            asm.push(chunk(0, 5))  # empty chunk, non-empty total


def send_chunked(sock, opcode: int, body: bytes, session_id: int) -> None:
    for raw in p.split_into_chunk_frames(opcode, body, session_id, 2):
        sock.sendall(raw)


def read_chunked(sock, opcode: int, cap: int) -> bytes:
    asm = p.ChunkAssembler(cap)
    while True:
        reply = read_reply(sock)
        assert reply.opcode == opcode, reply
        assert reply.flags == p.FLAG_CHUNK
        body = asm.push(reply.payload)
        if body is not None:
            return body


class WorldSyncTcpTests(unittest.TestCase):
    def test_host_then_joiner_flow(self) -> None:
        image = bytes(range(256)) * 1200  # 307200 bytes: three chunks
        info = make_info(len(image))
        status = make_status()
        with ServerThread() as server:
            host, ack = join(server.port, "HostFarmer")
            sid = ack.session_id
            host.sendall(frame(p.Opcode.WORLD_INFO, info.encode(), session_id=sid, seq=2))
            send_chunked(host, p.Opcode.MAP_IMAGE_CHUNK, image, sid)
            send_chunked(host, p.Opcode.WORLD_STATUS, status, sid)

            joiner = None
            deadline = time.monotonic() + 5
            while joiner is None:
                sock, ack2 = join(server.port, "Joiner01")
                first = read_reply(sock)
                if first.opcode == p.Opcode.WORLD_INFO:
                    joiner = (sock, ack2, first)
                else:
                    sock.close()
                    self.assertLess(time.monotonic(), deadline)
                    time.sleep(0.05)
            sock, ack2, first = joiner
            self.assertEqual(p.decode_world_info(first.payload), info)
            sid2 = ack2.session_id

            # Wait for the server to finish storing the host uploads.
            time.sleep(0.3)
            sock.sendall(frame(p.Opcode.MAP_IMAGE_REQUEST, session_id=sid2, seq=2))
            self.assertEqual(
                read_chunked(sock, p.Opcode.MAP_IMAGE_CHUNK, p.MAX_MAP_IMAGE_BYTES),
                image,
            )
            # Status before WorldReady is not served; after it, it is.
            sock.sendall(frame(p.Opcode.WORLD_STATUS_REQUEST, session_id=sid2, seq=3))
            self.assertTrue(is_open(sock))
            sock.sendall(
                frame(p.Opcode.WORLD_READY, p.WorldReady(8, bytes(32)).encode(), session_id=sid2, seq=4)
            )
            sock.sendall(frame(p.Opcode.WORLD_STATUS_REQUEST, session_id=sid2, seq=5))
            self.assertEqual(
                read_chunked(sock, p.Opcode.WORLD_STATUS, p.MAX_WORLD_STATUS_BYTES),
                status,
            )
            sock.close()
            host.close()

    def test_second_world_info_disconnects(self) -> None:
        with ServerThread() as server:
            host, ack = join(server.port, "HostFarmer")
            host.sendall(frame(p.Opcode.WORLD_INFO, make_info().encode(), session_id=ack.session_id, seq=2))
            time.sleep(0.2)
            other, ack2 = join(server.port, "Other0001")
            read_reply(other)  # WorldInfo
            other.sendall(
                frame(p.Opcode.WORLD_INFO, make_info().encode(), session_id=ack2.session_id, seq=2)
            )
            self.assertFalse(is_open(other, wait=1.0))


if __name__ == "__main__":
    unittest.main()
