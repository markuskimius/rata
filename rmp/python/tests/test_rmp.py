"""Tests for rata_rmp. Some use the rata and rmp binaries: set RATA_BIN and
RMP_BIN, or build them (cargo build) so target/debug has them."""

from __future__ import annotations

import asyncio
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import rata_rmp  # noqa: E402
from rata_rmp import _wire, ids  # noqa: E402
from rata_rmp import AsyncClient, Client, ClientOptions, Reply, RmpError, Server, ServerOptions  # noqa: E402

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
