# Appendix A. Upgrading

<!-- nav -->
[← 99. Messages between monitors](reference/cluster-messages.md) · [Contents](README.md) · [Appendix B. Design: health checks, system status, and alerts →](design/alerts.md)
<!-- /nav -->

To upgrade rata, install the new version the way you installed the old
one (see [Installing rata](intro/installing.md)), such as `brew upgrade
rata` or `cargo install rata`. An install keeps working: `rata init` is
only for new installs. Then:

1. Do the steps below for every version you skipped, **oldest first**.
2. Restart rata's own services, so they run the new version:

   ```sh
   rata restart RATA_MONITOR RATA_CRON
   ```

   Your own services don't need a restart. Restarting RATA_CRON never
   stops a job that is running.

The steps are listed newest first. Since rata 0.7 you edit the config
sources in `$RATA/core/cfg` and then run `rata install` (see [A rata
install](intro/install-layout.md)); the steps for older versions are
written that way too, so on an install older than 0.7, do the
[0.7 step](#upgrading-to-rata-07) first. Every change is also in the
[CHANGELOG](../CHANGELOG.md).

## Upgrading to rata 0.13

Nothing needs to change in an install that isn't a cluster. What
changed, and what may need a look:

- **`rata mon`'s text starts with a line for this node** (its name and
  state, `this node · no cluster` outside a cluster), followed by a blank
  line. A script that reads the first line of `rata mon` reads it one
  line later; better, use `rata mon --json`, which has `node` (and, in a
  cluster, `cluster`) now too.
- **`rata status` has two new states**, `held` (a service whose
  `run_in` leaves out the node's role) and `crashed` (a service rata
  started that ended without a clean stop). `held` exits 0, `crashed` 2,
  as `stopped` does. A script that matched only `running` and `stopped`
  should allow them.
- **Ports may be relative.** `rata init` now writes `port = "+67"` and
  `"+68"` for RATA_MONITOR and RATA_CRON, the same ports (7767, 7768) as
  before; existing installs keep their numbers, which still work.
- **Rust**: `config::Service` and `config::Remote` are
  `#[non_exhaustive]`, and `rmp::client::ClientOptions` and
  `rmp::server::ServerOptions` have new fields, so code that builds them
  with a struct literal without `..` no longer compiles: start from
  `ClientOptions::new` or `ServerOptions::default()`, or parse a config.
  `service::State` has `Held` and `Crashed`, `service::StartOutcome` has
  `Held`, and `rata::Error` has a `Cluster` variant: a `match` on any of
  them needs an arm for the new ones.
- **Python**: `ServiceState` has a `state` field (`running`,
  `stopped`, `held`, or `crashed`) and `running` is a property, so code
  that built a `ServiceState` positionally needs the new order; `rata.Error`
  takes a sixth argument, `warning`.
- **Java**: `ServiceState` is a record of `(name, state, pids, uptime,
  log)`; `running()` and `ok()` are methods, and the old constructor
  still works, but record patterns and `equals` see the new components.

To make installs a cluster, see [Clusters](clusters/README.md).

## Upgrading to rata 0.12

A certificate file is now only for remote services. In
`core/cfg/service.toml` (or a package's), `cert = "x.crt"` on a service
rata runs (one with `start`) is an error, and `rata install` and `rata
check` name its line. Such a service always served this install's own
certificate, whatever the line said, and clients on the same install
then trusted only `x.crt`, so they could not connect. Remove the line,
or write `cert = false` if the service has no TLS:

```toml
[[service]]
name  = "PRICES"
start = "${RATA}/shop/bin/prices"
port  = 7801
cert  = false
```

A top-level `cert = "x.crt"` is still allowed: it is the default for
remote services, and services rata runs no longer take it.

## Upgrading C and C++ programs to rata-dev

The C and C++ library `librata_rmp` (up to 0.0.6) is now `librata`, part
of rata-dev (from 0.11.0, released with rata, with rata's version), and
offers all of rata, not only RMP ([Getting started with
C](develop/c/getting-started.md)). A program that used it needs these
changes, and nothing else; RMP's functions keep their names:

| Before | Now |
|---|---|
| `#include "rata_rmp.h"`, `"rata_rmp.hpp"` | `#include "rata.h"`, `"rata.hpp"` |
| `-lrata_rmp`; pkg-config `rata_rmp`, `rata_rmp_static` | `-lrata`; pkg-config `rata`, `rata_static` |
| CMake `find_package(rata_rmp)`, `rata_rmp::rata_rmp`, `rata_rmp::static`, `rata_rmp::cpp` | `find_package(rata)`, `rata::rata`, `rata::static`, `rata::cpp` |
| `librata_rmp.so.1`, `librata_rmp.1.dylib`, `rata_rmp.dll` | `librata.so.1`, `librata.1.dylib`, `rata.dll` |
| `rmp_version()`, `rmp_abi_version()` | `rata_version()`, `rata_abi_version()` |
| `RATA_RMP_VERSION_*`, `RMP_ABI_VERSION` | `RATA_VERSION_*`, `RATA_ABI_VERSION` |
| C++ `rata::rmp::version()` | `rata::version()` |
| Homebrew `librata-rmp`; archives `librata_rmp-X.Y.Z-TARGET` | `rata-dev`; `rata-dev-X.Y.Z-TARGET` |

`rmp_error` is now another name for `rata_error`, which has the same
`code` and `message` fields (longer), plus `source`, `line`, and
`column`; in C++, `rata::rmp::Error` is `rata::Error`. Rebuild the
program: the new library has another name, so a program built against
the old one keeps using the old one until it is rebuilt.

## Upgrading Python programs to rata-dev

The Python library `rata-rmp` (up to 0.0.6, imported as `rata_rmp`) is
now `rata-dev` (from 0.11.0, with rata's version), imported as `rata`,
and offers all of rata, not only RMP ([Getting started with
Python](develop/python/getting-started.md)). It is a native extension
over rata's Rust code instead of pure Python. `pip uninstall rata-rmp`,
`pip install rata-dev`, and change the imports:

| Before | Now |
|---|---|
| `pip install rata-rmp`; `dependencies = ["rata-rmp==…"]` | `pip install rata-dev`; `["rata-dev==…"]` |
| `import rata_rmp`, `from rata_rmp import …` | `import rata.rmp`, `from rata.rmp import …` |
| `rata_rmp.__version__` | `rata.version()` (or `rata.__version__`) |
| `RmpError` | `rata.rmp.RmpError`, a subclass of `rata.Error` (`except RmpError` works as before) |
| `server_tls(…)`, `client_tls(…)`: `ssl.SSLContext`s | `ServerTls` and `ClientTls`; `ServerOptions.tls` takes a `ServerTls`, and `ClientOptions.tls` also a `ClientTls` |
| `ClientOptions.ssl_context()` | `ClientOptions.client_tls()` |
| `rata_rmp.ids.default_prefix(user)` | `rata.rmp.default_id_prefix(user)` |
| `info` reports `rata-rmp X.Y.Z (python)` | `rata-dev X.Y.Z (python)` |

The rest of the API is the same. What behaves differently, because it is
now rata's own client and server:

- **One network thread.** A server serves every connection on one
  thread, and runs a handler there unless it is `slow=True`: a handler
  that waits (on a file, a database, another service) must be `slow`, or
  it holds up every client, not only its own connection.
- **`stop()` waits** for running handlers, so none runs after it returns.
- **A port in use** makes `server.start()` raise `RmpError`
  `connect_failed`, not `OSError`.
- **Topics** are added before `start()`: adding one after raises
  `ValueError`.
- **No content and `null`**: a request whose content is `null` reaches a
  handler with no content (`req.content_json` is None), as in every rata
  server.
- **A broken connection stays broken**: after an error other than
  `timeout`, every later call on a `Client` raises the same `RmpError`.
- **By name**, clients and servers read the install's configuration
  directly, not `work/cfg/rmp.json`; an unknown name says `unknown
  service "NAME" (RMP services: …)`.
- **Waiting** releases the GIL; `^C` takes effect when a blocking call
  returns (its timeouts bound the wait).
- The pure-Python internals (`rata_rmp._wire`, `rata_rmp.config`,
  `rata_rmp.ids.split`) are gone.

## Upgrading JavaScript programs to rata-dev

The JavaScript library `rata-rmp` (up to 0.0.6) is now `rata-dev` (from
0.11.0, with rata's version), and
offers all of rata on Node, not only RMP ([Getting started with
JavaScript](develop/js/getting-started.md)). On Node it is a native addon
over rata's Rust code instead of plain JavaScript; the package carries the
addon for Linux, macOS, and Windows on x86-64 and ARM64 (glibc and musl on
Linux), and building it for another platform needs Rust. The browser
client is still plain JavaScript. `npm uninstall rata-rmp`, `npm install
rata-dev`, and change the imports:

| Before | Now |
|---|---|
| `npm install rata-rmp`; `"rata-rmp": "…"` | `npm install rata-dev`; `"rata-dev": "…"` |
| `import … from 'rata-rmp'` | `import … from 'rata-dev'` |
| `import … from 'rata-rmp/browser'` | `import … from 'rata-dev/browser'` |
| `RmpError` | `RmpError`, a subclass of the new `RataError` (`instanceof RmpError` works as before) |
| `info` reports `rata-rmp X.Y.Z (node)` | `rata-dev X.Y.Z (node)` |
| deep imports such as `rata-rmp/src/…` | gone: import from `rata-dev` |

Every name `rata-rmp` exported is still there, with the same calls and
options. What behaves differently, because it is now rata's own client and
server:

- **Who does what.** A server's connections are read and written by rata's
  network thread; handlers still run on Node's event loop, one at a time,
  and may return a Promise.
- **`maxInflight` counts every request**, not only unsettled Promises: a
  request counts from when rata's thread hands it to the event loop until
  it is answered, and requests beyond `maxInflight` on a connection get
  `busy`, even for handlers that answer at once. A client that sent more
  than `maxInflight` requests (64 by default) before reading replies got
  them all answered; now it gets `busy` for the rest. Send at most
  `maxInflight` at a time, or raise it.
- **`request.peer`** is the address and port, such as `127.0.0.1:51234`
  or `[::1]:51234` (it was the address alone).
- **No content and `null`**: a request whose content is `null` reaches a
  handler with no content (`req.content` is `undefined`), as in every
  rata server.
- **`ServerReply.raw(json)`** is checked: text that isn't JSON gives the
  client `handler_failed` (it was sent as it was).
- **`close()`** rejects the client's waiting requests with `closed` at
  once (they used to wait for their timeout).
- **`tls: 'default'`** trusts the operating system's authorities plus the
  install's `ca.crt`, not the list built into Node (so
  `NODE_EXTRA_CA_CERTS` no longer applies; add a CA to the system, or
  name its file in `tls`).
- **A port in use** makes `server.start()` reject with `RmpError`
  `connect_failed`, not Node's `EADDRINUSE` error; adding a topic after
  `start()` throws `RmpError` `invalid_argument`.
- **By name**, `clientOptionsForService`, `serverOptionsForService`, and
  `connectService` read the install's configuration directly, not
  `work/cfg/rmp.json`; an unknown name says `unknown service "NAME" (RMP
  services: …)`. A server started with `Server.optionsForService` (or a
  copy of them) picks up new TLS settings and secrets after `rata install`.
- **Error messages** come from rata's client and server, so their text
  differs; the codes are the same.
- **Ids** come from one counter per process, shared by `IdGen` and every
  client.
- The package no longer says `sideEffects: false`: importing it loads the
  addon.

New: `Server.addresses`, the `busyPoll` server option, and everything
outside RMP: `Install`, `rex`, `datetime`, `RataError`, and `version`.

## Upgrading Java programs to rata-dev

The Java library `io.github.markuskimius:rata-rmp` (up to 0.0.6) is now
`io.github.markuskimius:rata-dev` (from 0.11.0, with rata's version),
and offers all of rata, not only RMP ([Getting started with Java](develop/java/getting-started.md)). It runs
rata's Rust code through JNI instead of being plain Java; the jar carries
the native library for Linux, macOS, and Windows on x86-64 and ARM64
(glibc and musl on Linux), and another platform needs it built from
source, with Rust. Change the dependency, and a module's `requires`:

| Before | Now |
|---|---|
| `io.github.markuskimius:rata-rmp:…` | `io.github.markuskimius:rata-dev:…` |
| `requires io.github.markuskimius.rata.rmp;` | `requires io.github.markuskimius.rata;` |
| `RmpException` | `RmpException`, a subclass of the new `RataException` (`catch (RmpException e)` works as before) |
| `io.github.markuskimius.rata.rmp.Json` | `io.github.markuskimius.rata.Json` (the old name is the same class, and still works) |
| `Tls.server`, `Tls.clientTrusting`, `Tls.clientDefault` (`SSLContext`s); `ClientOptions.tls(SSLContext)`, `ServerOptions.tls(SSLContext)` | gone: `ClientOptions.trust(caFile)`, `trustDefault(dir)`, and `plain()`; `ServerOptions.tls(certFile, keyFile)` and `plain()` |
| `Rmp.VERSION` | the same, or `Rata.VERSION` |
| `info` reports `rata-rmp X.Y.Z (java)` | `rata-dev X.Y.Z (java)` |

The package `io.github.markuskimius.rata.rmp` keeps every other name
`rata-rmp` had, with the same calls, so most programs need only the new
dependency. What behaves differently, because it is now rata's own client
and server:

- **Who runs a handler.** rata's network thread reads every connection;
  a `topic` handler runs on the server's dispatch thread, one request at
  a time in the order they arrive (it used to run on its connection's own
  thread). A handler that waits (on a file, a database, another service)
  must be a `slowTopic`, or it holds up every client, not only its own.
  `slowTopic` handlers run on `workers` threads, as before.
- **`maxInflight` counts every request** on a connection, `topic` and
  `slowTopic` alike, from when the network thread queues it until it is
  answered; beyond it, requests get `busy`. A client that sends more than
  `maxInflight` (64 by default) before reading replies gets `busy` for
  the rest; send at most `maxInflight` at a time, or raise it.
- **Topics** are added before `start()`: adding one after throws
  `IllegalStateException` (it used to be served from then on).
- **No content and `null`**: a request whose content is `null` reaches a
  handler with no content (`req.contentJson()` is null), as in every rata
  server.
- **`Reply.raw(json)`** is checked: text that isn't JSON gives the client
  `handler_failed` (it was sent as it was).
- **TLS.** `trustDefault(dir)` trusts the operating system's authorities
  plus the install's `ca.crt`, not the JDK's `cacerts`, so
  `javax.net.ssl.trustStore` no longer applies (add a CA to the system,
  or name its file with `trust`). `trust` and `trustDefault`, and a
  server's `tls(cert, key)`, read and check the files at once, throwing
  `IOException`. A `jlink` runtime no longer needs `jdk.crypto.ec`.
- **By name**, `ClientOptions.forService`, `ServerOptions.forService`, and
  `Client.connectService` read the install's configuration directly, not
  `work/cfg/rmp.json`; an unknown name says `unknown service "NAME" (RMP
  services: …)`. A server started with `ServerOptions.forService`'s
  options picks up new TLS settings and secrets after `rata install`,
  unless the program changed them with `tls` or `secret`.
- **A blocking request** isn't interrupted by `Thread.interrupt()`; its
  timeout bounds the wait.
- **A client nobody holds** is closed by the garbage collector (it used
  to stay connected).
- **Ids** come from one counter per process, shared by `IdGen` and every
  client, and the default prefix's two letters from `USER`, `LOGNAME`, or
  `USERNAME` (it used `user.name`).
- **A bad listen address** throws `RmpException` `invalid_argument`; a
  port in use still makes `start()` throw `IOException`.
- **Error messages** come from rata's client and server, so their text
  differs; the codes are the same.

New: `Server.addresses()`, `ServerOptions.busyPoll`, `Request.connection()`,
`Secrets.newSecret`, `proof`, and `valid`, and everything outside RMP:
`Install`, `rex.Env`, `RataTime`, `RataException`, and `Rata`.

## Upgrading to rata 0.10

RATA_CRON serves its status over RMP, as RATA_MONITOR does:
`rmp test RATA_CRON status` returns the same document as `rata job
--json`. `rata init` gives it `port = 7768`; for an existing install, add
that line to RATA_CRON in `core/cfg/service.toml`, run `rata install`,
and restart it:

```toml
[[service]]
name          = "RATA_CRON"
description   = "rata Scheduler"
start         = "rata-cron"
explicit_stop = true
port          = 7768
```

Two installs on one machine need different ports.

The monitor now asks every local service with a port for its `status`
(the built-in check `service.status`; see [Health
checks](monitoring/health-checks.md)). A service of yours that has a
port but doesn't serve RMP is reported as an error; give it no port, or
let it answer.

## Upgrading to rata 0.9

RMP arrived. To have the monitor serve its status over RMP (`rmp test
RATA_MONITOR status`, the same document as `rata mon --json`), add
`port = 7767` to RATA_MONITOR in `core/cfg/service.toml`, run `rata
install`, and restart the monitor. A port already in use stops the
monitor, so `rata start` reports it; choose another.

`rata install` now also creates the install's certificate authority and
server certificate, in `work/private` and `work/public`; run it once
after upgrading.

- A `[[service]]` without `start` is no longer an error: it is a remote
  service, and needs `host` and `port`.
- Building from source (`cargo install rata`) now needs a C compiler, and
  on some platforms CMake, for the TLS library, aws-lc.

## Upgrading to rata 0.8

To take jobs and services from other packages (see [Services from other
packages](services/packages.md)) in an install set up before rata 0.8,
add the include lines to the end of your sources, then run `rata
install`:

<!-- toml: fragment -->
```toml
# at the end of $RATA/core/cfg/cron.toml
{% include glob("*/include/cron.toml") %}

# at the end of $RATA/core/cfg/service.toml
{% include glob("*/include/service.toml") %}
```

Two changes in REX may affect templates you wrote:

- A name `include` is now an error: it is a keyword.
- A template statement's header ends at the end of its line unless the
  line break is inside brackets, so a condition wrapped onto a second
  line now needs parentheses around it.

For Rust programs: the glob module moved from `rata::archive::glob` to
`rata::glob` (the old path still works).

## Upgrading to rata 0.7

Installs set up by rata 0.6 and earlier have hand-edited files in
`work/cfg`. `rata install` refuses to replace them; run `rata install
--adopt` once to move them into `core/cfg` and install them from there.
From then on, edit `core/cfg` and run `rata install`; `work/cfg` is
read-only.

`rata archive` now refuses rules on any `*/cfg` directory.

## Upgrading to rata 0.6

To add scheduled jobs to an existing install, add RATA_CRON to
`core/cfg/service.toml`, create `core/cfg/cron.toml` (copy
[`init.cron.toml`](init.cron.toml), which runs `rata archive` nightly as
the ARCHIVE job), run `rata install`, and then `rata start RATA_CRON`:

```toml
[[service]]
name          = "RATA_CRON"
description   = "rata Scheduler"
start         = "rata-cron"
explicit_stop = true
```

Add these rules to `core/cfg/archive.toml` so job logs and run files are
archived too:

```toml
[[rule]]
path           = "work/log/cron"
match          = ["*.log"]
compress_after = "3d"
delete_after   = "90d"

[[rule]]
path           = "work/cron"
match          = ["*.csv"]
compress_after = "3d"
delete_after   = "90d"
```

If you ran `rata archive` from the system's cron, you can move it to an
ARCHIVE job instead. See also [How jobs
run](jobs/how-jobs-run.md#older-installs-and-upgrades).

## Upgrading to rata 0.5

**The exit codes changed**: they now follow the Nagios plugin convention
(see [Exit codes](reference/exit-codes.md)). Check scripts that test for
specific codes:

| | 0.4 | 0.5 |
|---|---|---|
| `start`, `stop`, `restart`, or `archive` failed | 1 | 3 |
| config, environment, or usage error; `archive` already running | 2 | 3 |
| `status`: a service is not running | 3 | 2 |
| `mon`: out-of-date data, or a service is not running | 3 | 2 |
| `mon`: a check is at warn | - | 1 |

Scripts that only test for zero keep working. After upgrading, run
`rata restart RATA_MONITOR` so the monitor starts writing check results;
until then, `rata mon` judges only whether services are running.

## Upgrading to rata 0.4

To add archiving to an existing install, copy
[`init.archive.toml`](init.archive.toml) to `core/cfg/archive.toml` and
run `rata install`. It compresses logs and monitor files after 3 days
and deletes them after 90 (see [Archive rules](archive/rules.md)).

## Upgrading to rata 0.3

Network stats gained dropped-packet columns. A `net_YYYYMMDD.csv` written
by an older monitor on the same day continues in `net_YYYYMMDD.1.csv`
(see [The CSV files](monitoring/csv-files.md)). For Rust programs,
`monitor::sample::NetRow` has two new fields, `rx_dropped` and
`tx_dropped`.

## Upgrading an install from rata 0.1

rata 0.1 had no monitor, and `rata init` only sets up new, empty
directories. To add the monitor to an existing install, add the
`RATA_MONITOR` service at the top of `core/cfg/service.toml`, run `rata
install`, then run `rata start RATA_MONITOR`:

```toml
[[service]]
name          = "RATA_MONITOR"
description   = "rata Monitor"
start         = "rata-monitor"
explicit_stop = true
```

`monitor.toml` is optional; copy
[`monitor.example.toml`](monitor.example.toml) to `core/cfg/monitor.toml`
and run `rata install` to change the defaults (see [Configuring the
monitor](monitoring/configuring.md#older-installs-and-upgrades)).

## Upgrading on Windows

Windows does not let a running program's file be replaced. So that a
running monitor never blocks an upgrade, when a service's `start` program
is a bare name (no directory) of a program installed next to `rata.exe`,
such as `rata-monitor`, `rata start` copies it to `$RATA\work\run\bin` and
runs the copy. After an upgrade, `rata restart RATA_MONITOR` runs the new
version. Job runners run from a copy with the version in its name
(`rata-cron-0.6.0.exe`), so a long job never blocks upgrading rata-cron;
but a job that runs `rata` itself (such as `rata archive`) keeps `rata.exe`
in use while it runs. Linux and macOS need nothing like this.

<!-- nav -->
[← 99. Messages between monitors](reference/cluster-messages.md) · [Contents](README.md) · [Appendix B. Design: health checks, system status, and alerts →](design/alerts.md)
<!-- /nav -->
