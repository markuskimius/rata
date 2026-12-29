"""The examples in dev/examples/python, which the Python chapters of the
book show (docs/develop/python): their own tests, the PRICES service run by
rata in a scratch install with the clients run against it as programs, and
the programs of the chapters on the install and its services, the monitor
and jobs, the node in a cluster, and REX, against a scratch install of
their own."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import sysconfig
import tempfile
import time
import unittest
from pathlib import Path

from scratch import Scratch, env_with_cron, needs, remove_tree, toml_args
from test_rmp import REPO, binary, free_ports

EXAMPLES = REPO / "dev" / "examples" / "python"
SRC = REPO / "dev" / "python" / "python"  # the package, with the native module built in place
sys.path.insert(0, str(EXAMPLES))

from test_prices import PricesTest  # noqa: E402,F401 - runs here too


class QuickstartTests(unittest.TestCase):
    def test_quickstart(self):
        (port,) = free_ports(1)
        env = {**os.environ, "PYTHONPATH": str(SRC)}
        r = subprocess.run([sys.executable, "quickstart.py", str(port)], cwd=EXAMPLES, env=env, capture_output=True, text=True, timeout=60)
        self.assertEqual((r.returncode, r.stdout), (0, "ok hello, world\n"), r.stderr)

    def test_readme_quick_start(self):
        # The package's README (PyPI shows it) has its own copy of the quick start.
        readme = (REPO / "dev" / "python" / "README.md").read_text(encoding="utf-8")
        code = readme.split("```python\n", 1)[1].split("```", 1)[0]
        (port,) = free_ports(1)
        code = code.replace("7771", str(port))
        env = {**os.environ, "PYTHONPATH": str(SRC)}
        r = subprocess.run([sys.executable, "-c", code], env=env, capture_output=True, text=True, timeout=60)
        self.assertEqual((r.returncode, r.stdout), (0, "ok hello, world\n"), r.stderr)


class UnderRataTests(unittest.TestCase):
    """PRICES as a rata service, as "Running under rata" describes."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp(prefix="rmp-examples-")
        cls.root = os.path.join(cls.tmp, "rata")
        cls.env = {**os.environ, "RATA": cls.root, "PYTHONPATH": str(SRC), "PYTHONUNBUFFERED": "1"}
        (cls.port,) = free_ports(1)
        cls.rata("init", cls.root)
        os.makedirs(os.path.join(cls.root, "bin"), exist_ok=True)
        shutil.copy(EXAMPLES / "prices_server.py", Path(cls.root, "bin", "prices_server.py"))
        cls.rata("secret", os.path.join(cls.root, "core", "private", "prices.secret"))
        cfg = Path(cls.root, "core", "cfg", "service.toml")
        # The service.toml entry from docs/develop/python/rmp.md, with this Python and a free port.
        start = f'[{json.dumps(sys.executable)}, "${{RATA}}/bin/prices_server.py"]'
        # A macOS framework build of Python runs as .../Python.app/Contents/MacOS/Python.
        psline = '\npsline = ["Python", "${RATA}/bin/prices_server.py"]' if sysconfig.get_config_var("PYTHONFRAMEWORK") else ""
        cfg.write_text(
            cfg.read_text()
            + f'\n[[service]]\nname   = "PRICES"\nstart  = {start}{psline}\nport   = {cls.port}\nsecret = "prices.secret"\n'
        )
        cls.rata("install")
        cls.rata("start", "PRICES")
        cls.wait_ready()

    @classmethod
    def tearDownClass(cls):
        try:
            cls.rata("stop", "PRICES")
        finally:
            remove_tree(cls.tmp)

    @classmethod
    def rata(cls, *args: str) -> str:
        r = subprocess.run([binary("rata"), *args], env=cls.env, capture_output=True, text=True, timeout=60)
        if r.returncode != 0:
            raise AssertionError(f"rata {' '.join(args)}: exit {r.returncode}\n{r.stdout}{r.stderr}")
        return r.stdout

    @classmethod
    def wait_ready(cls) -> None:
        deadline = time.monotonic() + 15
        while True:
            r = subprocess.run([binary("rmp"), "test", "PRICES", "ping"], env=cls.env, capture_output=True, text=True)
            if r.returncode == 0:
                return
            if time.monotonic() > deadline:
                logs = "".join(p.read_text() for p in Path(cls.root, "work", "log").glob("PRICES_*.log"))
                raise AssertionError(f"PRICES never answered: {r.stdout}{r.stderr}\nlog:\n{logs}")
            time.sleep(0.2)

    def run_example(self, *args: str) -> str:
        r = subprocess.run([sys.executable, *args], cwd=EXAMPLES, env=self.env, capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        return r.stdout

    def test_client(self):
        # Run first and alone in this class's order (test_client < test_client_*):
        # it changes AAPL, which the other tests then read as 250.
        out = self.run_example("prices_client.py")
        self.assertTrue(out.startswith("PRICES isn't in a cluster\nAAPL: 187.5\n"), out)
        self.assertIn("XYZ: error: no price for XYZ (unknown_symbol)", out)
        self.assertIn("AAPL: warn: AAPL moves 33%, from 187.5 to 250.0 (big_move)", out)
        self.assertNotIn("set to", out)  # not confirmed
        self.assertIn("AAPL 187.5, MSFT 410.25, NVDA 129.0", out)
        self.assertIn("report: {'count': 3, 'average': 242.25}", out)
        self.assertIn("status: ok 3 prices, changed", out)

    def test_client_confirmed_then_direct(self):
        out = self.run_example("prices_client.py", "--yes")
        self.assertIn("AAPL: set to 250.0", out)
        out = self.run_example("prices_client.py", "--direct", str(self.port), "--yes")
        self.assertIn("AAPL: 250.0", out)  # set by the run before
        self.assertIn("AAPL: set to 250.0", out)  # no move, so no warning
        self.assertNotIn("big_move", out)

    def test_client_async(self):
        out = self.run_example("prices_async.py")
        self.assertIn("MSFT: 410.25", out)
        self.assertRegex(out, r"AAPL [0-9.]+, MSFT 410.25, NVDA 129.0")
        self.assertIn("status: ok 3 prices, changed", out)

    def test_monitor_status(self):
        # The first program in docs/develop/python/getting-started.md, asking PRICES
        # (not RATA_MONITOR, which this install doesn't run).
        out = self.run_example("monitor_status.py", "PRICES")
        self.assertRegex(out, r"^PRICES: ok  3 prices, changed \d+s ago\n$")

    def test_monitor_status_unknown_service(self):
        r = subprocess.run([sys.executable, "monitor_status.py", "NO_SUCH"], cwd=EXAMPLES, env=self.env, capture_output=True, text=True, timeout=60)
        self.assertEqual((r.returncode, r.stdout), (1, ""), r.stderr)
        self.assertEqual(r.stderr, 'NO_SUCH: unknown service "NO_SUCH" (RMP services: RATA_MONITOR, RATA_CRON, PRICES) (invalid_argument)\n')

    def test_rmp_test_and_rata_status(self):
        r = subprocess.run([binary("rmp"), "test", "PRICES", "price", '"NVDA"'], env=self.env, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn('"price": 129.0', r.stdout)
        out = self.rata("status", "-v", "PRICES")
        self.assertIn("PRICES", out)
        self.assertRegex(out, r"    status     OK +3 prices, changed")

    def test_wrong_secret_is_refused(self):
        code = (
            "import sys; from rata.rmp import Client, ClientOptions, RmpError\n"
            f"o = ClientOptions('localhost', {self.port}, tls='default', own_ca_dir=sys.argv[1], secret='rmp1_' + 'A' * 43)\n"
            "try:\n    Client.connect(o).request('ping')\nexcept RmpError as e:\n    print(e.code)\n"
        )
        r = subprocess.run([sys.executable, "-c", code, os.path.join(self.root, "work", "public")], env=self.env, capture_output=True, text=True)
        self.assertEqual(r.stdout.strip(), "auth_invalid", r.stderr)


@unittest.skipIf(needs(), needs())
class LibraryExampleTests(unittest.TestCase):
    """services.py, jobs.py, and rex.py, against a scratch install with WEB,
    IDLE (only started by name), RATA_MONITOR (a copy of rata-monitor in
    $RATA/bin, sampling every 5 seconds), a remote service FAR, and jobs OK,
    FAIL (exit 3), and SLOW."""

    @classmethod
    def setUpClass(cls):
        cls.sc = sc = Scratch("library")
        monitor = sc.monitor_copy()
        sc.write(
            "service.toml",
            f'[[service]]\nname = "RATA_MONITOR"\ndescription = "rata Monitor"\nstart = {toml_args([monitor])}\nexplicit_stop = true\n\n'
            f'[[service]]\nname = "WEB"\ndescription = "Web server"\nstart = {sc.svc("WEB")}\n\n'
            f'[[service]]\nname = "IDLE"\nstart = {sc.svc("IDLE")}\nexplicit_start = true\n\n'
            '[[service]]\nname = "FAR"\nhost = "far.example.com"\nport = 7767\n',
        )
        sc.write("monitor.toml", "interval = 5\nsystem = false\n")
        sc.write(
            "cron.toml",
            f'[[job]]\nname = "OK"\ncommand = {sc.svc("OK", "--exit-now", "0")}\n\n'
            f'[[job]]\nname = "FAIL"\ncommand = {sc.svc("FAIL", "--exit-now", "3")}\n\n'
            f'[[job]]\nname = "SLOW"\ncommand = {sc.svc("SLOW", "--exit-after", "60")}\nstop_timeout = "3s"\n',
        )
        sc.started = ["WEB", "IDLE", "RATA_MONITOR"]
        cls.env = {**env_with_cron(), "RATA": str(sc.root), "PYTHONPATH": str(SRC), "RATA_LOCK_TIMEOUT": "10"}

    @classmethod
    def tearDownClass(cls):
        cls.sc.close()

    def run_example(self, args, code=0):
        r = subprocess.run([sys.executable, *args], cwd=EXAMPLES, env=self.env, capture_output=True, text=True, timeout=120)
        self.assertEqual(r.returncode, code, f"{args}: {r.stdout}{r.stderr}\nlogs:\n{self.sc.logs()}")
        return r

    def test_programs(self):
        squeeze = lambda s: " ".join(s.split())  # noqa: E731 - ignoring how wide the columns are
        # The install and its services.
        out = squeeze(self.run_example(["services.py"]).stdout)
        for want in [
            f"install {self.sc.root} ",
            "RATA_MONITOR rata Monitor ",
            "WEB Web server IDLE [started only by name]",
            "FAR [remote, far.example.com:7767]",
            "RATA_MONITOR stopped WEB stopped IDLE stopped",
        ]:
            self.assertIn(want, out)
        self.assertTrue(self.run_example(["services.py", "start", "web"]).stdout.startswith("start WEB: started, pid "))
        self.run_example(["services.py", "start", "RATA_MONITOR"])
        self.assertIn("WEB running pid ", squeeze(self.run_example(["services.py"]).stdout))
        r = self.run_example(["services.py", "stop", "NOPE"], 1)
        self.assertIn("(unknown_service)", r.stderr)
        out = self.run_example(["services.py", "restart", "WEB"]).stdout
        self.assertTrue(out.startswith("stop WEB: stopped, pid ") and "\nstart WEB: started, pid " in out, out)

        # The monitor and jobs: wait for the monitor's first sample.
        deadline = time.monotonic() + 40
        while True:
            out = self.run_example(["jobs.py"]).stdout
            if out.startswith("system: ok"):
                break
            self.assertLess(time.monotonic(), deadline, f"the monitor reported no ok: {out}\n{self.sc.logs()}")
            time.sleep(0.5)
        self.assertIn(" ok\nsampled: ", out)
        self.assertTrue(out.endswith("s ago)\njobs: ok  3 jobs, none running\n"), out)
        self.assertEqual(self.run_example(["jobs.py", "run", "ok"]).stdout, "ok exited 0\n")
        self.assertEqual(self.run_example(["jobs.py", "run", "FAIL"], 3).stdout, "FAIL exited 3\n")
        self.assertIn("jobs: error  job FAIL failed (exit 3)", self.run_example(["jobs.py"]).stdout)
        self.assertEqual(self.run_example(["jobs.py", "stop", "SLOW"]).stdout, "SLOW: not running\n")
        self.assertIn("unknown_job", self.run_example(["jobs.py", "run", "NOPE"], 1).stderr)

    def test_rex(self):
        self.assertEqual(
            self.run_example(["rex.py"]).stdout,
            "{'name': 'web-eu', 'port': 8081}\n[[service]]\nname = \"WEB_EU\"\nport = 8081\n"
            "bad:1:1: cannot add int and string; hint: convert with str() (rex.type.operand)\n",
        )
        self.assertEqual(self.run_example(["rex.py", "[base, upper(region)]"]).stdout, '[8080, "EU"]\n')
        self.assertEqual(
            self.run_example(["rex.py", "1 +"], 1).stdout,
            "expr:1:4: expected an expression, found the end (rex.syntax.token)\n",
        )


@unittest.skipIf(needs(), needs())
class NodeExampleTests(unittest.TestCase):
    """node.py (the program of docs/develop/python/cluster.md) in an install
    without a cluster, where the node is always the primary. tests/cluster.rs
    runs the Rust program in a real cluster."""

    def test_node(self) -> None:
        sc = Scratch("node-example")
        try:
            sc.write("service.toml", f'[[service]]\nname = "WEB"\nstart = {sc.svc("WEB")}\n')
            sc.started = ["WEB"]
            env = {**os.environ, "RATA": str(sc.root), "PYTHONPATH": str(SRC)}

            def node(*args: str, code: int = 0) -> subprocess.CompletedProcess[str]:
                r = subprocess.run([sys.executable, "node.py", *args], cwd=EXAMPLES, env=env, capture_output=True, text=True, timeout=60)
                self.assertEqual(r.returncode, code, f"{args}: {r.stdout}{r.stderr}")
                return r

            r = node()
            self.assertRegex(r.stdout, r"^\S+ is PRIMARY \(epoch 0, settled\)\n$")
            self.assertEqual(node("where", "PRICES").stdout, "not in a cluster\n")
            for args in (["failover"], ["failover", "--force"], ["fail", "PRICES", "disk gone"]):
                r = node(*args, code=1)
                self.assertEqual(r.stdout, "")
                self.assertTrue(r.stderr.endswith("(not_in_cluster)\n"), r.stderr)
            self.assertIn("usage: node [where SERVICE", node("nope").stderr)

            # After rata start, the standalone node's document has changed:
            # a watcher sees its state at once.
            r = subprocess.run([str(binary("rata")), "start"], env=env, capture_output=True, text=True, timeout=60)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            out = node("watch", "WEB", "1").stdout
            self.assertRegex(out, r"^\S+ is PRIMARY \(role primary\): started \(rata start by [^)]*\)\n$")
        finally:
            sc.close()


if __name__ == "__main__":
    unittest.main()
