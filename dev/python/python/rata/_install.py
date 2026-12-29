"""A rata install: its folders, its services, their status, starting and
stopping them, the monitor's and the scheduler's documents and jobs, and
the node in a cluster."""

from __future__ import annotations

import json
import os
from collections.abc import Iterable, Iterator
from dataclasses import dataclass, field
from typing import Any, Literal

from . import _rata
from ._errors import Error

Level = Literal["ok", "warn", "error"]
"""A level: how rata (or a service) judges health."""
LEVELS: tuple[Level, ...] = ("ok", "warn", "error")
"""The levels, best first."""

PathName = Literal[
    "root",
    "core",
    "core_cfg",
    "work",
    "cfg",
    "log",
    "run",
    "monitor",
    "cron",
    "cron_state",
    "cron_log",
    "cron_run",
    "service_toml",
    "monitor_toml",
    "archive_toml",
    "cron_toml",
    "private",
    "public",
]
"""The folders and files `Install.path` names."""

Outcome = Literal[
    "started",
    "already_running",
    "unmatched",
    "start_failed",
    "stopped",
    "not_running",
    "stop_failed",
    "skipped",
    "held",
]
"""What happened to one service in a start, stop, or restart."""

State = Literal["running", "stopped", "held", "crashed"]
"""A service's state, as `rata status` shows it: `held` is not running
because the node's role keeps it stopped (its `run_in` leaves the role
out), which is as it should be; `crashed` is not running although rata
started it and didn't stop it."""

Role = Literal["primary", "secondary", "tertiary"]
"""A cluster node's role."""


def _names(names: str | Iterable[str] | None) -> list[str]:
    if names is None:
        return []
    if isinstance(names, str):
        return [names]
    return list(names)


@dataclass(frozen=True)
class Service:
    """A service rata runs: a `[[service]]` with `start`."""

    name: str
    description: str | None
    start: list[str]
    """The start command, split, with `${RATA}` expanded; the program first."""
    port: int | None
    """The port it serves RMP on, or None."""
    explicit_start: bool
    """A start or restart without names leaves it out."""
    explicit_stop: bool
    """A stop or restart without names leaves it out."""


@dataclass(frozen=True)
class Remote:
    """A remote service: a `[[service]]` without `start`, reached over RMP."""

    name: str
    description: str | None
    host: str
    port: int


@dataclass(frozen=True)
class ServiceState:
    """Whether a service is running, from the processes. (The `status`
    topic's answer is `rata.rmp.ServiceStatus`.)"""

    name: str
    state: State
    """`running`, `stopped`, `held` (kept stopped by the node's role), or
    `crashed` (it ended without being stopped)."""
    pids: list[int]
    """The processes that match it."""
    uptime: int | None
    """How long the first has been running, in seconds; None when stopped."""
    log: str | None
    """Its newest log file, or None."""

    @property
    def running(self) -> bool:
        """Whether it is running."""
        return self.state == "running"

    @property
    def ok(self) -> bool:
        """Whether it is as it should be: running, or held by the node's
        role (as `rata status`'s exit status counts it)."""
        return self.state in ("running", "held")


@dataclass(frozen=True)
class ReportEntry:
    """What happened to one service in a start, stop, or restart."""

    action: Literal["start", "stop", "restart"]
    """`restart` only for a service a restart skipped."""
    name: str
    outcome: Outcome
    message: str
    """What happened, in one line, as rata's commands say it."""
    pids: list[int] = field(default_factory=list)
    """The started process first, for a start."""
    log: str | None = None
    """A start's new log file."""

    @property
    def ok(self) -> bool:
        """Whether it went as asked: not `unmatched`, `start_failed`, or
        `stop_failed`."""
        return self.outcome not in ("unmatched", "start_failed", "stop_failed")


@dataclass(frozen=True)
class Report:
    """What a start, stop, or restart did: one entry per service and
    action, in the order they were done (a restart's stops, then its
    starts), then the services it skipped."""

    entries: list[ReportEntry]

    @property
    def ok(self) -> bool:
        """Whether no service failed to start or stop, as the commands'
        exit status 0."""
        return all(e.ok for e in self.entries)

    def __iter__(self) -> Iterator[ReportEntry]:
        return iter(self.entries)

    def __len__(self) -> int:
        return len(self.entries)

    def __getitem__(self, i: int) -> ReportEntry:
        return self.entries[i]


class Install:
    """A rata install: its root folder and its service configuration
    (`work/cfg/service.toml`), read when it is opened and by `reload`.
    Its other files (`cron.toml`, `monitor.toml`, the monitor's samples) are
    read each time a call needs them. Several threads may use one install
    at once."""

    def __init__(self, native: _rata.Install) -> None:
        self._i = native

    @staticmethod
    def open(root: str | os.PathLike[str] | None = None) -> Install:
        """Open the install at `root`, an absolute path, or the one `$RATA`
        names. Raises `rata.Error`: `rata_not_set`, `rata_invalid`,
        `config_not_found`, `config_invalid` (with where), or `config_read`."""
        return Install(_rata.Install.open(None if root is None else os.fspath(root)))

    def reload(self) -> None:
        """Read the service configuration again, as after `rata install`.
        On failure the install is left as it was."""
        self._i.reload()

    @property
    def root(self) -> str:
        """The root folder."""
        return self._i.root

    def path(self, name: PathName) -> str:
        """A folder or file of the install (it may not exist yet): `log` is
        `work/log`, `service_toml` is `work/cfg/service.toml`, and so on."""
        return self._i.path(name)

    def __repr__(self) -> str:
        return f"Install({self.root!r})"

    # ------------------------------------------------------------ configuration

    def services(self) -> list[Service]:
        """The services rata runs, in the configuration's order."""
        return [Service(*s) for s in self._i.services()]

    def service(self, name: str) -> Service:
        """The service `name`: an exact match, or else the only one matching
        ignoring case. Raises `rata.Error`: `unknown_service`,
        `ambiguous_service`, or `remote_service`."""
        return Service(*self._i.services()[self._i.find_service(name)])

    def remotes(self) -> list[Remote]:
        """The remote services."""
        return [Remote(*r) for r in self._i.remotes()]

    def remote(self, name: str) -> Remote | None:
        """The remote service `name` (matched as `service` matches), or None."""
        at = self._i.find_remote(name)
        return None if at is None else Remote(*self._i.remotes()[at])

    # ------------------------------------------------------------ status

    def status(self, names: str | Iterable[str] | None = None) -> list[ServiceState]:
        """Which services are running (the ones named, or all), from the
        running processes, as `rata status` shows them. It asks no service
        anything; `status_document` does."""
        return [ServiceState(n, st, p, u, lg) for n, st, p, u, lg in self._i.status(_names(names))]

    def status_document(self, names: str | Iterable[str] | None = None) -> dict[str, Any]:
        """The document `rata status --json` prints: each service's state,
        processes, and log, and what each running service with a port
        answered on RMP's `status` topic (waiting at most 3 seconds)."""
        doc: dict[str, Any] = json.loads(self._i.status_document(_names(names)))
        return doc

    # ------------------------------------------------------------ start, stop

    def start(self, names: str | Iterable[str] | None = None, *, all: bool = False) -> Report:
        """Start the services named, or every service except those that set
        `explicit_start` (unless `all`), as `rata start` does, holding the
        install's lock. Raises `rata.Error` only when it did nothing (an
        unknown name, `lock_busy`); a service that fails to start is in the
        report."""
        return self._act("start", names, all, None)

    def stop(
        self, names: str | Iterable[str] | None = None, *, all: bool = False, timeout: float | None = None
    ) -> Report:
        """Stop the services named, or every service except those that set
        `explicit_stop` (unless `all`), in reverse order, as `rata stop`
        does: gracefully, then by force after `timeout` seconds (each
        service's `stop_timeout` if None)."""
        return self._act("stop", names, all, timeout)

    def restart(
        self, names: str | Iterable[str] | None = None, *, all: bool = False, timeout: float | None = None
    ) -> Report:
        """Stop the services, then start the ones that stopped, as `rata
        restart` does."""
        return self._act("restart", names, all, timeout)

    def _act(self, action: str, names: str | Iterable[str] | None, all: bool, timeout: float | None) -> Report:
        entries = self._i.act(action, _names(names), all, timeout)
        return Report([ReportEntry(*e) for e in entries])

    # ------------------------------------------------------------ monitor and jobs

    def mon_document(self, names: str | Iterable[str] | None = None) -> dict[str, Any]:
        """The document `rata mon --json` prints (and RATA_MONITOR serves on
        its `status` topic): the system's level and summary, the checks, the
        newest sample, the services (only those named, if any), and the
        jobs."""
        doc: dict[str, Any] = json.loads(self._i.mon_document(_names(names)))
        return doc

    def mon_level(self) -> Level:
        """The system's level, as `rata mon` shows it: the worst of the
        monitor's checks, or `error` when its data is missing or out of
        date."""
        level = self.mon_document().get("level")
        return level if level in ("ok", "warn") else "error"

    def job_document(self, names: str | Iterable[str] | None = None) -> dict[str, Any]:
        """The document `rata job --json` prints (and RATA_CRON serves on
        its `status` topic): the jobs' level and summary, and each job (only
        those named, if any). Raises `rata.Error` `unknown_job` or
        `ambiguous_job` for a name that matches none or several."""
        doc: dict[str, Any] = json.loads(self._i.job_document(_names(names)))
        return doc

    def job_start(self, name: str, wait: bool = False) -> int | None:
        """Start a run of the job `name`, as `rata job start` does, through
        a runner (the `rata-cron` program, next to Python or on `PATH`).
        With `wait`, wait for it to end and return its exit code (128 + n
        for a signal); else None once it has started. Raises `rata.Error`:
        `unknown_job`, `ambiguous_job`, `job_running`, `job_failed`, or
        `job_lost` (it ended without recording its exit code)."""
        return self._i.job_start(name, wait)

    def job_stop(self, name: str) -> bool:
        """Stop the job's run, if one is going, as `rata job stop` does, and
        wait until its end is recorded. Returns whether it stopped one."""
        return self._i.job_stop(name)

    # ------------------------------------------------------------ the node in a cluster
    #
    # Each call but service_on talks to this node's monitor on the cluster
    # port (on loopback, with the cluster's TLS and secret), and raises
    # `rata.Error` `monitor_down` when it can't reach it, or with the
    # monitor's code when it refuses (`warning` set when it only warned).
    # Without a cluster, the node is always the primary: node_state and
    # node_wait give that, node_document lists no other node, and the
    # node's commands raise `not_in_cluster`.

    def node_state(self) -> dict[str, Any]:
        """The node's state document: `node`, `state` (such as `PRIMARY`),
        `role` (`primary`, `secondary`, `tertiary`, or None), `phase`,
        `epoch`, `seq`, `since`, `reason`, `peers`, and more."""
        doc: dict[str, Any] = json.loads(self._i.node_state())
        return doc

    def node_document(self) -> dict[str, Any]:
        """What `rata node --json` prints: `node`, the node's state
        document, and `nodes`, a row per node of the cluster (none without
        a cluster)."""
        doc: dict[str, Any] = json.loads(self._i.node_document())
        return doc

    def node_wait(self, after: int = 0, service: str | None = None, timeout: float = 60.0) -> dict[str, Any]:
        """Wait for the state document's `seq` to pass `after` (0: answer
        at once), up to `timeout` seconds; then the document, changed or
        not, with `ack` (True when `service`, which has `state = "ack"`,
        must acknowledge it with `node_ack`) and `deadline_ms` (how long the
        monitor waits for that). Releases the GIL while it waits."""
        doc: dict[str, Any] = json.loads(self._i.node_wait(after, service, timeout))
        return doc

    def node_ack(self, service: str, seq: int, warnings: Iterable[tuple[str, str]] = ()) -> None:
        """Acknowledge the state `seq` for `service`: it is ready in it.
        On a secondary, `warnings` (code and message pairs, such as
        replication lag) say why it shouldn't take over now: a `rata
        failover` without `--force` then stops with them."""
        self._i.node_ack(service, seq, [(c, m) for c, m in warnings])

    def report_failure(self, service: str, reason: str) -> dict[str, Any]:
        """Report that `service` failed in a way only a failover fixes. The
        answer's `action` says what the monitor did: `failover`, `alert` (a
        primary with no secondary to hand over to stays PRIMARY), `failed`
        (any other node goes to FAILED), or `none` (already stopped or
        failed)."""
        doc: dict[str, Any] = json.loads(self._i.report_failure(service, reason))
        return doc

    def start_node(self, role: Role | None = None, force: bool = False) -> dict[str, Any]:
        """Start the node, as `rata start` without names does in a cluster
        (`role` as `--primary`, `--secondary`, or `--tertiary`), starting
        RATA_MONITOR first if needed: the node's state document once it has
        started."""
        doc: dict[str, Any] = json.loads(self._i.start_node(role, force))
        return doc

    def stop_node(self, failover: bool = False) -> dict[str, Any]:
        """Stop the node, as `rata stop` without names does in a cluster
        (`rata stop --failover` with `failover`)."""
        doc: dict[str, Any] = json.loads(self._i.stop_node(failover))
        return doc

    def failover(self, force: bool = False, reason: str | None = None) -> dict[str, Any]:
        """Fail over, as `rata failover [--force] [--reason TEXT]`: the
        monitor's answer, whose `primary` names the new primary. A warning
        (nothing changed) raises `rata.Error` with `warning` set."""
        doc: dict[str, Any] = json.loads(self._i.failover(force, reason))
        return doc

    def promote(self, force: bool = False) -> dict[str, Any]:
        """Make this TERTIARY the SECONDARY, as `rata promote [--force]`."""
        doc: dict[str, Any] = json.loads(self._i.promote(force))
        return doc

    def service_on(self, node: str, service: str) -> tuple[str, int] | None:
        """Where `service` runs on `node` (names as in `cluster.toml`, any
        case): its host and port, from `work/cfg/cluster.json`. None if the
        node or the service (with a port) isn't there, or the install isn't
        in a cluster."""
        return self._i.service_on(node, service)


__all__ = [
    "Error",
    "Install",
    "LEVELS",
    "Level",
    "Outcome",
    "PathName",
    "Remote",
    "Report",
    "ReportEntry",
    "Role",
    "Service",
    "ServiceState",
    "State",
]
