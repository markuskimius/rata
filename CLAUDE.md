# rata — notes for Claude

`rata` is one package holding both the library and the CLI, with no
workspace. User-facing docs are the rata book in `docs/` (start at
`docs/README.md`), with a short `README.md` as the front door; keep the
book, `rata help` (`src/cli/mod.rs`), and `CHANGELOG.md` in sync with any
behavior change, in the same commit. A new feature users may care about
gets its own chapter (or section) where a reader would look for it, added
to `BOOK` in `tests/docs.rs`, with glossary and index entries.

## Layout

- `src/env.rs`: `$RATA` validation and paths (`core/cfg`, `work/cfg`, `work/log`,
  `work/run`, `work/monitor`, `work/cron`, `work/log/cron`, `work/run/cron`).
- `src/config.rs`: `service.toml` parsing and validation. Errors carry
  line and column. Unknown fields are rejected.
- `src/cmdline.rs`: splitting (POSIX on Unix, CommandLineToArgvW rules on
  Windows), `${RATA}` expansion, and **exact** command-line matching.
- `src/logfile.rs`: `<name>_YYYYMMDD_HHMMSS.n.log`, local time (jiff).
- `src/datetime.rs`: the rata datetime format
  (`2026-11-26 14:30:00.000000000 -0400s`; `s` = DST, a space = standard
  time). Use it for every timestamp rata writes (not file names).
- `src/init.rs`: `rata init` writes `core/cfg`; templates are `docs/init.service.toml`,
  `docs/monitor.example.toml`, `docs/init.archive.toml`, and
  `docs/init.cron.toml` (all `include_str!`, tested as valid). The CLI then
  runs `rata install`. The service and cron templates end with
  `{% include glob("*/include/<name>.toml") %}`, so packages can add
  services and jobs; tests render them (they are not plain TOML).
- `src/rex/` (feature `rex`): the rata expression language. `lex.rs`,
  `parse.rs` (recursive descent; `End` says what ends the text: EOF,
  `}}`, or `%}`; `block` splits a `{% %}` into statements and
  expressions, a statement header ending at the end of its line outside
  brackets), `resolve.rs` (names to frame slots before running;
  unknown and duplicate names), `eval.rs` (tree-walking; `run` puts parsing
  and evaluation on a 256 MiB-stack thread), `builtins/` (one table in
  `mod.rs`; `files.rs` has `glob`, which needs `Env::set_file_root`),
  `json.rs`, `template.rs` (TOML-aware `{{ }}` and `{% %}` blocks whose
  statements `if`/`for`/`include` nest across blocks; `#@` markers are
  queued and placed lazily on their own line, line numbers kept; each
  `include` renders a child template with `Env::include_env`, checks for
  cycles, depth, and keys after an include, and writes `#@ begin`/`#@ end`
  markers with the include chain), `error.rs` (codes `rex.<category>.<kind>`
  are a stable API). Documentation: the book's Part II (`docs/rex/`) and
  `docs/reference/rex-functions.md`, `rex-errors.md`; design:
  `docs/design/rex.md`. Every example in them has a test in
  `src/rex/tests.rs`: `book_rex_blocks` runs the `rex` code blocks of the
  pages in `BOOK_PAGES` (each example ends in `→ value` or `→ rex.code`),
  and templates and messages are copied into the `book_*` tests; keep them
  in sync.
- `src/install.rs` (feature `rex`): `rata install` (sources `*/cfg/*.toml`,
  render with `$RATA` as the rex file root and each included file's own
  `rata.file`/`rata.package`, validate, swap `work/cfg.new` in by rename,
  read-only output, `--adopt`, `source_chain` for mapping errors back
  through the markers, including the chain of includes).
- `src/rmp/` (feature `rmp`): the rata messaging
  protocol, a draft. `msg.rs` (envelope parsing, writers, error codes),
  `ws.rs` (sans-I/O WebSocket handshake and frames; no fragments, no
  extensions), `auth.rs` (secrets, nonce, HMAC proof, base64), `id.rs`
  (generated ids: `prefix`, `counter`, `partition`; the prefix source is
  replaceable, so nothing may read meaning from it), `server.rs` (one mio
  network thread, sleep or busy-poll, TLS sniffed per connection, handlers
  must be Send + Sync, slow ones on a worker pool, deferred ones answered
  later from any thread through a `Deferred`; slow and deferred requests
  count toward `max_inflight` per connection until answered (a
  `Deferred` until replied or dropped), more get `busy`), `client.rs`
  (blocking), `shared.rs` (`SharedClient`: many threads at once; one
  I/O thread with a mio `Poll` and a non-blocking socket (the connect
  and upgrade are `Client`'s, blocking, then the socket is handed over),
  woken by a mio `Waker` when callers queue; it owns the rustls state
  (no lock), routes replies by id to waiting requests or `request_then`
  functions (run on it), and sends an unbounded outbox of masked frames
  in order, so `request`/`send` only queue and never block the caller;
  no progress writing for `request_timeout` ends the connection with
  `timeout`; a write error ends it like a read error; `close()` queues
  the close frame, and the thread flushes, shuts the write side, and
  reads until the server's EOF, all by a deadline `CLOSE_FLUSH` (2 s)
  later; `close()` joins it, except from the thread itself. Never block
  in a socket call there: on Windows a shutdown wakes no blocked
  `send`/`recv`. Python's `AsyncClient` and the Node and Java clients
  are built on it),
  `pki.rs` (this install's CA and server cert with rcgen; JSON records
  `ca.json`/`host.json` beside them instead of parsing X.509; the CA is
  rebuilt from its saved name and key to sign; never replaced
  automatically), `keys.rs` (`rata install` merges `<package>/private` and
  `public` into `work/private` and `work/public` by staging and rename;
  reserved names; owner-only checks), `setup.rs` (config to
  `ServerOptions`/`ClientOptions`, trust, secrets, listen addresses:
  `localhost` = both loopbacks, loopback always added), `sock.rs` (socket2
  TCP settings; `listen` binds with `SO_EXCLUSIVEADDRUSE` on Windows and
  `SO_REUSEADDR` elsewhere; `NoSigpipe`: every TLS write goes through it,
  because rustls writes vectored and `writev` raises SIGPIPE, which kills a
  C program using librata), `owner.rs` (owner-only folders and files: mode
  bits on Unix, access lists on Windows), `status.rs` (the `status` topic
  convention: `ServiceStatus`, `parse`, `ask`; `Topics::add_status` and
  `Client::status` use it, as do the monitor's poller and `rata status -v`),
  `signal.rs` (`catch_stop`, `wait_for_stop`: what `rata stop` sends, for
  services; sigaction and a self-pipe on Unix, a console handler on
  Windows), `sched.rs` (`cpu`, `realtime`,
  `lock_memory`; Linux only, an error elsewhere; the network thread applies
  them before `start` returns). `src/cli/tls.rs`: `rata cert` and `rata secret`.
  `conformance.rs` (plays `dev/conformance/cases/*.json`, embedded with
  `include_str!`, against any server over TCP; the conformance topics and
  settings; `cargo test` runs every case against the Rust server; the
  format is in `dev/conformance/README.md`). `src/bin/rmp.rs`: the `rmp`
  command (`rmp test`, `rmp conformance`, `rmp conformance-server`). `testsvc --rmp NAME`
  serves RMP from the config for the end-to-end tests.
  Protocol reference: `docs/reference/rmp-protocol.md` (its HMAC test vector is tested in
  `auth.rs`); design: `docs/design/rmp.md`; end-to-end tests:
  `src/rmp/tests.rs`. `bench/rmp/` is a standalone benchmark prototype,
  run on Linux by `.github/workflows/bench.yml`.
- `dev/c/` (rata-dev for C and C++; its own crate and workspace,
  `rata-dev-c`, not published; was `rmp/c`): `librata` (staticlib,
  cdylib; the lib is named `rata`, so the rata crate is the dependency
  `rata_rs`), the C interface over the whole crate: `src/install.rs`
  (`rata_install`, services, remotes, `rata_status_*`, `rata_start`/`stop`/
  `restart` with the rata lock and `rata_report`), `src/jobs.rs`
  (`rata_mon_document`/`_level`, `rata_job_document`/`_start`/`_stop`),
  `src/rex.rs` (`rata_rex_*`), `src/datetime.rs`, `src/rmp.rs` (RMP keeps
  its `rmp_` names; `rmp_error` is a typedef of `rata_error`), `src/lib.rs`
  (`rata_error` with code, message, source, line, column; `guard`;
  `rata_version`, `rata_abi_version`, `rata_string_free`). On Windows,
  stops register `rata-cron.exe` or `rata.exe` (next to the program or on
  `PATH`) as the CTRL_BREAK helper. `include/rata.h` is generated by
  cbindgen (a test dependency only; MPL) and `tests/header.rs` fails if it
  is stale (`RATA_WRITE_HEADER=1 cargo test --test header`);
  `include/rata.hpp` is a hand-written C++17 wrapper (`rata::Install`,
  `rata::rex::Env`, `rata::datetime`, `rata::Error`, and `rata::rmp`,
  whose `Error` is `rata::Error`). `tests/api.rs` calls every `rata_*`
  function from Rust against scratch installs (`tests/common/scratch.rs`:
  `work/cfg` written directly, testsvc services, a `rata-cron` copy next
  to the test program for jobs); `tests/programs.rs` (Unix) compiles C/C++
  programs with `-Werror`: a C conformance server checked by
  `rata::rmp::conformance`, a C client, and a C++ server and client. No
  panic may cross into C (every extern function goes through `guard`).
  CI job `c-bindings`. `src/abi.rs` holds `RATA_ABI_VERSION`, which
  `build.rs` also reads to name the shared library (SONAME
  `librata.so.N`, install name `@rpath/librata.N.dylib`), so a build in
  `target/` lacks the versioned file names: build programs against a
  prefix from `package.sh`. `package.sh PREFIX` builds the release
  archive's install-prefix tree (`include`, `lib` with `pkgconfig/` and
  `cmake/rata/`, `bin/` for the Windows DLL, `share/doc/rata-dev`; Windows
  import library `rata.lib`, static `rata_static.lib`; musl targets with
  `-C target-feature=-crt-static`, or Rust makes no cdylib) from the
  templates `rata.pc.in`, `rata_static.pc.in` (the static archive by path,
  since `-lrata` picks the shared library), and `cmake/`;
  `dev-publish.yml` and `tests/package.rs` both use it, so the tests check
  what ships (`RMP_REQUIRE_TOOLS=1` fails instead of skipping without
  pkg-config or cmake). `homebrew-formula.sh` writes the tap's `rata-dev`
  formula from the archives; CI installs it with brew from a local tap.
- `dev/python/` (its own crate and workspace, `rata-dev-python`, not on
  crates.io; `rata-dev` on PyPI, imported as `rata`, Python 3.10+): rata-dev
  for Python, a PyO3 extension (abi3-py310: one wheel per platform) built
  by maturin (`pyproject.toml`: `module-name = "rata._rata"`,
  `python-source = "python"`; `build.rs` adds the extension link args so
  plain `cargo build`/`clippy` link). `src/*.rs` (the native module, like
  `dev/c/src`: `install.rs` with the monitor and job documents and jobs,
  `rex.rs`, `datetime.rs`, `rmp.rs`; values cross as tuples, documents and
  content as JSON text; every wait releases the GIL; handlers and
  callbacks run on rata's threads with `Python::try_attach`; `Drop` of a
  server or shared client detaches before joining threads) and
  `python/rata/` (the API: `__init__.py`, `_install.py` (`Install`,
  `ServiceState`, `Report`), `rex.py`, `datetime.py`, `rmp.py` (the old
  `rata_rmp` API: dataclasses, `Checks`, handler dispatch, `AsyncClient`
  on the native `SharedClient` completing futures with
  `call_soon_threadsafe`; an `atexit` hook stops servers and closes async
  clients), `_errors.py` (`Error`, `RmpError`; the native module imports
  it to raise them), `_rata.pyi` stubs, `py.typed`). Tests (`unittest`,
  `dev/python/tests`; `scratch.py` makes scratch installs with testsvc)
  need the module built in place (`maturin develop` in dev/python, in a
  venv, or `pip install -e dev/python`) and the `rata`, `rmp`,
  `rata-cron`, `rata-monitor`, and `testsvc` binaries (`*_BIN`, or
  `target/debug`); with mypy installed, a test runs `mypy --strict` over
  the package and the examples. In `dev/python`: `cargo fmt --check` and
  `cargo clippy --all-targets -- -D warnings`. `work/cfg/rmp.json`
  (`rmp::setup::compile`, written by `rata install`) is for programs
  that use no rata library; it holds no secret (every rata library reads
  the configuration through the crate).
- `dev/js/` (its own crate and workspace, `rata-dev-js`, not on
  crates.io; `rata-dev` on npm, Node 22+, ESM; was `rmp/js`): rata-dev for
  Node, a napi-rs addon (`src/*.rs`, like `dev/python/src`: `install.rs`,
  `rex.rs`, `datetime.rs`, `rmp.rs`; documents and lists cross as JSON
  text; everything that waits is an `AsyncTask` on Node's thread pool
  (`blocking` in `lib.rs`); errors are a JS `Error` whose message is
  `\u0001rata-error:` + JSON, which `lib/native.js` turns into
  `RataError`/`RmpError`; a function must return `napi::Result<T>` by
  that name, or napi-derive returns the error instead of throwing). RMP:
  the client is a `SharedClient` whose replies reach JS through one
  threadsafe function per client (`ClientEvent`); the server's topics are
  `Topics::add_deferred` (the network thread hands each request to JS
  through a threadsafe function, JS answers with `respond(token, …)`;
  the Rust server counts each toward `maxInflight` until answered, so JS
  counts nothing); threadsafe functions are let go on `close()`/`stop()` so Node can
  exit. `lib/` is the package: `index.js` (Node), `native.js` (loads
  `native/rata.<key>.node`, or `RATA_DEV_NATIVE`), `platform.js` (the 8
  keys and their Rust targets; musl detected from `process.report`),
  `install.js`, `rex.js`, `datetime.js`, `rmp.js`, `messages.js` (shared
  with the browser: errors, `Reply`, ids, `ServiceStatus`), `browser.js`
  (plain JS: WebSocket and WebCrypto), hand-written `.d.ts` files
  type-checked by `tests/types.ts`. `scripts/build.mjs` (`npm run build`,
  release; `build:debug`) runs cargo (`--target`, `--locked`; musl with
  `-C target-feature=-crt-static`) and copies the library to `native/`;
  `scripts/smoke.mjs` is the publish workflow's check. Tests (`npm test`,
  `node:test`): `rmp.test.js`, `install.test.js` (scratch installs from
  `tests/scratch.js`), `examples.test.js`; they need the addon built in
  place and the `rata`, `rmp`, `rata-cron`, `rata-monitor`, and
  `testsvc` binaries (`*_BIN`, or `target/debug`). In `dev/js`: `cargo
  fmt --check` and `cargo clippy --all-targets -- -D warnings`. The local
  Node may be older than 22: use a Node 22 for the tests.
- `dev/java/` (`rata-dev` on Maven Central, `io.github.markuskimius`,
  Java 17+, no dependencies; was `rmp/java`, `rata-rmp`): rata-dev for
  Java, a JNI library written in Rust (`native/`, its own crate and
  workspace `rata-dev-java`, the `jni` crate 0.22; `src/*.rs` like
  `dev/js/src`: `install.rs`, `rex.rs`, `datetime.rs`, `rmp.rs`, and
  `handles.rs`, the registry: Java holds a `long` id, every call works on
  its own `Arc`, so a release (from `close()` or a `Cleaner`) never frees
  memory in use; values cross as strings, documents and content as JSON;
  every function goes through `run` (`with_env` plus the `Throw` error
  policy: a `Fail` is thrown as `RataException`/`RmpException` with
  code, message, source, line, column; a panic as `internal`). No rata
  thread calls into the JVM: a server's topics are `add_deferred`, and
  the network thread queues each request for the Java dispatch thread
  (`serverNext`, a blocking native call), which runs `topic` handlers in
  order and `slowTopic` ones on a pool (the Rust server counts each
  request toward `maxInflight` until answered, which bounds both
  queues), and answers with `serverRespond`; the
  client is a `SharedClient` (blocking `request` on the caller's thread;
  `requestAsync` replies queue for the client's event thread,
  `clientNextEvent`). Java sources in `src/main/java`: module
  `io.github.markuskimius.rata` exporting `rata` (`Install`, records
  `Service`, `Remote`, `ServiceState`, `ReportEntry`, `Report`,
  `RataTime`, `RataException`, `Json`, `Rata.VERSION`, kept by
  `scripts/set-version.sh`), `rata.rex` (`Env`), and `rata.rmp` (the old
  `rata-rmp` API; `rmp.Json` is a subclass of `rata.Json`, so old code
  compiles; `RmpException` extends `RataException`); `rata.internal`
  (not exported): `Native` (the `native` methods; checks the library's
  version), `NativeLoader` (the jar's
  `io/github/markuskimius/rata/native/<rust target>/<lib>`, musl
  detected from `/proc/self/maps`; Unix: a private temp copy deleted once
  loaded; Windows: `%LOCALAPPDATA%\rata-dev\native\<version>-<sha>`,
  whose other `<version>-<sha>` folders `removeOldCopies` deletes after a
  load, best effort;
  `-Drata.dev.native` or `RATA_DEV_NATIVE` loads another file), and
  `Handle` (ids with a `Cleaner`). Tests: `dev/java/test.sh` (builds
  `native/` with cargo, `CARGO_FLAGS`; then plain javac and java, no
  JUnit; `JAVA_TEST_OPTS` for the JVMs): `RmpTest` (conformance through a
  Java server with Java handlers, clients against `rmp
  conformance-server`, handlers, TLS and by name), `InstallTest`
  (scratch installs from `Scratch.java`: testsvc services, a monitor
  copy, jobs; REX, `RataTime`, errors from Rust), the module check
  (`src/test/module/rata.consumer`, from a jar holding the native
  library, so the loader is tested), `PricesTest`, and `ExamplesTest`;
  `TestKit.java` has the helpers, `Smoke.java` is the publish workflow's
  check. In `dev/java/native`: `cargo fmt --check` and `cargo clippy
  --all-targets -- -D warnings`. `pom.xml` is for packaging (resources
  from `natives/`; `-P release` requires all eight libraries, signs, and
  publishes); Maven doesn't compile the tests.
- The rata book, `docs/`: `README.md` (cover and generated contents),
  `preface.md`; five Parts, each opened by a `README.md`: I Rata Basics
  (`basics/`, with groups `intro/`, `services/`, `monitoring/`, `jobs/`,
  `archive/`, each opened by its folder's `README.md`), II REX (`rex/`),
  III RMP concepts, no code (`rmp/`), IV Developing with Rata (`develop/`:
  the group Programming with RMP in `develop/rmp/`, then a group per
  language: `develop/<lang>/rmp.md` ("RMP in X", all with the same
  `##` sections, `SECTIONS`), and for Rust also `develop/rust/crate.md`
  and `embedding-rex.md`), V References (`reference/`: commands, every
  config file's settings, files, environment, exit codes, REX functions
  and errors, the RMP protocol and errors); appendices `upgrading.md`,
  `design/*.md`, `contributing.md`, `glossary.md`, `term-index.md` (not
  `index.md`, which GitHub Pages would serve as the folder's page). Part
  III is for operators; anything a programmer needs goes in Part IV. Guide
  chapters explain and link to Part V for complete tables; don't repeat a
  settings table in a guide chapter. `BOOK` in `tests/docs.rs` is the
  outline (parts, groups, pages): chapter numbers (through the whole
  book), part labels, the `<!-- nav -->` blocks, the contents, the
  `<!-- part-contents -->` lists of part and group openers, and the
  `<!-- in-code -->` lines of the chapters in `IN_CODE` (each Part IV RMP
  chapter and its language section) are generated from it
  (`RATA_WRITE_DOCS=1 cargo test --test docs`); every link and anchor must
  resolve; the glossary and index stay sorted, and
  every glossary term is in the index. `docs/rmp.md` and `docs/rex.md` are
  stubs for old links (`STUBS`). `tests/reference.rs` ties Part V to the
  code: every command and option in the help must be in
  `reference/commands.md` (and nothing more); each `*-toml.md` must list
  exactly the keys its parser accepts (read from the parser's "expected one
  of" error), with example values the parser takes; CSV columns, job state
  fields, metrics, and notifier variables must be documented; every
  ```` ```toml ```` block in docs/ must parse, unless marked
  `<!-- toml: fragment -->` (templates, snippets), and blocks marked
  `<!-- toml: service -->` (`monitor`, `cron`, `archive`) must pass that
  parser. User-facing changes go into the book, not only the README, which
  keeps just an overview, install, a quick start, and links.
  RMP: every code block in a language chapter is a region (`[doc: NAME]` … `[/doc]` comments) of a program under
  `dev/examples/<lang>/`, marked `<!-- example: PATH#NAME -->`; every
  region must be shown. `tests/docs.rs` checks blocks, sections, links,
  and anchors; `RATA_WRITE_DOCS=1 cargo test --test docs` rewrites the
  blocks. The
  examples build the PRICES service; each language's tests run them: its
  own tests, the quick start, and PRICES started by `rata start` in a
  scratch install with the clients run against it. Rust: cargo examples
  (`prices.rs` is a shared module) and `tests/rmp_examples.rs` (stop
  signals via `rmp::signal`); C/C++: `dev/c/tests/examples.rs`
  (Unix; `json_lite.h` is the examples' own minimal JSON; it also runs the
  library chapters' `services`, `jobs`, and `rex` and the test programs
  `tests/c/library.c` and `tests/cpp/library.cpp` in a scratch install
  with a monitor copy and jobs); Python:
  `dev/python/tests/test_examples.py` (also the library chapters'
  `services.py`, `jobs.py`, and `rex.py` in a scratch install with a
  monitor copy and jobs); JS: `dev/js/tests/examples.test.js`
  (`.mjs` files; links `node_modules/rata-dev` to `dev/js`; also the
  library chapters' examples in a scratch install); Java:
  `ExamplesTest.java` via `dev/java/test.sh` (PRICES from one jar with
  the native library in it; `-Xrs` on Windows, since a JVM ignores
  CTRL_BREAK; also the library chapters' `Services`, `Jobs`, and `Rex` in
  a scratch install with a monitor copy and jobs). Package READMEs keep only a quick start, which
  their tests run. Change an example, then rewrite the blocks, never the
  reverse. Scratch installs have a read-only `work/cfg`: make the tree
  writable before deleting it.
- Every RMP server, after its close frame, reads and discards input until
  the client closes (at most 2 s): closing a socket with unread input
  resets the connection, and on Windows the client then loses the close.
- `src/cluster/` (on the `cluster` branch until 0.13.0; design:
  `docs/design/cluster.md`): `config.rs` (`cluster.toml`; `this_node`
  names the install's `[[node]]`), `state.rs` (`Role`, the 13 `State`s,
  `NodeState`, the state document), `machine.rs` (feature `cluster`: the
  node's state machine as pure code, events in and actions out) and its
  simulation tests in `sim.rs` (random partitions, crashes, lost
  messages; the safety check is that no two nodes ever run as primary).
  `map.rs` (`work/cfg/cluster.json`: every node's host, ports, and
  services, written by `rata install`), `topics.rs` (`PEER_TOPICS`,
  `CONTROL_TOPICS`, `READ_TOPICS`; `tests/reference.rs` checks Part V's
  monitor-topics and cluster-messages pages list them), `runtime.rs` (the
  machine in the monitor: the cluster port, a worker thread per peer,
  services started with `service::start_in_role` under the rata lock,
  `node_wait`/`node_ack`, `on_state` hooks, `work/cluster/state.json`,
  `node_YYYYMMDD.csv`), `follow.rs` (a server's `rmp::node::NodeView` fed
  by `node_wait` on the local monitor; `setup::follow_node`), and
  `node.rs` (`rata::cluster::node`, a program's API, which every
  binding wraps and the CLI's `rata node`/`failover`/`promote` use;
  errors `Error::Cluster`). A document's `seq` starts at 1, so
  `node_wait` with `after` 0 means "now". `src/rmp/node.rs`: `Rmp-Node`,
  `Rmp-Node-Want`, 421 refusals, `NodeView`; a following `SharedClient`
  (`reconnect_timeout`) swaps in a new connection (a new `Inner` and I/O
  thread) when one ends. `tests/cluster.rs` runs real clusters on
  localhost (random base ports, `cert = false`), including the `node`
  example. Every dev/ binding enables rata's `cluster` feature; dev/c has
  `src/node.rs` (`rata_node_*`).
- `src/glob.rs` (feature `archive` or `rex`): extended globs (`[a-z]`,
  `{a,b}`, `\` escapes), used by `archive.toml` and rex's `glob()`; the
  monitor keeps its simpler matcher because Windows mount points contain
  `\`. `archive::glob` re-exports it.
- `src/process/`: `mod.rs` holds the cross-platform scan (sysinfo);
  `unix.rs` handles setsid and signals; `windows.rs` handles the new
  process group, the CTRL_BREAK helper (`rata __ctrl-break`, hidden) and
  TerminateProcess.
- `src/service.rs`: start, stop, restart, status and check logic, with
  typed reports; `status_json` (feature `rmp`) is `rata status --json`'s
  document. `src/error.rs`: `Error::code()` (stable short codes, which the
  C library reports) and `line_column()`. `config.rs` `select_for` applies `explicit_start` /
  `explicit_stop` / `--all`; names on the command line match case-insensitively
  when unique.
- `src/monitor/` (feature `monitor`): `collect.rs` (sysinfo sampling),
  `store.rs` (daily CSV files: append-only, header changes start `.1.csv`,
  tail reads), `sample.rs` (row types and columns, including `CheckRow` and
  `AlertRow`), `csv.rs`, `config.rs` (`monitor.toml`, durations
  `s`/`m`/`h`/`d`), `check.rs` (`[[check]]` parsing and `Evaluator`, which
  gives items levels per sample; starts clean every run, `unknown` items
  are not reported), `notify.rs` (`[[notify]]`, `Tracker` for `on` and
  `notify_grace`, subjects, the queued `Dispatcher`, `[heartbeat]`),
  `format.rs` (sizes and durations), `signal.rs` (graceful stop), `jobs.rs`
  (job state files `work/cron/state/<JOB>.json` and the job levels; here,
  not in `cron`, so the monitor never needs the cron code or `cron.toml`),
  `mod.rs` (the run loop), `view.rs` (what `rata mon` shows and its JSON,
  shared by `cli/mon.rs` and the monitor; public `monitor::status_json`
  for library users),
  `serve.rs` (feature `rmp`: the `status` topic, rebuilt after each sample
  and re-serialized once a second; the monitor marks itself running, since a
  process scan doesn't list its own process; a taken port stops the monitor),
  `poll.rs` (feature `rmp`: the `service.status` check; asks each local
  service with a port for `status` on threads while the sample is taken;
  caches client options, since building TLS loads the OS trust store
  (~120 ms); RATA_CRON is not in the built-in check).
  `format::summary` makes the `summary` line of every `status` document.
  Design notes: `docs/design/alerts.md`.
- `src/bin/rata-monitor.rs`: the `RATA_MONITOR` service's binary.
- `src/cron/` (feature `cron`): `schedule.rs` (five-field cron, `@` names,
  `next_after`, and `due_minutes`: no catch-up, DST rules), `config.rs`
  (`cron.toml`), `launch.rs` (starts runners through the hidden `__launch`
  so they are never RATA_CRON's descendants; "ready" files report back;
  Windows versioned runner copies), `runner.rs` (hidden `__run`: per-job
  lock `work/run/cron/<JOB>.lock`, log, state, timeout, the `<JOB>.stop`
  request file, exit codes), `runs.rs` (`run_YYYYMMDD.csv`), `control.rs`
  (`start`, `wait`, `stop`: `rata job start [-w]` and `rata job stop`),
  `mod.rs` (the minute loop, `@reboot`, `@shutdown`),
  `view.rs` (`rata job --json`, shared with `serve.rs`; public
  `cron::status_json`). `launch::runner_exe` finds `rata-cron` as this
  program, next to it, or on `PATH` (for library users),
  `serve.rs` (feature `rmp`: the `status` topic, rebuilt once a second from
  the state files and the loaded `cron.toml`; a taken port stops it).
  Hidden `RATA_CRON_TEST_TICK=<secs>` makes every tick a "minute" for
  tests. Design notes: `docs/design/cron.md`.
- `src/bin/rata-cron.rs`: the `RATA_CRON` service's binary (also `__run`,
  `__launch`, and `__ctrl-break`).
- `src/archive/` (feature `archive`): `config.rs` (`archive.toml`: rules,
  calendar ages `h`/`d`/`w`/`mo`/`y`, `move_to` templates), `mod.rs` (`decide` is the pure per-file
  decision; `run` scans, then compresses, moves, or deletes). Every action
  is on files in a rule's `path`; nothing under `move_to` is ever touched
  after a move, so `move_after` and `delete_after` are mutually exclusive.
- `src/cli/mon.rs`: `rata mon` (status line from the `check` CSV, text,
  `--json`, `--watch`, `--test-notify`, the JOBS table).
- `src/cli/job.rs`: `rata job` (status, start `-w`, stop, restart, log).
- `src/lock.rs`: `work/run/rata.lock` (`File::try_lock`).
  `RATA_LOCK_TIMEOUT` sets the wait. `rata archive` takes `archive.lock`
  without waiting.
- `src/cli/`: clap definitions with custom help templates; `output.rs`
  does all printing.
- `examples/rmp-fuzz.rs`: a fuzzer on stable Rust (`parsers`: mutated
  input into the WebSocket, upgrade, message, and secret parsers;
  `server HOST:PORT`: attacks a running RMP server of any language, then
  checks a new client still gets an answer; `hostile`: a server that
  answers wrongly, for clients, with `--drive` for the Rust client and
  drivers for Python, Node, and Java in `dev/fuzz/`). CI's `fuzz` job runs
  each briefly; findings are saved under `fuzz-failures/`.
- `examples/testsvc.rs`: a fake service for the end-to-end tests (not a
  usage example).
- `tests/cli.rs`: end-to-end tests through the real binaries. Monitor tests
  copy `rata-monitor` into each test's `$RATA/bin` so parallel tests do not
  match each other's monitor (or a real one: never run `rata stop` on a
  scratch install whose monitor is the bare `rata-monitor`).
  Cron tests copy `rata-cron` the same way and set `RATA_CRON_TEST_TICK`.
  `testsvc --sink <file>` is a notifier that records stdin and
  `RATA_ALERT_*`; `cargo test --test cli` alone does not rebuild it, so run
  `cargo build --examples` first. `tests/config.rs`
  covers config parsing.

## Rules

- `.cargo/config.toml` sets `MACOSX_DEPLOYMENT_TARGET = "11.0"` for every
  build here (rata, `dev/c`, the release workflows): without it, the C code
  of aws-lc targets the build machine's macOS. Changing it needs a clean
  rebuild of `aws-lc-sys` to take effect locally.
- Minimum Rust is 1.89, because of `File::try_lock` (and sysinfo 0.38 needs
  1.88). Do not bump sysinfo past 0.38 without raising the minimum.
- Features: `cli` (the default) implies `service`, `monitor`, `archive`,
  `cron`, `rex`, `rmp`, and `cluster`; `cluster` implies `monitor` and
  `rmp`; `archive` and `cron` imply `monitor` (`archive` adds
  flate2); `monitor` implies `service`; `rex` adds regex and sysinfo; the
  bare library has no process code. CI checks the
  `--no-default-features`, `--features service`, `--features monitor`,
  `--features archive`, `--features cron`, `--features rex`,
  `--features rmp`, and `--features cluster` builds. `rmp` adds mio,
  rustls on aws-lc-rs (CMake and a C compiler to build). serde_json is
  always a dependency.
- Config: users edit `*/cfg` sources; `work/cfg` is rendered and
  read-only. `Config.services` holds only services rata runs; remote ones
  (no `start`) are in `Config.remotes`, so process code never sees them.
  `work/private` and `work/public` are built only by `rata install` (and
  `rata cert new`); nothing reads packages' folders at run time. Tests that write `work/cfg` directly still work (rata reads
  it as before), but `rata install` refuses files without the footer.
- Jobs: RATA_CRON never runs a job itself; every run (scheduled or `rata
  job start`) goes through a runner. Stopping RATA_CRON never stops a job.
  A skipped timed run is an error (`job.skipped`); a skipped `@reboot` or
  `@shutdown` run is only recorded. A run stopped by `rata job stop` counts
  as failed. Every ended run records an exit code (128 + n for a signal,
  127 if it could not start) except `lost` ones.
- Long-running services that ship with rata get their own binary (like
  `rata-monitor`), never a subcommand of `rata`. On Windows, `rata start`
  runs a bare-named program installed next to `rata.exe` from a copy in
  `$RATA\work\run\bin` (`bundled_copy` in `process/windows.rs`), so a
  running service never blocks an upgrade.
- Conventions: service names are ALL CAPS; suite services start with
  `RATA_`. Neither is enforced or special-cased in code.
- The monitor never deletes files (retention is `rata archive`).
  Only today's files are written.
- Exit codes (Nagios convention): 0 ok, 1 warn (`mon`), 2 error (`mon`:
  a check at error or out-of-date data; `status`: a service not running),
  3 action failed (a service failed to start or stop, archive or notifier
  failure, config, environment, or usage error, archive lock held).
- Levels are only `ok`, `warn`, `error`. Notifier and heartbeat commands
  run without a shell, never block sampling, and log to the monitor's log.
- A service's RMP `status` topic (a rata convention, not a built-in
  topic) returns an object with `level` and `summary`; rata's own services
  serve the same document as their `--json` command. Every RMP library has
  a helper for it, named `ServiceStatus` (C `rmp_service_status`; never
  `Status`, which is a reply's status), plus server registration and a
  client `status()`; `invalid_status` is its library-only error code.
  `rmp conformance-server`'s open port answers `status`
  (`client_test_status`) so each library's client can test against it.
- Windows: services must not inherit rata's std handles
  (`disinherit_std_handles`), or anything reading rata's output hangs.
  `TerminateProcess` gives "access denied" on a process that is already
  exiting; treat that as stopped.
- The local toolchain is Homebrew Rust with no rustup, so Linux and
  Windows code is checked only in CI (`.github/workflows/ci.yml`, 6
  runners). Verify the windows-sys symbols against the registry source
  before pushing.
- CI: only `test (macos-arm64)` runs on Apple Silicon (`macos-latest`),
  whose runners are scarce (long waits, "not acquired by Runner"); other
  macOS jobs (clippy, Libraries) use `macos-15-intel`. Re-run a cancelled
  job with `gh run rerun <id> --failed`.
- Before committing, run: `cargo fmt`,
  `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test`.

## Releasing

rata and rata-dev (the libraries for C, C++, Python, JavaScript, and Java)
are one release train: one version, one tag `vX.Y.Z` (since 0.11.0; up to
0.0.6 the libraries had their own `rmp-vX.Y.Z` tags and versions).

1. Run `scripts/set-version.sh X.Y.Z` (semver; pre-1.0, a breaking API
   change bumps the minor version). It sets rata's `Cargo.toml` and
   `Cargo.lock`, every dev/ package (`dev/c` with `rata.h`'s version
   macros, `dev/python`'s pyproject and crate, `dev/js`'s package.json
   and crate, `dev/java`'s pom, `Rata.VERSION`, and JNI crate, and their
   locks), and the version strings in the book and the Java README (the
   Rust dependency lines, rata's output, the library chapters' pins and
   commands); a second run changes nothing, and `tests/docs.rs`
   (`rata_dev_and_the_book_have_ratas_version`) fails if any of them
   differs from `Cargo.toml`'s. Move the `CHANGELOG.md`
   "Unreleased" entries under the new version and update the compare
   links at the bottom.
2. Commit and push to `main`, then wait for CI to pass. Optionally run
   `gh workflow run dev-publish.yml --ref main` to build every rata-dev
   package without publishing.
3. Run `git tag -a vX.Y.Z -m "rata X.Y.Z" && git push origin vX.Y.Z`.
   This starts two workflows:
   - `release.yml` (rata; generated by dist): builds the 6 targets and the
     shell and PowerShell installers, then creates the GitHub Release
     (which becomes "Latest"); pushes `Formula/rata.rb` to
     `markuskimius/homebrew-tap`, using the `HOMEBREW_TAP_TOKEN` secret (a
     fine-grained token with write access to the tap's contents; if it
     expires, this job fails); runs `cargo publish` via
     `publish-crates.yml`, using crates.io trusted publishing with no
     stored token. The crates.io config names workflow `release.yml` (the
     caller, from the OIDC `workflow_ref` claim) and environment
     `release`, which GitHub restricts to `v*` tags. Do not publish from a
     laptop.
   - `dev-publish.yml` (rata-dev, "Publish rata-dev"; tags
     `v[0-9]+.[0-9]+.[0-9]+`): checks the tag equals rata's and every
     dev/ package's version, builds every package for 8 targets, and
     publishes each as soon as it is built. `c-release` waits (up to 90
     minutes) for `release.yml` to create the release, since dist's
     `gh release create` fails if it exists, then uploads the
     `rata-dev-X.Y.Z-TARGET` archives, `rata-dev-X.Y.Z-SHA256SUMS` (dist's
     own checksums are `sha256.sum` and `*.sha256`), and attestations,
     with `--clobber`, never changing which release is "Latest";
     `homebrew` waits for the tap's `rata.rb` to reach X.Y.Z (so it never
     breaks dist's push), then pushes `Formula/rata-dev.rb` (URLs
     `releases/download/vX.Y.Z/...`, from `dev/c/homebrew-formula.sh`);
     `pypi`, `npm`, and `maven` publish in the environments of those
     names, which allow only `v*` tags, and skip a version already
     published, so a failed run can be re-run. One-time registry setup,
     and retiring the old `rata-rmp` packages: `dev/PUBLISHING.md`.
4. Install locally with `brew upgrade rata` or `cargo install rata`.
5. Run `scripts/check-install.sh`: every install path in README.md and
   the book must work (GitHub's latest release is the new one, both
   installer links and the archives download, Homebrew and crates.io have
   the new version; from 0.11.0, rata-dev too: the 8 archives and the
   checksums on the release, the `rata-dev` formula, the PyPI wheels and
   sdist, npm, and Maven Central). It checks rata-dev only for 0.11.0 and
   later (`--no-dev` skips it). Run it also after changing an install
   section or a release workflow. It checks downloads only: ask the user
   to try an installer on a platform you can't run.

The rata-dev packages: the C library's archives are an install prefix
(`package.sh`), 8 targets (the musl ones built in Alpine with `docker
run`, then the quick start built and run against the archive). Python's
`rata-dev` is 8 abi3 wheels from `PyO3/maturin-action` (manylinux 2.28
and musllinux 1.2 on x86-64 and ARM64, macOS both, Windows both), each
imported where the runner can run it (musl in an Alpine container), and
an sdist that is built and imported once; the `pypi` job publishes them
by trusted publishing. Node's `rata-dev` is one npm package with the
addon for the same 8 targets (`js-native` builds each with
`scripts/build.mjs` and runs `scripts/smoke.mjs` on it, musl in Alpine;
`js-build` packs them together, checks all 8 are in, prints the sizes,
and tries the tarball); the `npm` job publishes it with provenance by
trusted publishing, which can't create a package, so its first version
is published by hand (`dev/PUBLISHING.md`). Java's `rata-dev` is one jar
with the JNI library for the same 8 targets (`java-native` builds each
with cargo, musl in Alpine with `openjdk17-jdk`, and runs `Smoke.java`
with the library laid out as the jar has it, so the loader picks it;
`java-build` runs `mvn package` with all 8 in `natives/`, checks they
are in the jar, prints its size, and tries it as a module); the `maven`
job publishes with `mvn -P release deploy` (stored credentials). Unless
a program sets its own name, `info` reports `rata-dev X.Y.Z (c)`,
`(python)`, `(node)`, and `(java)` from rata-dev, and `rata X.Y.Z` from
Rust's.

`release.yml` is generated by `dist` from `dist-workspace.toml`. Run
`scripts/dist-generate.sh`, never plain `dist generate` and never hand
edits. The script patches two bugs in dist 0.34's custom-job output (a
`$/` path, and a missing `contents: read`). Because of that,
`allow-dirty = ["ci"]` is set. When upgrading dist, check whether the
patches are still needed.
