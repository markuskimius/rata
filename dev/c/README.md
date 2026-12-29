# rata-dev for C and C++: librata

The C interface to rata, part of rata-dev, rata's libraries for
developers, and a header-only C++17 wrapper. It wraps the Rust `rata`
crate, so C and C++ programs get the same code as rata's own commands:

- a rata install and its services: their configuration, which are
  running, and starting, stopping, and restarting them;
- the monitor's and the scheduler's documents (`rata mon --json`, `rata
  job --json`), and starting and stopping jobs;
- the node in a cluster: its state, waiting for it to change, reporting
  a failure, and the node's commands (`rata node`, `rata failover`);
- REX, the rata expression language: expressions and TOML templates;
- the rata datetime format;
- RMP, the rata messaging protocol
  ([the protocol](https://github.com/markuskimius/rata/blob/main/docs/reference/rmp-protocol.md)):
  client and server, TLS, and secrets.

The C chapters of [the rata book](https://github.com/markuskimius/rata/blob/main/docs/README.md),
from [Getting started with C](https://github.com/markuskimius/rata/blob/main/docs/develop/c/getting-started.md),
and the C++ ones, from [Getting started with C++](https://github.com/markuskimius/rata/blob/main/docs/develop/cpp/getting-started.md),
cover all of it; the programs are in [dev/examples/c](https://github.com/markuskimius/rata/tree/main/dev/examples/c) and
[dev/examples/cpp](https://github.com/markuskimius/rata/tree/main/dev/examples/cpp).

## Install

rata-dev is released with rata, with the same version: each of rata's
[GitHub releases](https://github.com/markuskimius/rata/releases), `vX.Y.Z`,
has an archive for each platform, `rata-dev-X.Y.Z-TARGET.tar.gz` (`.zip`
on Windows), laid out as an install prefix:

```text
include/              rata.h, rata.hpp
lib/                  librata.a and the shared library (librata.so.1,
                      librata.1.dylib; Windows: rata.lib, the import
                      library, and rata_static.lib), pkgconfig/, cmake/rata/
bin/                  rata.dll (Windows)
share/doc/rata-dev/   this README and the licenses
```

The targets: Linux (x86-64 and ARM64, glibc and musl), macOS 11 and
later (Intel and Apple silicon), and Windows (x86-64 and ARM64, MSVC).

```sh
export PKG_CONFIG_PATH=/opt/rata-dev/lib/pkgconfig
cc app.c $(pkg-config --cflags --libs rata) -Wl,-rpath,/opt/rata-dev/lib -o app  # shared
cc app.c $(pkg-config --cflags --libs rata_static) -o app                        # static
```

With CMake, `find_package(rata X.Y.Z REQUIRED)` gives the targets
`rata::rata` (shared), `rata::static`, and `rata::cpp` (the C++17
wrapper). With Homebrew: `brew trust --formula markuskimius/tap/rata-dev`,
then `brew install markuskimius/tap/rata-dev`.
[Getting started with
C](https://github.com/markuskimius/rata/blob/main/docs/develop/c/getting-started.md)
has the details: the shared library's names, rpaths, Windows, and
versions.

## Building

```sh
dev/c/package.sh PREFIX            # build, and lay PREFIX out as a release archive is
dev/c/package.sh --debug --target TRIPLE PREFIX
```

This needs Rust 1.89 or later and a C compiler (for the TLS library,
aws-lc; some platforms also need CMake). Link against the prefix, not
`target/release`: build.rs names the shared library by `RATA_ABI_VERSION`
(SONAME `librata.so.1` on Linux, install name `@rpath/librata.1.dylib`
on macOS), and only the prefix has files by those names. For a `*-musl`
target, package.sh builds with `-C target-feature=-crt-static`, since
Rust makes no shared library for a statically linked musl; build on a
musl system such as Alpine. The release workflow
(`.github/workflows/dev-publish.yml`) archives what `package.sh` makes.

The crate is `rata-dev-c` (not published), and its library is named
`rata`, so it depends on the rata crate under the name `rata_rs`.

## Using it

```c
#include "rata.h"

rata_error err;
rata_install *inst = rata_install_open(NULL, &err); /* $RATA */
rata_status *st = inst ? rata_status_get(inst, NULL, 0, &err) : NULL;
for (size_t i = 0; st && i < rata_status_count(st); i++)
    printf("%s %s\n", rata_status_name(st, i),
           rata_status_state(st, i) == RATA_STATE_RUNNING ? "running" : "stopped");
rata_status_free(st);
rata_install_free(inst);
```

Objects are opaque pointers released by their `_free` or `_close`
function; calls that can fail return -1 or NULL and fill in a
`rata_error` (`rmp_error` is the same type); documents, REX values, and
RMP content are JSON text; strings a call returns as the caller's are
released with `rata_string_free`; RMP handlers may run on several threads
at once. `rata.hpp` wraps it all in RAII classes, `std::string` and
`std::vector` results, lambdas, and exceptions (`rata::Install`,
`rata::rex::Env`, `rata::datetime`, `rata::rmp`, and `rata::Error`). The
chapters cover the rest, with an API summary each.

## Testing

`cargo test` builds and runs C and C++ programs against the library (on Unix,
with `cc` and `c++`, or `CC` and `CXX`):

- the C interface from Rust (`tests/api.rs`): every `rata_*` function
  against scratch installs (services run from the `testsvc` example,
  jobs, the node outside a cluster, REX, datetimes), and RMP: `info`,
  stopping a server, client options and node info for a cluster, and
  primary-only topics;
- a C server for the conformance topics, checked with the conformance suite
  (`dev/conformance/`), a C client against it, and a C++ server and
  client (`tests/programs.rs`);
- the install prefix `package.sh` makes, as a release archive holds it
  (`tests/package.rs`): its layout, the shared library's SONAME or install
  name and its exports (only `rata_*` and `rmp_*`), and the quick starts
  built with pkg-config (shared and static) and CMake (each target) and
  run. A variant whose tool isn't installed is skipped, with a note (or
  fails, with `RMP_REQUIRE_TOOLS=1`, as in CI);
- the book's examples in `dev/examples/c` and `dev/examples/cpp`
  (`tests/examples.rs`): each quick start, each set of in-process tests,
  the PRICES service run by rata in a scratch install with its client
  against it, and the services, jobs, and REX programs, with the test
  programs `tests/c/library.c` and `tests/cpp/library.cpp`, in a scratch
  install with services, a monitor, and jobs.

The tests use rata's programs from the repository root (`rata`, `rmp`,
`rata-cron`, `rata-monitor`, and the `testsvc` example): `RATA_BIN`,
`RMP_BIN`, `RATA_CRON_BIN`, `RATA_MONITOR_BIN`, and `TESTSVC_BIN`, or else
they build them there.

It also checks that `include/rata.h` matches the code, and that its
version macros match `Cargo.toml` (`scripts/set-version.sh` sets them). After
changing the interface, update the header with:

```sh
RATA_WRITE_HEADER=1 cargo test --test header
```

cbindgen, which generates the header, is only a test dependency (it is
MPL-2.0 licensed); nothing of it is linked into the library.
