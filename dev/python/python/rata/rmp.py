"""RMP, the rata messaging protocol: a client (blocking and asyncio) and a
server, on rata's own implementation (the `rata` crate's).

    server = Server(ServerOptions(service="HELLO", listen=["127.0.0.1:7771"]))

    @server.topic("hello")
    def hello(req):
        return f"hello, {req.content}"

    server.start()
    with Client.connect(ClientOptions("127.0.0.1", 7771)) as client:
        print(client.request("hello", "world").content)   # hello, world
    server.stop()

The protocol is described in docs/reference/rmp-protocol.md in the rata
repository, and this module in docs/develop/python/rmp.md.
"""

from __future__ import annotations

import asyncio
import atexit
import dataclasses
import functools
import json
import os
import threading
import weakref
from collections.abc import Iterable
from dataclasses import dataclass, field
from typing import Any, Callable, Literal, TypeVar, Union, overload

from . import _rata
from ._errors import RmpError
from ._install import LEVELS, Level

DEFAULT_PORT: int = _rata.DEFAULT_PORT
"""RMP's port, 7767."""
SUBPROTOCOL: str = _rata.SUBPROTOCOL
"""The WebSocket subprotocol, `rmp.1+json`."""
STATUS_TOPIC = "status"
"""The `status` topic's name (a rata convention, not a built-in topic)."""

IssueLevel = Literal["warn", "error"]
"""An issue's level."""
Want = Literal["primary", "local", "any"]
"""In a cluster, which node's copy of a service a client wants: the one on
the PRIMARY node (followed across failovers), the one on the node it
connects to, or any that answers."""

ClientTls = _rata.ClientTls
"""TLS settings for a client (from `client_tls`): which authorities it trusts."""
ServerTls = _rata.ServerTls
"""TLS settings for a server (from `server_tls`): its certificate and key."""

_MISSING: Any = object()

# ---------------------------------------------------------------- replies


@dataclass
class Issue:
    """One entry of a reply's error list."""

    level: IssueLevel
    code: str
    message: str
    detail: Any = None

    def to_json(self) -> dict[str, Any]:
        d: dict[str, Any] = {"level": self.level, "code": self.code, "message": self.message}
        if self.detail is not None:
            d["detail"] = self.detail
        return d


@dataclass
class Reply:
    """A reply. On a client, what came back; in a handler, what to send."""

    status: Level = "ok"
    topic: str | None = None
    id: str | None = None
    content_json: str | None = None
    error: list[Issue] = field(default_factory=list)

    @property
    def content(self) -> Any:
        """The content, parsed (None if there is none)."""
        return None if self.content_json is None else json.loads(self.content_json)

    @staticmethod
    def ok(content: Any = _MISSING) -> Reply:
        """An ok reply, with `content` (any JSON value) if given."""
        return Reply("ok", content_json=None if content is _MISSING else _dumps(content, "handler_failed"))

    @staticmethod
    def raw(content_json: str) -> Reply:
        """An ok reply whose content is already JSON (sent as is, once
        checked)."""
        return Reply("ok", content_json=content_json)

    @staticmethod
    def failure(code: str, message: str, detail: Any = None) -> Reply:
        """A reply with one error."""
        return Reply.issues([Issue("error", code, message, detail)])

    @staticmethod
    def issues(issues: list[Issue]) -> Reply:
        """A reply with these issues: status `error` if any is an error,
        else `warn` (`ok` if there are none)."""
        if not issues:
            return Reply.ok()
        status: Level = "error" if any(i.level == "error" for i in issues) else "warn"
        return Reply(status, error=list(issues))


def _dumps(value: Any, code: str) -> str:
    try:
        return json.dumps(value, ensure_ascii=False, allow_nan=False)
    except (TypeError, ValueError) as e:
        raise RmpError(code, f"the content isn't JSON: {e}") from None


def _content_json(content: Any) -> str | None:
    return None if content is _MISSING else _dumps(content, "invalid_content")


_ReplyTuple = tuple[str, Union[str, None], Union[str, None], Union[str, None], list[tuple[str, str, str, Union[str, None]]]]


def _reply(t: _ReplyTuple) -> Reply:
    status, topic, id, content_json, issues = t
    return Reply(
        status,  # type: ignore[arg-type]
        topic,
        id,
        content_json,
        [Issue(lv, c, m, None if d is None else json.loads(d)) for lv, c, m, d in issues],  # type: ignore[arg-type]
    )


# ---------------------------------------------------------------- status


@dataclass
class ServiceStatus:
    """A service's status, by the `status` topic convention: its level, a
    one-line summary, and its own fields (never `level` or `summary`).

        @server.status
        def status():
            return ServiceStatus.warn("price feed 4s behind", lag_ms=4120)

        client.status()   # ServiceStatus(level="warn", summary=..., fields={"lag_ms": 4120})
    """

    level: Level
    summary: str = ""
    fields: dict[str, Any] = field(default_factory=dict)

    def __post_init__(self) -> None:
        if self.level not in LEVELS:
            raise ValueError(f"level must be one of {', '.join(LEVELS)}, not {self.level!r}")
        self.summary = " ".join(str(self.summary).split())
        self.fields = {k: v for k, v in self.fields.items() if k not in ("level", "summary")}

    @staticmethod
    def ok(summary: str = "", /, **fields: Any) -> ServiceStatus:
        return ServiceStatus("ok", summary, fields)

    @staticmethod
    def warn(summary: str = "", /, **fields: Any) -> ServiceStatus:
        return ServiceStatus("warn", summary, fields)

    @staticmethod
    def error(summary: str = "", /, **fields: Any) -> ServiceStatus:
        return ServiceStatus("error", summary, fields)

    def to_json(self) -> dict[str, Any]:
        """The object the `status` topic returns."""
        return {**self.fields, "level": self.level, "summary": self.summary}

    @staticmethod
    def parse(content: Any) -> ServiceStatus:
        """Read a `status` reply's content (already parsed from JSON).
        Raises RmpError `invalid_status` without a valid `level`."""
        try:
            text = json.dumps(content)
        except (TypeError, ValueError):
            raise RmpError("invalid_status", "the status reply is not a JSON object") from None
        return ServiceStatus._of(_rata.parse_status(text))

    @staticmethod
    def _of(t: tuple[str, str, str]) -> ServiceStatus:
        level, summary, fields = t
        return ServiceStatus(level, summary, json.loads(fields))  # type: ignore[arg-type]


def _status_of(reply: Reply) -> ServiceStatus:
    """The ServiceStatus in a reply to `status`, or the RmpError of its
    first issue (`unknown_topic` when the service offers none)."""
    if reply.status != "ok":
        if not reply.error:
            raise RmpError("handler_failed", "the status request failed")
        raise RmpError(reply.error[0].code, reply.error[0].message)
    return ServiceStatus._of(_rata.parse_status(reply.content_json))


# ---------------------------------------------------------------- nodes


@dataclass(frozen=True)
class NodeInfo:
    """In a cluster, the node of the server a client is connected to, as the
    server reported it when the client connected."""

    cluster: str
    node: str
    state: str
    """Such as `PRIMARY`."""
    epoch: int
    primary: str | None = None
    """The node that is PRIMARY, as far as the server's node knows (None
    when the server didn't say)."""

    @property
    def is_primary(self) -> bool:
        return self.state == "PRIMARY"


def _node(t: tuple[str, str, str, int, str | None] | None) -> NodeInfo | None:
    return None if t is None else NodeInfo(*t)


# ---------------------------------------------------------------- TLS, secrets, ids


def client_tls(ca_file: str | os.PathLike[str] | None = None, own_dir: str | os.PathLike[str] | None = None) -> ClientTls:
    """TLS for a client. With `ca_file`, trust only the authorities in it;
    otherwise the operating system's, plus `ca.crt` in `own_dir` if given.
    Raises RmpError `invalid_argument` if a file can't be read."""
    return _rata.client_tls(
        None if ca_file is None else os.fspath(ca_file),
        None if own_dir is None else os.fspath(own_dir),
    )


def server_tls(cert_file: str | os.PathLike[str], key_file: str | os.PathLike[str]) -> ServerTls:
    """TLS for a server, from a PEM certificate chain and private key."""
    return _rata.server_tls(os.fspath(cert_file), os.fspath(key_file))


def read_secrets(path: str | os.PathLike[str]) -> list[str]:
    """The secrets in a .secret file (one per line; # comments and blank
    lines ignored), in order. A client proves the first; a server accepts
    any. Raises RmpError `invalid_argument` if the file can't be read, holds
    no secret, or holds a line that isn't one."""
    return _rata.read_secrets(os.fspath(path))


def new_secret() -> str:
    """A new secret's text (`rmp1_...`)."""
    return _rata.new_secret()


def proof(secret: str, nonce: str) -> str:
    """The proof of `secret` for a challenge's `nonce`
    (docs/reference/rmp-protocol.md, "Secrets")."""
    return _rata.proof(secret, nonce)


def default_id_prefix(user: str | None = None) -> Callable[[str], str]:
    """The placeholder default prefix of generated ids: two characters from
    the user account (this process's if None) and two from the topic."""
    return lambda topic: _rata.default_id_prefix(user, topic)


class IdGen:
    """Makes request ids: a 4-character prefix, a counter (one per process,
    shared with every client's), and a partition letter (`RMP_PARTITION`,
    or `A`). Nothing should read meaning from a prefix."""

    def __init__(self, prefix: Callable[[str], str] | None = None, partition: str | None = None):
        p = _rata.env_partition() if partition is None else partition
        if not (len(p) == 1 and "A" <= p <= "Z"):
            raise ValueError("partition must be A to Z")
        self.prefix = prefix or default_id_prefix()
        self.partition = p

    def next(self, topic: str) -> str:
        return _rata.next_id(self.prefix(topic), self.partition)


# ---------------------------------------------------------------- options

_tls_cache: dict[tuple[str, str, float], ClientTls] = {}
_tls_lock = threading.Lock()


def _mtime(path: str) -> float:
    try:
        return os.stat(path).st_mtime
    except OSError:
        return -1.0


def _cached_tls(kind: str, path: str) -> ClientTls:
    """Client TLS, kept while its file is unchanged: loading the operating
    system's authorities takes a while."""
    stamp = _mtime(os.path.join(path, "ca.crt") if kind == "default" else path)
    key = (kind, path, stamp)
    with _tls_lock:
        tls = _tls_cache.get(key)
    if tls is None:
        tls = client_tls(ca_file=path) if kind == "file" else client_tls(own_dir=path or None)
        with _tls_lock:
            _tls_cache[key] = tls
    return tls


@dataclass
class ClientOptions:
    """How a client connects.

    `tls` is "plain" (no TLS), "default" (the operating system's authorities,
    plus ca.crt in `own_ca_dir`), the path of a PEM file whose authorities
    alone are trusted, or a `ClientTls` from `client_tls`.

    In a cluster, `want` says which node's copy of the service to connect to
    (None says nothing), `alternates` are the other places (host and port)
    to try after `host` and `port` until one serves what `want` asks for,
    `min_epoch` is the lowest epoch a primary may have, and
    `reconnect_timeout` (seconds, or None for no reconnecting) makes the
    client follow the primary: it connects again to the new one, and new
    requests wait up to that long meanwhile (then `no_primary`).
    `for_service` sets them all in a cluster install.
    """

    host: str
    port: int = DEFAULT_PORT
    tls: str | ClientTls = "plain"
    own_ca_dir: str | None = None
    secret: str | None = None
    connect_timeout: float = 5.0
    request_timeout: float = 10.0
    max_message: int = 1 << 20
    partition: str | None = None
    nodelay: bool = True
    want: Want | None = None
    alternates: list[tuple[str, int]] = field(default_factory=list)
    min_epoch: int = 0
    reconnect_timeout: float | None = None
    _tuning: _rata.Tuning | None = field(default=None, repr=False, compare=False)

    def local_only(self) -> ClientOptions:
        """A copy for this place's copy of the service only, whatever its
        node's state: `want` "local", no alternates, no reconnecting."""
        return dataclasses.replace(self, want="local", alternates=[], reconnect_timeout=None)

    def client_tls(self) -> ClientTls | None:
        """The TLS settings `tls` stands for (None for "plain")."""
        if isinstance(self.tls, ClientTls):
            return self.tls
        if self.tls == "plain":
            return None
        if self.tls == "default":
            return _cached_tls("default", self.own_ca_dir or "")
        return _cached_tls("file", self.tls)

    def _args(self) -> tuple[Any, ...]:
        return (
            self.host,
            self.port,
            self.client_tls(),
            self.secret,
            self.connect_timeout,
            self.request_timeout,
            self.max_message,
            self.partition,
            self._tuning,
            self.nodelay,
            (self.want, list(self.alternates), self.min_epoch, self.reconnect_timeout),
        )

    @staticmethod
    def for_service(name: str, rata: str | os.PathLike[str] | None = None) -> ClientOptions:
        """Options for the service `name` (matched as rata's commands match
        names) with its settings from the rata install in `rata` (default:
        `$RATA`): a remote service's host, or loopback for a local one; its
        port, TLS, the secret to prove, and timeouts; in a cluster, which
        node's copy it wants and the service's other nodes. Raises RmpError
        `invalid_argument` if there is no such service, or it doesn't serve
        RMP."""
        d = _rata.client_settings(None if rata is None else os.fspath(rata), name)
        return ClientOptions(
            host=d["host"],
            port=d["port"],
            tls=d["tls"] if d["tls"] is not None else "plain",
            own_ca_dir=d["own_ca_dir"],
            secret=d["secret"],
            connect_timeout=d["connect_timeout"],
            request_timeout=d["request_timeout"],
            max_message=d["max_message"],
            nodelay=d["nodelay"],
            want=d["want"],
            alternates=d["alternates"],
            min_epoch=d["min_epoch"],
            reconnect_timeout=d["reconnect_timeout"],
            _tuning=d["tuning"],
        )


@dataclass
class ServerOptions:
    """How a server runs. `server` is what the `info` topic reports as the
    program (by default `rata-dev X.Y.Z (python)`); `secrets` are
    (name, text) pairs, the name being what handlers see as `req.secret`."""

    service: str = ""
    server: str = field(default_factory=_rata.default_server_name)
    listen: list[str] = field(default_factory=lambda: [f"127.0.0.1:{DEFAULT_PORT}"])
    tls: ServerTls | None = None
    secrets: list[tuple[str, str]] = field(default_factory=list)
    max_message: int = 1 << 20
    max_inflight: int = 64
    handshake_timeout: float = 5.0
    ping: float = 30.0
    workers: int = 2
    busy_poll: bool = False
    _base: _rata.ServerBase | None = field(default=None, repr=False, compare=False)

    @staticmethod
    def for_service(name: str, rata: str | os.PathLike[str] | None = None) -> ServerOptions:
        """Options for serving the local service `name` with its settings
        from the rata install in `rata` (default: `$RATA`): where to listen,
        TLS, secrets, and limits. A server started with them picks up new
        TLS settings and secrets from its next connection after `rata
        install`. In a cluster install, the server follows its node's
        state, reports it to clients, and refuses those that want the
        primary while its node isn't PRIMARY. Raises RmpError
        `invalid_argument` if the service isn't configured, is remote, or
        has no port."""
        b = _rata.server_settings(None if rata is None else os.fspath(rata), name)
        return ServerOptions(
            service=b.service,
            listen=b.listen,
            tls=b.tls,
            secrets=b.secrets,
            max_message=b.max_message,
            max_inflight=b.max_inflight,
            handshake_timeout=b.handshake_timeout,
            ping=b.ping,
            workers=b.workers,
            busy_poll=b.busy_poll,
            _base=b,
        )


# ---------------------------------------------------------------- what is left running at exit

_live: weakref.WeakSet[Any] = weakref.WeakSet()


@atexit.register
def _stop_all() -> None:
    """Stop servers and close connections still open, while their threads
    can still call into Python."""
    for x in list(_live):
        try:
            x._end_at_exit()
        except Exception:  # noqa: BLE001 - exiting anyway
            pass


# ---------------------------------------------------------------- clients


class Client:
    """A blocking connection to an RMP service. Use it from one thread at
    a time (calls from several take turns)."""

    def __init__(self, native: _rata.Client):
        self._c = native

    @staticmethod
    def connect(opts: ClientOptions) -> Client:
        """Connect, upgrade, and answer the challenge if there is one."""
        return Client(_rata.Client.connect(*opts._args()))

    @staticmethod
    def connect_service(name: str, rata: str | os.PathLike[str] | None = None) -> Client:
        """Connect to a service by name, with its settings from $RATA (or
        the install in `rata`)."""
        return Client.connect(ClientOptions.for_service(name, rata))

    @property
    def challenged(self) -> bool:
        """Whether the service asked for a secret."""
        return self._c.challenged

    def send(self, topic: str, id: str | None = None, content: Any = _MISSING, ignore: Iterable[str] = ()) -> None:
        """Send a request without waiting for its reply (see `recv`)."""
        self._c.send(topic, id, _content_json(content), list(ignore))

    def recv(self) -> Reply:
        """The next reply, in the order replies arrive."""
        return _reply(self._c.recv())

    def request(self, topic: str, content: Any = _MISSING, ignore: Iterable[str] = ()) -> Reply:
        """Send a request with a generated id and wait for its reply."""
        return _reply(self._c.request(topic, _content_json(content), list(ignore)))

    def status(self) -> ServiceStatus:
        """Ask for the service's status (the `status` topic convention).
        Raises RmpError `unknown_topic` if it offers none, `invalid_status`
        if its answer has no valid level."""
        return ServiceStatus._of(self._c.status())

    @property
    def node(self) -> NodeInfo | None:
        """In a cluster, the server's node, as it said when the client
        connected (or last reconnected); None outside a cluster."""
        return _node(self._c.node())

    def close(self) -> None:
        """Close the connection. Later calls raise RmpError `closed`."""
        self._c.close()

    def __enter__(self) -> Client:
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()


class AsyncClient:
    """An asyncio connection to an RMP service: the same calls as `Client`,
    awaited, and `async with`.

    A thread of its own reads and writes the connection and hands each
    reply to the `request` waiting for its id, so any number of `request`
    calls may be awaited at once (as with `asyncio.gather`), from any task
    of the event loop that connected. Replies to `send` (and any reply no
    `request` waits for) go to `recv`, in the order they arrive. When the
    connection ends, every waiting `request` and `recv` raises the same
    RmpError.
    """

    def __init__(self, native: _rata.SharedClient, opts: ClientOptions, loop: asyncio.AbstractEventLoop):
        self._c = native
        self._opts = opts
        self._loop = loop
        self._replies: asyncio.Queue[Reply | RmpError] = asyncio.Queue()

    @staticmethod
    async def connect(opts: ClientOptions) -> AsyncClient:
        """Connect, upgrade, and answer the challenge if there is one."""
        loop = asyncio.get_running_loop()
        native = await loop.run_in_executor(None, functools.partial(_rata.SharedClient.connect, *opts._args()))
        c = AsyncClient(native, opts, loop)
        native.on_unclaimed(c._unclaimed)
        _live.add(c)
        return c

    @staticmethod
    async def connect_service(name: str, rata: str | os.PathLike[str] | None = None) -> AsyncClient:
        """Connect to a service by name, with its settings from $RATA (or
        the install in `rata`)."""
        loop = asyncio.get_running_loop()
        opts = await loop.run_in_executor(None, ClientOptions.for_service, name, rata)
        return await AsyncClient.connect(opts)

    @property
    def challenged(self) -> bool:
        """Whether the service asked for a secret."""
        return self._c.challenged

    def _soon(self, f: Callable[..., None], *args: Any) -> None:
        """Run `f` on the event loop (from the client's I/O thread)."""
        try:
            self._loop.call_soon_threadsafe(f, *args)
        except RuntimeError:
            pass  # The loop is closed: nobody is waiting.

    def _unclaimed(self, item: _ReplyTuple | RmpError) -> None:
        self._soon(self._replies.put_nowait, item if isinstance(item, RmpError) else _reply(item))

    @staticmethod
    def _settle(fut: asyncio.Future[Reply], item: _ReplyTuple | RmpError) -> None:
        if fut.done():
            return
        if isinstance(item, RmpError):
            fut.set_exception(RmpError(item.code, item.message))
        else:
            fut.set_result(_reply(item))

    async def send(self, topic: str, id: str | None = None, content: Any = _MISSING, ignore: Iterable[str] = ()) -> None:
        """Send a request without waiting for its reply (see `recv`)."""
        self._c.send(topic, id, _content_json(content), list(ignore))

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
        fut: asyncio.Future[Reply] = self._loop.create_future()
        id = self._c.request_then(topic, _content_json(content), list(ignore), lambda item: self._soon(self._settle, fut, item))
        try:
            return await asyncio.wait_for(fut, self._opts.request_timeout)
        except asyncio.TimeoutError:
            raise RmpError("timeout", f"timed out waiting for the reply to {topic!r}") from None
        finally:
            if not fut.done() or fut.cancelled():
                self._c.cancel(id)  # If its reply comes later, drop it.

    async def status(self) -> ServiceStatus:
        """Ask for the service's status; see Client.status."""
        return _status_of(await self.request(STATUS_TOPIC))

    @property
    def node(self) -> NodeInfo | None:
        """In a cluster, the server's node, as it said when the client
        connected (or last reconnected); None outside a cluster."""
        return _node(self._c.node())

    @property
    def follows(self) -> bool:
        """Whether it follows the primary (`reconnect_timeout`): when its
        connection ends, or a reply says `not_primary`, it connects again to
        the new primary on its own thread. Requests in flight then fail,
        and are never sent again; new ones wait up to `reconnect_timeout`."""
        return self._c.follows

    async def close(self) -> None:
        """Close the connection. Waiting requests raise RmpError `closed`."""
        self._c.close()
        await asyncio.sleep(0)  # let the waiting requests hear of it

    def _end_at_exit(self) -> None:
        self._c.close()

    async def __aenter__(self) -> AsyncClient:
        return self

    async def __aexit__(self, *exc: object) -> None:
        await self.close()


# ---------------------------------------------------------------- server


class Checks:
    """Warnings and errors found while checking a request. Check everything
    first, then call `finish`, and act only if it returns None."""

    def __init__(self, ignore: list[str]):
        self._ignore = ignore
        self.issues: list[Issue] = []

    def warn(self, code: str, message: str, detail: Any = None) -> Checks:
        self.issues.append(Issue("warn", code, message, detail))
        return self

    def error(self, code: str, message: str, detail: Any = None) -> Checks:
        self.issues.append(Issue("error", code, message, detail))
        return self

    def finish(self) -> Reply | None:
        """None if the request may go ahead, else the reply to return:
        every error, and every warning the client didn't ignore."""
        left = [i for i in self.issues if i.level == "error" or i.code not in self._ignore]
        return Reply.issues(left) if left else None


class Request:
    """A request, as a handler sees it."""

    def __init__(
        self,
        topic: str,
        id: str | None,
        content_json: str | None,
        ignore: list[str],
        secret: str | None,
        peer: tuple[str, int],
    ):
        self.topic, self.id, self.content_json = topic, id, content_json
        self.ignore, self.secret, self.peer = ignore, secret, peer

    @property
    def content(self) -> Any:
        """The content, parsed (None if there is none)."""
        return None if self.content_json is None else json.loads(self.content_json)

    def ignored(self, code: str) -> bool:
        """Whether the client asked to ignore warnings with `code`."""
        return code in self.ignore

    def checks(self) -> Checks:
        return Checks(self.ignore)


Handler = Callable[[Request], Any]
"""A topic's handler: a Request in; any JSON value, None, or a Reply out."""
StatusHandler = Callable[[], ServiceStatus]
"""The status handler: no arguments; a ServiceStatus out."""

_H = TypeVar("_H", bound=Handler)
_S = TypeVar("_S", bound=StatusHandler)

_Answer = Union[str, None, list[tuple[str, str, str, Union[str, None]]]]


def _failed(message: str) -> _Answer:
    return [("error", "handler_failed", message, None)]


def _answer(reply: Reply) -> _Answer:
    if reply.status == "ok":
        return reply.content_json
    try:
        return [(i.level, i.code, i.message, None if i.detail is None else _dumps(i.detail, "handler_failed")) for i in reply.error]
    except RmpError as e:
        return _failed(f"an issue's detail isn't JSON: {e.message}")


def _dispatch(handler: Handler) -> Callable[..., _Answer]:
    """`handler` as the native server calls it."""

    def call(topic: str, id: str | None, content_json: str | None, ignore: list[str], secret: str | None, peer: tuple[str, int]) -> _Answer:
        try:
            result = handler(Request(topic, id, content_json, ignore, secret, peer))
            if isinstance(result, Reply):
                return _answer(result)
            if result is None:
                return None
            return _dumps(result, "handler_failed")
        except Exception as e:  # noqa: BLE001 - a handler's failure goes to the client
            return _failed(str(e) or f"the {topic!r} handler failed")

    return call


class Server:
    """An RMP server: one network thread serves every connection, and a
    pool of `workers` threads runs slow handlers. Handlers may run on
    several threads at once; an exception in one becomes a `handler_failed`
    reply."""

    def __init__(self, options: ServerOptions | None = None):
        self.options = options or ServerOptions()
        self._s = _rata.Server()
        self._addrs: list[tuple[str, int]] = []

    @overload
    def topic(self, name: str, handler: None = None, *, slow: bool = False) -> Callable[[_H], _H]: ...
    @overload
    def topic(self, name: str, handler: _H, *, slow: bool = False) -> _H: ...

    def topic(self, name: str, handler: Handler | None = None, *, slow: bool = False) -> Any:
        """Answer `name` with `handler` (also usable as a decorator). A
        handler runs on the network thread, so it must be quick, unless it
        is `slow`: then it runs on a worker thread, and can't hold up other
        clients. Raises ValueError for a name that isn't valid (letters,
        digits, and _), is built in, or is already defined."""

        def add(h: Handler) -> Handler:
            self._s.topic(name, _dispatch(h), slow)
            return h

        return add(handler) if handler is not None else add

    def primary_only(self, name: str) -> None:
        """In a cluster, serve the topic `name` (added already) only on the
        primary: on any other node it answers `not_primary`, without calling
        the handler, and a client that follows the primary connects to the
        new one. Outside a cluster, this changes nothing. Raises ValueError
        for a topic not added."""
        self._s.primary_only(name)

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

    def start(self) -> Server:
        """Listen and serve, on threads of its own, until `stop`. Raises
        RmpError `connect_failed` if it can't listen (an address in use)."""
        o = self.options
        self._s.start(
            o.service,
            o.server,
            list(o.listen),
            o.tls,
            list(o.secrets),
            o.max_message,
            o.max_inflight,
            o.handshake_timeout,
            o.ping,
            max(1, o.workers),
            o.busy_poll,
            o._base,
        )
        self._addrs = self._s.addrs()
        _live.add(self)
        return self

    @property
    def local_addrs(self) -> list[tuple[str, int]]:
        """The addresses listened on (port 0 replaced by the port given)."""
        return list(self._addrs)

    def port(self, index: int = 0) -> int:
        """The port of listen address `index`."""
        return self._addrs[index][1]

    def stop(self) -> None:
        """Stop: clients get an abort (`shutdown`), connections close, and
        this waits for running handlers, so none runs after it returns. A
        stopped server can't be started again."""
        self._s.stop()

    def _end_at_exit(self) -> None:
        self._s.stop()

    def __enter__(self) -> Server:
        return self.start()

    def __exit__(self, *exc: object) -> None:
        self.stop()


__all__ = [
    "AsyncClient",
    "Checks",
    "Client",
    "ClientOptions",
    "ClientTls",
    "DEFAULT_PORT",
    "Handler",
    "IdGen",
    "Issue",
    "IssueLevel",
    "NodeInfo",
    "LEVELS",
    "Level",
    "Reply",
    "Request",
    "RmpError",
    "STATUS_TOPIC",
    "SUBPROTOCOL",
    "Server",
    "ServerOptions",
    "ServerTls",
    "ServiceStatus",
    "StatusHandler",
    "Want",
    "client_tls",
    "default_id_prefix",
    "new_secret",
    "proof",
    "read_secrets",
    "server_tls",
]
