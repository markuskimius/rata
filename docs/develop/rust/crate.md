# 40. The rata crate

<!-- nav -->
[← 39. Getting started with Rust](getting-started.md) · [Contents](../../README.md) · [41. The node in a cluster →](cluster.md)
<!-- /nav -->

## Adding it

The default build is the command-line tool, which needs a C compiler to
build its TLS library. A library user picks only the features it needs:

```toml
[dependencies]
rata = { version = "0.12", default-features = false, features = ["service"] }
```

The API may change between minor versions before 1.0, so pin the minor
version, as above. The minimum Rust version is 1.89.

## Features

| Feature | Provides |
|---|---|
| *(none)* | `env`, `config`, `cmdline`, `logfile`, `datetime`, `init`: paths, config parsing, command matching, the rata datetime format |
| `service` | `process`, `service`, `lock`: finding, starting, and stopping processes |
| `monitor` | `monitor` and the `rata-monitor` binary: sampling, the CSV files, `monitor.toml` (implies `service`) |
| `archive` | `archive`: `archive.toml` and compressing, moving, and deleting old files (implies `monitor`) |
| `cron` | `cron` and the `rata-cron` binary: `cron.toml`, schedules, runners, and the run CSV (implies `monitor`) |
| `rex` | `rex`: the rata expression language and its TOML templates; `install`: rendering config sources |
| `rmp` | `rmp`: the rata messaging protocol, server and client (a draft); needs a C compiler, and on some platforms CMake, to build aws-lc |
| `cli` *(default)* | The `rata` command-line interface (implies `service`, `monitor`, `archive`, `cron`, `rex`, and `rmp`) |

Without any feature, the library has no process code at all: it only
reads and validates an install. [docs.rs](https://docs.rs/rata) shows
which feature each item needs.

## What each module offers

- **`env`**: [`Rata`](https://docs.rs/rata/latest/rata/env/struct.Rata.html),
  a validated install root. `Rata::from_env()` reads `RATA` (it must be
  an absolute path to an existing directory); its methods give every
  path in the [layout](../../intro/install-layout.md#directory-layout), such
  as `cfg_dir()`, `log_dir()`, and `monitor_dir()`.
- **`config`**: `Config::load` parses `work/cfg/service.toml`, with the
  same checks and errors (line and column) as `rata check`.
  `Config.services` holds the services rata runs; remote ones are in
  `Config.remotes`. `select` picks services by name the way the command
  line does, and `select_for` also applies `explicit_start`,
  `explicit_stop`, and `--all`.
- **`cmdline`**: splitting a command line with each platform's rules,
  `${RATA}` replacement, and the exact matching described in [How rata
  finds a service's process](../../services/processes.md#how-rata-finds-a-services-process).
- **`logfile`** and **`datetime`**: log file names, and the [rata
  datetime format](../../intro/conventions.md#the-rata-datetime-format).
- **`init`**: what `rata init` does.
- **`service`** (feature `service`): `start`, `stop`, `restart`,
  `status`, and `check`, each returning typed reports, as the commands
  print them; `current_logs` lists the log files running services may
  still write. With `rmp` too, `status_json` is the document `rata
  status --json` prints, asking each running service with a port for its
  RMP `status` (`rmp::status::ask_all`). `act` is what `rata start`,
  `stop`, and `restart` do with a selection: under the lock, and without
  names in an install without a cluster, moving the standalone node's
  state (to PRIMARY, or STOPPED), which `start` holds services by.
  **`process`** scans processes
  and signals them, and **`lock`** is the lock that keeps two commands
  from changing services at once.
- **`monitor`** (feature `monitor`): `latest` reads the newest sample,
  and its modules read and write the [CSV
  files](../../monitoring/csv-files.md), parse `monitor.toml`, and evaluate
  health checks. `live_files` lists the files the monitor is still
  writing. `status_json` is the document `rata mon --json` prints, with
  the system's `level`.
- **`cron`** (feature `cron`): `cron.toml`, schedules (`next_after`),
  and the run files. `status_json` is the document `rata job --json`
  prints. `control::start` starts a job's run, as `rata job start` does,
  `control::wait` waits for its end (its exit code), and `control::stop`
  stops it; a program other than `rata` finds the runner, `rata-cron`,
  next to itself or on `PATH`.
- **`archive`** (feature `archive`): `archive.toml` and the decision for
  each file. `protected_files` lists the files that may still be written
  to (from `monitor::live_files` and `service::current_logs`), which
  archiving never touches.
- **`rex`** and **`install`** (feature `rex`): evaluating REX, rendering
  TOML templates (see [Embedding REX](embedding-rex.md)), and what `rata
  install` does.
- **`rmp`** (feature `rmp`): RMP servers and clients; see below.
- **`cluster`** (feature `cluster`): `cluster.toml`, the node's states,
  and `cluster::node`, a program's view of its node: its state, waiting
  for a change, acknowledging it, reporting a failure, the node's
  commands, and where a service runs ([The node in a
  cluster](cluster.md)).

## Errors

Every function that can fail returns a
[`rata::Error`](https://docs.rs/rata/latest/rata/error/enum.Error.html).
Its message is for people; `Error::code()` is a short code for programs,
such as `unknown_service`, `config_invalid`, or `lock_busy` (the same
codes the [C library](../c/install-and-services.md#opening-an-install)
reports), and `Error::line_column()` says where in a config file the
error is.

## An example

This program prints each service's state and the time of the monitor's
latest sample:

```rust,no_run
use rata::{Config, Rata};

fn main() -> rata::Result<()> {
    let rata = Rata::from_env()?;
    let config = Config::load(&rata)?;
    let services = config.select(&[])?;
    for s in rata::service::status(&rata, &services) {
        println!("{}: {}", s.name, s.state.as_str());
    }
    if let Some(sample) = rata::monitor::latest(&rata) {
        println!("latest sample: {}", sample.time);
    }
    Ok(())
}
```

```console
$ cargo run
RATA_MONITOR: running
RATA_CRON: running
WEB_API: running
WORKER: running
CACHE: stopped
latest sample: 2026-11-26 14:30:30.075409000 -0500 
```

It needs the `monitor` feature (which brings `service`).

## REX

With the `rex` feature, `rata::rex` evaluates REX expressions and renders
TOML templates, and a program can add functions of its own. [Embedding
REX](embedding-rex.md) shows how.

## RMP

With the `rmp` feature, `rata::rmp` has an RMP server and a blocking
client. `Client::connect_service` and `ServerOptions::for_service` take
their settings from `service.toml` by name, and `rmp::signal` catches
what `rata stop` sends. [The Rust chapter](rmp.md)
shows all of it, with examples that CI runs.

<!-- nav -->
[← 39. Getting started with Rust](getting-started.md) · [Contents](../../README.md) · [41. The node in a cluster →](cluster.md)
<!-- /nav -->
