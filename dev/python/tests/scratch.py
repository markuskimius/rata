"""Scratch rata installs for the tests, and the programs from the repository
root they need: rata, rata-cron (the runner of jobs), rata-monitor, and the
testsvc example (a fake service). Each is <NAME>_BIN if set (such as
RATA_BIN), or else target/debug's (cargo build --bin rata --bin rmp --bin
rata-cron --bin rata-monitor --example testsvc)."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

from test_rmp import REPO, binary


def toml_args(args: list[str]) -> str:
    """A TOML array of the arguments, each in single quotes."""
    return "[" + ", ".join(f"'{a}'" for a in args) + "]"


def remove_tree(path: str | Path) -> None:
    """rmtree, after making the tree writable: rata install makes work/cfg read-only."""
    for root, dirs, files in os.walk(path):
        for name in dirs + files:
            try:
                os.chmod(os.path.join(root, name), 0o700)
            except OSError:
                pass
    shutil.rmtree(path, ignore_errors=True)


def env_with_cron() -> dict[str, str]:
    """The environment with rata-cron's folder first on PATH, so the library
    finds the runner for jobs."""
    cron = binary("rata-cron")
    assert cron, "needs rata-cron"
    return {**os.environ, "PATH": os.path.dirname(cron) + os.pathsep + os.environ.get("PATH", "")}


class Scratch:
    """A scratch install: work/cfg written directly, as rata's own tests do
    (no rata init, so no RATA_MONITOR or RATA_CRON matching a real one).
    `close` stops the services named in `started` (by name only) and
    removes it."""

    def __init__(self, name: str):
        self.tag = f"{name}-{os.getpid()}-{time.time_ns()}"
        self.root = Path(tempfile.mkdtemp(prefix=f"rata-dev-py-{name}-"))
        (self.root / "work" / "cfg").mkdir(parents=True)
        self.started: list[str] = []

    def write(self, file: str, text: str) -> None:
        (self.root / "work" / "cfg" / file).write_text(text)

    def svc(self, svc: str, *extra: str) -> str:
        """A TOML array that runs testsvc, tagged for this install and `svc`."""
        exe = binary("testsvc")
        assert exe, "needs testsvc (cargo build --example testsvc)"
        return toml_args([exe, "--tag", f"{self.tag}-{svc}", *extra])

    def monitor_copy(self) -> str:
        """rata-monitor copied into $RATA/bin, so its command line is this
        install's own."""
        src = binary("rata-monitor")
        assert src, "needs rata-monitor"
        bin = self.root / "bin"
        bin.mkdir(exist_ok=True)
        exe = bin / Path(src).name
        shutil.copy(src, exe)
        return str(exe)

    def logs(self) -> str:
        out = ""
        for d in ("work/log", "work/log/cron"):
            for p in sorted((self.root / d).glob("*")) if (self.root / d).is_dir() else []:
                if p.is_file():
                    out += f"== {p}\n{p.read_text(errors='replace')}"
        return out

    def close(self) -> None:
        if self.started:
            subprocess.run(
                [str(binary("rata")), "stop", *self.started],
                env={**os.environ, "RATA": str(self.root)},
                capture_output=True,
                timeout=120,
            )
        remove_tree(self.root)


def needs() -> str | None:
    """Why the install tests can't run, or None."""
    for name in ("rata", "rata-cron", "rata-monitor", "testsvc"):
        if not binary(name):
            return f"needs {name} (cargo build --bin rata --bin rata-cron --bin rata-monitor --example testsvc)"
    return None


__all__ = ["REPO", "Scratch", "binary", "env_with_cron", "needs", "remove_tree", "toml_args"]
