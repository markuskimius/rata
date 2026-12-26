# 32. Getting started with Rust

<!-- nav -->
[← 31. Developing with rata](../overview.md) · [Contents](../../README.md) · [33. The rata crate →](crate.md)
<!-- /nav -->

This chapter sets up a Rust project that uses rata, and ends with a
first program: one that asks a service of your rata install for its
status, and lists the install's services.

## The crate

rata's library for Rust is the `rata` crate on crates.io. It is rata
itself: the same crate builds the `rata` command, the monitor
(`rata-monitor`), and the scheduler (`rata-cron`), and a program that
depends on it gets the code they use. Its features choose what is built:

- `service`: finding, starting, and stopping services' processes.
- `monitor`: the monitor's samples, CSV files, and health checks.
- `archive`: `archive.toml` and archiving old files.
- `cron`: `cron.toml`, schedules, and job runs.
- `rex`: [REX](../../rex/README.md), and rendering config sources.
- `rmp`: [RMP](../../rmp/README.md), servers and clients.
- `cli`, the default: the command-line tools, with every feature above.

A program turns the default off (`default-features = false`) and names
the features it needs. With none, the library reads and validates an
install, with no process code at all. [Features](crate.md#features) in
the next chapter says what each one brings.

## Requirements

- **Rust 1.89 or later**, on Linux, macOS, or Windows.
- **A C compiler, and on some platforms CMake**, for the `rmp` feature:
  its TLS library, rustls, uses aws-lc, which Cargo builds from C. The
  other features need neither.
- **A rata install**, for programs that work with one, as the first
  program here does. [Installing rata](../../intro/installing.md) and
  [the tour](../../intro/tour.md) set one up. Tests that start their own
  RMP server need no install.

## A project

Make a project, and add the crate with the features the first program
uses, `rmp` and `service`:

```sh
cargo new monitor-status
cd monitor-status
cargo add rata --no-default-features --features rmp,service
```

That writes the dependency into `Cargo.toml`:

```toml
[package]
name = "monitor-status"
version = "0.1.0"
edition = "2024"

[dependencies]
rata = { version = "0.10", default-features = false, features = ["rmp", "service"] }
```

The API may change between minor versions before 1.0, so keep the minor
version pinned, as above, and read the
[changelog](../../../CHANGELOG.md) before moving to a newer one.

The project is Cargo's usual layout:

```text
monitor-status/
├── Cargo.toml
├── Cargo.lock
└── src/
    └── main.rs
```

A program with several binaries puts each in `src/bin/`; tests that run
them go in `tests/`.

## The rata install

The library finds a rata install through the `RATA` environment
variable, as the `rata` command does. `Rata::from_env()` checks it (an
absolute path to an existing folder) and gives every path of the
[layout](../../intro/install-layout.md). RMP's connecting by name reads
the same install: the service's port and host from
`work/cfg/service.toml`, the certificate authority to trust from
`work/public`, and the secret to prove from `work/private`. That folder
is readable by its owner only, so a program that connects to a service
with a secret runs as the install's owner.

Set `RATA` in the shell that runs the program:

```sh
export RATA=~/rata
```

rata sets `RATA` for the services it starts, so a program run as a
service needs nothing more. To use another install, make a `Rata` with
`Rata::from_path(folder)` and pass it to the functions ending in `_in`,
such as `Client::connect_service_in(&rata, name)`.

## A first program

`monitor-status` asks a service for its status, by name. Every service
rata ships answers the `status` topic ([Reporting
status](../rmp/status.md)), and so can yours. It asks `RATA_MONITOR`,
the monitor, unless it is given another name; with `--services`, it
lists the install's services instead. Put this in `src/main.rs`:

<!-- example: rmp/examples/rust/monitor_status.rs#main -->
```rust
use std::error::Error;
use std::process::ExitCode;

use rata::rmp::client::Client;
use rata::{Config, Rata};

fn main() -> ExitCode {
    let arg = std::env::args().nth(1);
    let (what, done) = match arg.as_deref() {
        Some("--services") => ("services", list_services()),
        name => {
            let name = name.unwrap_or("RATA_MONITOR");
            (name, print_status(name))
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{what}: {e}");
            ExitCode::FAILURE
        }
    }
}
```

The status, over RMP:

<!-- example: rmp/examples/rust/monitor_status.rs#status -->
```rust
/// Print the level and summary the service `name` reports.
fn print_status(name: &str) -> Result<(), Box<dyn Error>> {
    // The host, port, TLS, and secret come from the install $RATA names.
    let mut client = Client::connect_service(name)?;
    let status = client.status()?;
    println!("{name}: {}  {}", status.level, status.summary);
    client.close();
    Ok(())
}
```

- `Client::connect_service(name)` reads the service's settings from
  `$RATA` and connects. The name matches as `rata` commands match names:
  exactly, or ignoring case when only one service matches.
- `client.status()` sends a request on the `status` topic and returns a
  `ServiceStatus`: its `level` (`ok`, `warn`, or `error`), a one-line
  `summary`, and the service's own `fields`.
- `client.close()` ends the connection politely, with a WebSocket close
  frame.
- Anything that keeps the program from getting an answer (`RATA` not
  set, no such service, the service not running, a wrong secret) is a
  `rata::rmp::Error`, whose `code` is one of [Errors a client
  sees](../../reference/rmp-errors.md). A `warn` or `error` level is not
  an error: it is the service's answer.

The services, from the install's config:

<!-- example: rmp/examples/rust/monitor_status.rs#services -->
```rust
/// Print each service of the install, and whether it is running.
fn list_services() -> Result<(), Box<dyn Error>> {
    let rata = Rata::from_env()?; // the install $RATA names
    let config = Config::load(&rata)?; // its work/cfg/service.toml
    let services = config.select(&[])?; // every service rata runs
    let reports = rata::service::status(&rata, &services); // one process scan
    for (service, report) in services.iter().zip(&reports) {
        let state = report.state.as_str();
        match service.port {
            Some(port) => println!("{}: {state}, port {port}", service.name),
            None => println!("{}: {state}", service.name),
        }
    }
    for remote in &config.remotes {
        println!("{}: remote, {}:{}", remote.name, remote.host, remote.port);
    }
    Ok(())
}
```

- `Config::load` reads `work/cfg/service.toml` with the checks `rata
  check` makes; its errors give the line and column.
- `config.select(&[])` gives every service rata runs, in the file's
  order; with names, it picks those, as the command line does. Remote
  services (ones with no `start`, which rata reaches but doesn't run)
  are in `config.remotes`.
- `rata::service::status` scans the processes once and reports each
  service's state, as `rata status` does, from its [command
  line](../../services/processes.md#how-rata-finds-a-services-process).
  This needs the `service` feature.

Run it with the monitor running. Here the install also runs PRICES, the
example service of [RMP in Rust](rmp.md#running-under-rata), and has a
remote service, FEED:

```console
$ cargo run -q
RATA_MONITOR: ok  6 checks ok
$ cargo run -q -- prices
prices: ok  3 prices, changed 36s ago
$ cargo run -q -- --services
RATA_MONITOR: running, port 7767
RATA_CRON: running, port 7768
PRICES: running, port 7770
FEED: remote, feed.example.com:7790
```

When it can't get an answer, it says why and exits with 1:

```console
$ cargo run -q -- RATA_CRON
RATA_CRON: localhost:7768: Connection refused (os error 61) (connect_failed)
$ cargo run -q -- NOPE
NOPE: unknown service "NOPE" (RMP services: RATA_MONITOR, RATA_CRON, PRICES) (invalid_argument)
```

`rmp test RATA_MONITOR status` asks the same question from the command
line ([Trying services with rmp test](../../rmp/rmp-test.md)).

The program is in
[rmp/examples/rust](../../../rmp/examples/rust/monitor_status.rs). In
this repository it is the example `monitor-status` (`cargo run --example
monitor-status`), and `tests/rmp_examples.rs` runs it against PRICES
under rata in a scratch install.

## Building and running

```sh
cargo build                       # target/debug/monitor-status
cargo build --release             # target/release/monitor-status
cargo install --path .            # into ~/.cargo/bin
```

The first build compiles aws-lc from C, so it takes longer than later
ones. The program is a single executable: copy it where it is needed. To run a program as a rata service, copy it to
`$RATA/bin` and name it in `service.toml`, as [Running under
rata](rmp.md#running-under-rata) shows.

## Testing

`cargo test` runs the project's tests. A test that starts its own RMP
server, on a free port with no TLS or secret, needs no rata install and
no `RATA`; [Testing](rmp.md#testing) in RMP in Rust shows one.

A test of a program that works with an install, like the first program
here, needs one. Make a scratch install in a temporary folder with
`rata init`, give it the services the test needs, run `rata install`,
and run the program with `RATA` set to it. `tests/rmp_examples.rs` in
this repository does that; it stops each service it started, by name.
Give a scratch install's services ports of their own, since the
defaults (7767 and 7768) are taken when the machine runs a rata install
of its own.

## Editors

rust-analyzer (in VS Code, Zed, Neovim, and other editors with LSP)
reads the features from `Cargo.toml`, so it needs no
setup for the project above. Two settings help in some projects:

- `rust-analyzer.cargo.features`: when your own crate's features turn
  rata's on, list them (or `"all"`), or the editor checks the code
  without them.
- `rust-analyzer.runnables.extraEnv`: `RATA`, for programs and tests run
  from the editor.

The editor's first check builds aws-lc too.

## Documentation

The API documentation is on [docs.rs](https://docs.rs/rata), with every
feature on; it marks the feature each item needs. `cargo doc --open`
builds it for the features your project turns on, offline.

## Next

- [The rata crate](crate.md): the library's modules, and what each
  feature brings.
- [Embedding REX](embedding-rex.md): evaluating REX in your own program.
- [RMP in Rust](rmp.md): a complete service, PRICES, and its clients.

<!-- nav -->
[← 31. Developing with rata](../overview.md) · [Contents](../../README.md) · [33. The rata crate →](crate.md)
<!-- /nav -->
