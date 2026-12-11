"""Run the session server: `python -m vxmp_server` from the server/ directory."""

from __future__ import annotations

import argparse
import asyncio
import logging
import signal
import sys
from typing import List, Optional

from .protocol import DEFAULT_PORT
from .server import VxmpServer


async def _run(host: str, port: int) -> None:
    server = VxmpServer(host, port)
    await server.start()
    print(f"VXMP server listening on {host}:{server.port}", flush=True)
    stop = asyncio.Event()
    try:
        asyncio.get_running_loop().add_signal_handler(signal.SIGTERM, stop.set)
    except NotImplementedError:
        # Windows ProactorEventLoop has no add_signal_handler. Ctrl+C still
        # reaches us: asyncio.run installs a SIGINT handler that cancels this
        # task and wakes the loop (set_wakeup_fd), then main() catches
        # KeyboardInterrupt. SIGTERM is not available the same way on Windows.
        pass
    try:
        await stop.wait()
    finally:
        await server.close()


def main(argv: Optional[List[str]] = None) -> int:
    parser = argparse.ArgumentParser(
        prog="vxmp_server", description="Voxel-Game coop session server (TCP)."
    )
    parser.add_argument("--host", default="0.0.0.0", help="bind address (default: %(default)s)")
    parser.add_argument("--port", type=int, default=DEFAULT_PORT, help="TCP port (default: %(default)s)")
    parser.add_argument("--log-level", default="INFO", choices=["DEBUG", "INFO", "WARNING", "ERROR"])
    args = parser.parse_args(argv)
    if not 0 <= args.port <= 65535:
        parser.error("--port must be between 0 and 65535")

    logging.basicConfig(
        level=args.log_level, format="%(asctime)s %(levelname)s %(message)s"
    )
    try:
        asyncio.run(_run(args.host, args.port))
    except KeyboardInterrupt:
        pass
    except OSError as exc:
        print(f"vxmp_server: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
