# 69. The install and its services

<!-- nav -->
[← 68. Getting started with Java](getting-started.md) · [Contents](../../README.md) · [70. The monitor and jobs →](monitor-and-jobs.md)
<!-- /nav -->

A Java program can work with a rata install as rata's own commands do:
read its configuration, see which services are running, and start, stop,
or restart them. This chapter builds `Services`, a small `rata status`
and `rata start` of its own. [Services](../../services/README.md)
explains what rata does with services; this chapter shows the calls.

The program is
[dev/examples/java/Services.java](../../../dev/examples/java/Services.java).
Run it with `RATA` set to the install:

```sh
java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.12.0.jar Services.java
java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.12.0.jar Services.java start WORKER
```

<!-- example: dev/examples/java/Services.java#imports -->
```java
import io.github.markuskimius.rata.Install;
import io.github.markuskimius.rata.RataException;
import io.github.markuskimius.rata.Remote;
import io.github.markuskimius.rata.Report;
import io.github.markuskimius.rata.ReportEntry;
import io.github.markuskimius.rata.Service;
import io.github.markuskimius.rata.ServiceState;
```

## Opening an install

Everything starts from an `Install`, which `Install.open()` makes from
`$RATA`, and `Install.open(root)` from a root folder (a `Path`):

<!-- example: dev/examples/java/Services.java#main -->
```java
public static void main(String[] args) {
    int code;
    try (Install inst = Install.open()) { // the install in $RATA
        if (args.length == 2) {
            code = act(inst, args[0], args[1]);
        } else {
            listServices(inst);
            code = status(inst);
        }
    } catch (RataException e) {
        System.err.println(e.getMessage()); // the message ends with e.code()
        code = 1;
    }
    System.exit(code);
}
```

Opening reads the install's service configuration,
`work/cfg/service.toml`, with the same checks as `rata check`. It throws
a `RataException` whose `code()` a program can test:

| Code | Why |
|---|---|
| `rata_not_set` | No root was given and `RATA` isn't set |
| `rata_invalid` | The root isn't an absolute path to a folder |
| `config_not_found` | The install has no `work/cfg/service.toml` (run `rata install`) |
| `config_invalid` | The file isn't valid; the exception's `source()`, `line()`, and `column()` say where |
| `config_read` | The file can't be read |

A `RataException`'s message is the whole line, `source:line:column: text
(code)`, where the location is there only for an error in a file;
`detail()` is the text alone. It is unchecked, as `RmpException`, its
subclass, is.

The configuration stays as it was read until `inst.reload()` reads it
again, as after a `rata install` (on failure, the install keeps what it
had). The install's other files, such as `cron.toml`, are read each time
a call needs them.

**On the calling thread.** Every call runs on the thread that makes it.
Reading the configuration is quick, so `services()`, `service`,
`remotes()`, `remote`, and `path` return at once; `status`, `start`,
`stop`, `restart`, and the documents scan processes, ask services, or
wait, so a program that must stay responsive calls them from a thread of
its own (an `ExecutorService`, or a virtual thread on Java 21). An
`Install` may be shared between threads. It is `AutoCloseable`: `close()`
lets go of its native state, as the garbage collector does once nothing
holds it; later calls throw `closed`.

`inst.root()` is the root, and `inst.path(name)` gives any of the
install's [folders and files](../../intro/install-layout.md#directory-layout)
as a `Path`: `inst.path("log")` is `work/log`, `inst.path("serviceToml")`
is `work/cfg/service.toml`, and so on (`Install.PATH_NAMES` lists the
names, which are camelCase: `coreCfg`, `cronState`, `monitorToml`). A
name it doesn't know throws `invalid_argument`.

## Services and remote services

The configuration has two kinds of entries: services rata runs (with a
`start` command), and remote services, reached over RMP:

<!-- example: dev/examples/java/Services.java#list -->
```java
/** The services in service.toml: the ones rata runs, then remote ones. */
static void listServices(Install inst) {
    System.out.println("install " + inst.root());
    for (Service svc : inst.services()) {
        String notes = svc.port().isPresent() ? " [port " + svc.port().getAsInt() + "]" : "";
        if (svc.explicitStart()) {
            notes += " [started only by name]";
        }
        System.out.printf("  %-14s %s%s%n", svc.name(), svc.description().orElse(""), notes);
    }
    for (Remote remote : inst.remotes()) {
        System.out.printf("  %-14s [remote, %s:%d]%n", remote.name(), remote.host(), remote.port());
    }
}
```

A `Service` is a record with the [service.toml
settings](../../reference/service-toml.md) a program is likely to need:
`name()`, `description()` (an `Optional`), `start()` (the start command,
split, with `${RATA}` expanded), `port()` (an `OptionalInt`), and
`explicitStart()` and `explicitStop()`. `inst.service(name)` finds one
by name as rata's commands do: the exact name, or the only one that
matches ignoring case, else it throws `unknown_service`,
`ambiguous_service`, or `remote_service`. A `Remote` has `name()`,
`description()`, `host()`, and `port()`; `inst.remote(name)` finds one,
as an `Optional`.

## Which services are running

`inst.status()` looks at the running processes, as [`rata
status`](../../services/starting-and-stopping.md#rata-status) does, for the
services named, or all of them:

<!-- example: dev/examples/java/Services.java#status -->
```java
/** Whether each service is running: from the processes, as `rata status`. */
static int status(Install inst) {
    for (ServiceState st : inst.status()) { // every service; or inst.status("WEB", "WORKER")
        if (st.running()) {
            long up = st.uptime().orElseThrow().toSeconds();
            System.out.printf("%-14s running  pid %d, up %ds%n", st.name(), st.pids().get(0), up);
        } else {
            System.out.printf("%-14s %s%n", st.name(), st.state()); // stopped, held, or crashed
        }
    }
    return 0;
}
```

Names are given as arguments, or as a `Collection`; none means every
service, in the configuration's order. Each `ServiceState` has the
service's `name()`, its `state()`, the `pids()` of the processes that
match it, `uptime()`, how long the first has been running (an
`Optional<Duration>`, empty when it isn't), and its newest `log()` file.
The state is one of `ServiceState.STATES`:

- **`"running"`**: a process matches it (`running()` is true).
- **`"stopped"`**: none does.
- **`"held"`**: none does, because the node's role keeps it stopped (its
  `run_in` leaves the role out, in a [cluster](cluster.md)). Not an error.
- **`"crashed"`**: none does, and rata started it and didn't stop it: it
  ended without a clean stop. A clean stop (`inst.stop`) clears it.

`ok()` is true for `"running"` and `"held"`, the states that are as they
should be.

`inst.statusDocument()` returns the document `rata status --json`
prints, parsed (a `Map`, read by the library's [JSON reader](rmp.md#sending-requests)),
and `inst.statusDocumentJson()` its text: the same, plus what each
running service with a port reports on RMP's [`status`
topic](../../services/starting-and-stopping.md#rmp-status). Asking takes
up to 3 seconds for a service that doesn't answer, so use `inst.status()`
when the processes are enough.

## Starting and stopping

`inst.start`, `inst.stop`, and `inst.restart` do what [`rata start`,
`rata stop`, and `rata
restart`](../../services/starting-and-stopping.md) do, and report what
happened to each service. Without names, in an install without a
cluster, they also move the node's [state](cluster.md) as the commands
do: a stop leaves it STOPPED, a start PRIMARY. In a cluster they start
and stop services only; `startNode` and `stopNode` start and stop the
node:

<!-- example: dev/examples/java/Services.java#act -->
```java
/** Start, stop, or restart one service, as `rata start NAME` does. */
static int act(Install inst, String action, String name) {
    Report report;
    try {
        report = switch (action) {
            case "start" -> inst.start(name);
            case "stop" -> inst.stop(name); // no timeout: its stop_timeout
            default -> inst.restart(name);
        };
    } catch (RataException e) {
        System.err.println(name + ": " + e.getMessage()); // nothing was done: an unknown name, or the lock is busy
        return 1;
    }
    for (ReportEntry entry : report) {
        System.out.println(entry.action() + " " + entry.name() + ": " + entry.message());
    }
    return report.ok() ? 0 : 1;
}
```

They follow the commands' rules:

- **Names, or none.** Named services are always acted on. With no names,
  a start leaves out the services that set `explicit_start`, a stop those
  that set `explicit_stop`, and a restart both, unless `all` is true
  (`inst.start(List.of(), true)`), as `--all` does. Services left out are
  in the report as `skipped`.
- **Order.** Starts go in the configuration's order, stops in reverse; a
  restart stops, then starts what stopped.
- **The lock.** While it works, the call holds the install's lock,
  `work/run/rata.lock`, so it never runs at the same time as a `rata
  start` or `rata stop`. It waits for the lock as the commands do
  (`RATA_LOCK_TIMEOUT` seconds, 30 by default), then throws `lock_busy`.
- **Stop timeout.** `stop(names, all, timeout)` and `restart(names, all,
  timeout)` take a `Duration` after which a process that hasn't exited is
  killed; with none (or null), each service's `stop_timeout` applies.

A call throws a `RataException` only when it did nothing (an unknown
name, or the lock). Otherwise it returns a `Report`: an `Iterable` of
`ReportEntry` records (also `report.entries()`, a list, and
`report.size()`), one per service and action, each with the `action()`
(`"start"` or `"stop"`), an `outcome()` (`started`, `already_running`,
`unmatched`, `start_failed`, `stopped`, `not_running`, `stop_failed`,
`skipped`, `held`: in a cluster, its `run_in` leaves out the node's
role), a `message()` in the commands' words, the `pids()`, and a
start's new `log()` file. `report.ok()` is true when no service failed,
as the commands' exit status 0 is.

A service started this way runs exactly as under `rata start`: in its
own session, with `RATA` set, its output in its log file. A program
named bare in `service.toml`, such as `rata-monitor`, is looked for on
the calling program's `PATH`. On Windows, a graceful stop (CTRL_BREAK)
goes through a helper program, as with `rata stop`: the library uses
`rata-cron.exe` or `rata.exe` next to `java.exe` or on `PATH`, and
without either, stops by force ([On
Windows](../../services/starting-and-stopping.md#on-windows)).

## The program

With RATA_MONITOR running, two services of your own, one that starts
only by name, and a remote service:

```text
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.12.0.jar Services.java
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
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.12.0.jar Services.java start worker
start WORKER: started, pid 5210
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.12.0.jar Services.java restart WEB_API
stop WEB_API: stopped, pid 4131
start WEB_API: started, pid 5216
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.12.0.jar Services.java stop nope
nope: unknown service "nope" (configured: RATA_MONITOR, WEB_API, WORKER, CACHE) (unknown_service)
```

## API summary

| | |
|---|---|
| `Install.open()`, `Install.open(root)`, `inst.reload()`, `inst.close()` | Open an install (`$RATA`, or a `Path`); read its configuration again; let it go |
| `inst.root()`, `inst.path(name)` | Its folders and files (`Install.PATH_NAMES`) |
| `inst.services()`, `inst.service(name)` | The services rata runs: `Service` (`name`, `description`, `start`, `port`, `explicitStart`, `explicitStop`) |
| `inst.remotes()`, `inst.remote(name)` | Remote services: `Remote` (`name`, `description`, `host`, `port`) |
| `inst.status(names…)` | Which services are running: `ServiceState` (`name`, `state`, `running`, `ok`, `pids`, `uptime`, `log`; `ServiceState.STATES`) |
| `inst.statusDocument(names…)`, `inst.statusDocumentJson(names…)` | What `rata status --json` prints |
| `inst.start(names…)`, `inst.start(names, all)`, `inst.stop(names, all, timeout)`, `inst.restart(…)` | Act on services, as the commands do |
| `Report` (`entries`, `size`, `ok`; iterable), `ReportEntry` (`action`, `name`, `outcome`, `message`, `pids`, `log`, `ok`) | What they did |
| `RataException` (`code`, `getMessage`, `detail`, `source`, `line`, `column`) | Every failure |

<!-- nav -->
[← 68. Getting started with Java](getting-started.md) · [Contents](../../README.md) · [70. The monitor and jobs →](monitor-and-jobs.md)
<!-- /nav -->
