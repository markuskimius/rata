"""Tests for rata.rmp. Build the native module first (`maturin develop` in
dev/python, in a virtual environment). Some tests use the rata and rmp
binaries: set RATA_BIN and RMP_BIN, or build them (cargo build) so
target/debug has them."""

from __future__ import annotations

import asyncio
import base64
import hashlib
import importlib.util
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "python"))

import rata  # noqa: E402
import rata.rmp  # noqa: E402
from rata.rmp import (  # noqa: E402
    AsyncClient,
    Client,
    ClientOptions,
    IdGen,
    Reply,
    Request,
    RmpError,
    Server,
    ServerOptions,
    ServiceStatus,
)

REPO = Path(__file__).resolve().parents[3]
SECRET = "rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"


def binary(name: str) -> str | None:
    env = os.environ.get(f"{name.upper().replace('-', '_')}_BIN")
    if env:
        return env
    exe = name + (".exe" if os.name == "nt" else "")
    built = REPO / "target" / "debug" / ("examples" if name == "testsvc" else "") / exe
    return str(built) if built.is_file() else shutil.which(name)


def free_ports(n: int) -> list[int]:
    """n free ports in a row."""
    while True:
        s = socket.socket()
        s.bind(("127.0.0.1", 0))
        base = s.getsockname()[1]
        s.close()
        if base + n > 65535:
            continue
        held: list[socket.socket] = []
        try:
            for p in range(base, base + n):
                t = socket.socket()
                t.bind(("127.0.0.1", p))
                held.append(t)
            return list(range(base, base + n))
        except OSError:
            pass
        finally:
            for t in held:
                t.close()


def conformance_server(port: int, secret: bool) -> Server:
    """The conformance topics (dev/conformance/README.md) in Python."""
    s = Server(
        ServerOptions(
            service="PY_SECRET" if secret else "PY",
            listen=[f"127.0.0.1:{port}"],
            secrets=[("conformance.secret", SECRET)] if secret else [],
            max_message=65536,
            max_inflight=4,
            handshake_timeout=2.0,
        )
    )
    s.topic("echo", lambda req: Reply.raw(req.content_json) if req.content_json is not None else None)

    @s.topic("warn")
    def warn(req: Request) -> Any:
        checks = req.checks()
        if req.content == "error":
            checks.error("e1", "error one")
        checks.warn("w1", "warning one")
        return checks.finish() or "done"

    @s.topic("slow", slow=True)
    def slow(req: Request) -> Any:
        ms = req.content or 0
        time.sleep(min(ms, 10000) / 1000)
        return ms

    @s.topic("fail")
    def fail(req: Request) -> Any:
        raise RuntimeError("the fail topic always fails")

    return s.start()


class SecretsAndIdsTests(unittest.TestCase):
    def test_spec_vector(self) -> None:
        # docs/reference/rmp-protocol.md's test vector.
        self.assertEqual(rata.rmp.proof(SECRET, "ZGVmZ2hpamtsbW5vcHFycw"), "yj2odqGAjsdLgKZfZRjqP9Wq8Hi4_op9yt6nxoWmO0Y")
        s = rata.rmp.new_secret()
        self.assertTrue(s.startswith("rmp1_") and len(s) == len(SECRET), s)
        self.assertNotEqual(s, rata.rmp.new_secret())

    def test_ids(self) -> None:
        p = rata.rmp.default_id_prefix("CORP\\mark")
        self.assertEqual(p("status"), "MAST")
        self.assertEqual(rata.rmp.default_id_prefix("q")("x"), "QXXX")
        self.assertEqual(rata.rmp.default_id_prefix("élodie")("ping"), "LOPI")
        g = IdGen(prefix=p, partition="B")
        a, b = g.next("status"), g.next("status")
        self.assertNotEqual(a, b)
        self.assertEqual((a[:4], a[-1], len(a)), ("MAST", "B", 13))
        self.assertTrue(a[4:-1].isdigit())
        self.assertEqual(IdGen(lambda t: "ab12", "Z").next("x")[:4], "ab12")
        with self.assertRaises(ValueError):
            IdGen(partition="b")
        with self.assertRaises(ValueError):
            IdGen(lambda t: "toolong").next("x")
        self.assertEqual(rata.rmp.DEFAULT_PORT, 7767)
        self.assertEqual(rata.rmp.SUBPROTOCOL, "rmp.1+json")

    def test_errors(self) -> None:
        e = RmpError("timeout", "timed out")
        self.assertIsInstance(e, rata.Error)
        self.assertEqual((e.code, e.message, str(e)), ("timeout", "timed out", "timed out (timeout)"))
        self.assertEqual(e.detail, "timed out")
        f = rata.Error("config_invalid", "bad value", "service.toml", 3, 7)
        self.assertEqual((f.message, f.detail), ("bad value", "bad value"))
        self.assertEqual(str(f), "service.toml:3:7: bad value (config_invalid)")
        self.assertIs(rata.RmpError, RmpError)
        import pickle

        again = pickle.loads(pickle.dumps(e))
        self.assertEqual((type(again), again.code, again.message, again.detail), (RmpError, "timeout", "timed out", "timed out"))


class HostileServerTests(unittest.TestCase):
    """Replies that break the protocol are `invalid_message`; an abort's
    code is the error's (found by examples/rmp-fuzz.rs in the old Python
    client; the Rust client is fuzzed there now)."""

    def serve(self, frames: list[bytes]) -> int:
        lst = socket.socket()
        lst.bind(("127.0.0.1", 0))
        lst.listen(1)

        def run() -> None:
            conn, _ = lst.accept()
            head = b""
            while b"\r\n\r\n" not in head:
                head += conn.recv(4096)
            key = next(ln.split(b":", 1)[1].strip() for ln in head.split(b"\r\n") if ln.lower().startswith(b"sec-websocket-key"))
            accept = base64.b64encode(hashlib.sha1(key + b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest())
            conn.sendall(
                b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                b"Sec-WebSocket-Accept: " + accept + b"\r\nSec-WebSocket-Protocol: rmp.1+json\r\n\r\n"
            )
            conn.recv(65536)  # the request
            for f in frames:
                conn.sendall(bytes([0x81, len(f)]) + f)
            time.sleep(0.5)
            conn.close()
            lst.close()

        threading.Thread(target=run, daemon=True).start()
        return int(lst.getsockname()[1])

    def code_for(self, payload: bytes) -> str:
        port = self.serve([payload])
        with Client.connect(ClientOptions("127.0.0.1", port, request_timeout=5)) as c:
            with self.assertRaises(RmpError) as e:
                c.request("x")
            # Every later call fails the same way.
            with self.assertRaises(RmpError) as again:
                c.request("x")
            self.assertEqual(again.exception.code, e.exception.code)
            return e.exception.code

    def test_malformed_replies(self) -> None:
        for bad in [
            b"[1]",
            b'{"type":"reply","status":"warn","error":[{"code":"w","message":"m"}]}',
            b'{"type":"reply","status":"warn","error":[{"level":"info","code":"w","message":"m"}]}',
            b'{"type":"reply","status":"fine"}',
            b'{"type":"what"}',
        ]:
            self.assertEqual(self.code_for(bad), "invalid_message", bad)
        self.assertEqual(self.code_for(b'{"type":"abort","abort":[{"code":"shutdown","message":"bye"}]}'), "shutdown")
        self.assertEqual(self.code_for(b'{"type":"abort"}'), "closed")


@unittest.skipUnless(binary("rmp"), "needs the rmp binary")
class ConformanceTests(unittest.TestCase):
    def test_python_server_passes(self) -> None:
        open_port, secret_port = free_ports(2)
        a, b = conformance_server(open_port, False), conformance_server(secret_port, True)
        try:
            out = subprocess.run(
                [str(binary("rmp")), "conformance", f"127.0.0.1:{open_port}", "--secret-addr", f"127.0.0.1:{secret_port}"],
                capture_output=True,
                text=True,
                timeout=180,
            )
        finally:
            a.stop()
            b.stop()
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)
        self.assertIn(" passed, 0 failed, 0 skipped", out.stdout)


class StatusTests(unittest.TestCase):
    def test_values(self) -> None:
        st = ServiceStatus.warn("feed\n  behind ", lag_ms=4120, level="ok", summary="x")
        self.assertEqual(st.to_json(), {"level": "warn", "summary": "feed behind", "lag_ms": 4120})
        self.assertEqual(ServiceStatus.ok().to_json(), {"level": "ok", "summary": ""})
        self.assertEqual(ServiceStatus.error("down").level, "error")
        with self.assertRaises(ValueError):
            ServiceStatus("bad")  # type: ignore[arg-type]
        self.assertEqual(ServiceStatus.parse({"level": "ok", "summary": 3, "n": 1}), ServiceStatus("ok", "", {"n": 1}))
        for bad in (None, [1], {"summary": "x"}, {"level": "fine"}, {1, 2}):
            with self.assertRaises(RmpError) as e:
                ServiceStatus.parse(bad)
            self.assertEqual(e.exception.code, "invalid_status")

    def test_server(self) -> None:
        server = Server(ServerOptions(service="PYSTATUS", listen=["127.0.0.1:0"]))
        calls: list[int] = []

        @server.status
        def status() -> ServiceStatus:
            calls.append(1)
            return ServiceStatus.error("db down", tries=len(calls))

        with self.assertRaises(ValueError):
            server.status(lambda: ServiceStatus.ok())
        bad = Server(ServerOptions(service="PYBAD", listen=["127.0.0.1:0"]))
        bad.status(lambda: {"level": "ok"}, slow=True)  # type: ignore[arg-type,return-value]
        broken = Server(ServerOptions(service="PYBROKEN", listen=["127.0.0.1:0"]))
        broken.topic("status", lambda req: {"summary": "no level"})
        with server, bad, broken:
            with Client.connect(ClientOptions("127.0.0.1", server.port())) as c:
                self.assertEqual(c.status(), ServiceStatus("error", "db down", {"tries": 1}))
                self.assertEqual(c.request("status").content, {"level": "error", "summary": "db down", "tries": 2})
                self.assertIn("status", c.request("info").content["topics"])
            with Client.connect(ClientOptions("127.0.0.1", bad.port())) as c, self.assertRaises(RmpError) as e:
                c.status()
            self.assertEqual(e.exception.code, "handler_failed")
            with Client.connect(ClientOptions("127.0.0.1", broken.port())) as c, self.assertRaises(RmpError) as e:
                c.status()
            self.assertEqual(e.exception.code, "invalid_status")
            # The Rust client reads the Python server's status.
            if not binary("rmp"):
                return
            out = subprocess.run(
                [str(binary("rmp")), "test", f"127.0.0.1:{server.port()}", "status", "--plain", "--json"],
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertEqual(out.returncode, 0, out.stderr)
            self.assertEqual(json.loads(out.stdout)["level"], "error")


class ServerTests(unittest.TestCase):
    def test_handlers_and_topics(self) -> None:
        server = Server(ServerOptions(service="PYSRV", listen=["127.0.0.1:0"], server="mine 1.0"))
        seen: list[Request] = []

        @server.topic("look")
        def look(req: Request) -> Any:
            seen.append(req)
            return {"id": req.id, "ignore": req.ignore, "ignored": req.ignored("x")}

        server.topic("none", lambda req: None)
        server.topic("unjson", lambda req: {1, 2})
        server.topic("badraw", lambda req: Reply.raw("{nope"))
        server.topic("detail", lambda req: Reply.failure("bad", "with detail", {"n": [1, 2]}))
        server.topic("empty_error", lambda req: (_ for _ in ()).throw(ValueError()))
        for name in ("bad name", "info", "look"):
            with self.assertRaises(ValueError, msg=name):
                server.topic(name, lambda req: None)
        with server:
            with self.assertRaises(ValueError):
                server.topic("late", lambda req: None)
            self.assertEqual(server.local_addrs[0][0], "127.0.0.1")
            with Client.connect(ClientOptions("127.0.0.1", server.port(), partition="P")) as c:
                r = c.request("look", None, ignore=["x"])
                self.assertEqual(r.content, {"id": r.id, "ignore": ["x"], "ignored": True})
                self.assertTrue(str(r.id).endswith("P"))
                # JSON null reads as no content, as in every Rust server.
                self.assertEqual((seen[0].content, seen[0].content_json), (None, None))
                self.assertEqual(seen[0].peer[0], "127.0.0.1")
                self.assertIsNone(seen[0].secret)
                c.request("look")
                self.assertIsNone(seen[1].content_json)  # no content at all
                r = c.request("none")
                self.assertEqual((r.status, r.content_json), ("ok", None))
                for topic in ("unjson", "badraw"):
                    r = c.request(topic)
                    self.assertEqual(r.error[0].code, "handler_failed", topic)
                r = c.request("detail")
                self.assertEqual((r.status, r.error[0].detail), ("error", {"n": [1, 2]}))
                r = c.request("empty_error")
                self.assertEqual(r.error[0].message, "the 'empty_error' handler failed")
                self.assertEqual(c.request("info").content["server"], "mine 1.0")
        with self.assertRaises(RmpError):
            server.start()  # a stopped server can't start again
        server.stop()  # again: nothing to do

    def test_listen_taken(self) -> None:
        with Server(ServerOptions(service="A", listen=["127.0.0.1:0"])) as a:
            b = Server(ServerOptions(service="B", listen=[f"127.0.0.1:{a.port()}"]))
            with self.assertRaises(RmpError) as e:
                b.start()
            self.assertEqual(e.exception.code, "connect_failed")

    def test_stop_waits_for_handlers(self) -> None:
        done = threading.Event()

        def slow(req: Request) -> Any:
            time.sleep(0.3)
            done.set()
            return 1

        server = Server(ServerOptions(service="PYSTOP", listen=["127.0.0.1:0"]))
        server.topic("slow", slow, slow=True)
        server.start()
        c = Client.connect(ClientOptions("127.0.0.1", server.port()))
        c.send("slow", "1")
        time.sleep(0.1)
        server.stop()
        self.assertTrue(done.is_set())  # no handler runs after stop returns
        with self.assertRaises(RmpError) as e:
            c.recv()
        self.assertIn(e.exception.code, ("shutdown", "closed", "connect_failed"))
        c.close()


class ClusterTests(unittest.TestCase):
    """The cluster parts of RMP outside a cluster: a server's primary-only
    topics, a client's want and reconnecting, and the node a client sees
    (none). tests/cluster.rs tests them in a real cluster."""

    def test_primary_only(self) -> None:
        server = Server(ServerOptions(service="PYNODE", listen=["127.0.0.1:0"]))
        server.topic("set", lambda req: req.content)
        with self.assertRaises(ValueError):
            server.primary_only("nope")  # not added
        server.primary_only("set")
        with server:
            with self.assertRaises(ValueError):
                server.primary_only("set")  # too late
            # Outside a cluster, it changes nothing.
            with Client.connect(ClientOptions("127.0.0.1", server.port())) as c:
                self.assertEqual(c.request("set", 1).content, 1)
                self.assertIsNone(c.node)

    def test_client_options(self) -> None:
        o = ClientOptions("127.0.0.1", 1)
        self.assertEqual((o.want, o.alternates, o.min_epoch, o.reconnect_timeout), (None, [], 0, None))
        o = ClientOptions("a", 1, want="primary", alternates=[("b", 2)], min_epoch=3, reconnect_timeout=4.0)
        lo = o.local_only()
        self.assertEqual((lo.want, lo.alternates, lo.min_epoch, lo.reconnect_timeout), ("local", [], 3, None))
        self.assertEqual(o.want, "primary")  # a copy
        with self.assertRaises(RmpError) as e:
            Client.connect(ClientOptions("127.0.0.1", 1, want="all"))  # type: ignore[arg-type]
        self.assertEqual(e.exception.code, "invalid_argument")
        with self.assertRaises(RmpError) as e:
            Client.connect(ClientOptions("127.0.0.1", 1, reconnect_timeout=-1.0))
        self.assertEqual(e.exception.code, "invalid_argument")

    def test_want_and_node(self) -> None:
        with Server(ServerOptions(service="PYNODE", listen=["127.0.0.1:0"])) as server:
            port = server.port()
            # A server that isn't in a cluster serves every client, and
            # reports no node.
            for want in ("primary", "local", "any"):
                with Client.connect(ClientOptions("127.0.0.1", port, want=want)) as c:  # type: ignore[arg-type]
                    self.assertEqual((c.request("ping").status, c.node), ("ok", None), want)

            async def run() -> tuple[Any, bool, bool]:
                async with await AsyncClient.connect(ClientOptions("127.0.0.1", port)) as a:
                    async with await AsyncClient.connect(ClientOptions("127.0.0.1", port, reconnect_timeout=5.0)) as b:
                        self.assertEqual((await b.request("ping")).status, "ok")
                        return a.node, a.follows, b.follows

            self.assertEqual(asyncio.run(run()), (None, False, True))

    def test_a_blocking_client_reconnects(self) -> None:
        # With reconnect_timeout, a request that fails because the service
        # went away doesn't end the client: the next one connects again.
        a = Server(ServerOptions(service="PYNODE", listen=["127.0.0.1:0"], server="first"))
        a.start()
        port = a.port()
        c = Client.connect(ClientOptions("127.0.0.1", port, reconnect_timeout=10.0))
        self.assertEqual(c.request("info").content["server"], "first")
        a.stop()
        with self.assertRaises(RmpError):
            for _ in range(3):  # the first may go out before the abort is read
                c.request("info")
        with Server(ServerOptions(service="PYNODE", listen=[f"127.0.0.1:{port}"], server="second")):
            self.assertEqual(c.request("info").content["server"], "second")
        c.close()


@unittest.skipUnless(binary("rmp"), "needs the rmp binary")
class ClientTests(unittest.TestCase):
    port: int
    secret_port: int
    proc: subprocess.Popen[bytes]

    @classmethod
    def setUpClass(cls) -> None:
        cls.port, cls.secret_port = free_ports(2)
        cls.proc = subprocess.Popen(
            [str(binary("rmp")), "conformance-server", "--port", str(cls.port)],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        deadline = time.time() + 10
        while time.time() < deadline:
            try:
                socket.create_connection(("127.0.0.1", cls.secret_port), timeout=1).close()
                return
            except OSError:
                time.sleep(0.05)
        raise RuntimeError("the conformance server didn't start")

    @classmethod
    def tearDownClass(cls) -> None:
        cls.proc.kill()
        cls.proc.wait()

    def opts(self, port: int | None = None, **kw: Any) -> ClientOptions:
        return ClientOptions("127.0.0.1", port or self.port, **kw)

    def test_requests(self) -> None:
        with Client.connect(self.opts(partition="P")) as c:
            r = c.request("echo", {"a": [1, "two"]})
            self.assertEqual((r.status, r.topic, r.content), ("ok", "echo", {"a": [1, "two"]}))
            self.assertTrue(str(r.id).endswith("P"))
            r = c.request("warn")
            self.assertEqual((r.status, r.content_json, r.error[0].code), ("warn", None, "w1"))
            self.assertEqual(c.request("warn", ignore=["w1"]).content, "done")
            r = c.request("warn", "error", ignore=["w1", "e1"])
            self.assertEqual([i.level for i in r.error], ["error"])
            self.assertEqual(c.request("nope").error[0].code, "unknown_topic")
            self.assertEqual(c.request("fail").error[0].code, "handler_failed")
            self.assertEqual(json.loads(str(c.request("info").content_json))["max_inflight"], 4)
            c.send("slow", "a", 300)
            c.send("echo", "b", 1)
            self.assertEqual([c.recv().id, c.recv().id], ["b", "a"])

    def test_status(self) -> None:
        with Client.connect(self.opts()) as c:
            st = c.status()
            self.assertEqual(st, ServiceStatus("warn", "conformance server status", {"answer": 42}))
        with Client.connect(self.opts(self.secret_port, secret=SECRET)) as c, self.assertRaises(RmpError) as e:
            c.status()
        self.assertEqual(e.exception.code, "unknown_topic")

        async def run() -> ServiceStatus:
            c = await AsyncClient.connect(self.opts())
            st = await c.status()
            await c.close()
            return st

        self.assertEqual(asyncio.run(run()).level, "warn")

    def test_secrets(self) -> None:
        with Client.connect(self.opts(self.secret_port, secret=SECRET)) as c:
            self.assertTrue(c.challenged)
            self.assertEqual(c.request("ping").status, "ok")
        with self.assertRaises(RmpError) as e:
            Client.connect(self.opts(self.secret_port, secret=rata.rmp.new_secret())).request("ping")
        self.assertEqual(e.exception.code, "auth_invalid")
        with self.assertRaises(RmpError) as e:
            Client.connect(self.opts(self.secret_port)).request("ping")
        self.assertEqual(e.exception.code, "auth_required")
        with self.assertRaises(RmpError) as e:
            Client.connect(self.opts(self.secret_port, secret="rmp1_short"))
        self.assertEqual(e.exception.code, "invalid_argument")

    def test_async(self) -> None:
        async def run() -> tuple[Any, list[str | None]]:
            c = await AsyncClient.connect(self.opts(self.secret_port, secret=SECRET))
            r = await c.request("echo", [1, 2])
            await c.send("slow", "a", 200)
            await c.send("echo", "b", 1)
            order = [(await c.recv()).id, (await c.recv()).id]
            await c.close()
            return r.content, order

        content, order = asyncio.run(run())
        self.assertEqual(content, [1, 2])
        self.assertEqual(order, ["b", "a"])

    def test_async_gather(self) -> None:
        # slow and echo together: the replies come back out of order, and
        # each goes to its own request.
        async def run() -> tuple[list[Any], bool]:
            async with await AsyncClient.connect(self.opts(self.secret_port, secret=SECRET)) as c:
                calls = [c.request("slow", 300), c.request("echo", "a"), c.request("slow", 100), c.request("echo", [1])]
                return [r.content for r in await asyncio.gather(*calls)], c.challenged

        contents, challenged = asyncio.run(run())
        self.assertEqual(contents, [300, "a", 100, [1]])
        self.assertTrue(challenged)

    def test_errors(self) -> None:
        with self.assertRaises(RmpError) as e:
            Client.connect(ClientOptions("127.0.0.1", 1))
        self.assertEqual(e.exception.code, "connect_failed")
        with self.assertRaises(RmpError) as e:
            Client.connect(self.opts(tls="default"))
        self.assertEqual(e.exception.code, "tls_mismatch")
        with Client.connect(self.opts()) as c:
            with self.assertRaises(RmpError) as e:
                c.request("echo", {1, 2})
            self.assertEqual(e.exception.code, "invalid_content")
            with self.assertRaises(RmpError) as e:
                c.request("echo", float("nan"))
            self.assertEqual(e.exception.code, "invalid_content")
            self.assertEqual(c.request("ping").status, "ok")  # the connection is fine
        c.close()
        with self.assertRaises(RmpError) as e:
            c.request("ping")
        self.assertEqual(e.exception.code, "closed")

        async def run() -> str:
            with self.assertRaises(RmpError) as e:
                await AsyncClient.connect(ClientOptions("127.0.0.1", 1))
            return e.exception.code

        self.assertEqual(asyncio.run(run()), "connect_failed")


class AsyncConcurrencyTests(unittest.TestCase):
    """AsyncClient with many requests at once, against an in-process server
    whose `wait` topic sleeps for the content's milliseconds."""

    def setUp(self) -> None:
        self.release = threading.Event()
        self.server = Server(ServerOptions(service="PYASYNC", listen=["127.0.0.1:0"], max_inflight=64, workers=32))
        self.server.topic("wait", lambda req: time.sleep(req.content / 1000) or req.content, slow=True)
        self.server.topic("echo", lambda req: req.content)
        self.server.topic("block", lambda req: self.release.wait(10) and "released", slow=True)
        self.server.start()

    def tearDown(self) -> None:
        self.release.set()
        self.server.stop()

    def opts(self, **kw: Any) -> ClientOptions:
        return ClientOptions("127.0.0.1", self.server.port(), **kw)

    def test_many_out_of_order(self) -> None:
        async def run() -> tuple[list[Any], list[Reply], Reply]:
            async with await AsyncClient.connect(self.opts()) as c:
                delays = [(30 - i) * 10 for i in range(30)]  # the last sent is answered first
                calls = [c.request("wait", d) for d in delays] + [c.request("echo", i) for i in range(20)]
                # send/recv on the same connection meanwhile: its reply goes to recv, not to a request.
                await c.send("echo", id="mine", content="by recv")
                replies = await asyncio.gather(*calls)
                mine = await c.recv()
                return delays + list(range(20)), replies, mine

        want, replies, mine = asyncio.run(run())
        self.assertEqual([r.content for r in replies], want)
        self.assertEqual(len({r.id for r in replies}), len(want))
        self.assertEqual((mine.id, mine.content), ("mine", "by recv"))

    def test_cancel_one(self) -> None:
        async def run() -> None:
            async with await AsyncClient.connect(self.opts(request_timeout=1.0)) as c:
                waiting = asyncio.ensure_future(c.request("wait", 300))
                other = asyncio.ensure_future(c.request("wait", 400))
                await asyncio.sleep(0.05)
                waiting.cancel()
                with self.assertRaises(asyncio.CancelledError):
                    await waiting
                self.assertEqual((await other).content, 400)  # the others go on
                self.assertEqual((await c.request("echo", "after")).content, "after")
                # The cancelled request's reply came, and was dropped: recv doesn't see it.
                with self.assertRaises(RmpError) as e:
                    await c.recv()
                self.assertEqual(e.exception.code, "timeout")

        asyncio.run(run())

    def test_timeout_leaves_the_connection(self) -> None:
        async def run() -> Any:
            async with await AsyncClient.connect(self.opts(request_timeout=0.2)) as c:
                with self.assertRaises(RmpError) as e:
                    await c.request("wait", 500)
                self.assertEqual(e.exception.code, "timeout")
                await asyncio.sleep(0.5)
                return (await c.request("echo", 1)).content

        self.assertEqual(asyncio.run(run()), 1)

    def test_connection_end_fails_every_waiter(self) -> None:
        async def run() -> tuple[list[Any], RmpError, RmpError]:
            c = await AsyncClient.connect(self.opts())
            calls = [asyncio.ensure_future(c.request("block", i)) for i in range(5)]
            await asyncio.sleep(0.1)
            # Stopping waits for the handlers to return; the clients hear first.
            stopping = asyncio.get_running_loop().run_in_executor(None, self.server.stop)
            results = await asyncio.wait_for(asyncio.gather(*calls, return_exceptions=True), 5)
            self.release.set()
            await stopping
            with self.assertRaises(RmpError) as later:
                await c.request("echo", 1)
            with self.assertRaises(RmpError) as recv:
                await c.recv()
            await c.close()
            return results, later.exception, recv.exception

        results, later, recv = asyncio.run(run())
        ends = ("shutdown", "closed", "connect_failed")
        for r in results:
            self.assertIsInstance(r, RmpError)
            self.assertIn(r.code, ends)
        self.assertEqual(len({r.code for r in results}), 1)  # the same error for all
        self.assertIn(later.code, ends)
        self.assertIn(recv.code, ends)

    def test_close_fails_waiters_and_async_with(self) -> None:
        async def run() -> None:
            async with await AsyncClient.connect(self.opts()) as c:
                waiting = asyncio.ensure_future(c.request("block"))
                await asyncio.sleep(0.05)
            with self.assertRaises(RmpError) as e:
                await waiting
            self.assertEqual(e.exception.code, "closed")
            with self.assertRaises(RmpError) as e:
                await c.request("echo", 1)
            self.assertEqual(e.exception.code, "closed")

        asyncio.run(run())

    def test_threads_share_a_blocking_client(self) -> None:
        # A Client used from several threads: calls take turns.
        with Client.connect(self.opts()) as c:
            out: list[Any] = []
            threads = [threading.Thread(target=lambda i=i: out.append(c.request("echo", i).content)) for i in range(8)]
            for t in threads:
                t.start()
            for t in threads:
                t.join()
            self.assertEqual(sorted(out), list(range(8)))


class SecretFileTests(unittest.TestCase):
    def test_read_secrets(self) -> None:
        other = rata.rmp.new_secret()
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp, "a.secret")
            path.write_text(f"# the current one first\n{SECRET}\n\n  {other}  \n")
            self.assertEqual(rata.rmp.read_secrets(path), [SECRET, other])
            self.assertEqual(rata.rmp.read_secrets(str(path))[0], SECRET)
            for text in ("# none\n", "rmp1_short\n"):
                path.write_text(text)
                with self.assertRaises(RmpError) as e:
                    rata.rmp.read_secrets(path)
                self.assertEqual(e.exception.code, "invalid_argument")
            with self.assertRaises(RmpError) as e:
                rata.rmp.read_secrets(Path(tmp, "missing.secret"))
            self.assertEqual(e.exception.code, "invalid_argument")

    def test_default_server_name(self) -> None:
        want = f"rata-dev {rata.__version__} (python)"
        self.assertEqual(ServerOptions().server, want)
        with Server(ServerOptions(service="PYINFO", listen=["127.0.0.1:0"])) as server:
            with Client.connect(ClientOptions("127.0.0.1", server.port())) as c:
                info = c.request("info").content
        self.assertEqual((info["service"], info["server"]), ("PYINFO", want))

    def test_levels(self) -> None:
        self.assertEqual(rata.rmp.LEVELS, ("ok", "warn", "error"))
        self.assertEqual(Reply.issues([rata.rmp.Issue("warn", "w", "m")]).status, "warn")
        self.assertEqual(Reply.ok({"a": 1}).content, {"a": 1})

    def test_py_typed(self) -> None:
        self.assertTrue((Path(rata.__file__).parent / "py.typed").is_file())
        self.assertTrue((Path(rata.__file__).parent / "_rata.pyi").is_file())


@unittest.skipUnless(shutil.which("mypy") or importlib.util.find_spec("mypy"), "needs mypy")
class TypeCheckTests(unittest.TestCase):
    def test_mypy_strict(self) -> None:
        # [tool.mypy] in pyproject.toml: strict, the package and the examples.
        cmd = [sys.executable, "-m", "mypy"] if importlib.util.find_spec("mypy") else ["mypy"]
        out = subprocess.run(cmd, cwd=REPO / "dev" / "python", capture_output=True, text=True, timeout=600)
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)


@unittest.skipUnless(binary("rata"), "needs the rata binary")
class InstallTests(unittest.TestCase):
    """TLS and settings by name, with scratch installs made by rata init."""

    def init(self, tmp: str, name: str, port: int) -> str:
        root = os.path.join(tmp, name)
        subprocess.run([str(binary("rata")), "init", root], check=True, capture_output=True)
        cfg = Path(root, "core", "cfg", "service.toml")
        text = cfg.read_text()
        self.assertIn('port          = "+67"', text)  # RATA_MONITOR's, from the base port
        cfg.write_text(text.replace('port          = "+67"', f"port          = {port}"))
        subprocess.run([str(binary("rata")), "install"], check=True, capture_output=True, env={**os.environ, "RATA": root})
        return root

    def test_tls_and_connect_service(self) -> None:
        (port,) = free_ports(1)
        with tempfile.TemporaryDirectory() as tmp:
            root = self.init(tmp, "a", port)
            other = self.init(tmp, "b", port)
            opts = ServerOptions.for_service("rata_monitor", root)
            self.assertEqual(opts.service, "RATA_MONITOR")
            self.assertIsNotNone(opts.tls)
            server = Server(opts)
            server.topic("echo", lambda req: req.content)
            server.start()
            try:
                # By name: TLS with the install's own CA.
                c = Client.connect_service("RATA_MONITOR", root)
                self.assertEqual(c.request("echo", "hi").content, "hi")
                c.close()
                co = ClientOptions.for_service("rata_monitor", root)
                self.assertEqual((co.host, co.port), ("localhost", port))
                self.assertIsInstance(co.tls, rata.rmp.ClientTls)

                async def run() -> Any:
                    async with await AsyncClient.connect_service("RATA_MONITOR", root) as ac:
                        return (await ac.request("echo", "async")).content

                self.assertEqual(asyncio.run(run()), "async")
                # Trusting only the CA file.
                ca = os.path.join(root, "work", "public", "ca.crt")
                with Client.connect(ClientOptions("localhost", port, tls=ca)) as c:
                    self.assertEqual(c.request("ping").status, "ok")
                with Client.connect(ClientOptions("localhost", port, tls=rata.rmp.client_tls(ca_file=ca))) as c:
                    self.assertEqual(c.request("ping").status, "ok")
                # The system's authorities and the install's own.
                with Client.connect(ClientOptions("localhost", port, tls="default", own_ca_dir=os.path.dirname(ca))) as c:
                    self.assertEqual(c.request("ping").status, "ok")
                # Plain is allowed from this machine.
                with Client.connect(ClientOptions("127.0.0.1", port)) as c:
                    self.assertEqual(c.request("ping").status, "ok")
                # Another install's CA isn't trusted; a name the certificate lacks isn't either.
                with self.assertRaises(RmpError) as e:
                    Client.connect(ClientOptions("localhost", port, tls=os.path.join(other, "work", "public", "ca.crt")))
                self.assertEqual(e.exception.code, "untrusted_cert")
                with self.assertRaises(RmpError) as e:
                    rata.rmp.client_tls(ca_file=os.path.join(tmp, "missing.crt"))
                self.assertEqual(e.exception.code, "invalid_argument")
            finally:
                server.stop()
            # Not in a cluster: nothing about nodes.
            co = ClientOptions.for_service("rata_monitor", root)
            self.assertEqual((co.want, co.alternates, co.min_epoch, co.reconnect_timeout), (None, [], 0, None))
            with self.assertRaises(RmpError) as e:
                ClientOptions.for_service("NOPE", root)
            self.assertEqual(e.exception.code, "invalid_argument")
            self.assertIn("NOPE", e.exception.message)


if __name__ == "__main__":
    unittest.main()
