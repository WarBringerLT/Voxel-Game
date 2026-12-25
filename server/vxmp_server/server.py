"""Asyncio TCP server: accepts up to four players through the Hello handshake."""

from __future__ import annotations

import asyncio
import logging
import secrets
from typing import Dict, Optional

from .protocol import (
    DEFAULT_PORT,
    FLAG_CHUNK,
    MAX_CHUNK_DATA_BYTES,
    MAX_CHUNK_TABLE_BYTES,
    MAX_MAP_IMAGE_BYTES,
    MAX_WORLD_STATUS_BYTES,
    MAX_PLAYERS,
    PREFIX_LEN,
    BadMagic,
    ChunkAssembler,
    Frame,
    Opcode,
    ProtocolError,
    RejectReason,
    WorldInfo,
    WorldMsgError,
    decode_chunk_data,
    decode_chunk_request,
    decode_chunk_table,
    decode_hello,
    decode_sync_status,
    encode_hello_ack,
    encode_hello_reject,
    parse_frame,
    parse_prefix,
    split_into_chunk_frames,
    decode_world_info,
    decode_world_ready,
    validate_world_status,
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
        # Open-world sync state. The host is the first admitted client that sends
        # WorldInfo; its data lives only while it stays connected.
        self._host_peer: Optional[int] = None
        self._world_info: Optional[WorldInfo] = None
        self._map_image: Optional[bytes] = None
        self._world_status: Optional[bytes] = None
        # Chunk-sync state: the host's latest ChunkTable body and its chunk
        # blobs. A stored ChunkData body is the full 41-byte entry header plus
        # blob, relayed verbatim so joiners can verify the hash.
        self._chunk_table: Optional[bytes] = None
        self._chunk_blobs: Dict[tuple, bytes] = {}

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
            await self._run_session(reader, writer, peer, peer_id)
        finally:
            if self._host_peer == peer_id:
                log.info("%s: host left, world state dropped", peer)
                self._host_peer = None
                self._world_info = None
                self._map_image = None
                self._world_status = None
                self._chunk_table = None
                self._chunk_blobs = {}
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

    async def _run_session(
        self,
        reader: asyncio.StreamReader,
        writer: asyncio.StreamWriter,
        peer: str,
        peer_id: int,
    ) -> None:
        """Serve world sync until the connection ends or the peer misbehaves.

        Host: the first client to send WorldInfo while no host exists. It then
        uploads the map image (MapImageChunk) and pushes WorldStatus, both
        chunked, and may upload the chunk-sync index (ChunkTable) and chunk
        blobs (ChunkData). Joiners get WorldInfo right after HelloAck (if a
        host world exists), the ChunkTable after WorldReady, and may send
        MapImageRequest, WorldReady, WorldStatusRequest and ChunkRequest;
        requests with nothing stored are ignored. SyncStatus is accepted from
        anyone and dropped. Anything else disconnects.
        """
        seq = 1  # HelloAck used seq 1
        map_asm = ChunkAssembler(MAX_MAP_IMAGE_BYTES)
        status_asm = ChunkAssembler(MAX_WORLD_STATUS_BYTES)
        table_asm = ChunkAssembler(MAX_CHUNK_TABLE_BYTES)
        blob_asm = ChunkAssembler(MAX_CHUNK_DATA_BYTES)
        ready = False

        async def send(frames: list) -> None:
            for raw in frames:
                writer.write(raw)
                await writer.drain()

        def next_frames(opcode: int, body: bytes, chunked: bool) -> list:
            nonlocal seq
            if chunked:
                frames = split_into_chunk_frames(opcode, body, self.session_id, seq + 1)
                seq += len(frames)
                return frames
            seq += 1
            return [Frame(opcode, body, session_id=self.session_id, seq=seq).encode()]

        if self._world_info is not None:
            await send(next_frames(Opcode.WORLD_INFO, self._world_info.encode(), False))
        try:
            while True:
                try:
                    frame = await read_frame(reader)
                except asyncio.IncompleteReadError:
                    return
                if frame.session_id != self.session_id:
                    log.warning("%s: disconnecting, wrong session_id", peer)
                    return
                is_host = self._host_peer == peer_id
                op = frame.opcode
                chunked = bool(frame.flags & FLAG_CHUNK)
                if op == Opcode.WORLD_INFO and not chunked:
                    if self._host_peer is not None:
                        log.warning("%s: disconnecting, a host already exists", peer)
                        return
                    self._world_info = decode_world_info(frame.payload)
                    self._host_peer = peer_id
                    self._map_image = None
                    self._world_status = None
                    self._chunk_table = None
                    self._chunk_blobs = {}
                    log.info("%s: peer %d is the host", peer, peer_id)
                elif op == Opcode.MAP_IMAGE_CHUNK and chunked and is_host:
                    body = map_asm.push(frame.payload)
                    if body is not None:
                        assert self._world_info is not None
                        if len(body) != self._world_info.map_image_len:
                            raise WorldMsgError("map image length != WorldInfo")
                        self._map_image = body
                elif op == Opcode.WORLD_STATUS and chunked and is_host:
                    body = status_asm.push(frame.payload)
                    if body is not None:
                        validate_world_status(body)
                        self._world_status = body
                elif op == Opcode.CHUNK_TABLE and chunked and is_host:
                    body = table_asm.push(frame.payload)
                    if body is not None:
                        decode_chunk_table(body)
                        self._chunk_table = body
                        log.info("%s: stored chunk table, %d bytes", peer, len(body))
                elif op == Opcode.CHUNK_DATA and chunked and is_host:
                    body = blob_asm.push(frame.payload)
                    if body is not None:
                        data = decode_chunk_data(body)
                        self._chunk_blobs[(data.x, data.z)] = body
                        log.info(
                            "%s: stored chunk (%d, %d), %d bytes",
                            peer, data.x, data.z, len(body),
                        )
                elif op == Opcode.MAP_IMAGE_REQUEST and not is_host:
                    if self._map_image is not None:
                        await send(
                            next_frames(Opcode.MAP_IMAGE_CHUNK, self._map_image, True)
                        )
                elif op == Opcode.WORLD_READY and not is_host and not chunked:
                    decode_world_ready(frame.payload)
                    ready = True
                    if self._chunk_table is not None:
                        await send(
                            next_frames(Opcode.CHUNK_TABLE, self._chunk_table, True)
                        )
                elif op == Opcode.WORLD_STATUS_REQUEST and not is_host:
                    # Status is only served after WorldReady.
                    if ready and self._world_status is not None:
                        await send(
                            next_frames(Opcode.WORLD_STATUS, self._world_status, True)
                        )
                elif op == Opcode.CHUNK_REQUEST and not is_host and not chunked:
                    # One ChunkData per unique known key; unknown keys are
                    # skipped silently and the connection stays alive.
                    keys = dict.fromkeys(decode_chunk_request(frame.payload).keys)
                    for key in keys:
                        body = self._chunk_blobs.get(key)
                        if body is not None:
                            await send(next_frames(Opcode.CHUNK_DATA, body, True))
                elif op == Opcode.SYNC_STATUS and not chunked:
                    status = decode_sync_status(frame.payload)
                    log.info(
                        "%s: sync status phase %d, %d/%d chunks, last key %s",
                        peer, status.phase, status.chunks_done, status.chunks_total,
                        status.last_key,
                    )
                else:
                    log.warning(
                        "%s: disconnecting, opcode %#06x not valid here", peer, op
                    )
                    return
        except (BadMagic, ProtocolError, WorldMsgError) as exc:
            log.warning("%s: disconnecting, %s", peer, exc)
            return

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
