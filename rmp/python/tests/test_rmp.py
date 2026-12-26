"""Tests for rata_rmp. Some use the rata and rmp binaries: set RATA_BIN and
RMP_BIN, or build them (cargo build) so target/debug has them."""

from __future__ import annotations

import asyncio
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

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import rata_rmp  # noqa: E402
from rata_rmp import _wire, ids  # noqa: E402
from rata_rmp import AsyncClient, Client, ClientOptions, Reply, RmpError, Server, ServerOptions, ServiceStatus  # noqa: E402

REPO = Path(__file__).resolve().parents[3]
SECRET = "rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"


def binary(name: str) -> str | None:
    env = os.environ.get(f"{name.upper()}_BIN")
    if env:
        return env
    exe = REPO / "target" / "debug" / (name + (".exe" if os.name == "nt" else ""))
    return str(exe) if exe.is_file() else shutil.which(name)


def free_ports(n: int) -> list[int]:
    """n free ports in a row."""
    while True:
        s = socket.socket()
        s.bind(("127.0.0.1", 0))
        base = s.getsockname()[1]
        s.close()
        if base + n > 65535:
            continue
        try:
            held = []
            for p in range(base, base + n):
                t = socket.socket()
                t.bind(("127.0.0.1", p))
                held.append(t)
            for t in held:
                t.close()
            return list(range(base, base + n))
        except OSError:
            for t in held:
                t.close()


def conformance_server(port: int, secret: bool) -> Server:
    """The conformance topics (rmp/conformance/README.md) in Python."""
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
    def warn(req):
        checks = req.checks()
        if req.content == "error":
            checks.error("e1", "error one")
        checks.warn("w1", "warning one")
        return checks.finish() or "done"

    @s.topic("slow", slow=True)
    def slow(req):
        ms = req.content or 0
        time.sleep(min(ms, 10000) / 1000)
        return ms

    @s.topic("fail")
    def fail(req):
        raise RuntimeError("the fail topic always fails")

    return s.start()


class WireTests(unittest.TestCase):
    def test_spec_vector(self):
        self.assertEqual(_wire.proof(SECRET, "ZGVmZ2hpamtsbW5vcHFycw"), "yj2odqGAjsdLgKZfZRjqP9Wq8Hi4_op9yt6nxoWmO0Y")
        self.assertEqual(_wire.verify([("a", SECRET)], "ZGVmZ2hpamtsbW5vcHFycw", "yj2odqGAjsdLgKZfZRjqP9Wq8Hi4_op9yt6nxoWmO0Y"), "a")
        self.assertTrue(_wire.valid_secret(rata_rmp.new_secret()))

    def test_accept_key(self):
        self.assertEqual(_wire.accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=")

    def test_frames(self):
        for n in (0, 5, 125, 126, 1000, 65535, 65536, 70000):
            payload = bytes(i % 251 for i in range(n))
            for mask in (False, True):
                buf = bytearray(_wire.encode(_wire.OP_TEXT, payload, mask) + b"next")
                self.assertEqual(_wire.decode(buf, mask, 1 << 20), (_wire.OP_TEXT, payload))
                self.assertEqual(bytes(buf), b"next")
        with self.assertRaises(_wire.FrameError):
            _wire.decode(bytearray(b"\x01\x80\0\0\0\0"), True, 100)

    def test_ids(self):
        p = ids.default_prefix("CORP\\mark")
        self.assertEqual(p("status"), "MAST")
        self.assertEqual(ids.default_prefix("q")("x"), "QXXX")
        self.assertEqual(ids.default_prefix("élodie")("ping"), "LOPI")
        g = ids.IdGen(prefix=p, partition="B")
        a, b = g.next("status"), g.next("status")
        self.assertNotEqual(a, b)
        self.assertEqual(ids.split(a)[0], "MAST")
        self.assertEqual(ids.split(a)[2], "B")

    def test_messages(self):
        self.assertEqual(
            _wire.request_message("status", "1", [], '{"host":false}'),
            '{"type":"request","topic":"status","id":"1","content":{"host":false}}',
        )
        self.assertEqual(_wire.reply_ok("ping", None, None), '{"type":"reply","topic":"ping","status":"ok"}')

    def test_malformed_replies_are_invalid_message(self):
        # Found by examples/rmp-fuzz.rs: an issue without a level raised KeyError.
        from rata_rmp.client import _Parser

        p = _Parser(1 << 20)
        good = p._message(b'{"type":"reply","status":"warn","error":[{"level":"warn","code":"w","message":"m","detail":1}]}')
        self.assertEqual(good.error[0].detail, 1)
        for bad in [
            b"[1]",
            b'"reply"',
            b'{"type":"reply","status":"warn","error":[{"code":"w","message":"m"}]}',
            b'{"type":"reply","status":"warn","error":[{"level":"info","code":"w","message":"m"}]}',
            b'{"type":"reply","status":"warn","error":[{"level":"warn","code":1,"message":"m"}]}',
            b'{"type":"reply","status":"warn","error":[{"level":"warn","code":"w"}]}',
            b'{"type":"reply","status":"warn","error":["x"]}',
            b'{"type":"reply","status":"warn","error":{"level":"warn"}}',
        ]:
            with self.assertRaises(RmpError, msg=bad) as e:
                p._message(bad)
            self.assertEqual(e.exception.code, "invalid_message", bad)
        for abort in [b'{"type":"abort"}', b'{"type":"abort","abort":"x"}', b'{"type":"abort","abort":[1]}', b'{"type":"abort","abort":[{"code":2}]}']:
            with self.assertRaises(RmpError) as e:
                p._message(abort)
            self.assertEqual(e.exception.code, "closed", abort)
        with self.assertRaises(RmpError) as e:
            p._message(b'{"type":"abort","abort":[{"code":"shutdown","message":"bye"}]}')
        self.assertEqual((e.exception.code, e.exception.message), ("shutdown", "bye"))


@unittest.skipUnless(binary("rmp"), "needs the rmp binary")
class ConformanceTests(unittest.TestCase):
    def test_python_server_passes(self):
        open_port, secret_port = free_ports(2)
        a, b = conformance_server(open_port, False), conformance_server(secret_port, True)
        try:
            out = subprocess.run(
                [binary("rmp"), "conformance", f"127.0.0.1:{open_port}", "--secret-addr", f"127.0.0.1:{secret_port}"],
                capture_output=True, text=True, timeout=180,
            )
        finally:
            a.stop()
            b.stop()
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)
        self.assertIn(" passed, 0 failed, 0 skipped", out.stdout)


@unittest.skipUnless(binary("rmp"), "needs the rmp binary")
class StatusTests(unittest.TestCase):
    def test_values(self):
        st = ServiceStatus.warn("feed\n  behind ", lag_ms=4120, level="ok", summary="x")
        self.assertEqual(st.to_json(), {"level": "warn", "summary": "feed behind", "lag_ms": 4120})
        self.assertEqual(ServiceStatus.ok().to_json(), {"level": "ok", "summary": ""})
        self.assertEqual(ServiceStatus.error("down").level, "error")
        with self.assertRaises(ValueError):
            ServiceStatus("bad")
        self.assertEqual(ServiceStatus.parse({"level": "ok", "summary": 3, "n": 1}), ServiceStatus("ok", "", {"n": 1}))
        for bad in (None, [1], {"summary": "x"}, {"level": "fine"}):
            with self.assertRaises(RmpError) as e:
                ServiceStatus.parse(bad)
            self.assertEqual(e.exception.code, "invalid_status")

    def test_server(self):
        server = Server(ServerOptions(service="PYSTATUS", listen=["127.0.0.1:0"]))
        calls = []

        @server.status
        def status():
            calls.append(1)
            return ServiceStatus.error("db down", tries=len(calls))

        with self.assertRaises(ValueError):
            server.status(lambda: ServiceStatus.ok())
        bad = Server(ServerOptions(service="PYBAD", listen=["127.0.0.1:0"]))
        bad.status(lambda: {"level": "ok"}, slow=True)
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
            out = subprocess.run([binary("rmp"), "test", f"127.0.0.1:{server.port()}", "status", "--plain", "--json"],
                                 capture_output=True, text=True, timeout=60)
            self.assertEqual(out.returncode, 0, out.stderr)
            self.assertEqual(json.loads(out.stdout)["level"], "error")


class ClientTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.port, cls.secret_port = free_ports(2)
        cls.proc = subprocess.Popen(
            [binary("rmp"), "conformance-server", "--port", str(cls.port)],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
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
    def tearDownClass(cls):
        cls.proc.kill()
        cls.proc.wait()

    def opts(self, port=None, **kw) -> ClientOptions:
        return ClientOptions("127.0.0.1", port or self.port, **kw)

    def test_requests(self):
        with Client.connect(self.opts(partition="P")) as c:
            r = c.request("echo", {"a": [1, "two"]})
            self.assertEqual((r.status, r.topic, r.content), ("ok", "echo", {"a": [1, "two"]}))
            self.assertTrue(r.id.endswith("P"))
            r = c.request("warn")
            self.assertEqual((r.status, r.content_json, r.error[0].code), ("warn", None, "w1"))
            self.assertEqual(c.request("warn", ignore=["w1"]).content, "done")
            r = c.request("warn", "error", ignore=["w1", "e1"])
            self.assertEqual([i.level for i in r.error], ["error"])
            self.assertEqual(c.request("nope").error[0].code, "unknown_topic")
            self.assertEqual(c.request("fail").error[0].code, "handler_failed")
            self.assertEqual(json.loads(c.request("info").content_json)["max_inflight"], 4)
            c.send("slow", "a", 300)
            c.send("echo", "b", 1)
            self.assertEqual([c.recv().id, c.recv().id], ["b", "a"])

    def test_status(self):
        with Client.connect(self.opts()) as c:
            st = c.status()
            self.assertEqual(st, ServiceStatus("warn", "conformance server status", {"answer": 42}))
        with Client.connect(self.opts(self.secret_port, secret=SECRET)) as c, self.assertRaises(RmpError) as e:
            c.status()
        self.assertEqual(e.exception.code, "unknown_topic")

        async def run():
            c = await AsyncClient.connect(self.opts())
            st = await c.status()
            await c.close()
            return st

        self.assertEqual(asyncio.run(run()).level, "warn")

    def test_secrets(self):
        with Client.connect(self.opts(self.secret_port, secret=SECRET)) as c:
            self.assertTrue(c.challenged)
            self.assertEqual(c.request("ping").status, "ok")
        with self.assertRaises(RmpError) as e:
            Client.connect(self.opts(self.secret_port, secret=rata_rmp.new_secret())).request("ping")
        self.assertEqual(e.exception.code, "auth_invalid")
        with self.assertRaises(RmpError) as e:
            Client.connect(self.opts(self.secret_port)).request("ping")
        self.assertEqual(e.exception.code, "auth_required")

    def test_async(self):
        async def run():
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

    def test_async_gather(self):
        # slow and echo together: the replies come back out of order, and
        # each goes to its own request.
        async def run():
            async with await AsyncClient.connect(self.opts(self.secret_port, secret=SECRET)) as c:
                calls = [c.request("slow", 300), c.request("echo", "a"), c.request("slow", 100), c.request("echo", [1])]
                return [r.content for r in await asyncio.gather(*calls)], c.challenged

        contents, challenged = asyncio.run(run())
        self.assertEqual(contents, [300, "a", 100, [1]])
        self.assertTrue(challenged)

    def test_errors(self):
        with self.assertRaises(RmpError) as e:
            Client.connect(ClientOptions("127.0.0.1", 1))
        self.assertEqual(e.exception.code, "connect_failed")
        with self.assertRaises(RmpError) as e:
            Client.connect(self.opts(tls="default"))
        self.assertEqual(e.exception.code, "tls_mismatch")
        with Client.connect(self.opts()) as c, self.assertRaises(RmpError) as e:
            c.request("echo", {1, 2})
        self.assertEqual(e.exception.code, "invalid_content")


class AsyncConcurrencyTests(unittest.TestCase):
    """AsyncClient with many requests at once, against an in-process server
    whose `wait` topic sleeps for the content's milliseconds."""

    def setUp(self):
        self.release = threading.Event()
        self.server = Server(ServerOptions(service="PYASYNC", listen=["127.0.0.1:0"], max_inflight=64, workers=32))
        self.server.topic("wait", lambda req: time.sleep(req.content / 1000) or req.content, slow=True)
        self.server.topic("echo", lambda req: req.content)
        self.server.topic("block", lambda req: self.release.wait(10) and "released", slow=True)
        self.server.start()

    def tearDown(self):
        self.release.set()
        self.server.stop()

    def opts(self, **kw) -> ClientOptions:
        return ClientOptions("127.0.0.1", self.server.port(), **kw)

    def test_many_out_of_order(self):
        async def run():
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

    def test_cancel_one(self):
        async def run():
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

    def test_timeout_leaves_the_connection(self):
        async def run():
            async with await AsyncClient.connect(self.opts(request_timeout=0.2)) as c:
                with self.assertRaises(RmpError) as e:
                    await c.request("wait", 500)
                self.assertEqual(e.exception.code, "timeout")
                await asyncio.sleep(0.5)
                return (await c.request("echo", 1)).content

        self.assertEqual(asyncio.run(run()), 1)

    def test_connection_end_fails_every_waiter(self):
        async def run():
            c = await AsyncClient.connect(self.opts())
            calls = [asyncio.ensure_future(c.request("block", i)) for i in range(5)]
            await asyncio.sleep(0.1)
            await asyncio.get_running_loop().run_in_executor(None, self.server.stop)
            results = await asyncio.wait_for(asyncio.gather(*calls, return_exceptions=True), 5)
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

    def test_close_fails_waiters_and_async_with(self):
        async def run():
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


class SecretFileTests(unittest.TestCase):
    def test_read_secrets(self):
        other = rata_rmp.new_secret()
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp, "a.secret")
            path.write_text(f"# the current one first\n{SECRET}\n\n  {other}  \n")
            self.assertEqual(rata_rmp.read_secrets(path), [SECRET, other])
            self.assertEqual(rata_rmp.read_secrets(str(path))[0], SECRET)
            for text in ("# none\n", "rmp1_short\n"):
                path.write_text(text)
                with self.assertRaises(RmpError) as e:
                    rata_rmp.read_secrets(path)
                self.assertEqual(e.exception.code, "invalid_argument")
            with self.assertRaises(RmpError) as e:
                rata_rmp.read_secrets(Path(tmp, "missing.secret"))
            self.assertEqual(e.exception.code, "invalid_argument")

    def test_default_server_name(self):
        self.assertEqual(ServerOptions().server, f"rata-rmp {rata_rmp.__version__} (python)")
        with Server(ServerOptions(service="PYINFO", listen=["127.0.0.1:0"])) as server:
            with Client.connect(ClientOptions("127.0.0.1", server.port())) as c:
                info = c.request("info").content
        self.assertEqual((info["service"], info["server"]), ("PYINFO", f"rata-rmp {rata_rmp.__version__} (python)"))

    def test_levels(self):
        self.assertEqual(rata_rmp.LEVELS, ("ok", "warn", "error"))
        self.assertEqual(Reply.issues([rata_rmp.Issue("warn", "w", "m")]).status, "warn")

    def test_py_typed(self):
        self.assertTrue((Path(rata_rmp.__file__).parent / "py.typed").is_file())


@unittest.skipUnless(shutil.which("mypy") or importlib.util.find_spec("mypy"), "needs mypy")
class TypeCheckTests(unittest.TestCase):
    def test_mypy_strict(self):
        # [tool.mypy] in pyproject.toml: strict, the package and the examples.
        out = subprocess.run([sys.executable, "-m", "mypy"] if importlib.util.find_spec("mypy") else ["mypy"],
                             cwd=REPO / "rmp" / "python", capture_output=True, text=True, timeout=300)
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)


@unittest.skipUnless(binary("rata"), "needs the rata binary")
class InstallTests(unittest.TestCase):
    """TLS and rmp.json, with a scratch install made by rata init."""

    def init(self, tmp: str, name: str, port: int) -> str:
        root = os.path.join(tmp, name)
        subprocess.run([binary("rata"), "init", root], check=True, capture_output=True)
        cfg = Path(root, "core", "cfg", "service.toml")
        cfg.write_text(cfg.read_text().replace("port          = 7767", f"port          = {port}"))
        subprocess.run([binary("rata"), "install"], check=True, capture_output=True, env={**os.environ, "RATA": root})
        return root

    def test_tls_and_connect_service(self):
        (port,) = free_ports(1)
        with tempfile.TemporaryDirectory() as tmp:
            root = self.init(tmp, "a", port)
            other = self.init(tmp, "b", port)
            server = Server(ServerOptions.for_service("rata_monitor", root))
            server.topic("echo", lambda req: req.content)
            server.start()
            try:
                self.assertTrue(json.loads(Path(root, "work/cfg/rmp.json").read_text())["services"]["RATA_MONITOR"])
                # By name, from rmp.json: TLS with the install's own CA.
                c = Client.connect_service("RATA_MONITOR", root)
                self.assertEqual(c.request("echo", "hi").content, "hi")
                c.close()
                # Trusting only the CA file.
                ca = os.path.join(root, "work", "public", "ca.crt")
                with Client.connect(ClientOptions("localhost", port, tls=ca)) as c:
                    self.assertEqual(c.request("ping").status, "ok")
                # Plain is allowed from this machine.
                with Client.connect(ClientOptions("127.0.0.1", port)) as c:
                    self.assertEqual(c.request("ping").status, "ok")
                # Another install's CA isn't trusted.
                with self.assertRaises(RmpError) as e:
                    Client.connect(ClientOptions("localhost", port, tls=os.path.join(other, "work", "public", "ca.crt")))
                self.assertEqual(e.exception.code, "untrusted_cert")
            finally:
                server.stop()


if __name__ == "__main__":
    unittest.main()
