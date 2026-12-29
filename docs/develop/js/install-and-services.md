# 63. The install and its services

<!-- nav -->
[← 62. Getting started with JavaScript](getting-started.md) · [Contents](../../README.md) · [64. The monitor and jobs →](monitor-and-jobs.md)
<!-- /nav -->

A Node program can work with a rata install as rata's own commands do:
read its configuration, see which services are running, and start, stop,
or restart them. This chapter builds `services.mjs`, a small `rata
status` and `rata start` of its own. [Services](../../services/README.md)
explains what rata does with services; this chapter shows the calls.

The program is
[dev/examples/js/services.mjs](../../../dev/examples/js/services.mjs).
Run it with `RATA` set to the install:

```sh
node services.mjs
node services.mjs start WORKER
```

## Opening an install

Everything starts from an `Install`, which `Install.open` makes from a
root folder, or from `$RATA` when it is given none:

<!-- example: dev/examples/js/services.mjs#main -->
```js
async function main(args) {
  let inst;
  try {
    inst = Install.open(); // the install in $RATA
  } catch (e) {
    if (!(e instanceof RataError)) throw e;
    console.error(e.message); // the message ends with e.code
    return 1;
  }
  if (args.length === 2) return act(inst, args[0], args[1]);
  listServices(inst);
  return status(inst);
}
```

Opening reads the install's service configuration,
`work/cfg/service.toml`, with the same checks as `rata check`. It throws
a `RataError` whose `code` a program can test:

| Code | Why |
|---|---|
| `rata_not_set` | No root was given and `RATA` isn't set |
| `rata_invalid` | The root isn't an absolute path to a folder |
| `config_not_found` | The install has no `work/cfg/service.toml` (run `rata install`) |
| `config_invalid` | The file isn't valid; the error's `source`, `line`, and `column` say where |
| `config_read` | The file can't be read |

A `RataError`'s `message` is the whole line, `source:line:column: text
(code)`, where the location is there only for an error in a file; its
`detail` is the text alone.

The configuration stays as it was read until `inst.reload()` reads it
again, as after a `rata install` (on failure, the install keeps what it
had). The install's other files, such as `cron.toml`, are read each time
a call needs them.

**Synchronous, or a Promise.** Reading the configuration is quick, so
`Install.open`, `reload`, and the calls that only look at it
(`services`, `service`, `remotes`, `remote`, `path`) return at once.
Everything that scans processes, reads the monitor's data, asks a
service, or waits returns a Promise, and runs on Node's thread pool: the
event loop goes on serving while a service starts or a job runs.

`inst.root` is the root, and `inst.path(name)` gives any of the
install's [folders and files](../../intro/install-layout.md#directory-layout):
`inst.path('log')` is `work/log`, `inst.path('serviceToml')` is
`work/cfg/service.toml`, and so on (`PATH_NAMES` lists the names, which
are camelCase: `coreCfg`, `cronState`, `monitorToml`). A name it doesn't
know throws `invalid_argument`.

## Services and remote services

The configuration has two kinds of entries: services rata runs (with a
`start` command), and remote services, reached over RMP:

<!-- example: dev/examples/js/services.mjs#list -->
```js
/** The services in service.toml: the ones rata runs, then remote ones. */
function listServices(inst) {
  console.log(`install ${inst.root}`);
  for (const svc of inst.services()) {
    let notes = svc.port ? ` [port ${svc.port}]` : '';
    if (svc.explicitStart) notes += ' [started only by name]';
    console.log(`  ${svc.name.padEnd(14)} ${svc.description ?? ''}${notes}`);
  }
  for (const remote of inst.remotes()) {
    console.log(`  ${remote.name.padEnd(14)} [remote, ${remote.host}:${remote.port}]`);
  }
}
```

A service is a plain object with the [service.toml
settings](../../reference/service-toml.md) a program is likely to need:
`name`, `description` (null if none), `start` (the start command, split,
with `${RATA}` expanded), `port` (null if none), and `explicitStart` and
`explicitStop`. `inst.service(name)` finds one by name as rata's
commands do: the exact name, or the only one that matches ignoring case,
else it throws `unknown_service`, `ambiguous_service`, or
`remote_service`. A remote service has `name`, `description`, `host`, and
`port`; `inst.remote(name)` finds one, or returns null.

## Which services are running

`inst.status()` looks at the running processes, as [`rata
status`](../../services/starting-and-stopping.md#rata-status) does, for the
services named, or all of them:

<!-- example: dev/examples/js/services.mjs#status -->
```js
/** Whether each service is running: from the processes, as `rata status`. */
async function status(inst) {
  for (const st of await inst.status()) { // every service; or inst.status(['WEB', 'WORKER'])
    if (st.running) console.log(`${st.name.padEnd(14)} running  pid ${st.pids[0]}, up ${st.uptime}s`);
    else console.log(`${st.name.padEnd(14)} stopped`);
  }
  return 0;
}
```

Names are given as an array (or any iterable), or one name as a string;
none means every service, in the configuration's order. Each state has
the service's `name`, `running`, `state` (`'running'`, `'stopped'`,
`'crashed'`, or `'held'`, as [`rata
status`](../../services/starting-and-stopping.md#rata-status) shows
them: `'held'` is a service the node's role keeps stopped in a cluster),
the `pids` of the processes that match it, `uptime`, how long the first
has been running in seconds (null when stopped), and its newest `log`
file.

`inst.statusDocument()` resolves with the document `rata status --json`
prints: the same, plus what each running service with a port reports on
RMP's [`status` topic](../../services/starting-and-stopping.md#rmp-status).
Asking takes up to 3 seconds for a service that doesn't answer, so use
`inst.status()` when the processes are enough.

## Starting and stopping

`inst.start`, `inst.stop`, and `inst.restart` do what [`rata start`,
`rata stop`, and `rata
restart`](../../services/starting-and-stopping.md) do, and report what
happened to each service. Without names, in an install without a
cluster, they also move the node's [state](cluster.md) as the commands
do: a stop leaves it STOPPED, a start PRIMARY. In a cluster they start
and stop services only; `startNode` and `stopNode` start and stop the
node:

<!-- example: dev/examples/js/services.mjs#act -->
```js
/** Start, stop, or restart one service, as `rata start NAME` does. */
async function act(inst, action, name) {
  let report;
  try {
    if (action === 'start') report = await inst.start(name);
    else if (action === 'stop') report = await inst.stop(name); // no timeout: its stop_timeout
    else report = await inst.restart(name);
  } catch (e) {
    if (!(e instanceof RataError)) throw e;
    console.error(`${name}: ${e.message}`); // nothing was done: an unknown name, or the lock is busy
    return 1;
  }
  for (const entry of report) console.log(`${entry.action} ${entry.name}: ${entry.message}`);
  return report.ok ? 0 : 1;
}
```

They follow the commands' rules:

- **Names, or none.** Named services are always acted on. With no names
  (`undefined` or `null`), a start leaves out the services that set
  `explicit_start`, a stop those that set `explicit_stop`, and a restart
  both, unless `{ all: true }`, as `--all` does. Services left out are in
  the report as `skipped`.
- **Order.** Starts go in the configuration's order, stops in reverse; a
  restart stops, then starts what stopped.
- **The lock.** While it works, the call holds the install's lock,
  `work/run/rata.lock`, so it never runs at the same time as a `rata
  start` or `rata stop`. It waits for the lock as the commands do
  (`RATA_LOCK_TIMEOUT` seconds, 30 by default), then rejects with
  `lock_busy`. The wait is on Node's thread pool, not the event loop.
- **Stop timeout.** `stop` and `restart` take `{ timeout }`, in
  milliseconds, after which a process that hasn't exited is killed;
  without it, each service's `stop_timeout` applies.

A call rejects with a `RataError` only when it did nothing (an unknown
name, or the lock). Otherwise it resolves with a `Report`: an iterable of
entries (also `report.entries`, an array, and `report.length`), one per
service and action, each a `ReportEntry` with the `action` (`'start'` or
`'stop'`), an `outcome` (`started`, `already_running`, `unmatched`,
`start_failed`, `stopped`, `not_running`, `stop_failed`, `skipped`,
`held`: in a cluster, its `run_in` leaves out the node's role), a
`message` in the commands' words, the `pids`, and a start's new `log`
file. `report.ok` is true when no service failed, as the commands' exit
status 0 is.

A service started this way runs exactly as under `rata start`: in its
own session, with `RATA` set, its output in its log file. A program
named bare in `service.toml`, such as `rata-monitor`, is looked for on
the calling program's `PATH`. On Windows, a graceful stop (CTRL_BREAK)
goes through a helper program, as with `rata stop`: the library uses
`rata-cron.exe` or `rata.exe` next to `node.exe` or on `PATH`, and
without either, stops by force ([On
Windows](../../services/starting-and-stopping.md#on-windows)).

## The program

With RATA_MONITOR running, two services of your own, one that starts
only by name, and a remote service:

```text
$ node services.mjs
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
$ node services.mjs start worker
start WORKER: started, pid 5210
$ node services.mjs restart WEB_API
stop WEB_API: stopped, pid 4131
start WEB_API: started, pid 5216
$ node services.mjs stop nope
nope: unknown service "nope" (configured: RATA_MONITOR, WEB_API, WORKER, CACHE) (unknown_service)
```

## API summary

| | |
|---|---|
| `Install.open(root)`, `inst.reload()` | Open an install (`$RATA` if no root); read its configuration again |
| `inst.root`, `inst.path(name)` | Its folders and files (`PATH_NAMES`) |
| `inst.services()`, `inst.service(name)` | The services rata runs: `{ name, description, start, port, explicitStart, explicitStop }` |
| `inst.remotes()`, `inst.remote(name)` | Remote services: `{ name, description, host, port }` |
| `await inst.status(names)` | Which services are running: `{ name, running, state, pids, uptime, log }` |
| `await inst.statusDocument(names)` | What `rata status --json` prints |
| `await inst.start(names, { all })`, `inst.stop(names, { all, timeout })`, `inst.restart(…)` | Act on services, as the commands do |
| `Report` (`entries`, `length`, `ok`; iterable), `ReportEntry` (`action`, `name`, `outcome`, `message`, `pids`, `log`, `ok`) | What they did |
| `RataError` (`code`, `message`, `detail`, `source`, `line`, `column`) | Every failure |

<!-- nav -->
[← 62. Getting started with JavaScript](getting-started.md) · [Contents](../../README.md) · [64. The monitor and jobs →](monitor-and-jobs.md)
<!-- /nav -->
