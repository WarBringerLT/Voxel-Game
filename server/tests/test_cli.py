"""The `python -m vxmp_server` entry point, run as a separate process."""

from __future__ import annotations

import queue
import signal
import subprocess
import sys
import threading
import time
import unittest
from pathlib import Path

from .support import (
    IO_TIMEOUT,
    OP_HELLO_ACK,
    ServerThread,
    connect,
    is_open,
    join,
    read_until_closed,
)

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


# A process started by automation often has Ctrl+C switched off: on Windows a
# child inherits "ignore Ctrl+C" from its parent, on POSIX an ignored SIGINT.
# These tests are about a server that does receive it, so each child first
# puts itself in the state a program started from a console window is in.
if sys.platform == "win32":
    _LISTEN_FOR_CTRL_C = (
        "import ctypes; ctypes.windll.kernel32.SetConsoleCtrlHandler(None, 0); "
    )
else:
    _LISTEN_FOR_CTRL_C = (
        "import signal; signal.signal(signal.SIGINT, signal.default_int_handler); "
    )

_SERVER = 'import runpy; runpy.run_module("vxmp_server", run_name="__main__", alter_sys=True)'
_STOPS_ON_CTRL_C = """import time
print("ready", flush=True)
try:
    time.sleep(60)
except KeyboardInterrupt:
    raise SystemExit(0)
"""
_IGNORES_CTRL_C = """import signal, time
signal.signal(signal.SIGINT, signal.SIG_IGN)
print("ready", flush=True)
time.sleep(60)
"""

# Windows delivers Ctrl+C to every process attached to a console, and only a
# process attached to that console can raise it. This runs as a helper process
# so the test runner neither leaves its own console nor receives the event.
_PRESS_CTRL_C_IN_CONSOLE_OF = """import ctypes, sys
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
kernel32.FreeConsole()
if not kernel32.AttachConsole(int(sys.argv[1])):
    sys.exit("AttachConsole: " + str(ctypes.WinError(ctypes.get_last_error())))
kernel32.SetConsoleCtrlHandler(None, 1)
if not kernel32.GenerateConsoleCtrlEvent(0, 0):
    sys.exit("GenerateConsoleCtrlEvent: " + str(ctypes.WinError(ctypes.get_last_error())))
"""


def start_in_console(code: str, *args: str) -> subprocess.Popen:
    """Run Python code as a child that Ctrl+C can reach.

    On Windows the child gets a console of its own, hidden, so the Ctrl+C sent
    to it reaches nothing else.
    """
    options = {}
    if sys.platform == "win32":
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = subprocess.SW_HIDE
        options = {
            "creationflags": subprocess.CREATE_NEW_CONSOLE,
            "startupinfo": startup,
        }
    return subprocess.Popen(
        [sys.executable, "-c", _LISTEN_FOR_CTRL_C + code, *args],
        cwd=SERVER_DIR,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        **options,
    )


def press_ctrl_c(process: subprocess.Popen) -> str:
    """Do what Ctrl+C in the child's console does; returns "" or why it failed."""
    if sys.platform != "win32":
        process.send_signal(signal.SIGINT)
        return ""
    helper = subprocess.run(
        [sys.executable, "-c", _PRESS_CTRL_C_IN_CONSOLE_OF, str(process.pid)],
        capture_output=True,
        text=True,
        timeout=IO_TIMEOUT,
    )
    return "" if helper.returncode == 0 else helper.stderr.strip() or "helper failed"


def stop(process: subprocess.Popen) -> None:
    if process.poll() is None:
        process.kill()
    process.communicate()


class CtrlC(unittest.TestCase):
    """Ctrl+C must stop the server cleanly, also while it sits idle.

    On Windows this presses a real console Ctrl+C. setUpClass first proves on
    two stand-in programs that the press arrives and that a program which does
    not stop is noticed; where the press cannot be delivered the tests skip
    rather than pass.
    """

    @classmethod
    def setUpClass(cls) -> None:
        listening = start_in_console(_STOPS_ON_CTRL_C)
        deaf = start_in_console(_IGNORES_CTRL_C)
        try:
            for stand_in in (listening, deaf):
                if first_stdout_line(stand_in) != "ready\n":
                    raise AssertionError("stand-in program did not start")
            problem = press_ctrl_c(listening) or press_ctrl_c(deaf)
            if not problem:
                try:
                    if listening.wait(IO_TIMEOUT) != 0:
                        problem = f"stand-in exited with {listening.returncode}"
                except subprocess.TimeoutExpired:
                    problem = "the stand-in program never saw it"
            if problem:
                raise unittest.SkipTest(f"cannot deliver Ctrl+C here: {problem}")
            time.sleep(1.0)
            if deaf.poll() is not None:
                raise AssertionError(
                    "a program that ignores Ctrl+C stopped anyway, so these "
                    "tests could not tell a hung server from a stopped one"
                )
        finally:
            stop(listening)
            stop(deaf)

    def start_server(self) -> "tuple[subprocess.Popen, int]":
        process = start_in_console(_SERVER, "--host", "127.0.0.1", "--port", "0")
        self.addCleanup(stop, process)
        line = first_stdout_line(process)
        self.assertRegex(line, r"^VXMP server listening on 127\.0\.0\.1:\d+$")
        return process, int(line.rsplit(":", 1)[1])

    def assert_ctrl_c_stops(self, process: subprocess.Popen) -> None:
        self.assertEqual(press_ctrl_c(process), "")
        try:
            _, stderr = process.communicate(timeout=IO_TIMEOUT)
        except subprocess.TimeoutExpired:
            self.fail(f"server still running {IO_TIMEOUT:g}s after Ctrl+C")
        self.assertEqual(process.returncode, 0, stderr)
        self.assertNotIn("Traceback", stderr)

    def test_stops_an_idle_server(self) -> None:
        process, _ = self.start_server()
        # Long enough for the event loop to be blocked waiting for connections.
        time.sleep(0.5)
        self.assert_ctrl_c_stops(process)

    def test_stops_a_server_with_connections(self) -> None:
        process, port = self.start_server()
        player, ack = join(port, "Farmer01")
        with player, connect(port) as waiting:
            self.assertEqual(ack.opcode, OP_HELLO_ACK)
            self.assertTrue(is_open(player) and is_open(waiting))
            self.assert_ctrl_c_stops(process)
            self.assertEqual(read_until_closed(player), b"")
            self.assertEqual(read_until_closed(waiting), b"")


@unittest.skipIf(sys.platform == "win32", "Windows has no SIGTERM to deliver")
class Sigterm(unittest.TestCase):
    def test_sigterm_stops_the_server(self) -> None:
        process = run_server("--host", "127.0.0.1", "--port", "0")
        self.addCleanup(stop, process)
        port = int(first_stdout_line(process).rsplit(":", 1)[1])
        player, _ = join(port, "Farmer01")
        with player:
            process.send_signal(signal.SIGTERM)
            _, stderr = process.communicate(timeout=IO_TIMEOUT)
            self.assertEqual(process.returncode, 0, stderr)
            self.assertNotIn("Traceback", stderr)
            self.assertEqual(read_until_closed(player), b"")


if __name__ == "__main__":
    unittest.main()
