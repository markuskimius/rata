# 45. The install and its services

<!-- nav -->
[← 44. Getting started with C](getting-started.md) · [Contents](../../README.md) · [46. The monitor and jobs →](monitor-and-jobs.md)
<!-- /nav -->

A C program can work with a rata install as rata's own commands do: read
its configuration, see which services are running, and start, stop, or
restart them. This chapter builds `services`, a small `rata status` and
`rata start` of its own. [Services](../../services/README.md) explains
what rata does with services; this chapter shows the calls.

The program is [dev/examples/c/services.c](../../../dev/examples/c/services.c).
Build it as [Getting started](getting-started.md#building) shows:

```sh
cc services.c $(pkg-config --cflags --libs rata_static) -o services
```

## Opening an install

Everything starts from a `rata_install`, which `rata_install_open` makes
from a root folder, or from `$RATA` when the root is NULL:

<!-- example: dev/examples/c/services.c#main -->
```c
int main(int argc, char **argv) {
    rata_error err;
    rata_install *inst = rata_install_open(NULL, &err); /* the install in $RATA */
    if (!inst) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    int rc;
    if (argc == 3) {
        rc = act(inst, argv[1], argv[2]);
    } else {
        list(inst);
        rc = status(inst);
    }
    rata_install_free(inst);
    return rc;
}
```

Opening reads the install's service configuration,
`work/cfg/service.toml`, with the same checks as `rata check`. It fails
with a code a program can test:

| Code | Why |
|---|---|
| `rata_not_set` | The root is NULL and `RATA` isn't set |
| `rata_invalid` | The root isn't an absolute path to a folder |
| `config_not_found` | The install has no `work/cfg/service.toml` (run `rata install`) |
| `config_invalid` | The file isn't valid; `err.source`, `err.line`, and `err.column` say where |
| `config_read` | The file can't be read |

The configuration stays as it was read until `rata_install_reload`
reads it again, as after a `rata install`; reloading invalidates the
`rata_service` and `rata_remote` pointers the install gave out. The
install's other files, such as `cron.toml`, are read each time a call
needs them.

`rata_install_root` is the root, and `rata_install_path` gives any of the
install's [folders and files](../../intro/install-layout.md#directory-layout):
`RATA_PATH_LOG` is `work/log`, `RATA_PATH_SERVICE_TOML` is
`work/cfg/service.toml`, and so on (`rata_path` lists them). Several
threads may use one install at once, except to reload or free it.

## Services and remote services

The configuration has two kinds of entries: services rata runs (with a
`start` command), and remote services, reached over RMP:

<!-- example: dev/examples/c/services.c#list -->
```c
/* The services in service.toml: the ones rata runs, then remote ones. */
static void list(const rata_install *inst) {
    printf("install %s\n", rata_install_root(inst));
    for (size_t i = 0; i < rata_service_count(inst); i++) {
        const rata_service *svc = rata_service_at(inst, i);
        const char *description = rata_service_description(svc);
        printf("  %-14s %s", rata_service_name(svc), description ? description : "");
        if (rata_service_port(svc) > 0) printf(" [port %u]", (unsigned)rata_service_port(svc));
        if (rata_service_explicit_start(svc)) printf(" [started only by name]");
        printf("\n");
    }
    for (size_t i = 0; i < rata_remote_count(inst); i++) {
        const rata_remote *r = rata_remote_at(inst, i);
        printf("  %-14s [remote, %s:%u]\n", rata_remote_name(r), rata_remote_host(r), (unsigned)rata_remote_port(r));
    }
}
```

A `rata_service` gives the [service.toml
settings](../../reference/service-toml.md) a program is likely to need:
its name, description (NULL if none), start command (split, with
`${RATA}` expanded: `rata_service_start_argc` and `_arg`), port (0 if
none), and `explicit_start` and `explicit_stop`. `rata_service_find`
finds one by name as rata's commands do: the exact name, or the only one
that matches ignoring case, else `unknown_service`, `ambiguous_service`,
or `remote_service`. `rata_remote_find` finds a remote one.

## Which services are running

`rata_status_get` looks at the running processes, as [`rata
status`](../../services/starting-and-stopping.md#rata-status) does, for the
services named, or all of them:

<!-- example: dev/examples/c/services.c#status -->
```c
/* Whether each service is running: from the processes, as `rata status`. */
static int status(const rata_install *inst) {
    rata_error err;
    rata_status *st = rata_status_get(inst, NULL, 0, &err); /* every service */
    if (!st) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    for (size_t i = 0; i < rata_status_count(st); i++) {
        if (rata_status_state(st, i) == RATA_STATE_RUNNING) {
            printf("%-14s running  pid %u, up %llds\n", rata_status_name(st, i),
                   (unsigned)rata_status_pid(st, i, 0), (long long)rata_status_uptime(st, i));
        } else {
            printf("%-14s stopped\n", rata_status_name(st, i));
        }
    }
    rata_status_free(st);
    return 0;
}
```

Names are given as an array and a count; a count of 0 means every
service, in the configuration's order. For each service, the status has
its state (`RATA_STATE_RUNNING` or `RATA_STATE_STOPPED`; or
`RATA_STATE_HELD`, not running because its `run_in` leaves out the
node's [role](cluster.md), which isn't an error; or
`RATA_STATE_CRASHED`, started by rata and ended without a clean stop),
the PIDs of the processes that match it
(`rata_status_process_count`, `rata_status_pid`), how long the first has
been running (`rata_status_uptime`, -1 when stopped), and its newest log
file (`rata_status_log`).

`rata_status_document` returns, as JSON text, the document `rata status
--json` prints: the same, plus what each running service with a port
reports on RMP's [`status` topic](../../services/starting-and-stopping.md#rmp-status). Asking takes up
to 3 seconds for a service that doesn't answer, so use `rata_status_get`
when the processes are enough. Release the text with `rata_string_free`.

## Starting and stopping

`rata_start`, `rata_stop`, and `rata_restart` do what [`rata start`,
`rata stop`, and `rata
restart`](../../services/starting-and-stopping.md) do, and report what
happened to each service. Without names, in an install without a
cluster, they also move the node's [state](cluster.md) as the commands
do: a stop leaves it STOPPED, a start PRIMARY. In a cluster they start
and stop services only; `rata_node_start` and `rata_node_stop` start and
stop the node:

<!-- example: dev/examples/c/services.c#act -->
```c
/* Start, stop, or restart one service, as `rata start NAME` does. */
static int act(const rata_install *inst, const char *action, const char *name) {
    rata_error err;
    rata_report *r;
    if (strcmp(action, "start") == 0) {
        r = rata_start(inst, &name, 1, 0, &err);
    } else if (strcmp(action, "stop") == 0) {
        r = rata_stop(inst, &name, 1, 0, -1, &err); /* -1: its stop_timeout */
    } else {
        r = rata_restart(inst, &name, 1, 0, -1, &err);
    }
    if (!r) { /* nothing was done: an unknown name, or the lock is busy */
        fprintf(stderr, "%s: %s (%s)\n", name, err.message, err.code);
        return 1;
    }
    for (size_t i = 0; i < rata_report_count(r); i++) {
        printf("%s %s: %s\n", rata_report_action(r, i), rata_report_name(r, i), rata_report_message(r, i));
    }
    int ok = rata_report_ok(r);
    rata_report_free(r);
    return ok ? 0 : 1;
}
```

They follow the commands' rules:

- **Names, or none.** Named services are always acted on. With no names
  (a count of 0), a start leaves out the services that set
  `explicit_start`, a stop those that set `explicit_stop`, and a
  restart both, unless the `all` argument is nonzero, as `--all` does.
  Services left out are in the report as `RATA_OUTCOME_SKIPPED`.
- **Order.** Starts go in the configuration's order, stops in reverse; a
  restart stops, then starts what stopped.
- **The lock.** While it works, the call holds the install's lock,
  `work/run/rata.lock`, so it never runs at the same time as a `rata
  start` or `rata stop`. It waits for the lock as the commands do
  (`RATA_LOCK_TIMEOUT` seconds, 30 by default), then fails with
  `lock_busy`.
- **Stop timeout.** `rata_stop` and `rata_restart` take a timeout in
  seconds, after which a process that hasn't exited is killed; -1 uses
  each service's `stop_timeout`.

A call returns NULL only when it did nothing (an unknown name, or the
lock). Otherwise its report has one entry per service and action, with
the action (`"start"` or `"stop"`), an outcome (`RATA_OUTCOME_STARTED`,
`_ALREADY_RUNNING`, `_UNMATCHED`, `_START_FAILED`, `_STOPPED`,
`_NOT_RUNNING`, `_STOP_FAILED`, `_SKIPPED`, `_HELD` (in a cluster, its
`run_in` leaves out the node's role)), a message in the commands'
words, the first PID, and a start's new log file. `rata_report_ok` is 1
when no service failed, as the commands' exit status 0 is.

A service started this way runs exactly as under `rata start`: in its
own session, with `RATA` set, its output in its log file. A program
named bare in `service.toml`, such as `rata-monitor`, is looked for on
the calling program's `PATH`. On Windows, a graceful stop (CTRL_BREAK)
goes through a helper program, as with `rata stop`: the library uses
`rata-cron.exe` or `rata.exe` next to the program or on `PATH`, and
without either, stops by force ([On
Windows](../../services/starting-and-stopping.md#on-windows)).

## The program

With RATA_MONITOR running, two services of your own, one that starts
only by name, and a remote service:

```text
$ ./services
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
$ ./services start worker
start WORKER: started, pid 5210
$ ./services restart WEB_API
stop WEB_API: stopped, pid 4131
start WEB_API: started, pid 5216
$ ./services stop nope
nope: unknown service "nope" (configured: RATA_MONITOR, WEB_API, WORKER, CACHE) (unknown_service)
```

## API summary

| | |
|---|---|
| `rata_install_open(root, err)`, `rata_install_reload(i, err)`, `rata_install_free(i)` | Open an install (`$RATA` if `root` is NULL); read its configuration again |
| `rata_install_root(i)`, `rata_install_path(i, RATA_PATH_…)` | Its folders and files |
| `rata_service_count(i)`, `rata_service_at(i, n)`, `rata_service_find(i, name, err)` | The services rata runs |
| `rata_service_name`, `_description`, `_start_argc`, `_start_arg`, `_port`, `_explicit_start`, `_explicit_stop` | A service's settings |
| `rata_remote_count(i)`, `rata_remote_at(i, n)`, `rata_remote_find(i, name)` | Remote services |
| `rata_remote_name`, `_description`, `_host`, `_port` | A remote service's settings |
| `rata_status_get(i, names, n, err)`, `rata_status_free(st)` | Which services are running |
| `rata_status_count`, `_name`, `_state`, `_process_count`, `_pid`, `_uptime`, `_log` | One service's status |
| `rata_status_document(i, names, n, err)` | What `rata status --json` prints |
| `rata_start(i, names, n, all, err)`, `rata_stop(…, all, timeout, err)`, `rata_restart(…)` | Act on services, as the commands do |
| `rata_report_count`, `_name`, `_action`, `_outcome`, `_message`, `_pid`, `_log`, `_ok`, `rata_report_free` | What they did |
| `rata_error` (`code`, `message`, `source`, `line`, `column`) | Every failure |
| `rata_string_free(s)` | Release a string the library returned |

<!-- nav -->
[← 44. Getting started with C](getting-started.md) · [Contents](../../README.md) · [46. The monitor and jobs →](monitor-and-jobs.md)
<!-- /nav -->
