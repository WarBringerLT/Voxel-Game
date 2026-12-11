"""The `python -m vxmp_server` entry point, run as a separate process."""

from __future__ import annotations

import queue
import subprocess
import sys
import threading
import unittest
from pathlib import Path

from .support import IO_TIMEOUT, OP_HELLO_ACK, ServerThread, join

SERVER_DIR = Path(__file__).resolve().parents[1]


def run_server(*args: str) -> subprocess.Popen:
    return subprocess.Popen(
        [sys.executable, "-m", "vxmp_server", *args],
        cwd=SERVER_DIR,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )


def first_stdout_line(process: subprocess.Popen) -> str:
    lines: "queue.Queue[str]" = queue.Queue()
    threading.Thread(
        target=lambda: lines.put(process.stdout.readline()), daemon=True
    ).start()
    try:
        return lines.get(timeout=IO_TIMEOUT)
    except queue.Empty:
        raise AssertionError("server printed nothing on stdout")


class CommandLine(unittest.TestCase):
    def test_server_process_accepts_hello(self) -> None:
        process = run_server("--host", "127.0.0.1", "--port", "0")
        try:
            line = first_stdout_line(process)
            self.assertRegex(line, r"^VXMP server listening on 127\.0\.0\.1:\d+$")
            port = int(line.rsplit(":", 1)[1])
            sock, ack = join(port, "Farmer01")
            with sock:
                self.assertEqual(ack.opcode, OP_HELLO_ACK)
                self.assertEqual(ack.payload, b"\x01")
                self.assertNotEqual(ack.session_id, 0)
        finally:
            process.terminate()
            _, stderr = process.communicate(timeout=IO_TIMEOUT)
        self.assertIn("Farmer01 joined as peer 1", stderr)

    def test_port_already_in_use_exits_with_error(self) -> None:
        with ServerThread() as running:
            process = run_server("--host", "127.0.0.1", "--port", str(running.port))
            _, stderr = process.communicate(timeout=IO_TIMEOUT)
        self.assertEqual(process.returncode, 1)
        self.assertIn("vxmp_server:", stderr)
        self.assertNotIn("Traceback", stderr)

    def test_default_port_is_43933(self) -> None:
        process = run_server("--help")
        stdout, _ = process.communicate(timeout=IO_TIMEOUT)
        self.assertEqual(process.returncode, 0)
        self.assertIn("43933", stdout)


if __name__ == "__main__":
    unittest.main()
