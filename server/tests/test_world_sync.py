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


def make_entry(x: int, z: int, fill: int = 0xAA) -> p.ChunkTableEntry:
    return p.ChunkTableEntry(x, z, bytes([fill]) * 32, 0)


def make_table(entries=None) -> p.ChunkTable:
    if entries is None:
        entries = (make_entry(1, 2), make_entry(3, 4, 0xBB))
    return p.ChunkTable(
        format_version=1,
        seed=0xDEADBEEFCAFEBABE,
        map_level="world",
        generator_version=3,
        fields_overlay_hash=bytes(32),
        map_image_hash=7,
        entries=tuple(entries),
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

    def test_chunk_table_round_trip(self) -> None:
        table = make_table()
        raw = p.encode_chunk_table(table)
        self.assertEqual(p.decode_chunk_table(raw), table)
        for n in range(len(raw)):
            with self.assertRaises(p.WorldMsgError, msg=n):
                p.decode_chunk_table(raw[:n])
        with self.assertRaises(p.WorldMsgError):
            p.decode_chunk_table(raw + b"\0")
        # An empty table (no entries) is valid.
        empty = make_table(entries=())
        self.assertEqual(p.decode_chunk_table(p.encode_chunk_table(empty)), empty)

    def test_chunk_table_rejects(self) -> None:
        def body(map_level: bytes, entries: bytes = b"", count: int = None) -> bytes:
            n = len(entries) // p.CHUNK_TABLE_ENTRY_LEN if count is None else count
            return (
                struct.pack("<HQ", 1, 5)
                + bytes([len(map_level)]) + map_level
                + struct.pack("<I32sQI", 3, b"\0" * 32, 9, n)
                + entries
            )

        with self.assertRaises(p.WorldMsgError):
            p.decode_chunk_table(body(b""))  # empty map_level
        with self.assertRaises(p.WorldMsgError):
            p.decode_chunk_table(body(b"x" * (p.MAX_MAP_LEVEL_LEN + 1)))
        with self.assertRaises(p.WorldMsgError):
            p.decode_chunk_table(body(b"\xff\xfe"))  # not utf8
        raw = bytearray(p.encode_chunk_table(make_table()))
        raw[0] = 2  # unsupported format version
        with self.assertRaises(p.WorldMsgError):
            p.decode_chunk_table(bytes(raw))
        one = struct.pack("<ii32sB", 1, 2, b"\0" * 32, 0)
        with self.assertRaises(p.WorldMsgError):
            p.decode_chunk_table(body(b"lvl", one + one))  # duplicate keys
        unsorted = struct.pack("<ii32sB", 2, 2, b"\0" * 32, 0) + one
        with self.assertRaises(p.WorldMsgError):
            p.decode_chunk_table(body(b"lvl", unsorted + one))  # descending
        # entry_count above the cap, and above the bytes available.
        for count in (p.MAX_CHUNK_TABLE_ENTRIES + 1, 0xFFFFFFFF):
            with self.assertRaises(p.WorldMsgError):
                p.decode_chunk_table(body(b"lvl", count=count))
        with self.assertRaises(p.WorldMsgError):
            p.decode_chunk_table(body(b"lvl", one, count=2))

    def test_chunk_request(self) -> None:
        req = p.ChunkRequest(((1, 2), (3, 4), (1, 2)))  # duplicates allowed
        raw = p.encode_chunk_request(req)
        self.assertEqual(p.decode_chunk_request(raw), req)
        self.assertEqual(p.decode_chunk_request(struct.pack("<I", 0)).keys, ())
        for n in range(len(raw)):
            with self.assertRaises(p.WorldMsgError, msg=n):
                p.decode_chunk_request(raw[:n])
        with self.assertRaises(p.WorldMsgError):
            p.decode_chunk_request(raw + b"\0")  # trailing bytes
        with self.assertRaises(p.WorldMsgError):
            p.decode_chunk_request(struct.pack("<I", p.MAX_CHUNK_REQUEST_KEYS + 1))
        with self.assertRaises(p.WorldMsgError):
            p.decode_chunk_request(struct.pack("<III", 2, 0, 0))  # count lies

    def test_chunk_data(self) -> None:
        blob = bytes(range(256)) * 3
        data = p.ChunkData(7, -9, b"\xcc" * 32, 0, blob)
        raw = p.encode_chunk_data(data)
        self.assertEqual(len(raw), p.CHUNK_DATA_HEADER_LEN + len(blob))
        self.assertEqual(p.decode_chunk_data(raw), data)
        empty = p.ChunkData(0, 0, bytes(32), 0, b"")
        self.assertEqual(p.decode_chunk_data(p.encode_chunk_data(empty)), empty)
        for n in range(p.CHUNK_DATA_HEADER_LEN):
            with self.assertRaises(p.WorldMsgError, msg=n):
                p.decode_chunk_data(raw[:n])
        with self.assertRaises(p.WorldMsgError):
            p.decode_chunk_data(b"\0" * (p.MAX_CHUNK_DATA_BYTES + 1))

    def test_sync_status(self) -> None:
        s = p.SyncStatus(3, 5, 10, (1, -2))
        raw = p.encode_sync_status(s)
        self.assertEqual(len(raw), p.SYNC_STATUS_LEN)
        self.assertEqual(p.decode_sync_status(raw), s)
        for n in range(len(raw)):
            with self.assertRaises(p.WorldMsgError, msg=n):
                p.decode_sync_status(raw[:n])
        with self.assertRaises(p.WorldMsgError):
            p.decode_sync_status(raw + b"\0")  # fixed length, never padded
        with self.assertRaises(p.WorldMsgError):
            p.decode_sync_status(
                p.encode_sync_status(p.SyncStatus(p.SYNC_STATUS_MAX_PHASE + 1, 0, 0, (0, 0)))
            )
        extreme = p.SyncStatus(
            p.SYNC_STATUS_MAX_PHASE, 0xFFFFFFFF, 0xFFFFFFFF, (-2**31, 2**31 - 1)
        )
        self.assertEqual(p.decode_sync_status(p.encode_sync_status(extreme)), extreme)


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

    def test_chunk_table_served_after_world_ready(self) -> None:
        table = make_table(entries=(make_entry(-5, 3), make_entry(0, 0), make_entry(2, 9, 0xCC)))
        table_body = p.encode_chunk_table(table)
        with ServerThread() as server:
            host, ack = join(server.port, "HostFarmer")
            sid = ack.session_id
            host.sendall(frame(p.Opcode.WORLD_INFO, make_info().encode(), session_id=sid, seq=2))
            send_chunked(host, p.Opcode.CHUNK_TABLE, table_body, sid)
            time.sleep(0.3)  # let the server store the table
            sock, ack2 = join(server.port, "Joiner01")
            first = read_reply(sock)
            self.assertEqual(first.opcode, p.Opcode.WORLD_INFO)
            sid2 = ack2.session_id
            sock.sendall(
                frame(p.Opcode.WORLD_READY, p.WorldReady(8, bytes(32)).encode(), session_id=sid2, seq=2)
            )
            got = read_chunked(sock, p.Opcode.CHUNK_TABLE, p.MAX_CHUNK_TABLE_BYTES)
            self.assertEqual(got, table_body)
            self.assertEqual(p.decode_chunk_table(got), table)
            self.assertTrue(is_open(sock))
            sock.close()
            host.close()

    def test_chunk_request_served(self) -> None:
        key = (5, 7)
        blob = bytes(range(256)) * 4
        entry = p.ChunkData(key[0], key[1], b"\xab" * 32, 0, blob)
        body = p.encode_chunk_data(entry)
        with ServerThread() as server:
            host, ack = join(server.port, "HostFarmer")
            sid = ack.session_id
            host.sendall(frame(p.Opcode.WORLD_INFO, make_info().encode(), session_id=sid, seq=2))
            send_chunked(host, p.Opcode.CHUNK_DATA, body, sid)
            time.sleep(0.3)  # let the server store the blob
            sock, ack2 = join(server.port, "Joiner01")
            first = read_reply(sock)
            self.assertEqual(first.opcode, p.Opcode.WORLD_INFO)
            sid2 = ack2.session_id
            # Duplicate and unknown keys: exactly one ChunkData, then silence.
            req = p.ChunkRequest((key, (999, 999), key))
            sock.sendall(
                frame(p.Opcode.CHUNK_REQUEST, p.encode_chunk_request(req), session_id=sid2, seq=2)
            )
            got = read_chunked(sock, p.Opcode.CHUNK_DATA, p.MAX_CHUNK_DATA_BYTES)
            self.assertEqual(got, body)
            decoded = p.decode_chunk_data(got)
            self.assertEqual((decoded.x, decoded.z), key)
            self.assertEqual(decoded.blob, blob)
            self.assertTrue(is_open(sock))  # connection stays alive
            sock.close()
            host.close()

    def test_sync_status_accepted_from_host_and_guest(self) -> None:
        with ServerThread() as server:
            host, ack = join(server.port, "HostFarmer")
            sid = ack.session_id
            host.sendall(frame(p.Opcode.WORLD_INFO, make_info().encode(), session_id=sid, seq=2))
            host.sendall(
                frame(
                    p.Opcode.SYNC_STATUS,
                    p.encode_sync_status(p.SyncStatus(1, 0, 3, (0, 0))),
                    session_id=sid,
                    seq=3,
                )
            )
            self.assertTrue(is_open(host))
            sock, ack2 = join(server.port, "Joiner01")
            first = read_reply(sock)
            self.assertEqual(first.opcode, p.Opcode.WORLD_INFO)
            sock.sendall(
                frame(
                    p.Opcode.SYNC_STATUS,
                    p.encode_sync_status(p.SyncStatus(4, 3, 3, (2, 2))),
                    session_id=ack2.session_id,
                    seq=2,
                )
            )
            self.assertTrue(is_open(sock))
            sock.close()
            host.close()

    def test_oversized_chunk_table_disconnects(self) -> None:
        with ServerThread() as server:
            host, ack = join(server.port, "HostFarmer")
            sid = ack.session_id
            host.sendall(frame(p.Opcode.WORLD_INFO, make_info().encode(), session_id=sid, seq=2))
            # First chunk declares a total above the reassembly cap; the cap is
            # checked before any memory is buffered.
            payload = struct.pack("<II", 0, p.MAX_CHUNK_TABLE_BYTES + 1) + b"\0" * 16
            host.sendall(
                frame(p.Opcode.CHUNK_TABLE, payload, flags=p.FLAG_CHUNK, session_id=sid, seq=3)
            )
            self.assertFalse(is_open(host, wait=1.0))
            host.close()

    def test_chunk_uploads_from_guest_disconnect(self) -> None:
        with ServerThread() as server:
            host, ack = join(server.port, "HostFarmer")
            sid = ack.session_id
            host.sendall(frame(p.Opcode.WORLD_INFO, make_info().encode(), session_id=sid, seq=2))
            time.sleep(0.2)
            sock, ack2 = join(server.port, "Joiner01")
            read_reply(sock)  # WorldInfo
            sid2 = ack2.session_id
            body = p.encode_chunk_data(p.ChunkData(1, 2, bytes(32), 0, b"x"))
            sock.sendall(frame(p.Opcode.CHUNK_DATA, body, flags=p.FLAG_CHUNK, session_id=sid2, seq=2))
            self.assertFalse(is_open(sock, wait=1.0))
            sock.close()
            # A fresh guest cannot upload a ChunkTable either.
            sock2, ack3 = join(server.port, "Joiner02")
            read_reply(sock2)  # WorldInfo
            table_body = p.encode_chunk_table(make_table())
            sock2.sendall(
                frame(p.Opcode.CHUNK_TABLE, table_body, flags=p.FLAG_CHUNK, session_id=ack3.session_id, seq=2)
            )
            self.assertFalse(is_open(sock2, wait=1.0))
            sock2.close()
            host.close()


if __name__ == "__main__":
    unittest.main()
