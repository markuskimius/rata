# 57. The install and its services

<!-- nav -->
[← 56. Getting started with Python](getting-started.md) · [Contents](../../README.md) · [58. The monitor and jobs →](monitor-and-jobs.md)
<!-- /nav -->

A Python program can work with a rata install as rata's own commands do:
read its configuration, see which services are running, and start, stop,
or restart them. This chapter builds `services.py`, a small `rata status`
and `rata start` of its own. [Services](../../services/README.md)
explains what rata does with services; this chapter shows the calls.

The program is
[dev/examples/python/services.py](../../../dev/examples/python/services.py).
Run it with `RATA` set to the install:

```sh
python services.py
python services.py start WORKER
```

## Opening an install

Everything starts from a `rata.Install`, which `Install.open` makes from
a root folder, or from `$RATA` when it is given none:

<!-- example: dev/examples/python/services.py#main -->
```python
def main(argv: list[str]) -> int:
    try:
        inst = rata.Install.open()  # the install in $RATA
    except rata.Error as e:
        print(f"{e.message} ({e.code})", file=sys.stderr)
        return 1
    if len(argv) == 3:
        return act(inst, argv[1], argv[2])
    list_services(inst)
    return status(inst)
```

Opening reads the install's service configuration,
`work/cfg/service.toml`, with the same checks as `rata check`. It fails
with a `rata.Error` whose `code` a program can test:

| Code | Why |
|---|---|
| `rata_not_set` | No root was given and `RATA` isn't set |
| `rata_invalid` | The root isn't an absolute path to a folder |
| `config_not_found` | The install has no `work/cfg/service.toml` (run `rata install`) |
| `config_invalid` | The file isn't valid; the error's `source`, `line`, and `column` say where |
| `config_read` | The file can't be read |

A `rata.Error`'s `message` is the text alone, and so is its `detail`
(the name JavaScript and Java use for it, where `message` is the whole
line); `str(e)` is the whole line, `source:line:column: message (code)`,
where the location is there only for an error in a file.

The configuration stays as it was read until `inst.reload()` reads it
again, as after a `rata install` (on failure, the install keeps what it
had). The install's other files, such as `cron.toml`, are read each time
a call needs them.

`inst.root` is the root, and `inst.path(name)` gives any of the
install's [folders and files](../../intro/install-layout.md#directory-layout):
`inst.path("log")` is `work/log`, `inst.path("service_toml")` is
`work/cfg/service.toml`, and so on (`rata.PathName` lists the names).
Several threads may use one install at once.

## Services and remote services

The configuration has two kinds of entries: services rata runs (with a
`start` command), and remote services, reached over RMP:

<!-- example: dev/examples/python/services.py#list -->
```python
def list_services(inst: rata.Install) -> None:
    """The services in service.toml: the ones rata runs, then remote ones."""
    print(f"install {inst.root}")
    for svc in inst.services():
        notes = f" [port {svc.port}]" if svc.port else ""
        if svc.explicit_start:
            notes += " [started only by name]"
        print(f"  {svc.name:<14} {svc.description or ''}{notes}")
    for remote in inst.remotes():
        print(f"  {remote.name:<14} [remote, {remote.host}:{remote.port}]")
```

A `rata.Service` holds the [service.toml
settings](../../reference/service-toml.md) a program is likely to need:
`name`, `description` (None if none), `start` (the start command, split,
with `${RATA}` expanded), `port` (None if none), and `explicit_start` and
`explicit_stop`. `inst.service(name)` finds one by name as rata's
commands do: the exact name, or the only one that matches ignoring case,
else it raises `unknown_service`, `ambiguous_service`, or
`remote_service`. A `rata.Remote` has `name`, `description`, `host`, and
`port`; `inst.remote(name)` finds one, or returns None.

## Which services are running

`inst.status()` looks at the running processes, as [`rata
status`](../../services/starting-and-stopping.md#rata-status) does, for the
services named, or all of them:

<!-- example: dev/examples/python/services.py#status -->
```python
def status(inst: rata.Install) -> int:
    """Whether each service is running: from the processes, as `rata status`."""
    for st in inst.status():  # every service; or inst.status(["WEB", "WORKER"])
        if st.running:
            print(f"{st.name:<14} running  pid {st.pids[0]}, up {st.uptime}s")
        else:
            print(f"{st.name:<14} {st.state}")  # stopped, held, or crashed
    return 0
```

Names are given as a list, or one name as a string; none means every
service, in the configuration's order. Each `rata.ServiceState` has the
service's `name`, its `state`, the `pids` of the processes that match
it, `uptime`, how long the first has been running in seconds (None when
it isn't), and its newest `log` file. The state is one of `rata.State`:

- **`"running"`**: a process matches it (`running` is True).
- **`"stopped"`**: none does.
- **`"held"`**: none does, because the node's role keeps it stopped (its
  `run_in` leaves the role out, in a [cluster](cluster.md)). Not an error.
- **`"crashed"`**: none does, and rata started it and didn't stop it: it
  ended without a clean stop. A clean stop (`inst.stop`) clears it.

`ok` is True for `"running"` and `"held"`, the states that are as they
should be.

`inst.status_document()` returns, as a dict, the document `rata status
--json` prints: the same, plus what each running service with a port
reports on RMP's [`status` topic](../../services/starting-and-stopping.md#rmp-status).
Asking takes up to 3 seconds for a service that doesn't answer, so use
`inst.status()` when the processes are enough.

## Starting and stopping

`inst.start`, `inst.stop`, and `inst.restart` do what [`rata start`,
`rata stop`, and `rata
restart`](../../services/starting-and-stopping.md) do, and report what
happened to each service. Without names, in an install without a
cluster, they also move the node's [state](cluster.md) as the commands
do: a stop leaves it STOPPED, a start PRIMARY. In a cluster they start
and stop services only; `start_node` and `stop_node` start and stop the
node:

<!-- example: dev/examples/python/services.py#act -->
```python
def act(inst: rata.Install, action: str, name: str) -> int:
    """Start, stop, or restart one service, as `rata start NAME` does."""
    try:
        if action == "start":
            report = inst.start(name)
        elif action == "stop":
            report = inst.stop(name)  # timeout=None: its stop_timeout
        else:
            report = inst.restart(name)
    except rata.Error as e:  # nothing was done: an unknown name, or the lock is busy
        print(f"{name}: {e.message} ({e.code})", file=sys.stderr)
        return 1
    for entry in report:
        print(f"{entry.action} {entry.name}: {entry.message}")
    return 0 if report.ok else 1
```

They follow the commands' rules:

- **Names, or none.** Named services are always acted on. With no names,
  a start leaves out the services that set `explicit_start`, a stop those
  that set `explicit_stop`, and a restart both, unless `all=True`, as
  `--all` does. Services left out are in the report as `skipped`.
- **Order.** Starts go in the configuration's order, stops in reverse; a
  restart stops, then starts what stopped.
- **The lock.** While it works, the call holds the install's lock,
  `work/run/rata.lock`, so it never runs at the same time as a `rata
  start` or `rata stop`. It waits for the lock as the commands do
  (`RATA_LOCK_TIMEOUT` seconds, 30 by default), then raises `lock_busy`.
- **Stop timeout.** `stop` and `restart` take `timeout`, in seconds,
  after which a process that hasn't exited is killed; None (the default)
  uses each service's `stop_timeout`.

A call raises `rata.Error` only when it did nothing (an unknown name, or
the lock). Otherwise it returns a `rata.Report`: a list of entries, one
per service and action, each a `rata.ReportEntry` with the `action`
(`"start"` or `"stop"`), an `outcome` (`started`, `already_running`,
`unmatched`, `start_failed`, `stopped`, `not_running`, `stop_failed`,
`skipped`, `held`: in a cluster, its `run_in` leaves out the node's
role), a `message` in the commands' words, the `pids`, and a start's
new `log` file. `report.ok` is true when no service failed, as the
commands' exit status 0 is.

A service started this way runs exactly as under `rata start`: in its
own session, with `RATA` set, its output in its log file. A program
named bare in `service.toml`, such as `rata-monitor`, is looked for on
the calling program's `PATH`. The calls release Python's GIL while they
wait, so other threads go on. On Windows, a graceful stop (CTRL_BREAK)
goes through a helper program, as with `rata stop`: the library uses
`rata-cron.exe` or `rata.exe` next to Python or on `PATH`, and without
either, stops by force ([On
Windows](../../services/starting-and-stopping.md#on-windows)).

## The program

With RATA_MONITOR running, two services of your own, one that starts
only by name, and a remote service:

```text
$ python services.py
install /opt/rata
  RATA_MONITOR   rata Monitor
  WEB_API        Web API Server
  WORKER         Queue worker
  CACHE           [started only by name]
  PROD2_MONITOR  [remote, prod2.example.com:7767]
RATA_MONITOR   running  pid 4127, up 86400s
WEB_API        running  pid 4131, up 86399s
WORKER         stopped
CACHE          stopped
$ python services.py start worker
start WORKER: started, pid 5210
$ python services.py restart WEB_API
stop WEB_API: stopped, pid 4131
start WEB_API: started, pid 5216
$ python services.py stop nope
nope: unknown service "nope" (configured: RATA_MONITOR, WEB_API, WORKER, CACHE) (unknown_service)
```

## API summary

| | |
|---|---|
| `rata.Install.open(root=None)`, `inst.reload()` | Open an install (`$RATA` if no root); read its configuration again |
| `inst.root`, `inst.path(name)` | Its folders and files (`rata.PathName`) |
| `inst.services()`, `inst.service(name)` | The services rata runs: `rata.Service` (`name`, `description`, `start`, `port`, `explicit_start`, `explicit_stop`) |
| `inst.remotes()`, `inst.remote(name)` | Remote services: `rata.Remote` (`name`, `description`, `host`, `port`) |
| `inst.status(names=None)` | Which services are running: `rata.ServiceState` (`name`, `state`, a `rata.State`, `running`, `ok`, `pids`, `uptime`, `log`) |
| `inst.status_document(names=None)` | What `rata status --json` prints, as a dict |
| `inst.start(names=None, all=False)`, `inst.stop(…, timeout=None)`, `inst.restart(…)` | Act on services, as the commands do |
| `rata.Report` (`entries`, `ok`; iterable), `rata.ReportEntry` (`action`, `name`, `outcome`, `message`, `pids`, `log`, `ok`) | What they did |
| `rata.Error` (`code`, `message` and `detail`, `source`, `line`, `column`, `warning`; `str(e)` the whole line) | Every failure |

<!-- nav -->
[← 56. Getting started with Python](getting-started.md) · [Contents](../../README.md) · [58. The monitor and jobs →](monitor-and-jobs.md)
<!-- /nav -->
