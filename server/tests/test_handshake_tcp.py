"""Handshake tests over real TCP connections to a running server."""

from __future__ import annotations

import socket
import struct
import threading
import time
import unittest

from .support import (
    BAD_USERNAME,
    FRAME_TOO_LARGE,
    MALFORMED,
    MAX_FRAME_LEN,
    OP_HELLO,
    OP_HELLO_ACK,
    OP_HELLO_REJECT,
    SERVER_FULL,
    USERNAME_TAKEN,
    VECTOR_SESSION_ID,
    VECTORS,
    ServerThread,
    connect,
    frame,
    hello,
    is_open,
    join,
    join_when_slot_free,
    read_reply,
    read_until_closed,
    recv_exact,
)

REPLY_VECTORS = {v["name"]: bytes.fromhex(v["hex"]) for v in VECTORS["server_to_client"]}


def reject_reason(reply) -> int:
    assert reply.opcode == OP_HELLO_REJECT, reply
    (reason,) = struct.unpack("<H", reply.payload)
    return reason


def race(test: unittest.TestCase, usernames):
    """Send one Hello per username at the same moment, each on its own
    connection to one fresh server; returns (socket, reply) in username order.
    The sockets are still open and the server has shut down."""
    results = [None] * len(usernames)
    start = threading.Barrier(len(usernames))

    def attempt(index: int) -> None:
        sock = connect(server.port)
        start.wait()
        sock.sendall(hello(usernames[index]))
        results[index] = (sock, read_reply(sock))

    with ServerThread() as server:
        threads = [
            threading.Thread(target=attempt, args=(i,)) for i in range(len(usernames))
        ]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join(10)
    test.assertNotIn(None, results, "a racing client got no reply")
    return results


class ConformanceVectors(unittest.TestCase):
    """Every vector in docs/multiplayer/handshake_vectors.json, byte for byte."""

    def test_client_to_server_vectors(self) -> None:
        self.assertGreaterEqual(len(VECTORS["client_to_server"]), 30)
        for vector in VECTORS["client_to_server"]:
            with self.subTest(vector["name"]), ServerThread(
                session_id=VECTOR_SESSION_ID
            ) as server, connect(server.port) as sock:
                sock.sendall(bytes.fromhex(vector["hex"]))
                if vector["reply"] is None:
                    self.assertEqual(read_until_closed(sock), b"")
                    continue
                expected = REPLY_VECTORS[vector["reply"]]
                if vector["reply"].startswith("hello_ack"):
                    reply = recv_exact(sock, len(expected))
                    self.assertEqual(reply.hex(), expected.hex())
                    self.assertTrue(is_open(sock), "admitted peer was disconnected")
                else:
                    self.assertEqual(read_until_closed(sock).hex(), expected.hex())

    def test_scenarios(self) -> None:
        self.assertGreaterEqual(len(VECTORS["scenarios"]), 4)
        for scenario in VECTORS["scenarios"]:
            with self.subTest(scenario["name"]), ServerThread(
                session_id=VECTOR_SESSION_ID
            ) as server:
                admitted = []
                try:
                    for step in scenario["steps"]:
                        sock = connect(server.port)
                        sock.sendall(bytes.fromhex(step["hex"]))
                        expected = REPLY_VECTORS[step["reply"]]
                        if step["reply"].startswith("hello_ack"):
                            admitted.append(sock)
                            reply = recv_exact(sock, len(expected))
                        else:
                            with sock:
                                reply = read_until_closed(sock)
                        self.assertEqual(reply.hex(), expected.hex(), step["username"])
                    for sock in admitted:
                        self.assertTrue(is_open(sock), "an admitted peer was dropped")
                finally:
                    for sock in admitted:
                        sock.close()


class Hello(unittest.TestCase):
    def test_two_clients_complete_hello(self) -> None:
        with ServerThread() as server:
            alice, alice_ack = join(server.port, "Alice01")
            bob, bob_ack = join(server.port, "Bob02")
            with alice, bob:
                for ack in (alice_ack, bob_ack):
                    self.assertEqual(ack.opcode, OP_HELLO_ACK)
                    self.assertEqual((ack.proto_major, ack.proto_minor), (1, 0))
                    self.assertEqual(ack.flags, 0)
                    self.assertEqual(ack.seq, 1)
                    self.assertNotEqual(ack.session_id, 0)
                self.assertEqual(alice_ack.payload, b"\x01")
                self.assertEqual(bob_ack.payload, b"\x02")
                self.assertEqual(alice_ack.session_id, bob_ack.session_id)
                self.assertTrue(is_open(alice))
                self.assertTrue(is_open(bob))

    def test_hello_arriving_one_byte_at_a_time(self) -> None:
        with ServerThread() as server, connect(server.port) as sock:
            for byte in hello("Farmer01"):
                sock.sendall(bytes([byte]))
                time.sleep(0.002)
            self.assertEqual(read_reply(sock).opcode, OP_HELLO_ACK)

    def test_session_id_is_random_per_server(self) -> None:
        session_ids = set()
        for _ in range(2):
            with ServerThread() as server:
                sock, ack = join(server.port, "Farmer01")
                sock.close()
                session_ids.add(ack.session_id)
        self.assertEqual(len(session_ids), 2)
        self.assertNotIn(0, session_ids)


class PlayerLimit(unittest.TestCase):
    def test_four_connected_fifth_refused(self) -> None:
        with ServerThread() as server:
            joined = [join(server.port, f"Player{i}") for i in range(1, 5)]
            try:
                self.assertEqual(
                    [ack.opcode for _, ack in joined], [OP_HELLO_ACK] * 4
                )
                self.assertEqual(
                    [ack.payload for _, ack in joined],
                    [b"\x01", b"\x02", b"\x03", b"\x04"],
                )

                with connect(server.port) as fifth:
                    fifth.sendall(hello("Player5"))
                    reply = read_reply(fifth)
                    self.assertEqual(reject_reason(reply), SERVER_FULL)
                    self.assertEqual((reply.session_id, reply.seq), (0, 0))
                    self.assertEqual(read_until_closed(fifth), b"")

                for sock, _ in joined:
                    self.assertTrue(is_open(sock), "refusal disturbed a player")

                # A slot comes back when its player disconnects.
                joined[1][0].close()
                sock, ack = join_when_slot_free(server.port, "Player6")
                with sock:
                    self.assertEqual(ack.opcode, OP_HELLO_ACK)
                    self.assertEqual(ack.payload, b"\x02")
                    with connect(server.port) as extra:
                        extra.sendall(hello("Player7"))
                        self.assertEqual(reject_reason(read_reply(extra)), SERVER_FULL)
            finally:
                for sock, _ in joined:
                    sock.close()

    def test_simultaneous_hellos_admit_exactly_four(self) -> None:
        results = race(self, [f"Racer{i:02d}" for i in range(12)])
        try:
            acks = [r for _, r in results if r.opcode == OP_HELLO_ACK]
            rejects = [r for _, r in results if r.opcode == OP_HELLO_REJECT]
            self.assertEqual(
                sorted(ack.payload for ack in acks),
                [b"\x01", b"\x02", b"\x03", b"\x04"],
            )
            self.assertEqual(len(rejects), 8)
            self.assertEqual({reject_reason(r) for r in rejects}, {SERVER_FULL})
        finally:
            for sock, _ in results:
                sock.close()

    def test_connections_without_hello_hold_no_player_slot(self) -> None:
        with ServerThread() as server:
            idle = [connect(server.port) for _ in range(6)]
            joined = [join(server.port, f"Player{i}") for i in range(1, 5)]
            try:
                self.assertEqual(
                    [ack.opcode for _, ack in joined], [OP_HELLO_ACK] * 4
                )
            finally:
                for sock in idle + [sock for sock, _ in joined]:
                    sock.close()


class UsernameTaken(unittest.TestCase):
    def test_name_is_free_again_when_its_holder_disconnects(self) -> None:
        with ServerThread() as server:
            holder, ack = join(server.port, "Farmer01")
            self.assertEqual(ack.opcode, OP_HELLO_ACK)
            for _ in range(3):
                with connect(server.port) as sock:
                    sock.sendall(hello("farmer01"))
                    self.assertEqual(reject_reason(read_reply(sock)), USERNAME_TAKEN)
                    self.assertEqual(read_until_closed(sock), b"")
            self.assertTrue(is_open(holder), "refusal disturbed the name's holder")
            holder.close()
            sock, ack = join_when_slot_free(server.port, "farmer01")
            with sock:
                self.assertEqual(ack.payload, b"\x01")

    def test_simultaneous_hellos_for_one_name_admit_exactly_one(self) -> None:
        spellings = ["Racer001", "racer001", "RACER001", "rAcEr001"]
        results = race(self, [spellings[i % 4] for i in range(12)])
        try:
            acks = [r for _, r in results if r.opcode == OP_HELLO_ACK]
            rejects = [r for _, r in results if r.opcode == OP_HELLO_REJECT]
            self.assertEqual([ack.payload for ack in acks], [b"\x01"])
            self.assertEqual(len(rejects), 11)
            self.assertEqual({reject_reason(r) for r in rejects}, {USERNAME_TAKEN})
        finally:
            for sock, _ in results:
                sock.close()

    def test_simultaneous_hellos_for_shared_names_and_slots(self) -> None:
        # Six names, each sent twice in different case, racing for four slots.
        names = [f"{prefix}{i}" for i in range(6) for prefix in ("Racer00", "RACER00")]
        results = race(self, names)
        try:
            acks = [(name, r) for name, (_, r) in zip(names, results) if r.opcode == OP_HELLO_ACK]
            rejects = [r for _, r in results if r.opcode == OP_HELLO_REJECT]
            self.assertEqual(
                sorted(ack.payload for _, ack in acks),
                [b"\x01", b"\x02", b"\x03", b"\x04"],
            )
            self.assertEqual(len({name.lower() for name, _ in acks}), 4)
            self.assertEqual(len(rejects), 8)
            self.assertLessEqual(
                {reject_reason(r) for r in rejects}, {SERVER_FULL, USERNAME_TAKEN}
            )
        finally:
            for sock, _ in results:
                sock.close()


class OversizedFrames(unittest.TestCase):
    def test_largest_allowed_frame_len_is_not_too_large(self) -> None:
        # frame_len == 262144 passes the size check; it is rejected only
        # because a Hello that long has trailing bytes.
        payload = b"\x08Farmer01" + bytes(MAX_FRAME_LEN - 16 - 9)
        data = frame(OP_HELLO, payload)
        self.assertEqual(len(data), 12 + MAX_FRAME_LEN)
        with ServerThread() as server, connect(server.port) as sock:
            sock.sendall(data)
            self.assertEqual(reject_reason(read_reply(sock)), MALFORMED)
            self.assertEqual(read_until_closed(sock), b"")

    def test_oversized_hello_rejected_while_body_is_still_arriving(self) -> None:
        # With a small send buffer the body cannot all be queued up front, so
        # the send only completes if the server keeps draining after its
        # reply; otherwise the connection resets and the HelloReject is lost.
        body = bytes(900 * 1024)
        with ServerThread() as server, connect(server.port) as sock:
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_SNDBUF, 4096)
            sock.sendall(frame(OP_HELLO, frame_len=16 + len(body)) + body)
            self.assertEqual(reject_reason(read_reply(sock)), FRAME_TOO_LARGE)
            self.assertEqual(read_until_closed(sock), b"")

    def test_oversized_frame_after_hello_disconnects_and_frees_slot(self) -> None:
        with ServerThread() as server:
            joined = [join(server.port, f"Player{i}") for i in range(1, 5)]
            try:
                offender = joined[0][0]
                session_id = joined[0][1].session_id
                offender.sendall(
                    frame(
                        0x0020,
                        session_id=session_id,
                        seq=1,
                        frame_len=MAX_FRAME_LEN + 1,
                    )[:12]
                )
                self.assertEqual(read_until_closed(offender), b"")
                sock, ack = join_when_slot_free(server.port, "Player5")
                with sock:
                    self.assertEqual(ack.opcode, OP_HELLO_ACK)
                    self.assertEqual(ack.payload, b"\x01")
            finally:
                for sock, _ in joined:
                    sock.close()


class AfterHelloAck(unittest.TestCase):
    def test_any_further_frame_disconnects(self) -> None:
        cases = {
            "second Hello": lambda sid: hello("Farmer01"),
            "ClientEphemeral": lambda sid: frame(4, bytes(32), session_id=sid, seq=1),
            "not a frame": lambda sid: bytes(12),
        }
        for name, build in cases.items():
            with self.subTest(name), ServerThread() as server:
                sock, ack = join(server.port, "Farmer01")
                with sock:
                    sock.sendall(build(ack.session_id))
                    self.assertEqual(read_until_closed(sock), b"")


class Abuse(unittest.TestCase):
    def test_peers_that_stall_are_dropped_without_a_reply(self) -> None:
        stalls = {
            "nothing sent": b"",
            "partial prefix": hello("Farmer01")[:6],
            "partial body": hello("Farmer01")[:30],
        }
        for name, sent in stalls.items():
            with self.subTest(name), ServerThread(
                handshake_timeout=0.3
            ) as server, connect(server.port) as sock:
                started = time.monotonic()
                sock.sendall(sent)
                self.assertEqual(read_until_closed(sock), b"")
                self.assertGreaterEqual(time.monotonic() - started, 0.25)

    def test_peer_that_quits_mid_frame_does_not_disturb_the_server(self) -> None:
        with ServerThread() as server:
            with connect(server.port) as sock:
                sock.sendall(hello("Farmer01")[:20])
            sock, ack = join(server.port, "Farmer01")
            with sock:
                self.assertEqual(ack.opcode, OP_HELLO_ACK)
                self.assertEqual(ack.payload, b"\x01")

    def test_pending_connection_cap(self) -> None:
        with ServerThread(max_pending=2) as server:
            idle = [connect(server.port) for _ in range(2)]
            try:
                # Let the server register both before the third arrives.
                self.assertTrue(all(is_open(sock) for sock in idle))
                with connect(server.port) as third:
                    try:
                        third.sendall(hello("Farmer01"))
                    except ConnectionError:
                        pass  # already dropped, which is the point
                    self.assertEqual(read_until_closed(third), b"")
            finally:
                for sock in idle:
                    sock.close()
            sock, ack = join_when_slot_free(server.port, "Farmer01")
            with sock:
                self.assertEqual(ack.opcode, OP_HELLO_ACK)

    def test_server_shutdown_closes_players_and_pending_connections(self) -> None:
        with ServerThread() as server:
            socks = [join(server.port, name)[0] for name in ("Alice01", "Bob02")]
            socks.append(connect(server.port))
            self.assertTrue(all(is_open(sock) for sock in socks))
        for sock in socks:
            with sock:
                self.assertEqual(read_until_closed(sock), b"")

    def test_invalid_username_does_not_take_a_slot(self) -> None:
        with ServerThread() as server:
            for bad in ("abc", "ab_cd", "x" * 17):
                with connect(server.port) as sock:
                    sock.sendall(hello(bad))
                    self.assertEqual(reject_reason(read_reply(sock)), BAD_USERNAME)
            joined = [join(server.port, f"Player{i}") for i in range(1, 5)]
            try:
                self.assertEqual(
                    [ack.payload for _, ack in joined],
                    [b"\x01", b"\x02", b"\x03", b"\x04"],
                )
            finally:
                for sock, _ in joined:
                    sock.close()


if __name__ == "__main__":
    unittest.main()
