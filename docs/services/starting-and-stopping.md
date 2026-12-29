# 8. Starting and stopping

<!-- nav -->
[← 7. Commands and processes](processes.md) · [Contents](../README.md) · [9. Services from other packages →](packages.md)
<!-- /nav -->

Five commands work on services:

| Command | What it does |
|---|---|
| `rata start [NAME]... [--all]` | Start services that are not already running |
| `rata stop [NAME]... [--all] [-t SECS]` | Stop running services (reverse config order) |
| `rata restart [NAME]... [--all] [-t SECS]` | Stop, then start services |
| `rata status [NAME]... [-v] [--json]` | Show whether each service is running |
| `rata check` | Validate the config and show what each service matches |

[Commands](../reference/commands.md) lists every option of every command.

## Choosing services

Without names, a command acts on every service in `service.toml`. With
names, it acts on those only, still in config order. A name ignores case
when only one service matches it, so `rata stop web_api` stops
`WEB_API`. An unknown name is an error, and so is the name of a remote
service, which rata never starts or stops:

```console
$ rata status nosuch
error: unknown service "nosuch" (configured: RATA_MONITOR, RATA_CRON, WEB_API, WORKER, CACHE)
```

`-q` (`--quiet`) prints errors only.

## Starting

```console
$ rata start
WEB_API  started           pid 4121  log work/log/WEB_API_20261125_143207.0.log
WORKER   already running   pid 3010
CACHE    FAILED            exited within 500ms (code 1), see work/log/CACHE_20261125_143207.0.log
```

- Services start in config order. A service already running is skipped.
- Each new process is detached from the terminal and writes to a new log
  file (see [Commands and processes](processes.md#how-commands-run)).
- After 500 ms, rata reports `FAILED` if the process has exited, with its
  exit code and the log to read, or if no process matches its `psline`
  (see [When the process isn't the
  command](processes.md#when-the-process-isnt-the-command)).

`rata start` exits with 0 when every service it acted on is running, and
3 when one failed to start.

Half a second only catches a service that fails at once. A service that
dies later is the monitor's to report: its built-in `service.running`
check gives an error for every service that should be running and isn't
(see [Health checks](../monitoring/health-checks.md)).

## Stopping

```console
$ rata stop
CACHE         not running
WORKER        stopped           pid 3010
WEB_API       stopped           pid 4121
RATA_MONITOR  skipped           explicit_stop; stop it with: rata stop RATA_MONITOR
RATA_CRON     skipped           explicit_stop; stop it with: rata stop RATA_CRON
```

Services stop in the **reverse** of config order, so a service stops
before the ones it was started after. For each, rata:

1. asks every matching process to stop: SIGTERM on Linux and macOS,
   CTRL_BREAK on Windows;
2. waits up to the service's `stop_timeout` (10 seconds unless set);
3. force-kills what is left: SIGKILL, or `TerminateProcess` on Windows.

`-t SECS` (`--timeout`) sets the wait for this command, for every
service. A service that had to be killed is reported, but counts as
stopped:

```console
$ rata stop STUBBORN
STUBBORN  stopped (forced)  pid 5230  did not exit within 2s; killed
```

**Child processes.** A service rata started leads a process group of its
own, so the signals go to the whole group: the service and any processes
it started. A process started by hand gets the signal on its own process
id only, so rata never signals the shell or the other jobs of a
terminal.

`rata stop` exits with 0 when every service it acted on is stopped, and 3
when a process couldn't be stopped, such as one owned by another user,
or one still running 5 seconds after it was killed.

**Stopping cleanly.** A service should catch SIGTERM (and CTRL_BREAK on
Windows), finish or abandon its work, and exit within `stop_timeout`. Set
`stop_timeout` higher for a service that needs longer, up to 3600
seconds. [Running under rata](../develop/rmp/running-under-rata.md)
shows how in each RMP language.

## Restarting

`rata restart` stops the services, in reverse order, then starts again,
in config order, every one that is now stopped, including one that
wasn't running before:

```console
$ rata restart
CACHE         not running
WORKER        stopped           pid 3010
WEB_API       stopped           pid 4121
WEB_API       started           pid 4130  log work/log/WEB_API_20261126_100326.0.log
WORKER        started           pid 4131  log work/log/WORKER_20261126_100326.0.log
CACHE         FAILED            exited within 500ms (code 1), see work/log/CACHE_20261126_100326.0.log
RATA_MONITOR  skipped           explicit_stop; restart it with: rata restart RATA_MONITOR
RATA_CRON     skipped           explicit_stop; restart it with: rata restart RATA_CRON
```

A service that couldn't be stopped isn't started again. `-t` works as for
`rata stop`.

## `explicit_start` and `explicit_stop`

Some services should only start or stop when you ask for them by name:

- **`explicit_start = true`**: `rata start` and `rata restart` without
  names skip the service. Use it for a service you run only now and then.
- **`explicit_stop = true`**: `rata stop` and `rata restart` without
  names skip the service. RATA_MONITOR and RATA_CRON set it, so a bare
  `rata stop` leaves the monitor recording and the scheduler running
  jobs.

Such a service is included when you name it (`rata stop RATA_MONITOR`)
or pass `--all` (`-a`), which acts on every service:

```console
$ rata stop --all
CACHE         not running
WORKER        not running
WEB_API       not running
RATA_CRON     stopped           pid 4101
RATA_MONITOR  stopped           pid 4100
```

A bare command lists the services it skipped, with the command that
would include them. `rata check` shows which services set either flag.
The monitor doesn't report a service with `explicit_start` that isn't
running.

## `rata status`

```console
$ rata status
NAME          STATE    PID   DESCRIPTION
RATA_MONITOR  running  4100  rata Monitor
WEB_API       running  4121  Web API Server
WORKER        running  3010  Background Job Worker
CACHE         stopped  -     Cache Server
```

A service's state is one of:

| State | Means |
|---|---|
| `running` | At least one process matches it |
| `stopped` | No process matches it |
| `crashed` | No process matches it, and rata started it and didn't stop it: it ended without a clean stop (it crashed, was killed from outside rata, or the machine went down) |
| `held` | No process matches it, because in a cluster the node's role keeps it stopped: its `run_in` leaves the role out |

`rata status` exits with 0 when every service shown is running or held,
and 2 when one is stopped or crashed, so a script can test it.

rata tells a crash from a stop by a **run record**,
`work/run/service/<NAME>.json`: `rata start` writes one once the service
is up, with its processes and their start times, and a clean `rata stop`
deletes it. A record whose processes are gone (no process with that PID
that started at that time) means the service crashed. Its next `rata
start` or `rata stop` clears it.

`-v` (`--verbose`) adds, for each service, the command line it matches,
each matching process, its latest log, where it serves RMP, and the
status it reports; for a stopped service, it lists [near
misses](processes.md#near-misses).

`--json` prints the same information as JSON, for scripts:

```console
$ rata status --json WEB_API
{
  "services": [
    {
      "description": "Web API Server",
      "log": "/opt/rata/work/log/WEB_API_20261126_142952.0.log",
      "name": "WEB_API",
      "near_misses": [],
      "processes": [],
      "state": "stopped"
    }
  ],
  "version": 1
}
```

## RMP status

A service with a `port` serves RMP, and may answer the `status` topic
with its own judgment of its health: a level and a one-line summary (see
[The status topic](../rmp/status.md)). `rata status -v` shows where each
local service serves RMP and, without names, lists the remote services
after the local ones. It also asks each running local service with a
port, and each remote service, for its `status`, all at once, waiting at
most 3 seconds, and shows the level and summary it reports:

```text
RATA_MONITOR  running  4120  rata Monitor
    rmp        port 7767 on localhost; TLS; no secret
    status     WARN   /data disk 85% full (over 80%)

REMOTE         ADDRESS                 DESCRIPTION
PROD2_MONITOR  prod2.example.com:7767  The monitor on prod2
    rmp        TLS, trusting prod2.crt; secret monitoring.secret
    status     OK     14 checks ok
```

A service that can't be reached, or whose answer has no `level`, shows
`ERROR` and why; one without a `status` topic shows `none`. The exit
status still says only whether services are running.

`rata status --json` always asks the running local services with a port
(remote services aren't in the JSON) and gives each of them
`rmp_status`:

```json
"rmp_status": {"result": "answered", "level": "warn", "summary": "price feed 4s behind", "fields": {"lag_ms": 4120}}
"rmp_status": {"result": "none"}
"rmp_status": {"result": "failed", "message": "does not answer on RMP: ..."}
```

A stopped service, or one without a port, has no `rmp_status`. The
monitor asks the same question at every sample, and reports the answer
as the `service.status` check (see [Health
checks](../monitoring/health-checks.md)).

## One command at a time

Only one `rata start`, `stop`, or `restart` runs at a time per install.
Another one waits for it, up to 30 seconds, then fails with exit code 3.
The `RATA_LOCK_TIMEOUT` environment variable sets a different wait, in
seconds. `rata install` and `rata cert new` take the same lock.
`status`, `mon`, and `check` never wait. The lock is the file
`$RATA/work/run/rata.lock`; the operating system releases it when the
command exits, so a crash never leaves it held.

## On Windows

The commands work the same on Windows, with these differences:

- A service is started in a new process group, and stopped with
  CTRL_BREAK, which a C program sees as `SIGBREAK`. A JVM answers
  CTRL_BREAK with a thread dump and goes on running, so run Java services
  with `-Xrs` on Windows (see [the Java
  chapter](../develop/java/rmp.md#running-under-rata)).
- A process started by hand in a shared console window is force-stopped
  directly, because a CTRL_BREAK would also reach the shell. `rata stop`
  reports it as `stopped (forced)`, with `no graceful stop possible`.
- A process that is already exiting may refuse `TerminateProcess`; rata
  counts it as stopped.
- **Program copies.** Windows does not let a running program's file be
  replaced. So when a service's `start` program is a bare name (no
  directory) of a program installed next to `rata.exe`, such as
  `rata-monitor`, `rata start` copies it to `$RATA\work\run\bin` and runs
  the copy. A running monitor then never blocks an upgrade of rata; see
  [Upgrading on Windows](../upgrading.md#upgrading-on-windows).

<!-- nav -->
[← 7. Commands and processes](processes.md) · [Contents](../README.md) · [9. Services from other packages →](packages.md)
<!-- /nav -->
