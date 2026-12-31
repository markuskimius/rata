# Changelog

All notable changes to this project are documented here. The format is based
on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.13.1] - 2026-12-31

### Changed

- `rata mon` in a cluster is easier to read: it starts with an overview
  of every node (state, since when, system level, default role, host),
  then shows this node, the primary, and the secondary each under a rule
  (`━━ NY2  PRIMARY ━━━━ rata mon --node NY2 ━━`), in its level's colour
  with `--watch`. The other nodes' sections are laid out as this node's.
  "No node is PRIMARY." replaces `PRIMARY  none: no node holds it`.
  **Breaks** anything that reads `rata mon`'s text in a cluster (`--json`
  is unchanged; use it).
- `rata mon`'s `Sampled` line gives the time to the second, without the
  time zone (`Sampled 2026-12-28 14:30:00`), standalone too; `--json`
  keeps the full time. **Breaks** anything that parses that line.
- The `cluster.peer` warning gives the last answer to the second:
  `node NY1 unreachable (last answer 2026-12-28 14:20:03)`.

### Fixed

- After a crash, a cluster node's monitor started it as FAILED but left
  `work/cluster/state.json` saying its old state (PRIMARY, say), wrote
  no history row, and ran no `on_state` hook. So `rata start NAME` on
  the FAILED node started a primary-only service, which could run on two
  nodes once another was made primary. The monitor now records the
  change as any other: it saves FAILED, writes the row, and runs the
  hooks, and `rata start NAME` holds the service.
- Restarting only RATA_MONITOR reset the node's `since` to the restart
  and its `previous` to none; they are now kept, with the reason. The
  first change after such a restart that wasn't a new state (such as the
  takeover a failover begins with) was recorded as one: a second history
  row and a second call of every `on_state` hook for the same state.
- In a cluster, the monitor reported a service whose `run_in` leaves out
  the node's role (such as a primary-only service on the secondary) as
  not running, an error. It now records it as `held`, as `rata status`
  does, and its built-in `service.running` check is `ok` (`NAME held`).
  The `state` column of `service_YYYYMMDD.csv` can now be `held`.
- `rata mon` on the primary said `PRIMARY  none: no node holds it`: the
  monitor's `cluster_status` topic left out the node it runs on. It now
  includes it when it holds the primary or secondary slot.

## [0.13.0] - 2026-12-29

### Added

- Clusters: `cluster.toml` names a cluster and its nodes,
  each with a default role (`primary`, `secondary`, or `tertiary`) and
  an optional `base_port`. `rata install` renders it before every other
  file and writes `work/cfg/cluster.json` with every node's ports. The
  design is in the book's appendix "Design: clusters".
- Ports can be relative: `port = "+70"` in `service.toml` is the node's
  base port (7700 by default) plus 70, so two nodes can share a machine.
  A remote service with a relative port names its `node`.
- Templates can read `rata.cluster`, `rata.node`, and `rata.services`,
  as in `port = {{ rata.node.base_port + 70 }}`.
- `service.toml`: `run_in`, `on_state`, `state`, and
  `close_on_role_change`, for services in a cluster.
- Clusters run: RATA_MONITOR serves the cluster port (base port + 69),
  negotiates the node's role with the other nodes' monitors, and starts
  and stops the services that run in it. `rata start` and `rata stop`
  without names start and stop the node (`rata start --primary`,
  `--secondary`, `--tertiary`, `--force`; `rata stop --failover`), and
  `rata failover`, `rata promote`, and `rata node` are new. The node's
  state is saved in `work/cluster/state.json` and its changes in
  `work/monitor/node_YYYYMMDD.csv`.
- The monitor's RMP port answers `node_state`, `node_wait`, and
  `cluster_status` too.
- `cron.toml`: `run_in` holds a job outside the node's roles (`rata job
  start --force` runs it anyway); the monitor stops a running job when
  the node leaves its roles.
- Services get `RATA_SERVICE`, their name, in their environment.
- `rata mon` starts with a header for this node (its name, state, and,
  in a cluster, its host and default role, as `DEFAULT_PRIMARY`). In a
  cluster it then shows the primary and the secondary, shortened to
  their status and services (`--full`, `--node NAME`, `--local`), and
  `--json` adds `node` and `cluster`. The cluster port serves the
  monitor's `status` too.
- Cluster checks, built in: `cluster.peer` (another node can't be
  reached), `cluster.primary` (no node, or two, is PRIMARY), and
  `node.state` (the node is FAILED, or slow to start). A `[[check]]`
  with `failover = true` makes the node fail when it reaches error: the
  primary fails over to the secondary.
- RMP in a cluster: a server started by name follows its node's state
  and reports it in the upgrade response (`Rmp-Node: cluster=…; node=…;
  state=…; epoch=…`). A client says which copy it wants with
  `Rmp-Node-Want` (`primary`, `local`, or `any`), set by the new
  `want` setting; by name in a cluster, the default is `primary` for a
  service with a `run_in` and `local` for one without. A server whose
  node isn't PRIMARY refuses a client that wants the primary (HTTP 421,
  with an `Rmp-Primary` hint), and when its node leaves PRIMARY, it ends
  those clients' connections (`abort` `not_primary`, close code 4003;
  `close_on_role_change`). Clients that want the primary try each node,
  refuse a stale primary (a lower epoch), and reconnect: Rust's
  `SharedClient` holds new requests up to `reconnect_timeout` (default
  30 s) while it does, and `Client` reconnects on its next request.
  Requests in flight fail and are never sent again. New error codes
  `not_primary` and `no_primary`. `Topics::primary_only` makes a topic
  answer `not_primary` on any node but the primary. `rmp test --want`.
- A remote service's `host` can list every node of a cluster, as `HOST`
  or `HOST:PORT`: a client outside the cluster then follows the primary
  among them.
- Rust: `ClientOptions` has `want`, `alternates`, `min_epoch`, and
  `reconnect_timeout`, and `local_only()`; `ServerOptions` has `node`
  and `close_on_role_change`; `setup::follow_node`, `rmp::node`
  (`NodeInfo`, `NodeView`, `Want`), `Client::node`/`place`, and
  `SharedClient::node`/`follows`.
- Rust: `rata::cluster::node`, a program's view of its node in a
  cluster: `state`, `document` (`rata node --json`), `wait` (the next
  change, and whether to acknowledge it), `ack`, `report_failure`,
  `start`, `stop`, `failover`, `promote`, and `service_on`. Its errors
  are the new `Error::Cluster` (`code()` such as `peer_unreachable`,
  `monitor_down`, or `not_in_cluster`). The book's new chapter "The node
  in a cluster" shows them, with the cargo example `node`.
- `rata check` warns when, in a cluster, RATA_MONITOR isn't
  `explicit_stop = true` (the monitor runs the node, so it must keep
  running when the node stops).
- The book: a Clusters group in Part I (roles and states, setting up,
  starting and stopping, failing over, promoting, services and jobs,
  watching), "Following the primary" in Programming with RMP, an "In a
  cluster" section in every language's RMP chapter, "The node in a
  cluster" for every language, and three Part V pages: the monitor's
  topics (with the state document), the messages between monitors, and
  the scheduler's topics; a test checks they list every topic served.
- rata-dev for C and C++: `rata_node_state`, `_document`, `_wait`,
  `_ack` (with `rata_warning`), `_report_failure`, `_start`, `_stop`,
  `_failover`, `_promote` (each with an `int *warning` out-parameter),
  and `_service_on`; in RMP, `rmp_client_options_want`,
  `rmp_client_options_reconnect_timeout`, `rmp_client_node`
  (`rmp_node_info`), and `rmp_server_primary_only`. C++: the same as
  `rata::Install::node_*`, `rata::Error::warning()`, `rata::Place`,
  `rata::Warning`, `rmp::NodeInfo`, `Client::node()`,
  `Server::primary_only`. `rata_state` and `rata::State` have held and
  crashed. A C server started by name (`rmp_server_options_for_service`)
  follows its node in a cluster, as Rust's does.
- In a cluster, `service::start` (and every library's start, and `rata
  start NAME`) leaves a service whose `run_in` leaves out the node's role
  not started, with the outcome `held` (C `RATA_OUTCOME_HELD`), which
  isn't an error.
- rata-dev for Python: the node API on `Install` (`node_state`,
  `node_document`, `node_wait`, `node_ack`, `report_failure`,
  `start_node`, `stop_node`, `failover`, `promote`, `service_on`),
  `rata.Error.warning`, the types `rata.State` and `rata.Role`; in
  `rata.rmp`, `ClientOptions` `want`, `alternates`, `min_epoch`,
  `reconnect_timeout`, and `local_only()`, `NodeInfo`, `Client.node`,
  `AsyncClient.node` and `follows`, and `Server.primary_only`.
- rata-dev for Node: the node API on `Install` (async `nodeState`,
  `nodeDocument`, `nodeWait`, `nodeAck`, `reportFailure`, `startNode`,
  `stopNode`, `failover`, `promote`, `serviceOn`), `RataError.warning`,
  `ServiceState.state` `held` and `crashed`; in RMP, `ClientOptions`
  `want`, `alternates`, and `reconnectTimeout`, `Client.node` and
  `follows`, and `Server.primaryOnly`. A following client's requests in
  flight now fail with the error that ended the connection.
- rata-dev for Java: the node API on `Install` (`nodeState`,
  `nodeDocument`, `nodeWait` with the record `NodeChange`, `nodeAck`,
  `reportFailure`, `startNode`, `stopNode`, `failover`, `promote`,
  `serviceOn` with `ServiceAddress`), `RataException.warning()`; in
  `rata.rmp`, `ClientOptions.want`, `reconnectTimeout`, and
  `localOnly()`, `NodeInfo`, `Client.node()` and `follows()`, and
  `Server.primaryOnly`.
- Rust: `service::act`, what `rata start`, `stop`, and `restart` do
  with a selection: under the lock, and without names in an install
  without a cluster, moving the standalone node's state. The CLI and
  every rata library's start, stop, and restart use it, so a program's
  start or stop without names moves the node as the commands do (and a
  start after `rata stop` no longer leaves `run_in` services held).
  `rata restart` without names moves it too, through STOPPED to PRIMARY.
- `rata status` tells a crash from a stop: a service rata started that
  ended without a clean stop is `crashed`, from its run record
  (`work/run/service/<NAME>.json`). A service whose `run_in` leaves out
  the node's role is `held`, which isn't an error (exit 0).

### Changed

- `rata mon`'s text starts with the node's header line, in every
  install: scripts that parse the text see one more line.
- Rust: `config::Service` and `config::Remote` are `#[non_exhaustive]`,
  and have new fields (`port_offset`, `run_in`, `on_state`, `state`,
  `close_on_role_change`; `Remote::node`). Code that built them with a
  struct literal no longer compiles; parse a config instead.
- Rust: `ClientOptions` and `ServerOptions` have new fields: code that
  builds them with a struct literal without `..Default::default()` (or
  `..ClientOptions::new(..)`) no longer compiles.
- Python: `ServiceState` is `(name, state, pids, uptime, log)`, with
  `state` one of `running`, `stopped`, `held`, `crashed`; `running` is a
  property, and `ok` is true for running or held. `rata.Error` takes a
  sixth argument, `warning`, so `e.args` has six items.
- Java: `ServiceState` is `record ServiceState(String name, String
  state, …)` with `running()` and `ok()` methods (the old constructor is
  kept), which changes its `equals`, `toString`, and record patterns.
- Rust: `service::StartOutcome` has `Held`, so a `match` on it needs
  an arm for it.
- serde_json is always a dependency of the rata crate.
- `rata status --json`'s `state` can be `held` or `crashed` too, and Rust's
  `service::State` has `Held` and `Crashed`. C's `rata_state` has
  `RATA_STATE_HELD` and `RATA_STATE_CRASHED`.

### Fixed

- On Windows, usage lines in `rmp`'s help say `rmp`, not `rmp.exe`, as
  `rata`'s do since 0.12.0.

## [0.12.0] - 2026-12-27

### Added

- rata-dev for Python: `rata.Error` (and `RmpError`) has `detail`, the
  message alone, the same text as its `message`. JavaScript's and Java's
  errors call that text `detail` (their `message` is the whole line, as
  Python's `str(e)` is), so code can use one name in every language.
  `message` stays as it was.
- Rust: `Config::rmp_for_service`, a local service's effective RMP
  settings (without a top-level `cert` file, which is for remote services).

### Changed

- `service.toml`: `cert = "x.crt"` on a service rata runs is now an error
  (`rata install` and `rata check` fail, naming the line). A local service
  always serves this install's own certificate, so the setting did nothing
  for the service, and clients on the same install then trusted only
  `x.crt` and could not connect. Remove the line (or set `cert = false`
  for no TLS); a certificate file is for remote services. A top-level
  `cert = "x.crt"` is still allowed, as the default for remote services
  only: local services no longer inherit it.
- `rata help` takes a subcommand: `rata help job start` and `rata help
  cert new` show the same help as `--help` on that subcommand (it was a
  usage error). An unknown word is still a usage error (exit status 3).
- On Windows, usage lines in rata's help say `rata`, as the book does,
  not `rata.exe`.
- Repository: the RMP conformance suite moved from `rmp/conformance/` to
  `dev/conformance/`, beside the rata-dev libraries, as did the book's
  example programs (`dev/examples/`, was `rmp/examples/`) and the clients'
  fuzz drivers (`dev/fuzz/`, was `rmp/fuzz/`). `rmp conformance --help`
  names the new path; the cases and the `rmp` command are unchanged.

### Fixed

- REX: an unknown name's "did you mean" hint counts two swapped
  neighbouring letters as one edit, and on a tie suggests a name in scope
  (a constant, parameter, or loop variable) before a built-in: `nmae` in a
  `for name in ...` now suggests `name`, not `max`.
- REX: in an error on lines 1 to 9, the `= hint`, `= in`, `= called from`,
  and `= included from` lines were indented one column more than the `|`
  gutter; they now line up for every line-number width. So do the
  `= source`, `= included from`, and `= first defined` lines that `rata
  install` and other commands print after a TOML error, which were
  indented two spaces whatever the line number's width.
- rata-dev for Java: on Windows, the copies of the native library that
  older versions left in `%LOCALAPPDATA%\rata-dev\native` were never
  deleted. Loading the library now deletes the other versions' folders
  there, as far as it can (a copy another JVM is using stays until a later
  load).

## [0.11.0] - 2026-12-27

### Added

- RMP (Rust): `Client::connect_service`, `ClientOptions::for_service`, and
  `ServerOptions::for_service` (and `_in` variants taking a `&Rata`)
  connect or serve by name in one call, with one error type,
  `rmp::Error` (code `invalid_argument` for a problem with the install or
  its settings). `rmp::signal` (`catch_stop`, `wait_for_stop`,
  `wait_for_stop_timeout`, `stop_requested`, `request_stop`) catches what
  `rata stop` sends (SIGTERM, CTRL_BREAK) and ^C, with no extra crate.
  Issue details: `Reply::error_with_detail`, `Checks::warn_with_detail`
  and `error_with_detail`, `Issue::warn`, `Issue::with_detail`.
  `auth::read_secret` and `read_secrets` read `.secret` files.
  `msg::Level::as_str` and `parse`, `Display` for `msg::Level` and
  `msg::Status`, `Debug` for `ClientOptions` (without the secret). docs.rs
  shows which feature each item needs.
- rata-dev for C and C++: the C library, `librata` (`rata.h`, and the C++17
  wrapper `rata.hpp`), now offers what the rata crate does, not only RMP
  (book: Part IV, the C and C++ chapters):
  - a rata install (`rata_install_open`, `rata_install_path`) and its
    `service.toml`: services rata runs (`rata_service_*`: name,
    description, start command, port, `explicit_start`/`explicit_stop`)
    and remote ones (`rata_remote_*`), found by name as rata's commands
    find them;
  - services' status (`rata_status_get`: state, PIDs, uptime, log; and
    `rata_status_document`, what `rata status --json` prints), and
    `rata_start`, `rata_stop`, and `rata_restart`, which take the rata
    lock and skip `explicit_start`/`explicit_stop` services as the
    commands do, with a report per service;
  - `rata_mon_document` and `rata_mon_level` (`rata mon --json` and the
    system level), `rata_job_document` (`rata job --json`),
    `rata_job_start` (optionally waiting for the run's exit code) and
    `rata_job_stop`;
  - REX: `rata_rex_eval` (a value as JSON), `rata_rex_render` (a TOML
    template), names from JSON, definitions, a file root, limits, and
    errors with their code, source, line, and column;
  - the rata datetime format: `rata_datetime_now`, `_format`, `_parse`;
  - `rata_version()`, `rata_abi_version()`, and the `RATA_VERSION_*` and
    `RATA_ABI_VERSION` macros; `rata_error`, the error of every call
    (`rmp_error` is the same type).
  In C++: `rata::Install`, `rata::rex::Env`, `rata::datetime`, and
  `rata::Error` (with `source()`, `line()`, and `column()`), next to
  `rata::rmp`. Packaging: the release archives
  (`rata-dev-X.Y.Z-TARGET`) are an install prefix: `include/`, `lib/`
  with `pkgconfig/rata.pc` (and `rata_static.pc` for static linking) and
  a CMake package (`find_package(rata)`, targets `rata::rata`,
  `rata::static`, and `rata::cpp`), `bin/` for the Windows DLL, and
  `share/doc/rata-dev/`. The shared library is versioned: SONAME
  `librata.so.1` on Linux, install name `@rpath/librata.1.dylib` on
  macOS. Archives for Linux with musl (`x86_64-unknown-linux-musl`,
  `aarch64-unknown-linux-musl`), built on Alpine. A Homebrew formula,
  `rata-dev`, in the same tap as rata. New RMP functions:
  `rmp_server_options_program` (the name `info` reports),
  `rmp_server_stop`, `rmp_status_name`, `rmp_level_name`; in C++,
  `ServerOptions::program`, `Server::stop`, and `name()`.
- Rust: what the CLI's `--json` commands print, as library functions:
  `service::status_json` (and `status_document`), `monitor::status_json`,
  and `cron::status_json`; `rmp::status::ask_all` and `Answer::to_json`.
  `cron::control::start` and `wait` start a job's run and wait for its
  end, as `rata job start --wait` does; a program other than `rata` finds
  the runner, `rata-cron`, on `PATH`. `Error::code` (such as
  `unknown_service` or `config_invalid`) and `Error::line_column`.
  `rex::Value::to_json` and `from_json`.
- rata-dev for Python: `rata-dev` on PyPI (imported as `rata`; source in
  `dev/python`) replaces `rata-rmp`. It is a native extension (PyO3, abi3:
  one wheel per platform for Python 3.10 and later, for Linux x86-64 and
  ARM64 with glibc and with musl, macOS, and Windows x86-64 and ARM64,
  plus an sdist that builds with Rust 1.89) over the rata crate, and
  offers what the C library does (book: Part IV, the Python chapters):
  - `rata.Install.open(root=None)`: the install's root and paths
    (`path(name)`), its services (`services()`, `service(name)`) and
    remote services (`remotes()`, `remote(name)`), `reload()`,
    `status(names)` (`ServiceState`: running, PIDs, uptime, log) and
    `status_document()`, and `start`, `stop`, and `restart` (with `all`
    and `timeout`), which take the rata lock and return a `Report`;
  - `mon_document()`, `mon_level()`, `job_document()`, `job_start(name,
    wait=False)` (the exit code when waiting), and `job_stop(name)`;
  - `rata.rex.Env`: `set` (any JSON-compatible value), `define`, `eval`
    (a Python value) and `eval_json`, `render`, `file_root`,
    `system_functions`, and limits;
  - `rata.datetime`: `now`, `format` (a `datetime.datetime` or seconds),
    `format_ns`, and `parse` (a `RataTime`, with an aware `datetime`);
  - `rata.Error` (`code`, `message`, `source`, `line`, `column`), the
    error of every call, and `rata.version()`;
  - `rata.rmp`: the API of `rata_rmp`, on rata's own client and server
    (see Changed). New: `ClientTls` and `ServerTls`, `proof`,
    `default_id_prefix`, `STATUS_TOPIC`, `ClientOptions.client_tls()`,
    and stubs for the native module, so `mypy --strict` passes.
- RMP (Rust): `rmp::shared::SharedClient`, a client many threads use at
  once: a thread of its own does the connection's I/O on a non-blocking
  socket (mio) and hands each reply to the request waiting for its id
  (`request`, waiting; `request_then`, with a function called with the
  reply; `cancel`), next to `send`, `recv`, and `on_unclaimed`. The same
  thread sends the requests, in order: `request`, `request_then`, and
  `send` only queue them, so a server slow to read never blocks the
  caller (such as an event loop); a write that makes no progress for the
  request timeout ends the connection, and `close()` sends what is queued
  first, then waits for the server to close its side, at most 2 seconds
  in all, on every platform (no thread ever waits inside a socket call,
  which on Windows a shutdown doesn't interrupt). When the connection
  ends, by a read or a write failing, every waiting request gets the same
  error. Python's `AsyncClient` and the Node and Java clients are built
  on it.
- RMP libraries (Python): `AsyncClient` can have many requests in flight
  on one connection (await several `request()` calls at once, as with
  `asyncio.gather`); a timeout or a cancellation affects only its own
  request, and when the connection ends every waiting request fails with
  the same error. `AsyncClient` supports `async with`. `read_secrets(path)`
  reads a `.secret` file. The package is typed (`py.typed`) and passes
  `mypy --strict`; `Level`, `LEVELS`, `IssueLevel`, `Handler`, and
  `StatusHandler` are exported for annotations.
- rata-dev for Node: `rata-dev` on npm (source in `dev/js`) replaces
  `rata-rmp`. On Node it is a native addon (napi-rs) over the rata crate,
  and one package carries it for Linux x86-64 and ARM64 with glibc and
  with musl, macOS x86-64 and arm64, and Windows x86-64 and ARM64 (a
  loader picks the one to use; `RATA_DEV_NATIVE` names another; building
  from source needs Rust 1.89). It offers what the Python library does
  (book: Part IV, the JavaScript chapters), with Promises for everything
  that waits, run on Node's thread pool:
  - `Install.open(root)`: `root`, `path(name)` (camelCase names such as
    `cronState`), `services()`, `service(name)`, `remotes()`,
    `remote(name)`, `reload()`, `status(names)` and `statusDocument()`,
    and `start`, `stop`, and `restart` (with `all` and `timeout` in
    milliseconds), which take the rata lock and resolve with a `Report`;
  - `monDocument()`, `monLevel()`, `jobDocument()`, `jobStart(name,
    {wait})` (the exit code when waiting), and `jobStop(name)`;
  - `rex.Env`: `set`, `define`, `eval` and `evalJson`, `evalAsync`,
    `render` and `renderAsync`, `fileRoot`, `systemFunctions`, and limits;
  - `datetime`: `now`, `format` (a `Date`, milliseconds, or nanoseconds
    as a BigInt), `formatNs`, and `parse` (a `RataTime`, with `unixNs` as
    a BigInt, and `date`);
  - `RataError` (`code`, `detail`, `source`, `line`, `column`), the error
    of every call, and `version`;
  - RMP: the API of `rata-rmp` (see Changed), on rata's own client and
    server; new: `Server.addresses` and the `busyPoll` option.
  `readSecret(path)` and `readSecrets(path)` read a `.secret` file.
  TypeScript declarations cover it all; `rata-dev/browser` is the browser
  client, in plain JavaScript.
- RMP (Rust): `server::Topics::add_deferred` adds a topic whose handler
  answers later, from any thread, through a `server::Deferred` (for
  handlers on an event loop of their own, as rata-dev for Node's are); a
  deferred request counts toward `max_inflight` on its connection until
  its `Deferred` is answered or dropped, and requests beyond it get
  `busy`. `Request::connection` is a number unique to each connection. `setup::server_tls_pem` makes server TLS from PEM text, and
  `setup::client_settings` gives a service's client options without
  building TLS.
- rata-dev for Java: `io.github.markuskimius:rata-dev` on Maven Central
  (source in `dev/java`) replaces `rata-rmp`. It is a JNI library written
  in Rust (`dev/java/native`, the `jni` crate) over the rata crate, for
  Java 17 and later, and one jar carries it for Linux x86-64 and ARM64
  with glibc and with musl, macOS x86-64 and arm64, and Windows x86-64 and
  ARM64 (a loader picks this platform's, on Linux the musl one for a JVM
  on musl, and loads a private copy; `-Drata.dev.native` or
  `RATA_DEV_NATIVE` names another; building from source needs Rust 1.89).
  It offers what the Python and Node libraries do (book: Part IV, the Java
  chapters), in a named module, `io.github.markuskimius.rata`, that needs
  only `java.base`:
  - `Install.open()` and `Install.open(root)`: `root()`, `path(name)`
    (camelCase names), `services()`, `service(name)`, `remotes()`,
    `remote(name)` (records `Service`, `Remote`), `reload()`,
    `status(names)` (`ServiceState`) and `statusDocument()` (also as
    JSON text), and `start`, `stop`, and `restart` (with `all` and a
    `Duration` timeout), which take the rata lock and return a `Report`
    of `ReportEntry` records;
  - `monDocument()`, `monLevel()`, `jobDocument()`, `jobStart(name,
    wait)` (an `OptionalLong`, the exit code when waiting), and
    `jobStop(name)`;
  - `rex.Env`: `set`, `setJson`, `define`, `eval` and `evalJson`,
    `render`, `fileRoot`, `systemFunctions`, and limits;
  - `RataTime`: `now`, `of(Instant)`, `format`, and `parse` (an `Instant`
    with every nanosecond, the offset, and daylight saving time);
  - `RataException` (`code`, `detail`, `source`, `line`, `column`),
    unchecked, the error of every call; `Json`, the library's JSON reader
    and writer; and `Rata.VERSION`, `nativeVersion()`, and
    `nativeLibrary()`;
  - RMP (`io.github.markuskimius.rata.rmp`): the API of `rata-rmp` (see
    Changed), on rata's own client and server; new:
    `Server.addresses()`, `ServerOptions.busyPoll` and `plain()`,
    `ClientOptions.plain()`, `Request.connection()`, and
    `Secrets.newSecret`, `proof`, and `valid`.
  The publish workflow builds the JNI library for the 8 targets (musl in
  Alpine), tries each through the loader, and checks the jar holds all 8.
- RMP libraries (Java): `ServerOptions.server(program)` sets the name
  `info` reports; `Client.connectService(name, rata)`. `Reply.error`, `Checks.warn` and
  `error`, and `Issue.warn` and `error` take an optional `detail`.
  `Secrets.read(path)` and `Secrets.readFirst(path)` read a `.secret` file.
- Releases: the rata-dev C and C++ archives come with checksums
  (`rata-dev-X.Y.Z-SHA256SUMS`) and build attestations (`gh attestation
  verify`), and npm publishing requires provenance.

### Changed

- Releases: rata-dev (the libraries for C, C++, Python, JavaScript, and
  Java) is released with rata, with the same version and the same tag
  `vX.Y.Z`, starting with this release (they were 0.0.6, tagged
  `rmp-v0.0.6`). The C and C++ archives (`rata-dev-X.Y.Z-TARGET`, with
  `rata-dev-X.Y.Z-SHA256SUMS`) are on rata's own GitHub release, and the
  Homebrew formula `rata-dev` downloads them from there. For
  contributors: `scripts/set-version.sh` sets every version (it replaces
  `rmp/set-version.sh`), and `.github/workflows/dev-publish.yml` (was
  `rmp-publish.yml`) publishes rata-dev; its setup is in
  `dev/PUBLISHING.md` (was `rmp/PUBLISHING.md`).
- RMP libraries (C, Python, JavaScript, Java): a server's default program
  name, which `info` reports, includes the library's version:
  `rata-dev X.Y.Z (c)`, `rata-dev X.Y.Z (python)`, `rata-dev X.Y.Z (node)`,
  `rata-dev X.Y.Z (java)`.
- The Java library is renamed for rata-dev and moved onto the Rust core:
  `io.github.markuskimius:rata-dev` (was `rata-rmp`), module
  `io.github.markuskimius.rata` (was `io.github.markuskimius.rata.rmp`);
  the source moved from `rmp/java` to `dev/java`. The package
  `io.github.markuskimius.rata.rmp` keeps its names; `RmpException` is a
  subclass of `RataException`, and `Json` moved to
  `io.github.markuskimius.rata` (`rmp.Json` is the same class). `Tls` and
  the `tls(SSLContext)` setters are gone (`trust`, `trustDefault`,
  `plain()`, and `ServerOptions.tls(cert, key)` remain). Behaviour that
  changed with the Rust client and server: rata's network thread reads
  every connection, and `topic` handlers run one at a time on the
  server's dispatch thread (a handler that waits must be a `slowTopic`);
  `maxInflight` counts every request on a connection, `topic` and
  `slowTopic` alike, until it is answered (more get `busy`);
  a topic added after `start()` throws `IllegalStateException`; a request
  whose content is `null` reaches handlers with no content;
  `Reply.raw(json)` text that isn't JSON gives `handler_failed`;
  `trustDefault` trusts the operating system's authorities plus `ca.crt`
  (not the JDK's `cacerts`), and TLS files are read and checked at once;
  by name, settings come from the install's configuration (not
  `work/cfg/rmp.json`), an unknown name says `unknown service "NAME" (RMP
  services: …)`, and a server started with `ServerOptions.forService`'s
  options picks up new TLS settings and secrets after `rata install`; a
  blocking request isn't interruptible (its timeout bounds it); a client
  nobody holds is closed by the garbage collector; one id counter per
  process, the default prefix from `USER`/`LOGNAME`/`USERNAME`; a bad
  listen address throws `RmpException` `invalid_argument`; error
  messages are rata's; the default `info` name is `rata-dev X.Y.Z
  (java)`. See the book's upgrading notes.
- The Python library is renamed for rata-dev and moved onto the Rust
  core: `pip install rata-dev`, `import rata.rmp` (was `rata-rmp`,
  `import rata_rmp`); the source moved from `rmp/python` to `dev/python`.
  `RmpError` is a subclass of `rata.Error`. Behaviour that changed with
  the Rust client and server: a server serves every connection on one
  network thread, where handlers run unless they are `slow` (a handler
  that waits must be `slow`, or it holds up every client); `stop()` waits
  for running handlers; a port in use raises `RmpError` `connect_failed`
  (not `OSError`); topics added after `start()` raise `ValueError`; a
  request whose content is `null` reaches handlers with no content; after
  an error other than `timeout`, a `Client` raises that error on every
  later call; `server_tls` and `client_tls` return `ServerTls` and
  `ClientTls` instead of `ssl.SSLContext`s, and
  `ClientOptions.ssl_context()` is `client_tls()`; by name, settings come
  from the install's configuration (not `work/cfg/rmp.json`), and an
  unknown name says `unknown service "NAME" (RMP services: …)`; blocking
  calls release the GIL, and `^C` takes effect when they return; the
  default `info` name is `rata-dev X.Y.Z (python)`. `rata_rmp._wire`,
  `config`, and `ids.split` are gone. See the book's upgrading notes.
- The JavaScript library is renamed for rata-dev and moved onto the Rust
  core on Node: `npm install rata-dev`, `import … from 'rata-dev'` and
  `'rata-dev/browser'` (was `rata-rmp`); the source moved from `rmp/js`
  to `dev/js` (JavaScript in `lib/`). `RmpError` is a subclass of
  `RataError`. Behaviour that changed with the Rust client and server:
  rata's network thread does a server's I/O while handlers run on the
  event loop, and `maxInflight` counts every request on a connection, not
  only unsettled Promises, from when it is handed to the event loop until
  it is answered (so a client that sends more than `maxInflight` before
  reading replies gets `busy` for the rest); `request.peer` is the address and port; a request whose
  content is `null` reaches handlers with no content; `ServerReply.raw`
  text that isn't JSON gives `handler_failed`; `close()` rejects waiting
  requests with `closed` at once; `tls: 'default'` trusts the operating
  system's authorities plus `ca.crt` (not Node's built-in list); a port
  in use rejects `start()` with `RmpError` `connect_failed`, and a topic
  added after `start()` throws; by name, settings come from the
  install's configuration (not `work/cfg/rmp.json`), an unknown name
  says `unknown service "NAME" (RMP services: …)`, and a server started
  with `Server.optionsForService` picks up new TLS settings and secrets
  after `rata install`; error messages are rata's; one id counter per
  process; the default `info` name is `rata-dev X.Y.Z (node)`; no more
  `sideEffects: false`. See the book's upgrading notes.
- The C and C++ library is renamed for rata-dev: `librata_rmp` is now
  `librata` (`-lrata`), `rata_rmp.h` and `rata_rmp.hpp` are `rata.h` and
  `rata.hpp`, the pkg-config packages are `rata` and `rata_static`, the
  CMake package is `rata`, the archives are `rata-dev-X.Y.Z-TARGET`, and
  the Homebrew formula is `rata-dev`. `rmp_version()` and
  `rmp_abi_version()` are now `rata_version()` and `rata_abi_version()`,
  the macros `RATA_VERSION_*` and `RATA_ABI_VERSION`; `rmp_error` is now
  `rata_error` (it keeps its name in RMP's functions), with room for
  longer codes and messages and a source, line, and column. In C++,
  errors are `rata::Error` (`rata::rmp::Error` is the same class), and
  `version()` is `rata::version()`. A C server's default program name in
  `info` is `rata-dev X.Y.Z (c)`. The RMP functions keep their names. The
  source moved from `rmp/c` to `dev/c`. On Windows the static library is
  `rata_static.lib`, the DLL's import library `rata.lib`, and the DLL is
  in `bin/`; the archives no longer have `link-flags.txt` (the `.pc`
  files and the CMake package give the flags). C++
  `StatusResponse::set` and `field` throw instead of ignoring a failure.

### Fixed

- RMP libraries (Java): on Java 22 and later, loading the native library
  printed a "restricted method" warning (and a later Java will refuse
  it). The book now runs every program with
  `--enable-native-access=ALL-UNNAMED` (or the module's name on the
  module path) and explains why, in Getting started with Java.

- The crate published to crates.io included every `README.md` in the
  repository (the book's pages among them): `include` now names the top
  folder's `README.md`, `CHANGELOG.md`, and licenses only.

- RMP: connecting by name to a service the install doesn't have now lists
  the services a client can reach (local ones with a port, and remote
  ones) instead of every local service, e.g. `unknown service "NOPE" (RMP
  services: RATA_MONITOR, RATA_CRON, FEED)`; `rmp test` says the same.

- C and C++ library: on macOS, `librata_rmp.dylib`'s install name was a
  path on the build machine, so programs linked against it failed to
  load it. The library (now `librata`) has the install name
  `@rpath/librata.1.dylib`.

- A C or C++ program using librata_rmp (now librata) on Linux could be
  killed by SIGPIPE when a TLS client closed its connection at the wrong
  moment: rustls writes with `writev`, which can't suppress the signal.
  TLS writes now go through plain `send` calls with `MSG_NOSIGNAL` (and
  sockets on Apple systems set `SO_NOSIGPIPE`). Rust and Python programs ignore
  SIGPIPE and weren't affected. Found by the C++ example's test.

- The Python RMP client raises `RmpError` `invalid_message`, not
  `KeyError` or `AttributeError`, for a reply whose `error` list holds an
  issue without a valid `level`, `code`, or `message`, or for a message
  that isn't a JSON object, and no longer fails on a malformed `abort`.
  Found by the fuzzer.

### Documentation

- The rata book, `docs/` (open the folder on GitHub to start): all of
  rata's documentation as one book, with a preface and five Parts:
  I. Rata Basics (getting started, services, monitoring and alerts,
  scheduled jobs, archiving); II. The Rata Expression Language (REX);
  III. The Rata Messaging Protocol (RMP), for operators: what it is,
  services in an install, the `status` topic, TLS and secrets, `rmp test`;
  IV. Developing with Rata: programming with RMP, then a group per
  language (Rust, with the `rata` crate and embedding REX; C; C++;
  Python; JavaScript; Java); V. References: every command, setting, file,
  environment variable, and exit code, and the REX and RMP references.
  Then appendices: upgrade notes, the design notes, contributing, a
  glossary, and an index. The README now keeps only an overview, install,
  a quick start, and links to the book. `docs/rex.md` and `docs/rmp.md`
  point to their new places.
- Part IV, Developing with Rata, starts with an overview of each
  language's library and what it offers, then a group per language: a
  Getting started chapter (installing, setting up a project and its build,
  a first program that asks a service of the install for its status) and
  then the library's features, RMP among them (and for Rust, the `rata`
  crate and embedding REX). RMP in depth, explaining each RMP section once
  for every language, comes last. The first program, `monitor_status`, is
  an example in every language that CI runs.
- The book is checked by tests:
  - **Navigation:** chapter numbers, the contents, each Part's list of
    chapters, and every page's navigation links are generated from one
    outline, and every link and anchor must resolve.
  - **RMP code:** every code block in the RMP language chapters comes from
    an example program that CI runs, including the PRICES service started
    by rata.
  - **REX examples:** every one runs as a test, 242 in all.
  - **Reference:** the commands chapter must cover every command and option
    in the help, the configuration chapters must list exactly the keys
    each parser accepts, the CSV columns, metrics, and notifier variables
    must all be documented, and every TOML example parses (and full
    examples pass rata's own parsers).
- Corrected while writing the book: `rata help` for `-q` (with `mon`, it
  prints nothing) and for `archive` (running jobs' logs and today's job-run
  file are protected too); the library documentation's features table
  (`cli` implies `rmp`) and version; `docs/service.example.toml` (copy it
  to `core/cfg`, and give each service its own port); and examples in the
  old REX reference that didn't run as shown.
- The JavaScript, Java, and Python package READMEs are now a tested quick
  start and links to the book. The JavaScript chapter says how CommonJS
  code loads the package (`require()` on Node 22.12 and later).

## [0.10.1] - 2026-12-25

### Added

- `rata status -v` asks each running local service with a port, and each
  remote service, for its RMP `status` (all at once, at most 3 seconds)
  and shows the level and summary it reports. `rata status --json` gives
  each running local service with a port an `rmp_status` (`result`
  `answered` with `level`, `summary`, and `fields`; `none`; or `failed`
  with `message`).
- A `status` helper in every RMP library, with the type `ServiceStatus`
  (C: `rmp_service_status`): Rust `rata::rmp::status` (`Topics::add_status`,
  `add_status_slow`, `Client::status`, and `status::ask`); C
  `rmp_server_status` and `rmp_client_status`; C++ `Server::status` and
  `Client::status`; Python `server.status` and `client.status()`;
  JavaScript `server.status` and `client.status()` (Node and browsers);
  Java `server.status`, `slowStatus`, `client.status()`, and
  `statusAsync()`. A new library-only error code, `invalid_status`, means
  a `status` answer had no valid `level`.
- `rmp conformance-server` also answers `status` on its open port, for
  testing clients' status helpers (it is not a conformance topic).

### Fixed

- Rust: `Topics::add` with a topic that was already defined returned an
  error but replaced the first handler anyway.
- C: `rmp_server_topic` after `rmp_server_start` did nothing and returned
  0; it now fails with `invalid_argument`.

### Documentation

- README: Homebrew 7 and later need `brew trust --formula
  markuskimius/tap/rata` before `brew install`.

## [0.10.0] - 2026-12-25

### Added

- RATA_CRON serves RMP: `rmp test RATA_CRON status` returns the same
  document as `rata job --json`. `rata init` gives it `port = 7768`; for an
  existing install, add `port = 7768` to RATA_CRON in
  `core/cfg/service.toml`, run `rata install`, and restart it.
- The `status` topic convention: a service's `status` returns an object
  with `level` (`ok`, `warn`, or `error`) and a one-line `summary`, next to
  its own fields (see `docs/rmp.md`). `rata mon --json` (and the monitor's
  `status`) and `rata job --json` gain top-level `level` and `summary`.
- Built-in monitor check `service.status`: at each sample the monitor asks
  every local service with a port for its `status` and reports the `level`
  it answers, with its `summary`. A service that can't be reached, or
  whose answer has no `level`, is an error; one without a `status` topic
  isn't checked, nor is one that started less than 10 seconds ago.
  RATA_CRON is left out (the job checks already report its jobs) unless a
  `[[check]]` for `service.status` matches it.

### Changed

- Library: `monitor::check::Evaluator::evaluate` takes the services'
  `status` answers (`&[ServiceFact]`), and `Metric` has a new variant,
  `ServiceStatus`.

### Fixed

- RMP for Java: `Client.requestAsync` failed a timed-out request with
  `java.util.concurrent.TimeoutException` instead of an `RmpException`
  with code `timeout`, as every other failure is. Found by the new client
  fuzzing (`rmp/fuzz/`).
- RMP for Java: a request sent just as the server ended the connection
  (such as after a wrong secret) failed with `connect_failed` instead of
  the server's reason (`auth_invalid`). Both were released in the RMP
  libraries 0.0.5.

## [0.9.1] - 2026-12-24

### Fixed

- The macOS binaries support macOS 11 and later, as intended. The TLS
  library's C code was compiled for the macOS of the machine that built
  the release, so they could need a newer macOS (`.cargo/config.toml` now
  sets `MACOSX_DEPLOYMENT_TARGET`).

### Changed

- Dependencies: windows-sys 0.101 (from 0.61), jiff 1.1.1, libc 0.2.192.

### Security

- The RMP WebSocket frame decoder no longer panics on a frame whose 64-bit
  length is near the largest possible value. With rata's own settings the
  frame was already refused as too large, but a program that set the
  largest message size to `usize::MAX` (or `SIZE_MAX` through the C
  interface) could be stopped by one such frame. Found by the new fuzzer,
  `examples/rmp-fuzz.rs`.

## [0.9.0] - 2026-12-22

### Added

- A draft of RMP, the rata messaging protocol: JSON requests and replies
  over WebSocket, with TLS by default. The protocol is in `docs/rmp.md`; it
  may change before release. The library has a server and a client
  (`rata::rmp`, feature `rmp`, now part of the default build).
- `service.toml` settings for RMP: a service with a `port` serves RMP, and a
  `[[service]]` without `start` is a remote service, which rata never starts.
  Settings such as `host`, `cert`, `secret`, `max_message`, and `busy_poll`
  go in a service or, as defaults, at the top of the file.
- `rata install` (and so `rata init`) creates this install's certificate
  authority and server certificate, and merges every package's `private/`
  (secrets, owner-only) and `public/` (trusted certificates) folders into
  `work/private` and `work/public`.
- `rata cert` shows or replaces the certificates; `rata secret` creates a
  shared secret or shows its fingerprints.
- The `rmp` command: `rmp test SERVICE TOPIC [CONTENT]` sends a request.
- The monitor serves its status over RMP, as the topic `status` (the same
  document as `rata mon --json`), when RATA_MONITOR has a `port`. `rata init`
  sets `port = 7767`; for an existing install, add it to RATA_MONITOR in
  `core/cfg/service.toml`, run `rata install`, and restart the monitor. A
  port already in use stops the monitor, so `rata start` reports it.
- The RMP conformance suite (`rmp/conformance/`): scripted exchanges every
  server must pass. `rmp conformance HOST:PORT` plays them against any
  server; `rmp conformance-server` serves the topics client libraries are
  tested against.
- RMP for C and C++ (`rmp/c/`): `librata_rmp`, a C interface over
  `rata::rmp` (header `rata_rmp.h`, generated by cbindgen), and
  `rata_rmp.hpp`, a header-only C++17 wrapper. A C server passes the
  conformance suite.
- `rata install` writes `work/cfg/rmp.json`: every RMP service with its
  settings resolved, for the RMP libraries in other languages. It names
  secret files but holds no secret.
- RMP for Python (`rmp/python/`, package `rata-rmp`): a client (blocking
  and asyncio) and a server, standard library only. The Python server passes
  the conformance suite.
- RMP for JavaScript (`rmp/js/`, package `rata-rmp`): a client and a server
  for Node 22 and later, and a client for browsers, with TypeScript
  declarations and no dependencies. The Node server passes the conformance
  suite.
- RMP for Java (`rmp/java/`, `rata-rmp` on Maven Central): a client
  (shareable between threads, with `CompletableFuture`s) and a server for
  Java 17 and later, with no dependencies. The Java server passes the
  conformance suite.
- `rata status -v` shows where each service serves RMP (addresses, TLS,
  secrets) and lists the remote services.
- RMP settings `cpu`, `realtime`, and `lock_memory` (Linux): pin a
  server's network thread, give it a real-time priority, and lock the
  service's memory. A server that can't apply one doesn't start.
- On Windows, RMP servers bind with `SO_EXCLUSIVEADDRUSE`, so no other
  program can take over their port, and `rata install` checks that
  packages' `private` folders and files are owner-only (by their access
  lists) and makes `work/private` owner-only.
- A workflow (`rmp-publish.yml`, tags `rmp-vX.Y.Z`) to publish the RMP
  libraries: librata_rmp archives on a GitHub Release, and the packages on
  PyPI, npm, and Maven Central. Setup: `rmp/PUBLISHING.md`.
- Running RMP services pick up new secrets and certificates from
  `rata install` at their next connection, without restarting.

### Changed

- A `[[service]]` without `start` is no longer an error: it is a remote
  service, and needs `host` and `port`.
- The default build now needs a C compiler (and on some platforms CMake) to
  build the TLS library, aws-lc.

### Security

- serde_json 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650,
  RUSTSEC-2026-0659), and serde 1.0.230 in place of the yanked 1.0.229.

## [0.8.0] - 2026-12-05

### Added

- Other packages can provide cron jobs and services: `rata install` adds
  `$RATA/<package>/include/cron.toml` and `include/service.toml` to
  `work/cfg/cron.toml` and `work/cfg/service.toml`, through
  `{% include glob(...) %}` lines at the end of the sources `rata init`
  writes. `rata install` lists the files each source included. For an
  existing install, add these lines to the end of the sources:

  ```toml
  # $RATA/core/cfg/cron.toml
  {% include glob("*/include/cron.toml") %}

  # $RATA/core/cfg/service.toml
  {% include glob("*/include/service.toml") %}
  ```

- Templates: one `{% ... %}` block can now hold rex and the statements
  `if`, `elif`, `else`, `for`, `end`, and `include`, one per line, and an
  `if` or `for` can open in one block and end in another.
- Templates: `include` renders other template files in place: a path or
  an array of paths, relative to `$RATA`. Each is rendered in a scope of
  its own, with its own `rata.file` and `rata.package`. A key after an
  include, or at the top of an included file, is an error
  (`rex.template.after_include`), because TOML would put it in the
  wrong table. `#@ begin` and `#@ end` markers show where each included
  file came from, and errors name the chain of includes.
- rex: `glob(pattern)` lists files, relative to the file root. File access
  is off unless the program using rex turns it on
  (`Env::set_file_root`); `rata install` turns it on with `$RATA` as the
  root. New error codes `rex.io.disabled`, `rex.io.read`,
  `rex.template.include_missing`, `rex.template.include_cycle`,
  `rex.template.after_include`, and `rex.limit.include`.

### Changed

- **Breaking:** `include` is a rex keyword and cannot be a name.
- A template statement's header ends at the end of its line unless the
  line break is inside brackets, so a condition wrapped onto a second
  line now needs parentheses around it.
- Markers for multi-line statements are now on the statement's last
  line, so lines after them map to the right source line.
- Library: `rata::rex::Location` has a new field, `included_from`;
  `Limits` has `include_depth`; `install::Report` has `included`. The
  glob module moved from `rata::archive::glob` to `rata::glob` (the old
  path still works).

## [0.7.0] - 2026-12-03

### Added

- rex, the rata expression language (`docs/rex.md`): constants
  (`const`), functions (`fn(x) { ... }`) with defaults, rest parameters,
  destructuring, and spread; ints, floats with `nan` and `inf`, strings,
  arrays, objects, and null; strict types; 89 built-in functions for
  conversion, math, strings, arrays, objects, paths, regex, and the
  environment; resource limits; and errors with stable codes
  (`rex.<category>.<kind>`), the source line, and the function calls that
  led there. In the library behind the new `rex` feature
  (`rata::rex::Env`), with host functions.
- Config sources and `rata install`: you edit `$RATA/core/cfg/*.toml` (and
  `cfg/*.toml` in other directories under `$RATA`), and `rata install`
  renders them into a read-only `$RATA/work/cfg`. Sources are TOML
  templates with `{{ ... }}`, `{% ... %}`, `{% if %}`, and `{% for %}`;
  `#@` lines in the output name the source line of what follows. Every
  file is checked before anything changes. `--check`, `--print FILE`, and
  `--adopt` (move hand-written files from `work/cfg` into `core/cfg`).
- A config error in a rendered file also names its source line.

### Changed

- `rata init` writes the config to `$RATA/core/cfg` and then runs `rata
  install`.
- `rata archive` refuses rules on any `*/cfg` directory.

## [0.6.0] - 2026-11-28

### Added

- Scheduled jobs: the new `rata-cron` program, run as the `RATA_CRON`
  service, runs the `[[job]]` entries in `$RATA/work/cfg/cron.toml`. A job
  has a `name`, a `command`, and optionally a `description`, a `schedule`
  (one entry or a list: five-field cron in local time, `@hourly`, `@daily`,
  `@weekly`, `@monthly`, `@yearly`, `@reboot` for when RATA_CRON starts,
  and `@shutdown` for when it stops), `max_runtime`, `timeout`,
  `stop_timeout`, and `ok_exit`. Runs missed while RATA_CRON is not running
  are not made up. RATA_CRON never runs a job itself: each run has its own
  runner process, so stopping or restarting RATA_CRON leaves runs that are
  going alone.
- Each run's output goes to `$RATA/work/log/cron/<JOB>_YYYYMMDD_HHMMSS.n.log`,
  and its start, end, exit code (128 + n for a signal on Unix, 127 if it
  could not start), signal, duration, and outcome (`ok`, `failed`,
  `stopped`, `timeout`, or `lost`) to `$RATA/work/cron/run_YYYYMMDD.csv`.
  A job never runs twice at once: a run that comes due while the last one
  is still going is skipped and recorded.
- `rata job` lists jobs with their level, state, last run, and next run
  (`--json` too), and `rata job start [-w]`, `stop`, `restart`, and `log
  [-f] [--path]` run them by hand, with the same lock, logging, and
  monitoring. `start -w` shows the output and exits with the job's own exit
  code.
- rata-monitor reports three built-in checks for every job: `job.failed`
  (error when the last run did not end `ok`, including runs stopped with
  `rata job stop`; clears on the next `ok` run), `job.runtime` (error while
  a run is past `max_runtime`, warn after such a run ends; clears when the
  job next starts), and `job.skipped` (error when a timed run was skipped
  because the previous one was still going; clears when the job next
  starts). A `[[check]]` for a job metric can set `match`, `exclude`,
  `name`, `notify_grace`, and `warn = true`. `rata mon` shows a JOBS
  section.
- `rata init` adds RATA_CRON to `service.toml` (with `explicit_stop`), a
  `cron.toml` whose ARCHIVE job runs `rata archive` at 03:15 and at
  `@reboot`, and archive rules for `work/log/cron` and `work/cron`.
- `rata check` validates `cron.toml` and shows each job's next run.
- `rata archive` never touches the log of a run that is going, or today's
  run file.

### Upgrading

To add jobs to an existing install, add this to `service.toml`, create
`work/cfg/cron.toml` (see `docs/init.cron.toml`), and run
`rata start RATA_CRON`:

```toml
[[service]]
name          = "RATA_CRON"
description   = "rata Scheduler"
start         = "rata-cron"
explicit_stop = true
```

Add these rules to `archive.toml` so job logs and run files are archived
too:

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
ARCHIVE job instead.

## [0.5.0] - 2026-11-28

**The exit codes changed** (they now follow the Nagios plugin convention):

| | 0.4 | 0.5 |
|---|---|---|
| `start`, `stop`, `restart`, or `archive` failed | 1 | 3 |
| config, environment, or usage error; `archive` already running | 2 | 3 |
| `status`: a service is not running | 3 | 2 |
| `mon`: out-of-date data, or a service is not running | 3 | 2 |
| `mon`: a check is at warn | - | 1 |

Scripts that only test for zero keep working. After upgrading, run
`rata restart RATA_MONITOR` so the monitor writes check results.

### Added

- Health checks: `[[check]]` entries in `monitor.toml` give each item they
  match (a mount point, an interface, a service, or the host) a level, `ok`,
  `warn`, or `error`, from `warn` and `error` thresholds on a metric:
  `cpu.pct`, `load.per_core`, `mem.avail_pct`, `mem.avail`,
  `swap.used_pct`, `disk.used_pct`, `disk.avail`, `net.rx_rate`,
  `net.tx_rate`, `net.drop_rate`, `net.error_rate`, `service.running`,
  `service.restarts`, `service.cpu_pct`, or `service.rss`. Thresholds take
  an optional direction and unit (`"< 15"`, `"> 5GB"`, `"> 10MB/s"`).
  `warn_clear` and `error_clear` stop a level from flapping, `for` delays a
  rise, and `match` / `exclude` pick items; an item named exactly that is
  missing is an error. Every service also gets a built-in running check
  (not services that set `explicit_start`, nor the monitor itself).
- The monitor writes each sample's levels to `check_YYYYMMDD.csv` and each
  change to `alert_YYYYMMDD.csv`. It keeps no state between runs.
  `startup_grace` holds back rises for a while after it starts.
- `rata mon` starts with the system status (the worst level), then the
  items that are not ok, with when they reached their level. Out-of-date
  data, or a stopped monitor, is an error. A named service that is stopped
  is an error even with `explicit_start`. `--json` adds a `status` object.
- Notifiers: `[[notify]]` runs a command when levels change, as `on` says
  (levels such as `"error"`, or changes such as `"ok->error"`), once a
  change has lasted `notify_grace`. Changes in one sample go to one run. The
  command gets JSON, text, or a mail message (`input = "mail"`, for
  `sendmail`) on stdin, and `RATA_ALERT_*` variables. The subject puts the
  level first (`ERROR web1: /data disk 96% full (over 95%)`); `subject`
  adds your own wording, and `host` sets the name used.
- The heartbeat: `[heartbeat]` runs a command every `every` (such as a
  `curl` to healthchecks.io) with `RATA_STATUS` set, so a service outside
  the machine notices when the monitor stops.
- `rata mon --test-notify` runs every notifier with a test message, and
  the heartbeat once.
- `rata check` shows the checks, notifiers, and heartbeat, and warns about
  checks that will be skipped and commands that are not found.
- `rata init`'s `monitor.toml` shows the new settings, commented out.
- Library: the `monitor::check`, `monitor::notify`, and `monitor::format`
  modules, `CheckRow` and `AlertRow`, `store::rows_on`,
  `store::Writer::append`, `monitor::is_monitor`, `EXIT_WARN`, and new
  `MonitorConfig` fields. `MonitorConfig` is no longer `Eq`. The `monitor`
  feature now uses `serde_json`.

### Changed

- The exit codes, as above. `rata-monitor` exits 3 for a bad argument or
  config.
- `rata mon` explains out-of-date data in its status line on stdout, not as
  a warning on stderr.
- Without names, `rata mon` no longer fails because a service that sets
  `explicit_start` is stopped.

## [0.4.0] - 2026-11-27

To add archiving to an existing install, copy `docs/init.archive.toml` to
`$RATA/work/cfg/archive.toml`.

### Added

- `rata archive` compresses (gzip), moves, or deletes old files, following
  rules in the new `$RATA/work/cfg/archive.toml`. Each rule names a
  directory and file name patterns, with `compress_after`, and either
  `delete_after` or `move_after` with `move_to`. `move_to` takes `{yyyy}`,
  `{mm}`, and `{dd}` from the file's modified date. Leaving out
  `compress_after` moves or deletes files as they are. `exclude` leaves out
  files that `match` would take. Patterns support `*`, `?`, `[a-z]`,
  `[!a-z]`, `{a,b}`, and `\` escapes. Ages (`12h`, `3d`, `2w`, `6mo`, `1y`,
  or spelled out, like `90 days`) count from each file's last-modified time,
  which is kept; all but hours go by the calendar. Every action
  applies only to files in the rule's directory, and rata never touches
  what it moved. The current log of a running service and today's monitor
  files are never touched. `-n`/`--dry-run` shows what would happen. Runs
  are safe to interrupt and never overlap (`work/run/archive.lock`), so
  `rata archive -q` can run from cron. Exit code 1 means a file could not be
  handled.
- `rata init` writes an `archive.toml` that compresses logs and monitor
  files after 3 days and deletes them after 90.
- `rata check` validates `archive.toml` and lists its rules.
- Library: the `archive` feature and module (included in `cli`), with
  `Lock::acquire_named`, `Rata::archive_config_path`,
  `init::ARCHIVE_TEMPLATE`, and `Error::ArchiveBusy`.

## [0.3.0] - 2026-11-27

### Added

- Network stats record dropped packets: new `rx_dropped` and `tx_dropped`
  columns in `net_YYYYMMDD.csv` (packets discarded without an error, per
  interval), on Linux, macOS, and Windows. `rata mon` shows them summed in a
  new `DROPPED` column, and `--json` includes both. Files written by an
  older version during the same day continue in `net_YYYYMMDD.1.csv`.

### Changed

- Library: `monitor::sample::NetRow` has two new fields, `rx_dropped` and
  `tx_dropped` (a breaking change for code that builds `NetRow` values).

## [0.2.1] - 2026-11-26

### Changed

- `rata-monitor` takes its first sample at the first clock boundary at least
  5 seconds after it starts (within 5 to 35 seconds with the default
  30-second interval), instead of waiting a whole interval (30 to 60
  seconds). That first sample covers less than an interval, so its interval
  amounts (disk and network I/O, and per-service disk I/O) are left empty.

## [0.2.0] - 2026-11-26

To add the monitor to an install set up with 0.1, add the `RATA_MONITOR`
service to the top of `service.toml` (see "Upgrading an install from rata
0.1" in the README) and run `rata start RATA_MONITOR`.

### Added

- `rata init [DIR]` sets up a new install in an empty directory (hidden
  files do not count): the `work/` tree, a `service.toml` that runs the rata
  monitor (`RATA_MONITOR`, with `explicit_stop = true`), and a commented
  `monitor.toml`. Without `DIR` it uses `$RATA`.
- The rata monitor: `rata-monitor`, a second binary, records host stats
  (CPU, load, memory, swap, disks, network) and per-service stats (state,
  process count, CPU, memory, disk I/O, uptime) every 30 seconds, as daily
  CSV files in `$RATA/work/monitor`. Run it as the `RATA_MONITOR` service.
  Settings are in the optional `$RATA/work/cfg/monitor.toml` (`interval`,
  `system`, `[disks] exclude`, `[net] exclude`). It never deletes files;
  older days' files never change.
- `rata mon [NAME]...` shows the newest sample: host CPU, load, memory,
  disks, and network, and each service's state, PID, process count, CPU,
  memory, and uptime. `--json` prints raw values, `-w`/`--watch` redraws
  every second, and `-q` only sets the exit status. Naming services shows
  only those. Exit status 3 means the data is out of date (older than two
  intervals, or the monitor is not running) or a service shown is not
  running.
- `monitor` library feature (`rata::monitor`), included in `cli`.
- `rata check` also validates `monitor.toml`.
- Windows: a service whose program is a bare name of a program installed
  next to `rata.exe` (such as `rata-monitor`) runs from a copy in
  `$RATA\work\run\bin`, so a running service never blocks an upgrade.
- `service::current_logs` lists the log files that running services may
  still write to.
- `explicit_start` and `explicit_stop` service options: `start`, `stop`, and
  `restart` without names skip such services. Name them, or pass the new
  `--all` option, to include them. Skipped services are listed in the output.
- `rata check` shows which services set `explicit_start` or `explicit_stop`.
- `rata::datetime`: the rata datetime format
  (`2026-11-26 14:30:00.000000000 -0400s`), used by default for timestamps
  that rata writes.

### Changed

- Service names on the command line ignore case when exactly one service
  matches (an exact match always wins). A name that matches several services
  is an error.
- Docs and examples use ALL CAPS service names, the new convention.

## [0.1.1] - 2026-11-26

### Added

- Homebrew formula: `brew install markuskimius/tap/rata`.

## [0.1.0] - 2026-11-26

### Added

- `rata start`, `stop`, `restart`, `status`, `check`, and `help`.
- Service config in `$RATA/work/cfg/service.toml` (`name`, `description`,
  `start`, `psline`, `stop_timeout`).
- Exact command-line matching, including processes started without rata.
- A new log file per start: `$RATA/work/log/<name>_YYYYMMDD_HHMMSS.n.log`.
- `status --json` and `status -v` (matched processes and near misses).
- Library API (`config`, `cmdline`, `process`, `service`) for other rata packages.
- Prebuilt binaries for Linux, macOS, and Windows (x86_64 and ARM64) on
  GitHub Releases, with shell and PowerShell installers.

[Unreleased]: https://github.com/markuskimius/rata/compare/v0.13.1...HEAD
[0.13.1]: https://github.com/markuskimius/rata/compare/v0.13.0...v0.13.1
[0.13.0]: https://github.com/markuskimius/rata/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/markuskimius/rata/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/markuskimius/rata/compare/v0.10.1...v0.11.0
[0.10.1]: https://github.com/markuskimius/rata/compare/v0.10.0...v0.10.1
[0.10.0]: https://github.com/markuskimius/rata/compare/v0.9.1...v0.10.0
[0.9.1]: https://github.com/markuskimius/rata/compare/v0.9.0...v0.9.1
[0.9.0]: https://github.com/markuskimius/rata/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/markuskimius/rata/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/markuskimius/rata/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/markuskimius/rata/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/markuskimius/rata/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/markuskimius/rata/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/markuskimius/rata/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/markuskimius/rata/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/markuskimius/rata/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/markuskimius/rata/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/markuskimius/rata/releases/tag/v0.1.0
