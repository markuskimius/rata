# 51. The install and its services

<!-- nav -->
[← 50. Getting started with C++](getting-started.md) · [Contents](../../README.md) · [52. The monitor and jobs →](monitor-and-jobs.md)
<!-- /nav -->

A C++ program can work with a rata install as rata's own commands do:
read its configuration, see which services are running, and start, stop,
or restart them. This chapter builds `services`, a small `rata status`
and `rata start` of its own, with `rata::Install` from `rata.hpp`.
[Services](../../services/README.md) explains what rata does with
services; [the C chapter](../c/install-and-services.md) shows the C calls
underneath.

The program is [dev/examples/cpp/services.cpp](../../../dev/examples/cpp/services.cpp).
Build it as [Getting started](getting-started.md#building) shows:

```sh
c++ -std=c++17 services.cpp $(pkg-config --cflags --libs rata_static) -o services
```

## Opening an install

`rata::Install::open()` opens the install in `$RATA`, or the one at the
absolute path it is given:

<!-- example: dev/examples/cpp/services.cpp#main -->
```cpp
int main(int argc, char** argv) {
    try {
        rata::Install install = rata::Install::open();  // the install in $RATA
        if (argc == 3) return act(install, argv[1], argv[2]) ? 0 : 1;
        list(install);
        status(install);
    } catch (const rata::Error& e) {  // nothing was done
        std::cerr << e.what() << "\n";
        return 1;
    }
    return 0;
}
```

Opening reads `work/cfg/service.toml`, with the same checks as `rata
check`, and throws `rata::Error` if it can't: `code()` is
`rata_not_set`, `rata_invalid`, `config_not_found`, `config_invalid`
(with `source()`, `line()`, and `column()`), or `config_read`. The
configuration stays as read until `reload()`. `root()` is the root, and
`path(rata::Path::Log)` and the like give the install's [folders and
files](../../intro/install-layout.md#directory-layout). An `Install`
moves but doesn't copy; several threads may use one at once, except to
reload it.

## Services and remote services

`services()` lists the services rata runs, and `remotes()` the remote
ones, as plain structs:

<!-- example: dev/examples/cpp/services.cpp#list -->
```cpp
// The services in service.toml: the ones rata runs, then remote ones.
void list(const rata::Install& install) {
    std::cout << "install " << install.root() << "\n";
    for (const rata::Service& svc : install.services()) {
        std::cout << "  " << std::left << std::setw(14) << svc.name << " " << svc.description.value_or("");
        if (svc.port > 0) std::cout << " [port " << svc.port << "]";
        if (svc.explicit_start) std::cout << " [started only by name]";
        std::cout << "\n";
    }
    for (const rata::Remote& r : install.remotes()) {
        std::cout << "  " << std::left << std::setw(14) << r.name << " [remote, " << r.host << ":" << r.port
                  << "]\n";
    }
}
```

A `rata::Service` has `name`, `description` (a `std::optional`), `start`
(the start command, split, with `${RATA}` expanded), `port` (0 if none),
`explicit_start`, and `explicit_stop`. `service(name)` finds one as
rata's commands do (the exact name, or the only one matching ignoring
case), and throws `unknown_service`, `ambiguous_service`, or
`remote_service`; `remote(name)` returns a remote one, if there is one.

## Which services are running

`status()` looks at the running processes, as [`rata
status`](../../services/starting-and-stopping.md#rata-status) does, for
the services named, or all of them:

<!-- example: dev/examples/cpp/services.cpp#status -->
```cpp
// Whether each service is running: from the processes, as `rata status`.
void status(const rata::Install& install) {
    for (const rata::ServiceState& s : install.status()) {  // every service
        std::cout << std::left << std::setw(14) << s.name << " ";
        if (s.state == rata::State::Running) {
            std::cout << "running  pid " << s.pids.front() << ", up " << s.uptime_secs.value_or(0) << "s\n";
        } else {
            std::cout << "stopped\n";
        }
    }
}
```

Each `rata::ServiceState` has the service's `name`, `state`
(`rata::State::Running` or `Stopped`; or `Held`, not running because
its `run_in` leaves out the node's [role](cluster.md), which isn't an
error; or `Crashed`, started by rata and ended without a clean stop),
the `pids` that match it,
`uptime_secs` (while running), and its newest `log`. `status({"WEB"})`
asks about some services only. `status_document()` returns, as JSON
text, what `rata status --json` prints: the same, plus what each running
service with a port reports on RMP's [`status`
topic](../../services/starting-and-stopping.md#rmp-status), which takes up
to 3 seconds for a service that doesn't answer.

## Starting and stopping

`start`, `stop`, and `restart` do what [`rata start`, `rata stop`, and
`rata restart`](../../services/starting-and-stopping.md) do. Without
names, in an install without a cluster, they also move the node's
[state](cluster.md) as the commands do: a stop leaves it STOPPED, a
start PRIMARY. In a cluster they start and stop services only;
`node_start` and `node_stop` start and stop the node:

<!-- example: dev/examples/cpp/services.cpp#act -->
```cpp
// Start, stop, or restart one service, as `rata start NAME` does.
bool act(rata::Install& install, const std::string& action, const std::string& name) {
    rata::Report report = action == "start" ? install.start({name})
                          : action == "stop" ? install.stop({name})
                                             : install.restart({name});
    for (const rata::ReportEntry& e : report.entries) {
        std::cout << e.action << " " << e.name << ": " << e.message << "\n";
    }
    return report.ok;
}
```

They follow the commands' rules ([the C
chapter](../c/install-and-services.md#starting-and-stopping) has them in
full): named services are always acted on; with no names, services that
set `explicit_start` (for a start) or `explicit_stop` (for a stop) are
skipped unless `all` is true; starts go in order, stops in reverse; and
the call holds the install's lock while it works, waiting for it as the
commands do. `stop` and `restart` take a timeout in seconds that
overrides each service's `stop_timeout`.

They throw only when they did nothing (an unknown name, or `lock_busy`).
Otherwise the `rata::Report` has an entry per service and action, with
`action` (`"start"` or `"stop"`), `outcome` (`rata::Outcome::Started`,
`AlreadyRunning`, `Unmatched`, `StartFailed`, `Stopped`, `NotRunning`,
`StopFailed`, `Skipped`, or `Held`: in a cluster, its `run_in` leaves
out the node's role), a `message` in the commands' words, a
`pid`, and a start's new `log`; `ok` is true when no service failed.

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
unknown service "nope" (configured: RATA_MONITOR, WEB_API, WORKER, CACHE) (unknown_service)
```

## API summary

| | |
|---|---|
| `rata::Install::open(root = $RATA)`, `install.reload()` | Open an install; read its configuration again |
| `install.root()`, `install.path(rata::Path::…)` | Its folders and files |
| `install.services()`, `install.service(name)` | The services rata runs: `rata::Service` |
| `install.remotes()`, `install.remote(name)` | Remote services: `rata::Remote` |
| `install.status(names = {})` | Which services are running: `rata::ServiceState` |
| `install.status_document(names = {})` | What `rata status --json` prints |
| `install.start(names, all)`, `stop(names, all, timeout)`, `restart(…)` | Act on services: a `rata::Report` |
| `rata::Error` (`code()`, `message()`, `source()`, `line()`, `column()`) | Every failure |

<!-- nav -->
[← 50. Getting started with C++](getting-started.md) · [Contents](../../README.md) · [52. The monitor and jobs →](monitor-and-jobs.md)
<!-- /nav -->
