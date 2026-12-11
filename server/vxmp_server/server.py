"""Asyncio TCP server: accepts up to four players through the Hello handshake."""

from __future__ import annotations

import asyncio
import logging
import secrets
from typing import Dict, Optional

from .protocol import (
    DEFAULT_PORT,
    MAX_PLAYERS,
    PREFIX_LEN,
    BadMagic,
    Frame,
    ProtocolError,
    RejectReason,
    decode_hello,
    encode_hello_ack,
    encode_hello_reject,
    parse_frame,
    parse_prefix,
)

log = logging.getLogger("vxmp_server")

_LINGER_MAX_BYTES = 1024 * 1024


async def read_frame(reader: asyncio.StreamReader) -> Frame:
    """Read one frame; the length is validated before any body is buffered."""
    prefix = parse_prefix(await reader.readexactly(PREFIX_LEN))
    return parse_frame(prefix, await reader.readexactly(prefix.frame_len))


class VxmpServer:
    def __init__(
        self,
        host: str = "0.0.0.0",
        port: int = DEFAULT_PORT,
        *,
        session_id: Optional[int] = None,
        handshake_timeout: float = 10.0,
        linger_timeout: float = 2.0,
        max_pending: int = 16,
    ) -> None:
        self.host = host
        self.port = port
        # One session per server process; never 0, which means "no session yet".
        self.session_id = session_id or secrets.randbelow(2**64 - 1) + 1
        self.handshake_timeout = handshake_timeout
        self.linger_timeout = linger_timeout
        self.max_pending = max_pending
        self._server: Optional[asyncio.AbstractServer] = None
        self._players: Dict[int, str] = {}
        self._pending = 0
        self._connections: Dict[asyncio.Task, asyncio.StreamWriter] = {}

    async def start(self) -> None:
        self._server = await asyncio.start_server(self._handle, self.host, self.port)
        self.port = self._server.sockets[0].getsockname()[1]
        log.info("listening on %s:%d", self.host, self.port)

    async def close(self) -> None:
        if self._server is None:
            return
        self._server.close()
        for writer in self._connections.values():
            writer.close()
        await asyncio.gather(*self._connections, return_exceptions=True)
        await self._server.wait_closed()
        self._server = None

    async def _handle(
        self, reader: asyncio.StreamReader, writer: asyncio.StreamWriter
    ) -> None:
        task = asyncio.current_task()
        assert task is not None
        self._connections[task] = writer
        peer = _peer_name(writer)
        try:
            await self._serve(reader, writer, peer)
        except OSError as exc:
            log.info("%s: connection lost: %s", peer, exc)
        finally:
            del self._connections[task]
            writer.close()
            try:
                await writer.wait_closed()
            except OSError:
                pass

    async def _serve(
        self, reader: asyncio.StreamReader, writer: asyncio.StreamWriter, peer: str
    ) -> None:
        # Connections that have not finished Hello hold no player slot, so they
        # are capped separately to keep idle sockets from exhausting the process.
        if self._pending >= self.max_pending:
            log.warning("%s: dropped, too many connections awaiting Hello", peer)
            return
        self._pending += 1
        try:
            peer_id = await self._admit(reader, writer, peer)
        finally:
            self._pending -= 1
        if peer_id is None:
            return
        try:
            writer.write(encode_hello_ack(peer_id, self.session_id))
            await writer.drain()
            await self._run_session(reader, peer)
        finally:
            username = self._players.pop(peer_id)
            log.info(
                "%s: %s (peer %d) left, %d/%d players",
                peer, username, peer_id, len(self._players), MAX_PLAYERS,
            )

    async def _admit(
        self, reader: asyncio.StreamReader, writer: asyncio.StreamWriter, peer: str
    ) -> Optional[int]:
        """Run the Hello exchange; return the assigned peer_id, or None."""
        try:
            frame = await asyncio.wait_for(read_frame(reader), self.handshake_timeout)
            username = decode_hello(frame)
        except asyncio.TimeoutError:
            log.info("%s: no Hello within %gs", peer, self.handshake_timeout)
            return None
        except asyncio.IncompleteReadError:
            log.info("%s: closed before completing Hello", peer)
            return None
        except BadMagic as exc:
            log.info("%s: %s", peer, exc)
            return None
        except ProtocolError as exc:
            log.info("%s: rejected, %s", peer, exc)
            await self._reject(reader, writer, exc.reason)
            return None

        peer_id = next(
            (i for i in range(1, MAX_PLAYERS + 1) if i not in self._players), None
        )
        if peer_id is None:
            log.info("%s: rejected %s, server full", peer, username)
            await self._reject(reader, writer, RejectReason.SERVER_FULL)
            return None
        # Checked after capacity: a new name cannot get anyone into a full
        # server, so "full" is the answer the player can act on.
        holder = next(
            (name for name in self._players.values() if _same_name(name, username)),
            None,
        )
        if holder is not None:
            log.info("%s: rejected %s, name held by %s", peer, username, holder)
            await self._reject(reader, writer, RejectReason.USERNAME_TAKEN)
            return None
        # No await between the checks above and this claim, so of two Hellos
        # racing for one name or one slot exactly one is admitted.
        self._players[peer_id] = username
        log.info(
            "%s: %s joined as peer %d, %d/%d players",
            peer, username, peer_id, len(self._players), MAX_PLAYERS,
        )
        return peer_id

    async def _run_session(self, reader: asyncio.StreamReader, peer: str) -> None:
        """Hold the player's slot until the connection ends.

        WP-N01 defines nothing after HelloAck, so any further frame is a
        protocol error. WP-N01b replaces this with the ClientEphemeral step.
        """
        try:
            frame = await read_frame(reader)
        except asyncio.IncompleteReadError:
            return
        except (BadMagic, ProtocolError) as exc:
            log.warning("%s: disconnecting, %s", peer, exc)
            return
        log.warning(
            "%s: disconnecting, opcode %#06x is not supported after HelloAck",
            peer, frame.opcode,
        )

    async def _reject(
        self,
        reader: asyncio.StreamReader,
        writer: asyncio.StreamWriter,
        reason: RejectReason,
    ) -> None:
        writer.write(encode_hello_reject(reason))
        try:
            await asyncio.wait_for(self._linger(reader, writer), self.linger_timeout)
        except (asyncio.TimeoutError, OSError):
            pass

    @staticmethod
    async def _linger(
        reader: asyncio.StreamReader, writer: asyncio.StreamWriter
    ) -> None:
        """Half-close, then discard input until the peer closes.

        Closing a socket that still has unread input makes the OS send RST,
        which can destroy the HelloReject before the peer has read it.
        """
        await writer.drain()
        if writer.can_write_eof():
            writer.write_eof()
        remaining = _LINGER_MAX_BYTES
        while remaining > 0:
            chunk = await reader.read(min(remaining, 65536))
            if not chunk:
                return
            remaining -= len(chunk)


def _same_name(a: str, b: str) -> bool:
    """Usernames are ASCII letters and digits; letters compare without case."""
    return a.lower() == b.lower()


def _peer_name(writer: asyncio.StreamWriter) -> str:
    addr = writer.get_extra_info("peername")
    return f"{addr[0]}:{addr[1]}" if addr else "unknown peer"
