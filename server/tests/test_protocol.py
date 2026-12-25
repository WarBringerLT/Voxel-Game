"""Codec checks that need no socket, plus the docs-to-code consistency guard."""

from __future__ import annotations

import unittest

from vxmp_server import protocol
from vxmp_server.protocol import ProtocolError, RejectReason

from .support import MULTIPLAYER_DOCS, VECTOR_SESSION_ID, VECTORS

REPLY_VECTORS = {v["name"]: v["hex"] for v in VECTORS["server_to_client"]}


class Encoding(unittest.TestCase):
    def test_hello_ack_matches_vector(self) -> None:
        self.assertEqual(
            protocol.encode_hello_ack(1, VECTOR_SESSION_ID).hex(),
            REPLY_VECTORS["hello_ack_peer_1"],
        )

    def test_every_reject_reason_matches_its_vector(self) -> None:
        self.assertEqual(len(RejectReason), 7)
        for reason in RejectReason:
            with self.subTest(reason.name):
                self.assertEqual(
                    protocol.encode_hello_reject(reason).hex(),
                    REPLY_VECTORS[f"hello_reject_{reason.name.lower()}"],
                )

    def test_magic_is_vxmp_on_the_wire_and_0x504d5856_as_le_u32(self) -> None:
        encoded = protocol.Frame(protocol.Opcode.HELLO).encode()
        self.assertEqual(encoded[:4], b"VXMP")
        self.assertEqual(int.from_bytes(encoded[:4], "little"), 0x504D5856)


class FrameLenBounds(unittest.TestCase):
    @staticmethod
    def prefix(frame_len: int) -> bytes:
        return (
            b"VXMP"
            + protocol.PROTO_MAJOR.to_bytes(2, "little")
            + bytes(2)
            + frame_len.to_bytes(4, "little")
        )

    def test_bounds_are_inclusive(self) -> None:
        self.assertEqual(protocol.MAX_FRAME_LEN, 262144)
        for accepted in (16, 17, 262143, 262144):
            self.assertEqual(protocol.parse_prefix(self.prefix(accepted)).frame_len, accepted)

    def test_out_of_bounds(self) -> None:
        for frame_len, reason in (
            (0, RejectReason.MALFORMED),
            (15, RejectReason.MALFORMED),
            (262145, RejectReason.FRAME_TOO_LARGE),
            (2**32 - 1, RejectReason.FRAME_TOO_LARGE),
        ):
            with self.subTest(frame_len), self.assertRaises(ProtocolError) as caught:
                protocol.parse_prefix(self.prefix(frame_len))
            self.assertEqual(caught.exception.reason, reason)


class Flags(unittest.TestCase):
    @staticmethod
    def parse(flags: int) -> protocol.Frame:
        body = (0x0020).to_bytes(2, "little") + flags.to_bytes(2, "little") + bytes(12)
        return protocol.parse_frame(
            protocol.Prefix(protocol.PROTO_MAJOR, 0, len(body)), body
        )

    def test_defined_flags_are_accepted(self) -> None:
        for flags in (0x0000, 0x0001, 0x0002, 0x0004, 0x0008, 0x000D, 0x000E):
            self.assertEqual(self.parse(flags).flags, flags)

    def test_reserved_bits_and_both_compressions_are_rejected(self) -> None:
        for flags in (0x0010, 0x8000, 0xFFF0, 0x0003, 0x000F):
            with self.subTest(hex(flags)), self.assertRaises(ProtocolError) as caught:
                self.parse(flags)
            self.assertEqual(caught.exception.reason, RejectReason.MALFORMED)


class Usernames(unittest.TestCase):
    def test_valid(self) -> None:
        for name in (b"abcd", b"ABCD", b"0123", b"aB3d", b"A" * 16, b"Farmer01"):
            self.assertTrue(protocol.is_valid_username(name), name)

    def test_invalid(self) -> None:
        for name in (
            b"", b"abc", b"A" * 17, b"ab cd", b"ab-cd", b"ab_cd", b"abcd\n",
            b"\nabcd", b"abc\x00", b"abcd\xff", "Zo\u00eb12".encode(),
            "\uff11\uff12\uff13\uff14".encode(), "\u0661\u0662\u0663\u0664".encode(),
        ):
            self.assertFalse(protocol.is_valid_username(name), name)


class DocsMatchVectors(unittest.TestCase):
    """PACKET_DESIGN.md prints example frames; they must be the tested bytes."""

    def test_packet_design_examples_are_the_vectors(self) -> None:
        text = (MULTIPLAYER_DOCS / "PACKET_DESIGN.md").read_text(encoding="utf-8")
        examples = set()
        for block in text.split("```")[1::2]:
            lines = [line.split("#")[0] for line in block.splitlines()]
            candidate = "".join("".join(lines).split())
            if candidate and all(c in "0123456789abcdef" for c in candidate):
                examples.add(candidate)
        client_vectors = {v["name"]: v["hex"] for v in VECTORS["client_to_server"]}
        self.assertEqual(
            examples,
            {
                client_vectors["hello_valid"],
                REPLY_VECTORS["hello_ack_peer_1"],
                REPLY_VECTORS["hello_reject_bad_username"],
            },
        )


if __name__ == "__main__":
    unittest.main()
