# 44. Getting started with C

<!-- nav -->
[← 43. RMP in Rust](../rust/rmp.md) · [Contents](../../README.md) · [45. The install and its services →](install-and-services.md)
<!-- /nav -->

`librata` is rata's library for C, part of rata-dev, rata's libraries
for developers. It is a C interface over the Rust code that rata itself
runs, so a C program gets the same behavior as rata's own commands. This
chapter installs the library, writes and builds a first program, and
sets up a project. The chapters after it cover what the library offers.

## The library

The library offers what the [rata crate](../rust/crate.md) offers Rust
programs:

- **A rata install and its services**: its folders and its
  `service.toml`, which services are running, and starting, stopping,
  and restarting them, as `rata status`, `rata start`, `rata stop`, and
  `rata restart` do ([The install and its
  services](install-and-services.md)).
- **The monitor and jobs**: the documents `rata mon --json` and `rata
  job --json` print, and starting and stopping jobs, as `rata job` does
  ([The monitor and jobs](monitor-and-jobs.md)).
- **The node in a cluster**: its state, waiting for it to change,
  reporting a failure, and the node's commands, as `rata node`, `rata
  failover`, and `rata promote` do ([The node in a cluster](cluster.md)).
- **REX**: evaluating an expression, and rendering a TOML template, as
  `rata install` does ([Evaluating REX](rex.md)). The [rata datetime
  format](../../intro/conventions.md#the-rata-datetime-format) too.
- **[RMP](../../rmp/what-is-rmp.md)**, the rata messaging protocol: a
  blocking client and a server, TLS and secrets, connecting to a service
  by its name in a rata install, and the [`status`
  topic](../../rmp/status.md) ([RMP in C](rmp.md)).

It comes as:

- `rata.h`, the interface, for C99 and later. Every function and type
  starts with `rata_` (RMP's with `rmp_`), every macro with `RATA_` (RMP's
  with `RMP_`).
- `librata`, as a static and a shared library.
- `rata.hpp`, a C++17 wrapper over the same library. [Getting started
  with C++](../cpp/getting-started.md) covers it.

It runs on Linux (x86-64 and ARM64, with glibc or musl), macOS 11 and
later (Intel and Apple silicon), and Windows (x86-64 and ARM64, with
MSVC).

## Installing

### From a release archive

rata-dev is released with rata, with the same version: each [GitHub
release](https://github.com/markuskimius/rata/releases) of rata, tagged
`vX.Y.Z` (from 0.11.0), also has an archive of rata-dev for each
platform, `rata-dev-X.Y.Z-TARGET.tar.gz` (`.zip` on Windows), and their
checksums, `rata-dev-X.Y.Z-SHA256SUMS`. The targets are
`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-unknown-linux-musl`,
`aarch64-unknown-linux-musl` (for Alpine and other musl systems),
`x86_64-apple-darwin`, `aarch64-apple-darwin`, `x86_64-pc-windows-msvc`,
and `aarch64-pc-windows-msvc`. The archive holds one folder, an install
prefix:

```text
rata-dev-X.Y.Z-aarch64-apple-darwin/
  include/rata.h, rata.hpp
  lib/librata.a                        the static library
  lib/librata.1.dylib                  the shared library (Linux: librata.so.1)
  lib/librata.dylib -> librata.1.dylib (Linux: librata.so -> librata.so.1)
  lib/pkgconfig/rata.pc, rata_static.pc
  lib/cmake/rata/rataConfig.cmake, rataConfigVersion.cmake
  share/doc/rata-dev/README.md, LICENSE-MIT, LICENSE-APACHE
```

Put the folder anywhere. This book uses `/opt/rata-dev`:

```sh
curl -LO https://github.com/markuskimius/rata/releases/download/vX.Y.Z/rata-dev-X.Y.Z-aarch64-apple-darwin.tar.gz
gh attestation verify rata-dev-X.Y.Z-aarch64-apple-darwin.tar.gz -R markuskimius/rata   # optional
tar xzf rata-dev-X.Y.Z-aarch64-apple-darwin.tar.gz
sudo mv rata-dev-X.Y.Z-aarch64-apple-darwin /opt/rata-dev
```

The pkg-config and CMake files find the rest relative to themselves, so
the folder works wherever it is, and you can also copy its folders into
an existing prefix such as `/usr/local`. (Releases up to 0.0.6, tagged
`rmp-vX.Y.Z`, were called `librata_rmp`, with `rata_rmp.h` and RMP only;
see [Upgrading C and C++
programs](../../upgrading.md#upgrading-c-and-c-programs-to-rata-dev).)

### With Homebrew

On macOS and Linux, from the same tap as rata. Homebrew 7 and later
load a formula from a third-party tap only once you trust it, so trust
the formula first, then install it:

```sh
brew trust --formula markuskimius/tap/rata-dev
brew install markuskimius/tap/rata-dev
```

`brew upgrade rata-dev` installs later versions.

Its prefix is `$(brew --prefix rata-dev)`: use it wherever this chapter
says `/opt/rata-dev`.

### From source

With Rust 1.89 or later, a C compiler, and on some platforms CMake (for
the TLS library), `dev/c/package.sh` in the rata repository builds the
library and makes the same prefix as a release archive:

```sh
git clone https://github.com/markuskimius/rata
rata/dev/c/package.sh /opt/rata-dev        # a release build for this machine
rata/dev/c/package.sh --target x86_64-unknown-linux-gnu /tmp/rata-dev
```

Use the prefix rather than `dev/c/target/release`: the libraries there
have cargo's names, not the ones a program records when it links. For
musl, build on a musl system such as Alpine (`apk add build-base cmake
perl` and Rust), as the release workflow does in an Alpine container.

## A first program

`monitor_status` asks a service of your rata install for its status and
prints it: the monitor, RATA_MONITOR, unless you name another. It needs
`RATA` set to the install (the folder `rata init` made), with the service
running. It uses RMP; the next chapters read an install directly.

<!-- example: dev/examples/c/monitor_status.c#main -->
```c
#include <stdio.h>
#include <string.h>

#include "rata.h"

int main(int argc, char **argv) {
    const char *service = argc > 1 ? argv[1] : "RATA_MONITOR";
    if (strcmp(service, "--version") == 0) {
        /* The header's version, which the program was built with, and the
         * library's, which it runs with. */
        printf("built with %s, running %s\n", RATA_VERSION_STRING, rata_version());
        return 0;
    }

    /* Connect by name: the host, port, TLS, and secret come from the
     * settings `rata install` wrote in $RATA. */
    rmp_error err;
    rmp_client *client = rmp_client_connect_service(service, &err);
    /* Ask for its status: a level (ok, warn, or error) and a summary. */
    rmp_service_status *st = client ? rmp_client_status(client, &err) : NULL;
    if (!st) {
        fprintf(stderr, "%s: %s (%s)\n", service, err.message, err.code);
        rmp_client_close(client);
        return 1;
    }
    printf("%s: %s  %s\n", service, rmp_status_name(rmp_service_status_level(st)), rmp_service_status_summary(st));

    rmp_service_status_free(st);
    rmp_client_close(client);
    return 0;
}
```

The program names a service, not a host, a port, a certificate, and a
secret: the library reads those from the install. A call that can fail
returns NULL (or -1) and fills in the `rmp_error`, with a `code` a
program can test and a `message` for people. Each object is released by
its `_free` or `_close` function, which accepts NULL.

Built as the next section shows, it prints:

```text
$ ./monitor_status
RATA_MONITOR: ok  6 checks ok
$ ./monitor_status RATA_CRON
RATA_CRON: ok  1 job, none running
$ ./monitor_status WEB_API
WEB_API: unknown service "WEB_API" (configured: RATA_MONITOR, RATA_CRON, PRICES) (invalid_argument)
$ echo $?
1
```

It exits with 0 whenever the service answered, whatever its level, and
with 1 when it could not ask: `RATA` not set, a name the install doesn't
have, or a service that isn't running (`connect_failed`).

The program and its build files are in
[dev/examples/c](../../../dev/examples/c): `monitor_status.c`,
`Makefile`, and `CMakeLists.txt`. Copy the three into a folder of their
own to build them.

## Building

### pkg-config

`rata` is the pkg-config package for the shared library;
`rata_static` links the static one, with the system libraries it needs. Point `PKG_CONFIG_PATH` at the prefix's `lib/pkgconfig`, unless it
is a prefix pkg-config already searches. The example's `Makefile`:

```make
# Builds monitor_status, the first program of
# docs/develop/c/getting-started.md, with pkg-config: `make` links the
# shared library, with an rpath so the program finds it when it runs;
# `make RATA_PKG=rata_static` links the static one.
RATA_PKG = rata
CFLAGS  += $(shell pkg-config --cflags $(RATA_PKG))
LDFLAGS += -Wl,-rpath,$(shell pkg-config --variable=libdir $(RATA_PKG))
LDLIBS  += $(shell pkg-config --libs $(RATA_PKG))

monitor_status: monitor_status.c
```

```sh
$ export PKG_CONFIG_PATH=/opt/rata-dev/lib/pkgconfig
$ make
cc -I/opt/rata-dev/lib/pkgconfig/../../include  -Wl,-rpath,/opt/rata-dev/lib/pkgconfig/../../lib  monitor_status.c  -L/opt/rata-dev/lib/pkgconfig/../../lib -lrata -o monitor_status
```

Without make, the same in one line each:

```sh
cc monitor_status.c $(pkg-config --cflags --libs rata) -Wl,-rpath,/opt/rata-dev/lib -o monitor_status
cc monitor_status.c $(pkg-config --cflags --libs rata_static) -o monitor_status
```

`pkg-config --static --libs rata` lists the same system libraries (its
`Libs.private`), for a prefix that holds only the static library. With
both in one folder, the linker picks the shared one for `-lrata`, which
is why `rata_static` names the archive itself.

### CMake

The prefix has a CMake package, `rata`, with three targets: `rata::rata`
(the shared library), `rata::static` (the static one, with the system
libraries it needs), and `rata::cpp` (the C++ wrapper). The example's `CMakeLists.txt`:

```cmake
# Builds monitor_status, the first program of
# docs/develop/c/getting-started.md, with CMake:
#
#   cmake -S . -B build -DCMAKE_PREFIX_PATH=/opt/rata-dev
#   cmake --build build
cmake_minimum_required(VERSION 3.16)
project(monitor_status C)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)  # build/compile_commands.json, for clangd

find_package(rata REQUIRED)
add_executable(monitor_status monitor_status.c)
target_link_libraries(monitor_status PRIVATE rata::rata)
```

```sh
cmake -S . -B build -DCMAKE_PREFIX_PATH=/opt/rata-dev
cmake --build build
./build/monitor_status
```

CMake sets the rpath of a program it builds to the shared library's
folder. For the static library, link `rata::static` instead.

`find_package` can ask for a version: `find_package(rata X.Y.Z
REQUIRED)`. Before 1.0, versions are compatible as Cargo's are: `0.0.7`
accepts only 0.0.7, and `0.2.1` accepts 0.2.1 and later 0.2 releases;
from 1.0, the same major version.

### Shared or static

- **Static** is simplest to deploy: the program carries the library, and
  nothing needs to be installed next to it. It is the better choice for a
  service that rata runs.
- **Shared** keeps programs small and lets them share one copy, which a
  newer release of the same interface version can replace without
  rebuilding them.

The program's source is the same either way.

### Finding the shared library

The shared library is named by its interface version, `RATA_ABI_VERSION`:
`librata.so.1` is its SONAME on Linux, and `@rpath/librata.1.dylib` its
install name on macOS. A program records that name when it links, and
looks for it when it starts; a program built against version 1 runs with
any library that keeps the name.

- **Give the program an rpath** (`-Wl,-rpath,DIR`, DIR being the
  prefix's `lib`), as the Makefile and CMake do, or install the library
  where the system looks. On macOS, the `@rpath` name needs an rpath.
- **Link a service statically**, or with an rpath: rata starts a service
  with its own environment, so a library found through `LD_LIBRARY_PATH`
  or `DYLD_LIBRARY_PATH` in your shell isn't found under rata.

### Windows

The `.zip` holds `bin\rata.dll`; `lib\rata.lib`, its import library;
and `lib\rata_static.lib`, the static library. With MSVC, link
`rata.lib` and put `rata.dll` next to the program (or on `PATH`), or
link `rata_static.lib` and the system libraries that
`lib\pkgconfig\rata_static.pc` lists. The CMake targets do either
(`-DCMAKE_PREFIX_PATH=C:\rata-dev`); with `rata::rata`, copy the DLL
next to the program yourself.

## Editors

Editors that use clangd (VS Code with its clangd extension, Vim, Emacs,
and others) need the compiler's flags to find `rata.h`:

- **With CMake**, `CMAKE_EXPORT_COMPILE_COMMANDS` (set in the example's
  `CMakeLists.txt`) writes `build/compile_commands.json`, where clangd
  looks for it.
- **With make**, write the flags to `compile_flags.txt` in the project's
  folder, one per line:

  ```sh
  pkg-config --cflags rata | tr ' ' '\n' > compile_flags.txt
  ```

## Versions

`rata.h` defines the version it comes from: `RATA_VERSION_MAJOR`,
`_MINOR`, `_PATCH`, and `RATA_VERSION_STRING` (such as `"X.Y.Z"`).
`rata_version()` returns the version of the library the program runs
with, which can be newer when it is shared. `monitor_status --version`
prints both:

```text
$ ./monitor_status --version
built with 0.13.1, running 0.13.1
```

`rata_abi_version()` returns the library's interface version, to compare
with the header's `RATA_ABI_VERSION`. The shared library's name already
carries it, so a program never loads a library of another interface
version.

## Where next

- [The install and its services](install-and-services.md): an
  install's configuration, and its services' state.
- [The monitor and jobs](monitor-and-jobs.md): the system's health, and
  running jobs.
- [The node in a cluster](cluster.md): the node's state, failures, and
  failovers.
- [Evaluating REX](rex.md): expressions and templates in a program.
- [RMP in C](rmp.md): writing a service and its client, step by step.
- [Getting started with C++](../cpp/getting-started.md): the same
  library, through `rata.hpp`.

<!-- nav -->
[← 43. RMP in Rust](../rust/rmp.md) · [Contents](../../README.md) · [45. The install and its services →](install-and-services.md)
<!-- /nav -->
