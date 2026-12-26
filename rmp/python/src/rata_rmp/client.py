"""RMP clients: `Client` (blocking) and `AsyncClient` (asyncio).

    c = Client.connect(ClientOptions("localhost", 7767, tls="default"))
    reply = c.request("status")
    print(reply.status, reply.content)
"""

from __future__ import annotations

import asyncio
import json
import os
import socket
import ssl
from collections import deque
from collections.abc import Iterable
from dataclasses import dataclass
from typing import Any

from . import _wire
from .config import ClientOptions
from .status import TOPIC as STATUS_TOPIC
from .status import ServiceStatus, reply_status
from .errors import Issue, Reply, RmpError, _MISSING
from .ids import IdGen

CLOSED = "closed"


def _content_json(content: Any) -> str | None:
    if content is _MISSING:
        return None
    try:
        return json.dumps(content, ensure_ascii=False)
    except (TypeError, ValueError) as e:
        raise RmpError("invalid_content", f"the content isn't JSON: {e}") from None


def _ssl_error(e: ssl.SSLError) -> RmpError:
    if isinstance(e, ssl.SSLCertVerificationError):
        if e.verify_code == 62 or "hostname" in (e.verify_message or "").lower() or "IP address mismatch" in str(e):
            return RmpError("cert_name", f"the server's certificate doesn't name this host: {e.verify_message}")
        return RmpError("untrusted_cert", f"the server's certificate isn't trusted: {e.verify_message}")
    return RmpError("tls_mismatch", f"TLS failed ({e.reason or e}); the server may not use TLS")


def _issues(raw: Any) -> list[Issue]:
    """A reply's error list, checked: invalid_message unless every issue
    has a valid level and string code and message."""
    if not isinstance(raw, list):
        raise RmpError("invalid_message", "a reply whose error isn't a list")
    out = []
    for i in raw:
        if not (
            isinstance(i, dict)
            and i.get("level") in ("warn", "error")
            and isinstance(i.get("code"), str)
            and isinstance(i.get("message"), str)
        ):
            raise RmpError("invalid_message", "a reply with an issue without a valid level, code, and message")
        out.append(Issue(i["level"], i["code"], i["message"], i.get("detail")))
    return out


@dataclass
class _Challenge:
    nonce: str


class _Parser:
    """Turns received bytes into replies and challenges."""

    def __init__(self, max_message: int):
        self.buf = bytearray()
        self.max = max_message
        self.pongs: list[bytes] = []

    def next(self) -> Reply | _Challenge | None:
        """A reply or a challenge; None if more bytes are needed. Raises
        RmpError for aborts and closes."""
        while True:
            try:
                f = _wire.decode(self.buf, False, self.max)
            except _wire.FrameError as e:
                raise RmpError("too_large" if e.code == _wire.CLOSE_TOO_BIG else "invalid_message", str(e)) from None
            if f is None:
                return None
            op, payload = f
            if op == _wire.OP_PING:
                self.pongs.append(payload)
            elif op == _wire.OP_CLOSE:
                code = _wire.close_code(payload)
                raise RmpError(CLOSED, f"the server closed the connection ({code}) {payload[2:].decode(errors='replace')}".strip())
            elif op == _wire.OP_TEXT:
                return self._message(payload)
            elif op != _wire.OP_PONG:
                raise RmpError("invalid_message", "the server sent a binary frame")

    def _message(self, payload: bytes) -> Reply | _Challenge:
        try:
            m = json.loads(payload)
        except ValueError as e:
            raise RmpError("invalid_message", f"not JSON from the server: {e}") from None
        if not isinstance(m, dict):
            raise RmpError("invalid_message", "the server sent JSON that isn't an object")
        kind = m.get("type")
        if kind == "reply":
            if m.get("status") not in ("ok", "warn", "error"):
                raise RmpError("invalid_message", "a reply without a valid status")
            content = m.get("content", _MISSING)
            return Reply(
                status=m["status"],
                topic=m.get("topic"),
                id=m.get("id"),
                content_json=None if content is _MISSING else json.dumps(content, ensure_ascii=False),
                error=_issues(m.get("error", [])),
            )
        if kind == "challenge":
            nonce = m.get("nonce", "")
            return _Challenge(nonce if isinstance(nonce, str) else "")
        if kind == "abort":
            items = m.get("abort")
            first = items[0] if isinstance(items, list) and items and isinstance(items[0], dict) else {}
            code, message = first.get("code"), first.get("message")
            raise RmpError(
                code if isinstance(code, str) else CLOSED,
                message if isinstance(message, str) else "the server aborted the connection",
            )
        raise RmpError("invalid_message", f"the server sent a {kind!r} message")


class Client:
    """A blocking connection to an RMP service. Use it from one thread at a
    time."""

    def __init__(self, sock: socket.socket, opts: ClientOptions, parser: _Parser):
        self._sock = sock
        self._opts = opts
        self._parser = parser
        self._waiting: deque[Reply] = deque()
        self._ids = IdGen(partition=opts.partition)
        self.challenged = False

    @staticmethod
    def connect(opts: ClientOptions) -> Client:
        """Connect, upgrade, and answer the challenge if there is one."""
        try:
            raw = socket.create_connection((opts.host, opts.port), timeout=opts.connect_timeout)
        except OSError as e:
            raise RmpError("connect_failed", f"{opts.host}:{opts.port}: {e}") from None
        if opts.nodelay:
            raw.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        ctx = opts.ssl_context()
        try:
            sock = ctx.wrap_socket(raw, server_hostname=opts.host) if ctx else raw
        except ssl.SSLError as e:
            raw.close()
            raise _ssl_error(e) from None
        except OSError as e:
            raw.close()
            raise RmpError("tls_mismatch", f"the connection ended during TLS ({e}); the server may not use TLS") from None
        c = Client(sock, opts, _Parser(opts.max_message))
        try:
            c._upgrade()
        except BaseException:
            sock.close()
            raise
        sock.settimeout(opts.request_timeout)
        return c

    @staticmethod
    def connect_service(name: str, rata: str | None = None) -> Client:
        """Connect to a service by name, with its settings from $RATA."""
        return Client.connect(ClientOptions.for_service(name, rata))

    def _fill(self, during: str) -> None:
        try:
            data = self._sock.recv(65536)
        except socket.timeout:
            raise RmpError("timeout", f"timed out {during}") from None
        except ssl.SSLError as e:
            raise _ssl_error(e) from None
        except OSError as e:
            raise RmpError("connect_failed" if during != "connecting" else "tls_mismatch", f"{e} {during}") from None
        if not data:
            if during == "connecting":
                hint = "it may require TLS" if self._opts.tls == "plain" else "it may not use TLS"
                raise RmpError("tls_mismatch", f"the server closed the connection while connecting; {hint}")
            raise RmpError(CLOSED, "the server closed the connection")
        self._parser.buf += data

    def _write(self, data: bytes) -> None:
        try:
            self._sock.sendall(data)
        except OSError as e:
            raise RmpError("connect_failed", f"{e} while sending") from None

    def _upgrade(self) -> None:
        key = _wire.b64url(os.urandom(16)) + "=="
        self._write(_wire.request(f"{self._opts.host}:{self._opts.port}", key))
        while (end := _wire.head_end(self._parser.buf)) < 0:
            if len(self._parser.buf) > _wire.MAX_HEAD:
                raise RmpError("connect_failed", "the server's upgrade response is too long")
            self._fill("connecting")
        why = _wire.check_response(bytes(self._parser.buf[:end]), bytes(self._parser.buf[end:]), key)
        if why:
            raise RmpError("connect_failed", f"the server refused the upgrade: {why}")
        del self._parser.buf[:end]
        if self._opts.secret:
            self._sock.settimeout(min(1.0, self._opts.connect_timeout))
            try:
                item = self._next()
            except RmpError as e:
                if e.code != "timeout":
                    raise
                return  # No challenge: none needed.
            if isinstance(item, _Challenge):
                self._answer(item.nonce)
            else:
                self._waiting.append(item)

    def _answer(self, nonce: str) -> None:
        self.challenged = True
        if self._opts.secret:
            self._write(_wire.encode(_wire.OP_TEXT, _wire.response(_wire.proof(self._opts.secret, nonce)).encode(), True))

    def _next(self) -> Reply | _Challenge:
        try:
            while True:
                item = self._parser.next()
                for p in self._parser.pongs:
                    self._write(_wire.encode(_wire.OP_PONG, p, True))
                self._parser.pongs.clear()
                if item is not None:
                    return item
                self._fill("waiting for a reply")
        except RmpError as e:
            if e.code != "timeout":
                self._sock.close()  # The connection is over (an abort, a close).
            raise

    def _reply(self) -> Reply:
        """The next reply received, answering challenges on the way."""
        while True:
            item = self._next()
            if isinstance(item, Reply):
                return item
            self._answer(item.nonce)

    def send(self, topic: str, id: str | None = None, content: Any = _MISSING, ignore: Iterable[str] = ()) -> None:
        """Send a request without waiting for its reply (see `recv`)."""
        msg = _wire.request_message(topic, id, list(ignore), _content_json(content))
        self._write(_wire.encode(_wire.OP_TEXT, msg.encode(), True))

    def recv(self) -> Reply:
        """The next reply, in the order replies arrive."""
        if self._waiting:
            return self._waiting.popleft()
        return self._reply()

    def request(self, topic: str, content: Any = _MISSING, ignore: Iterable[str] = ()) -> Reply:
        """Send a request with a generated id and wait for its reply."""
        id = self._ids.next(topic)
        self.send(topic, id, content, ignore)
        for i, r in enumerate(self._waiting):
            if r.id == id:
                del self._waiting[i]
                return r
        while True:
            reply = self._reply()
            if reply.id == id:
                return reply
            self._waiting.append(reply)

    def status(self) -> ServiceStatus:
        """Ask for the service's status (the `status` topic convention).
        Raises RmpError `unknown_topic` if it offers none, `invalid_status`
        if its answer has no valid level."""
        return reply_status(self.request(STATUS_TOPIC))

    def close(self) -> None:
        try:
            self._sock.sendall(_wire.encode(_wire.OP_CLOSE, _wire.close_payload(_wire.CLOSE_NORMAL), True))
        except OSError:
            pass
        self._sock.close()

    def __enter__(self) -> Client:
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()


class AsyncClient:
    """An asyncio connection to an RMP service: the same calls as `Client`,
    awaited, and `async with`.

    A task of its own reads the connection and hands each reply to the
    `request` waiting for its id, so any number of `request` calls may be
    awaited at once (as with `asyncio.gather`), from any tasks of the loop
    that connected. Replies to `send` (and any reply no `request` waits
    for) go to `recv`, in the order they arrive. When the connection ends,
    every waiting `request` and `recv` raises the same RmpError.
    """

    def __init__(self, reader: asyncio.StreamReader, writer: asyncio.StreamWriter, opts: ClientOptions):
        self._r, self._w, self._opts = reader, writer, opts
        self._parser = _Parser(opts.max_message)
        self._ids = IdGen(partition=opts.partition)
        self._pending: dict[str, asyncio.Future[Reply]] = {}
        self._abandoned: set[str] = set()  # ids of requests that stopped waiting
        self._replies: asyncio.Queue[Reply | RmpError] = asyncio.Queue()
        self._write_lock = asyncio.Lock()
        self._reader: asyncio.Task[None] | None = None
        self._error: RmpError | None = None
        self.challenged = False

    @staticmethod
    async def connect(opts: ClientOptions) -> AsyncClient:
        """Connect, upgrade, and answer the challenge if there is one."""
        ctx = opts.ssl_context()
        try:
            r, w = await asyncio.wait_for(
                asyncio.open_connection(opts.host, opts.port, ssl=ctx, server_hostname=opts.host if ctx else None),
                opts.connect_timeout,
            )
        except asyncio.TimeoutError:
            raise RmpError("timeout", "timed out connecting") from None
        except ssl.SSLError as e:
            raise _ssl_error(e) from None
        except OSError as e:
            raise RmpError("connect_failed", f"{opts.host}:{opts.port}: {e}") from None
        if opts.nodelay and (raw := w.get_extra_info("socket")) is not None:
            raw.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        c = AsyncClient(r, w, opts)
        try:
            await c._upgrade()
        except BaseException:
            w.close()
            raise
        c._reader = asyncio.get_running_loop().create_task(c._read())
        return c

    @staticmethod
    async def connect_service(name: str, rata: str | None = None) -> AsyncClient:
        """Connect to a service by name, with its settings from $RATA."""
        return await AsyncClient.connect(ClientOptions.for_service(name, rata))

    async def _fill(self, timeout: float | None, during: str) -> None:
        try:
            data = await asyncio.wait_for(self._r.read(65536), timeout)
        except asyncio.TimeoutError:
            raise RmpError("timeout", f"timed out {during}") from None
        except ssl.SSLError as e:
            raise _ssl_error(e) from None
        except OSError as e:
            raise RmpError("connect_failed", f"{e} {during}") from None
        if not data:
            if during == "connecting":
                raise RmpError("tls_mismatch", "the server closed the connection while connecting")
            raise RmpError(CLOSED, "the server closed the connection")
        self._parser.buf += data

    async def _write(self, data: bytes) -> None:
        # write() queues the whole frame at once, so frames never interleave;
        # the lock is for drain(), which only some Pythons let several tasks await.
        try:
            self._w.write(data)
            async with self._write_lock:
                await self._w.drain()
        except OSError as e:
            raise RmpError("connect_failed", f"{e} while sending") from None

    async def _upgrade(self) -> None:
        key = _wire.b64url(os.urandom(16)) + "=="
        await self._write(_wire.request(f"{self._opts.host}:{self._opts.port}", key))
        while (end := _wire.head_end(self._parser.buf)) < 0:
            if len(self._parser.buf) > _wire.MAX_HEAD:
                raise RmpError("connect_failed", "the server's upgrade response is too long")
            await self._fill(self._opts.connect_timeout, "connecting")
        why = _wire.check_response(bytes(self._parser.buf[:end]), bytes(self._parser.buf[end:]), key)
        if why:
            raise RmpError("connect_failed", f"the server refused the upgrade: {why}")
        del self._parser.buf[:end]
        if self._opts.secret:
            try:
                item = await self._next(min(1.0, self._opts.connect_timeout))
            except RmpError as e:
                if e.code != "timeout":
                    raise
                return  # No challenge: none needed.
            if isinstance(item, _Challenge):
                await self._answer(item.nonce)
            else:
                self._deliver(item)

    async def _answer(self, nonce: str) -> None:
        self.challenged = True
        if self._opts.secret:
            await self._write(_wire.encode(_wire.OP_TEXT, _wire.response(_wire.proof(self._opts.secret, nonce)).encode(), True))

    async def _next(self, timeout: float | None) -> Reply | _Challenge:
        while True:
            item = self._parser.next()
            for p in self._parser.pongs:
                await self._write(_wire.encode(_wire.OP_PONG, p, True))
            self._parser.pongs.clear()
            if item is not None:
                return item
            await self._fill(timeout, "waiting for a reply")

    async def _read(self) -> None:
        """The reader task: runs until the connection ends."""
        try:
            while True:
                item = await self._next(None)
                if isinstance(item, _Challenge):
                    await self._answer(item.nonce)
                else:
                    self._deliver(item)
        except RmpError as e:
            self._fail(e)
        except asyncio.CancelledError:
            self._fail(RmpError(CLOSED, "the connection was closed"))
            raise
        except Exception as e:  # noqa: BLE001 - whatever ends the reader ends the connection
            self._fail(RmpError("connect_failed", f"{e} while reading"))

    def _deliver(self, reply: Reply) -> None:
        if reply.id is not None:
            fut = self._pending.pop(reply.id, None)
            if fut is not None:
                if not fut.done():
                    fut.set_result(reply)
                return
            if reply.id in self._abandoned:
                self._abandoned.discard(reply.id)  # Its request stopped waiting: drop it.
                return
        self._replies.put_nowait(reply)

    def _fail(self, error: RmpError) -> None:
        """The connection is over: every waiter gets the error, and so does
        every later call."""
        if self._error is not None:
            return
        self._error = error
        for fut in self._pending.values():
            if not fut.done():
                fut.set_exception(RmpError(error.code, error.message))
        self._pending.clear()
        self._replies.put_nowait(error)
        self._w.close()

    def _check(self) -> None:
        if self._error is not None:
            raise RmpError(self._error.code, self._error.message)

    async def send(self, topic: str, id: str | None = None, content: Any = _MISSING, ignore: Iterable[str] = ()) -> None:
        """Send a request without waiting for its reply (see `recv`)."""
        self._check()
        msg = _wire.request_message(topic, id, list(ignore), _content_json(content))
        await self._write(_wire.encode(_wire.OP_TEXT, msg.encode(), True))

    async def recv(self) -> Reply:
        """The next reply no `request` is waiting for, in the order replies
        arrive: the replies to `send`."""
        try:
            item = await asyncio.wait_for(self._replies.get(), self._opts.request_timeout)
        except asyncio.TimeoutError:
            raise RmpError("timeout", "timed out waiting for a reply") from None
        if isinstance(item, RmpError):
            self._replies.put_nowait(item)  # for the next recv
            raise RmpError(item.code, item.message)
        return item

    async def request(self, topic: str, content: Any = _MISSING, ignore: Iterable[str] = ()) -> Reply:
        """Send a request with a generated id and wait for its reply. Any
        number may wait at once; cancelling one leaves the others, and the
        connection, as they were."""
        self._check()
        id = self._ids.next(topic)
        msg = _wire.request_message(topic, id, list(ignore), _content_json(content))
        fut: asyncio.Future[Reply] = asyncio.get_running_loop().create_future()
        self._pending[id] = fut  # before sending, so the reply finds it
        try:
            await self._write(_wire.encode(_wire.OP_TEXT, msg.encode(), True))
            return await asyncio.wait_for(fut, self._opts.request_timeout)
        except asyncio.TimeoutError:
            raise RmpError("timeout", f"timed out waiting for the reply to {topic!r}") from None
        finally:
            if self._pending.pop(id, None) is not None:
                self._abandoned.add(id)  # If its reply comes later, drop it.

    async def status(self) -> ServiceStatus:
        """Ask for the service's status; see Client.status."""
        return reply_status(await self.request(STATUS_TOPIC))

    async def close(self) -> None:
        """Close the connection. Waiting requests raise RmpError `closed`."""
        if self._error is None:
            try:
                await self._write(_wire.encode(_wire.OP_CLOSE, _wire.close_payload(_wire.CLOSE_NORMAL), True))
            except RmpError:
                pass
        if self._reader is not None and not self._reader.done():
            self._reader.cancel()
            await asyncio.wait([self._reader])
        self._fail(RmpError(CLOSED, "the connection was closed"))
        try:
            await asyncio.wait_for(self._w.wait_closed(), 1.0)
        except (asyncio.TimeoutError, OSError, ssl.SSLError):
            pass

    async def __aenter__(self) -> AsyncClient:
        return self

    async def __aexit__(self, *exc: object) -> None:
        await self.close()
