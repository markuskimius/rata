# rata

Start, stop, and monitor long-running services.

`rata` is a command-line tool that manages the services listed in a TOML
config file, and a Rust library for programs that work with rata installs.
Its built-in monitor records host and per-service stats as CSV files you can
open in a spreadsheet, checks them against thresholds you set, and runs a
command (to send an email, for example) when something goes wrong. Its
built-in scheduler runs jobs on a cron schedule, logs each run, and
records its exit code and run time, and the monitor reports runs that
failed, ran too long, or were skipped. `rata archive` compresses, archives,
or deletes old logs and stats. It runs on Linux, macOS, and Windows, on
x86_64 and ARM64.

```console
$ rata start
WEB_API  started           pid 4121  log work/log/WEB_API_20261125_143207.0.log
WORKER   already running   pid 3010
CACHE    FAILED            exited within 500ms (code 1), see work/log/CACHE_20261125_143207.0.log

$ rata status
NAME          STATE    PID   DESCRIPTION
RATA_MONITOR  running  4100  rata Monitor
WEB_API       running  4121  Web API Server
WORKER        running  3010  Background Job Worker
CACHE         stopped  -     Cache Server

$ rata mon WEB_API WORKER
mbp.local  PRIMARY     since 09:30:02  this node · no cluster

System: WARN   (0 errors, 1 warning; showing 2 of 4 services)

Sampled 2026-11-26 14:30:00.000000000 -0500   12s ago, every 30s

SERVICE  STATE     PID  PROCS   CPU      RSS  UPTIME
WEB_API  running  4121      3  3.1%   82 MiB  2h 01m
WORKER   running  3010      1  0.4%  310 MiB  6d 03:10
```

## Documentation

**[The rata book](docs/README.md)** covers everything: start with
[Part I](docs/basics/README.md), which introduces rata and takes you on a
tour. Its Parts:

| Part | |
|---|---|
| I. [Rata Basics](docs/basics/README.md) | What rata is, installing it, a tour; services, monitoring and alerts, scheduled jobs, archiving |
| II. [The Rata Expression Language (REX)](docs/rex/README.md) | The expression language that makes config files templates |
| III. [The Rata Messaging Protocol (RMP)](docs/rmp/README.md) | How services answer requests, their status, TLS and secrets, `rmp test` |
| IV. [Developing with Rata](docs/develop/README.md) | Programming with RMP in Rust, C, C++, Python, JavaScript, and Java; the `rata` crate, embedding REX, and rata-dev for C, C++, Python, JavaScript, and Java (installs, services, the monitor, jobs, and REX) |
| V. [References](docs/reference/README.md) | Every command, setting, file, and exit code |

The appendices hold the [upgrade notes](docs/upgrading.md), the design
notes, [contributing](docs/contributing.md), a
[glossary](docs/glossary.md), and an [index](docs/term-index.md).
`rata help`, `rata help COMMAND`, and `rata help COMMAND SUBCOMMAND`
(such as `rata help job start`) summarize each command.

## Install

Prebuilt binaries for Linux, macOS, and Windows (x86_64 and ARM64) are on
[GitHub Releases](https://github.com/markuskimius/rata/releases). The
installers put `rata`, `rata-monitor`, `rata-cron`, and `rmp` in
`~/.cargo/bin`:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/markuskimius/rata/releases/latest/download/rata-installer.sh | sh
```
```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/markuskimius/rata/releases/latest/download/rata-installer.ps1 | iex"
```

With [Homebrew](https://brew.sh) (macOS and Linux). Homebrew 7 and later
load a formula from a third-party tap only once you trust it:

```sh
brew trust --formula markuskimius/tap/rata
brew install markuskimius/tap/rata
```

Or build from source with Rust 1.89 or newer:

```sh
cargo install rata
```

## Quick start

1. Choose a root directory for your install and point `RATA` at it. It must
   be an absolute path.

   ```sh
   export RATA=/opt/rata            # bash/zsh
   ```
   ```powershell
   $env:RATA = "C:\rata"            # PowerShell
   ```

2. Set it up. `rata init` creates the directory layout and the config
   sources in `$RATA/core/cfg` (a `service.toml` that runs the rata monitor
   and scheduler, a commented `monitor.toml`, an `archive.toml`, and a
   `cron.toml` that runs `rata archive` every night), then renders them
   into `$RATA/work/cfg`, where rata reads them:

   ```sh
   rata init                        # or: rata init /opt/rata
   ```

3. Add your services to `$RATA/core/cfg/service.toml`, then install the
   config:

   ```toml
   [[service]]
   name = "WEB_API"
   description = "Web API Server"
   start = "${RATA}/bin/api --port 8080"
   ```

   ```sh
   rata install
   ```

4. Check the config, start your services, and watch them:

   ```sh
   rata check
   rata start
   rata mon --watch
   ```

[A tour of rata](docs/intro/tour.md) goes through these steps with their
output, and on to jobs, archiving, and messaging.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this work, as defined in the Apache-2.0 license,
shall be dual licensed as above, without any additional terms or conditions.
