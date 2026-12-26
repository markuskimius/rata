"""An RMP server: one thread per connection, a pool for slow handlers.

    server = Server(ServerOptions(service="HELLO", listen=["127.0.0.1:7768"]))

    @server.topic("hello")
    def hello(req):
        checks = req.checks()
        if req.content is None:
            checks.warn("empty", "no name given")
        if (stop := checks.finish()) is not None:
            return stop
        return f"hello, {req.content}"   # any JSON value; or a Reply

    server.start()

Handlers may run on several threads at once. An exception in a handler
becomes a `handler_failed` reply.
"""

from __future__ import annotations

import ipaddress
import json
import socket
import ssl
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from typing import Any, Callable, TypeVar, overload

from . import _wire
from .config import ServerOptions
from .errors import Issue, Reply
from .status import TOPIC as STATUS_TOPIC
from .status import ServiceStatus

BUILTIN_TOPICS = ("info", "ping")


class Checks:
    """Warnings and errors found while checking a request. Check everything
    first, then call `finish`, and act only if it returns None."""

    def __init__(self, ignore: list[str]):
        self._ignore = ignore
        self.issues: list[Issue] = []

    def warn(self, code: str, message: str, detail: Any = None) -> "Checks":
        self.issues.append(Issue("warn", code, message, detail))
        return self

    def error(self, code: str, message: str, detail: Any = None) -> "Checks":
        self.issues.append(Issue("error", code, message, detail))
        return self

    def finish(self) -> Reply | None:
        """None if the request may go ahead, else the reply to return."""
        left = [i for i in self.issues if i.level == "error" or i.code not in self._ignore]
        return Reply.issues(left) if left else None


class Request:
    """A request, as a handler sees it."""

    def __init__(self, topic: str, id: str | None, content_json: str | None, ignore: list[str], secret: str | None, peer: Any):
        self.topic, self.id, self.content_json = topic, id, content_json
        self.ignore, self.secret, self.peer = ignore, secret, peer

    @property
    def content(self) -> Any:
        """The content, parsed (None if there is none)."""
        return None if self.content_json is None else json.loads(self.content_json)

    def ignored(self, code: str) -> bool:
        return code in self.ignore

    def checks(self) -> Checks:
        return Checks(self.ignore)


Handler = Callable[[Request], Any]
"""A topic's handler: a Request in; any JSON value, None, or a Reply out."""
StatusHandler = Callable[[], ServiceStatus]
"""The status handler: no arguments; a ServiceStatus out."""

_H = TypeVar("_H", bound=Handler)
_S = TypeVar("_S", bound=StatusHandler)


def _parse_addr(addr: str) -> tuple[str, int]:
    host, _, port = addr.rpartition(":")
    return host.strip("[]"), int(port)


def _loopback(peer: Any) -> bool:
    try:
        return ipaddress.ip_address(peer[0]).is_loopback
    except (ValueError, TypeError, IndexError):
        return False


def _drain(sock: socket.socket, limit: float = 2.0) -> None:
    """After a close frame, read until the client closes (or `limit`
    seconds), so input it was still sending doesn't make the system reset
    the connection before the client reads the close."""
    end = time.monotonic() + limit
    try:
        while (left := end - time.monotonic()) > 0:
            sock.settimeout(left)
            if not sock.recv(65536):
                return
    except (OSError, ssl.SSLError):
        pass


class _Conn:
    def __init__(self, server: "Server", sock: socket.socket, peer: Any):
        self.server, self.sock, self.peer = server, sock, peer
        self.lock = threading.Lock()
        self.inflight = 0
        self.closing = False
        self.pending: str | None = None  # the nonce, while a response is due
        self.secret: str | None = None

    def send(self, data: bytes) -> None:
        with self.lock:
            if self.closing:
                return
            try:
                self.sock.sendall(data)
            except OSError:
                self.closing = True

    def message(self, text: str) -> None:
        self.send(_wire.encode(_wire.OP_TEXT, text.encode(), False))

    def close(self, code: int, reason: str = "") -> None:
        self.send(_wire.encode(_wire.OP_CLOSE, _wire.close_payload(code, reason), False))
        with self.lock:
            self.closing = True

    def abort(self, code: str, message: str, close_code: int) -> None:
        self.message(_wire.abort(code, message))
        self.close(close_code, message)


class Server:
    """An RMP server."""

    def __init__(self, options: ServerOptions | None = None):
        self.options = options or ServerOptions()
        self._topics: dict[str, tuple[Handler, bool]] = {}
        self._listeners: list[socket.socket] = []
        self._conns: set[_Conn] = set()
        self._conns_lock = threading.Lock()
        self._stopping = False
        self._pool: ThreadPoolExecutor | None = None
        self._info = b"{}"

    @overload
    def topic(self, name: str, handler: None = None, *, slow: bool = False) -> Callable[[_H], _H]: ...
    @overload
    def topic(self, name: str, handler: _H, *, slow: bool = False) -> _H: ...

    def topic(self, name: str, handler: Handler | None = None, *, slow: bool = False) -> Any:
        """Answer `name` with `handler` (also usable as a decorator). A slow
        handler runs on a worker thread, so it can't hold up other clients."""

        def add(h: Handler) -> Handler:
            if not _wire.valid_topic(name):
                raise ValueError(f"{name!r} is not a valid topic name (letters, digits, and _)")
            if name in BUILTIN_TOPICS:
                raise ValueError(f"{name!r} is a built-in topic")
            if name in self._topics:
                raise ValueError(f"topic {name!r} is already defined")
            self._topics[name] = (h, slow)
            return h

        return add(handler) if handler is not None else add

    @overload
    def status(self, handler: None = None, *, slow: bool = False) -> Callable[[_S], _S]: ...
    @overload
    def status(self, handler: _S, *, slow: bool = False) -> _S: ...

    def status(self, handler: StatusHandler | None = None, *, slow: bool = False) -> Any:
        """Answer the `status` topic with what `handler()` returns, a
        ServiceStatus (also usable as a decorator). A handler that returns
        anything else, or raises, gives a `handler_failed` reply."""

        def add(h: StatusHandler) -> StatusHandler:
            def answer(req: Request) -> Any:
                st = h()
                if not isinstance(st, ServiceStatus):
                    raise TypeError("the status handler must return a ServiceStatus")
                return st.to_json()

            self.topic(STATUS_TOPIC, answer, slow=slow)
            return h

        return add(handler) if handler is not None else add

    def start(self) -> "Server":
        o = self.options
        if any(slow for _, slow in self._topics.values()):
            self._pool = ThreadPoolExecutor(max_workers=max(1, o.workers), thread_name_prefix="rmp-worker")
        self._info = _wire.dumps(
            {
                "service": o.service,
                "server": o.server,
                "max_message": o.max_message,
                "max_inflight": o.max_inflight,
                "topics": sorted([*self._topics, *BUILTIN_TOPICS]),
            }
        ).encode()
        for addr in o.listen:
            host, port = _parse_addr(addr)
            family = socket.AF_INET6 if ":" in host else socket.AF_INET
            s = socket.socket(family, socket.SOCK_STREAM)
            if hasattr(socket, "SO_EXCLUSIVEADDRUSE"):
                s.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
            else:
                s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            if family == socket.AF_INET6:
                s.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
            try:
                s.bind((host, port))
            except OSError:
                s.close()
                self.stop()
                raise
            s.listen(128)
            self._listeners.append(s)
            threading.Thread(target=self._accept, args=(s,), daemon=True, name=f"rmp-accept-{addr}").start()
        return self

    @property
    def local_addrs(self) -> list[tuple[Any, ...]]:
        """The addresses listened on (port 0 replaced by the port given)."""
        return [s.getsockname() for s in self._listeners]

    def port(self, index: int = 0) -> int:
        """The port of listen address `index`."""
        port: int = self.local_addrs[index][1]
        return port

    def stop(self) -> None:
        """Stop: clients get an abort (shutdown), and connections close."""
        self._stopping = True
        for s in self._listeners:
            try:
                s.close()
            except OSError:
                pass
        with self._conns_lock:
            conns = list(self._conns)
        what = f"{self.options.service} is stopping" if self.options.service else "the service is stopping"
        for c in conns:
            c.abort("shutdown", what, _wire.CLOSE_GOING_AWAY)
            try:
                c.sock.close()
            except OSError:
                pass
        if self._pool:
            self._pool.shutdown(wait=False, cancel_futures=True)

    def __enter__(self) -> "Server":
        return self.start()

    def __exit__(self, *exc: object) -> None:
        self.stop()

    # ------------------------------------------------------------ connections

    def _accept(self, listener: socket.socket) -> None:
        while not self._stopping:
            try:
                sock, peer = listener.accept()
            except OSError:
                return
            threading.Thread(target=self._serve, args=(sock, peer), daemon=True).start()

    def _serve(self, sock: socket.socket, peer: Any) -> None:
        o = self.options
        try:
            sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            sock.settimeout(o.handshake_timeout)
            first = sock.recv(1, socket.MSG_PEEK)
            if not first:
                return sock.close()
            if first[0] == 0x16:
                if o.tls is None:
                    return sock.close()  # A TLS client: say so by closing.
                sock = o.tls.wrap_socket(sock, server_side=True)
            elif o.tls is not None and not _loopback(peer):
                return sock.close()  # Plain is only for clients on this machine.
        except (OSError, ssl.SSLError):
            return sock.close()
        c = _Conn(self, sock, peer)
        with self._conns_lock:
            self._conns.add(c)
        try:
            self._run(c)
            if c.closing:
                _drain(sock)
        except (OSError, ssl.SSLError):
            pass
        finally:
            with self._conns_lock:
                self._conns.discard(c)
            try:
                sock.close()
            except OSError:
                pass

    def _run(self, c: _Conn) -> None:
        o = self.options
        buf = bytearray()
        while (end := _wire.head_end(buf)) < 0:
            if len(buf) > _wire.MAX_HEAD:
                c.sock.sendall(b"HTTP/1.1 431 Request Header Fields Too Large\r\nConnection: close\r\n\r\n")
                return
            data = c.sock.recv(65536)
            if not data:
                return
            buf += data
        ok, resp = _wire.accept(bytes(buf[:end]))
        del buf[:end]
        if not ok:
            c.sock.sendall(resp)
            return
        deadline = None
        if o.secrets:
            c.pending = _wire.nonce()
            resp += _wire.encode(_wire.OP_TEXT, _wire.challenge(c.pending).encode(), False)
            deadline = time.monotonic() + o.handshake_timeout
        c.send(resp)
        pinged, last = False, time.monotonic()
        while not c.closing and not self._stopping:
            if not self._frames(c, buf):
                break
            if c.closing:
                break
            if c.pending is not None and deadline is not None:
                left = deadline - time.monotonic()
                if left <= 0:
                    c.close(_wire.CLOSE_HANDSHAKE_TIMEOUT, "no response to the challenge")
                    break
                c.sock.settimeout(left)
            else:
                c.sock.settimeout(o.ping if o.ping > 0 else None)
            try:
                data = c.sock.recv(65536)
            except socket.timeout:
                if c.pending is None and o.ping > 0 and not pinged and time.monotonic() - last >= o.ping:
                    c.send(_wire.encode(_wire.OP_PING, b"", False))
                    pinged = True
                continue
            if not data:
                break
            buf += data
            pinged, last = False, time.monotonic()

    def _frames(self, c: _Conn, buf: bytearray) -> bool:
        """Handle the complete frames in `buf`. False when the connection ends."""
        while not c.closing:
            try:
                f = _wire.decode(buf, True, self.options.max_message)
            except _wire.FrameError as e:
                if e.code == _wire.CLOSE_TOO_BIG:
                    c.abort("too_large", f"message of {e.size} bytes exceeds {self.options.max_message}", e.code)
                else:
                    c.close(e.code, str(e))
                return False
            if f is None:
                return True
            op, payload = f
            if op == _wire.OP_TEXT:
                self._message(c, payload)
            elif op == _wire.OP_PING:
                c.send(_wire.encode(_wire.OP_PONG, payload, False))
            elif op == _wire.OP_CLOSE:
                c.close(_wire.close_code(payload) or _wire.CLOSE_NORMAL)
                return False
            elif op == _wire.OP_BINARY:
                c.close(_wire.CLOSE_UNSUPPORTED, "RMP uses text frames only")
                return False
        return False

    def _message(self, c: _Conn, payload: bytes) -> None:
        try:
            m = json.loads(payload)
        except ValueError as e:
            return c.abort("invalid_json", str(e), _wire.CLOSE_INVALID_DATA)
        kind = m.get("type") if isinstance(m, dict) else None
        if kind == "response":
            if c.pending is None:
                return
            p = m.get("proof")
            name = _wire.verify(self.options.secrets, c.pending, p) if isinstance(p, str) else None
            if name is None:
                return c.abort("auth_invalid", "no secret matches the response", _wire.CLOSE_AUTH_FAILED)
            c.pending, c.secret = None, name
        elif kind == "request":
            if c.pending is not None:
                return c.abort("auth_required", "this service requires a secret", _wire.CLOSE_AUTH_FAILED)
            self._request(c, m)
        else:
            what = f"unknown message type {kind!r}" if isinstance(kind, str) else "a message without a string type"
            c.abort("unknown_type", what, _wire.CLOSE_POLICY)

    def _request(self, c: _Conn, m: dict[str, Any]) -> None:
        topic, id, ignore = m.get("topic"), m.get("id"), m.get("ignore", [])
        rid = id if isinstance(id, str) else None
        rtopic = topic if isinstance(topic, str) else None

        def bad(msg: str) -> None:
            c.message(_wire.reply_issues(rtopic, rid, [Issue("error", "invalid_message", msg).to_json()]))

        if topic is None:
            return bad("'topic' is missing")
        if rtopic is None:
            return bad("'topic' must be a string")
        if id is not None and rid is None:
            return bad("'id' must be a string")
        if not (isinstance(ignore, list) and all(isinstance(i, str) for i in ignore)):
            return bad("'ignore' must be a list of strings")
        if topic == "ping":
            return c.message(_wire.reply_ok(topic, rid, None))
        if topic == "info":
            return c.message(_wire.reply_ok(topic, rid, self._info.decode()))
        found = self._topics.get(topic)
        if found is None:
            return c.message(_wire.reply_issues(topic, rid, [Issue("error", "unknown_topic", f"no topic {topic!r}").to_json()]))
        handler, slow = found
        content_json = _wire.dumps(m["content"]) if "content" in m else None
        req = Request(topic, rid, content_json, ignore, c.secret, c.peer)
        if not slow:
            return self._reply(c, req, handler)
        with c.lock:
            busy = c.inflight >= self.options.max_inflight
            if not busy:
                c.inflight += 1
        if busy:
            msg = f"{self.options.max_inflight} requests already waiting"
            return c.message(_wire.reply_issues(topic, rid, [Issue("error", "busy", msg).to_json()]))

        def run() -> None:
            try:
                self._reply(c, req, handler)
            finally:
                with c.lock:
                    c.inflight -= 1

        assert self._pool is not None
        self._pool.submit(run)

    def _reply(self, c: _Conn, req: Request, handler: Handler) -> None:
        try:
            result = handler(req)
            reply = result if isinstance(result, Reply) else Reply.ok() if result is None else Reply.ok(result)
        except Exception as e:  # noqa: BLE001 - a handler's failure goes to the client
            reply = Reply.failure("handler_failed", str(e) or f"the {req.topic!r} handler failed")
        if reply.status == "ok":
            c.message(_wire.reply_ok(req.topic, req.id, reply.content_json))
        else:
            c.message(_wire.reply_issues(req.topic, req.id, [i.to_json() for i in reply.error]))
