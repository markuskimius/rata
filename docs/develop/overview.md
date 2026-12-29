# 38. Developing with rata

<!-- nav -->
[← Part IV. Developing with Rata](README.md) · [Contents](../README.md) · [39. Getting started with Rust →](rust/getting-started.md)
<!-- /nav -->

Every language with a rata library gets a group of chapters in this part.
This chapter says what each library is, what it offers today, and where
to start.

## The libraries

| Language | Package | Install | Needs |
|---|---|---|---|
| Rust | `rata` on crates.io | `cargo add rata` | Rust 1.89; a C compiler and CMake for RMP |
| C | `librata` (rata-dev), with `rata.h` | GitHub release archives, Homebrew `rata-dev`, or build from source | A C99 compiler |
| C++ | `librata` (rata-dev), with `rata.hpp` | The same as C | A C++17 compiler |
| Python | `rata-dev` on PyPI (imported as `rata`) | `pip install rata-dev` | Python 3.10 |
| JavaScript | `rata-dev` on npm | `npm install rata-dev` | Node 22; or a browser, for the RMP client |
| Java | `io.github.markuskimius:rata-dev` (rata-dev) on Maven Central | Maven or Gradle | Java 17 |

Each language's **Getting started** chapter covers installing its library,
setting up a project, and a first program.

## What each one offers

The Rust library is rata itself: the same code as the `rata` command, the
monitor, and the scheduler. rata-dev's libraries for the other languages
are interfaces over that code (`librata` for C, a native extension for
Python, a native addon for Node, a JNI library for Java), so every
language offers what Rust does. Only the JavaScript client for browsers,
which can't load native code, offers RMP alone.

| | Rust | C, C++, Python, JavaScript (Node), Java | JavaScript in browsers |
|---|---|---|---|
| RMP: clients, services, the `status` topic | Yes | Yes | A client |
| A rata install: its folders and settings | Yes ([the rata crate](rust/crate.md)) | Yes ([C](c/install-and-services.md), [C++](cpp/install-and-services.md), [Python](python/install-and-services.md), [JavaScript](js/install-and-services.md), [Java](java/install-and-services.md)) | — |
| Services: finding, starting, and stopping them | Yes | Yes | — |
| The monitor's data and health checks | Yes | The system's level and `rata mon --json` ([C](c/monitor-and-jobs.md), [C++](cpp/monitor-and-jobs.md), [Python](python/monitor-and-jobs.md), [JavaScript](js/monitor-and-jobs.md), [Java](java/monitor-and-jobs.md)) | Through the monitor's `status` topic |
| Scheduled jobs | Yes | `rata job --json`; starting and stopping jobs | Through the scheduler's `status` topic |
| Evaluating REX | Yes ([embedding REX](rust/embedding-rex.md)) | Yes ([C](c/rex.md), [C++](cpp/rex.md), [Python](python/rex.md), [JavaScript](js/rex.md), [Java](java/rex.md)) | — |
| The rata datetime format | Yes | Yes | — |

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
- Working with an install from C, C++, Python, JavaScript, or Java: [the
  install and its services](c/install-and-services.md)
  ([C++](cpp/install-and-services.md),
  [Python](python/install-and-services.md),
  [JavaScript](js/install-and-services.md),
  [Java](java/install-and-services.md)).
- Evaluating REX in your own program: [embedding REX](rust/embedding-rex.md),
  or [in C](c/rex.md), [C++](cpp/rex.md), [Python](python/rex.md),
  [JavaScript](js/rex.md), and [Java](java/rex.md).

<!-- nav -->
[← Part IV. Developing with Rata](README.md) · [Contents](../README.md) · [39. Getting started with Rust →](rust/getting-started.md)
<!-- /nav -->
