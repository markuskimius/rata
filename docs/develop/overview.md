# 31. Developing with rata

<!-- nav -->
[← Part IV. Developing with Rata](README.md) · [Contents](../README.md) · [32. Getting started with Rust →](rust/getting-started.md)
<!-- /nav -->

Every language with a rata library gets a group of chapters in this part.
This chapter says what each library is, what it offers today, and where
to start.

## The libraries

| Language | Package | Install | Needs |
|---|---|---|---|
| Rust | `rata` on crates.io | `cargo add rata` | Rust 1.89; a C compiler and CMake for RMP |
| C | `librata_rmp` | GitHub release archives, or build from source | A C99 compiler |
| C++ | `librata_rmp`, with `rata_rmp.hpp` | The same as C | A C++17 compiler |
| Python | `rata-rmp` on PyPI | `pip install rata-rmp` | Python 3.10 |
| JavaScript | `rata-rmp` on npm | `npm install rata-rmp` | Node 22; or a browser, for the client |
| Java | `io.github.markuskimius:rata-rmp` on Maven Central | Maven or Gradle | Java 17 |

Each language's **Getting started** chapter covers installing its library,
setting up a project, and a first program.

## What each one offers

The Rust library is rata itself: the same code as the `rata` command, the
monitor, and the scheduler. The other languages' libraries offer RMP
today.

| | Rust | C, C++, Python, JavaScript, Java |
|---|---|---|
| RMP: clients, services, the `status` topic | Yes | Yes |
| A rata install: its folders and settings | Yes ([the rata crate](rust/crate.md)) | Through RMP's connecting by name |
| Services: finding, starting, and stopping them | Yes | — |
| The monitor's data and health checks | Yes | Through the monitor's `status` topic |
| Scheduled jobs | Yes | Through the scheduler's `status` topic |
| Evaluating REX | Yes ([embedding REX](rust/embedding-rex.md)) | — |

The monitor (RATA_MONITOR) and the scheduler (RATA_CRON) answer RMP's
[`status` topic](../rmp/status.md) with the same documents as `rata mon
--json` and `rata job --json`, so a program in any language can read an
install's health and its jobs' state over RMP.

## The first program

Every language's Getting started chapter shows, right after installing,
the same small program, `monitor_status`: it connects to a service of the local install
by name (RATA_MONITOR unless told another) and prints the status it
reports:

```text
$ monitor_status
RATA_MONITOR: ok  4 checks ok
```

It needs only `RATA` set to a rata install whose monitor is running, and
it shows the pattern every program follows: the library reads the
install's settings, so the program names a service rather than a host,
a port, a certificate, and a secret.

## Where next

- Writing a service, or a client of one: your language's RMP chapter,
  then [RMP in depth](rmp/prices.md) for the ideas behind each section.
- Working with an install from Rust: [the rata crate](rust/crate.md).
- Evaluating REX in your own program: [embedding REX](rust/embedding-rex.md).

<!-- nav -->
[← Part IV. Developing with Rata](README.md) · [Contents](../README.md) · [32. Getting started with Rust →](rust/getting-started.md)
<!-- /nav -->
