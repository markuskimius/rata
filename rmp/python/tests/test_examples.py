"""The examples in rmp/examples/python, which docs/develop/python/getting-started.md
and docs/develop/python/rmp.md show:
their own tests, then the PRICES service run by rata in a scratch install,
with the clients run against it as programs."""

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

from test_rmp import REPO, binary, free_ports

EXAMPLES = REPO / "rmp" / "examples" / "python"
SRC = REPO / "rmp" / "python" / "src"
sys.path.insert(0, str(EXAMPLES))

from test_prices import PricesTest  # noqa: E402,F401 - runs here too


def remove_tree(path: str) -> None:
    """rmtree, after making the tree writable: rata install makes work/cfg read-only."""
    for root, dirs, files in os.walk(path):
        for name in dirs + files:
            try:
                os.chmod(os.path.join(root, name), 0o700)
            except OSError:
                pass
    shutil.rmtree(path, ignore_errors=True)


class QuickstartTests(unittest.TestCase):
    def test_quickstart(self):
        (port,) = free_ports(1)
        env = {**os.environ, "PYTHONPATH": str(SRC)}
        r = subprocess.run([sys.executable, "quickstart.py", str(port)], cwd=EXAMPLES, env=env, capture_output=True, text=True, timeout=60)
        self.assertEqual((r.returncode, r.stdout), (0, "ok hello, world\n"), r.stderr)

    def test_readme_quick_start(self):
        # The package's README (PyPI shows it) has its own copy of the quick start.
        readme = (REPO / "rmp" / "python" / "README.md").read_text(encoding="utf-8")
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
        self.assertIn("AAPL: 187.5", out)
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
        self.assertRegex(r.stderr, r"^NO_SUCH: no RMP service 'NO_SUCH' in .* \(invalid_argument\)\n$")

    def test_rmp_test_and_rata_status(self):
        r = subprocess.run([binary("rmp"), "test", "PRICES", "price", '"NVDA"'], env=self.env, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn('"price": 129.0', r.stdout)
        out = self.rata("status", "-v", "PRICES")
        self.assertIn("PRICES", out)
        self.assertRegex(out, r"    status     OK +3 prices, changed")

    def test_wrong_secret_is_refused(self):
        code = (
            "import sys; from rata_rmp import Client, ClientOptions, RmpError\n"
            f"o = ClientOptions('localhost', {self.port}, tls='default', own_ca_dir=sys.argv[1], secret='rmp1_' + 'A' * 43)\n"
            "try:\n    Client.connect(o).request('ping')\nexcept RmpError as e:\n    print(e.code)\n"
        )
        r = subprocess.run([sys.executable, "-c", code, os.path.join(self.root, "work", "public")], env=self.env, capture_output=True, text=True)
        self.assertEqual(r.stdout.strip(), "auth_invalid", r.stderr)


if __name__ == "__main__":
    unittest.main()
