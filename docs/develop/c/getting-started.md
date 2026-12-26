# 36. Getting started with C

<!-- nav -->
[← 35. RMP in Rust](../rust/rmp.md) · [Contents](../../README.md) · [37. RMP in C →](rmp.md)
<!-- /nav -->

`librata_rmp` is rata's library for C. It is a C interface over the Rust
code that rata itself runs, so a C program gets the same behavior as
rata's own commands. This chapter installs the library, writes and builds
a first program, and sets up a project. [RMP in C](rmp.md) then covers
what the library offers.

## The library

Today the library offers one of rata's features:
[RMP](../../rmp/what-is-rmp.md), the rata messaging protocol. That
includes a blocking client and a server, TLS and secrets, connecting to a
service by its name in a rata install, and the [`status`
topic](../../rmp/status.md). A later release will cover more of rata, and
the library will get a new name then.

It comes as:

- `rata_rmp.h`, the interface, for C99 and later. Every function and type
  starts with `rmp_`, every macro with `RMP_` or `RATA_RMP_`.
- `librata_rmp`, as a static and a shared library.
- `rata_rmp.hpp`, a C++17 wrapper over the same library. [Getting started
  with C++](../cpp/getting-started.md) covers it.

It runs on Linux (x86-64 and ARM64, with glibc), macOS 11 and later
(Intel and Apple silicon), and Windows (x86-64 and ARM64, with MSVC).

## Installing

### From a release archive

Each GitHub release tagged `rmp-vX.Y.Z` has an archive for each platform,
`librata_rmp-X.Y.Z-TARGET.tar.gz` (`.zip` on Windows), and a
`SHA256SUMS` file. The archive holds one folder, an install prefix:

```text
librata_rmp-X.Y.Z-aarch64-apple-darwin/
  include/rata_rmp.h, rata_rmp.hpp
  lib/librata_rmp.a                          the static library
  lib/librata_rmp.1.dylib                    the shared library (Linux: librata_rmp.so.1)
  lib/librata_rmp.dylib -> librata_rmp.1.dylib   (Linux: librata_rmp.so -> librata_rmp.so.1)
  lib/pkgconfig/rata_rmp.pc, rata_rmp_static.pc
  lib/cmake/rata_rmp/rata_rmpConfig.cmake, rata_rmpConfigVersion.cmake
  share/doc/rata_rmp/README.md, LICENSE-MIT, LICENSE-APACHE
```

Put the folder anywhere. This book uses `/opt/rata_rmp`:

```sh
curl -LO https://github.com/markuskimius/rata/releases/download/rmp-vX.Y.Z/librata_rmp-X.Y.Z-aarch64-apple-darwin.tar.gz
gh attestation verify librata_rmp-X.Y.Z-aarch64-apple-darwin.tar.gz -R markuskimius/rata   # optional
tar xzf librata_rmp-X.Y.Z-aarch64-apple-darwin.tar.gz
sudo mv librata_rmp-X.Y.Z-aarch64-apple-darwin /opt/rata_rmp
```

The pkg-config and CMake files find the rest relative to themselves, so
the folder works wherever it is, and you can also copy its folders into
an existing prefix such as `/usr/local`. (Archives up to 0.0.6 hold the
headers and libraries in a flat folder, without the pkg-config and CMake
files.)

### With Homebrew

From the next RMP release, on macOS and Linux:

```sh
brew install markuskimius/tap/librata-rmp
```

Its prefix is `$(brew --prefix librata-rmp)`: use it wherever this
chapter says `/opt/rata_rmp`.

### From source

With Rust 1.89 or later, a C compiler, and on some platforms CMake (for
the TLS library), `rmp/c/package.sh` in the rata repository builds the
library and makes the same prefix as a release archive:

```sh
git clone https://github.com/markuskimius/rata
rata/rmp/c/package.sh /opt/rata_rmp        # a release build for this machine
rata/rmp/c/package.sh --target x86_64-unknown-linux-gnu /tmp/rata_rmp
```

Use the prefix rather than `rmp/c/target/release`: the libraries there
have cargo's names, not the ones a program records when it links.

## A first program

`monitor_status` asks a service of your rata install for its status and
prints it: the monitor, RATA_MONITOR, unless you name another. It needs
`RATA` set to the install (the folder `rata init` made), with the service
running.

<!-- example: rmp/examples/c/monitor_status.c#main -->
```c
#include <stdio.h>
#include <string.h>

#include "rata_rmp.h"

int main(int argc, char **argv) {
    const char *service = argc > 1 ? argv[1] : "RATA_MONITOR";
    if (strcmp(service, "--version") == 0) {
        /* The header's version, which the program was built with, and the
         * library's, which it runs with. */
        printf("built with %s, running %s\n", RATA_RMP_VERSION_STRING, rmp_version());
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
[rmp/examples/c](../../../rmp/examples/c): `monitor_status.c`,
`Makefile`, and `CMakeLists.txt`. Copy the three into a folder of their
own to build them.

## Building

### pkg-config

`rata_rmp` is the pkg-config package for the shared library;
`rata_rmp_static` links the static one, with the system libraries it
needs. Point `PKG_CONFIG_PATH` at the prefix's `lib/pkgconfig`, unless it
is a prefix pkg-config already searches. The example's `Makefile`:

```make
# Builds monitor_status, the first program of
# docs/develop/c/getting-started.md, with pkg-config: `make` links the
# shared library, with an rpath so the program finds it when it runs;
# `make RATA_RMP=rata_rmp_static` links the static one.
RATA_RMP = rata_rmp
CFLAGS  += $(shell pkg-config --cflags $(RATA_RMP))
LDFLAGS += -Wl,-rpath,$(shell pkg-config --variable=libdir $(RATA_RMP))
LDLIBS  += $(shell pkg-config --libs $(RATA_RMP))

monitor_status: monitor_status.c
```

```sh
$ export PKG_CONFIG_PATH=/opt/rata_rmp/lib/pkgconfig
$ make
cc -I/opt/rata_rmp/lib/pkgconfig/../../include  -Wl,-rpath,/opt/rata_rmp/lib/pkgconfig/../../lib  monitor_status.c  -L/opt/rata_rmp/lib/pkgconfig/../../lib -lrata_rmp -o monitor_status
```

Without make, the same in one line each:

```sh
cc monitor_status.c $(pkg-config --cflags --libs rata_rmp) -Wl,-rpath,/opt/rata_rmp/lib -o monitor_status
cc monitor_status.c $(pkg-config --cflags --libs rata_rmp_static) -o monitor_status
```

`pkg-config --static --libs rata_rmp` lists the same system libraries
(its `Libs.private`), for a prefix that holds only the static library.
With both in one folder, the linker picks the shared one for
`-lrata_rmp`, which is why `rata_rmp_static` names the archive itself.

### CMake

The prefix has a CMake package, `rata_rmp`, with three targets:
`rata_rmp::rata_rmp` (the shared library), `rata_rmp::static` (the
static one, with the system libraries it needs), and `rata_rmp::cpp`
(the C++ wrapper). The example's `CMakeLists.txt`:

```cmake
# Builds monitor_status, the first program of
# docs/develop/c/getting-started.md, with CMake:
#
#   cmake -S . -B build -DCMAKE_PREFIX_PATH=/opt/rata_rmp
#   cmake --build build
cmake_minimum_required(VERSION 3.16)
project(monitor_status C)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)  # build/compile_commands.json, for clangd

find_package(rata_rmp REQUIRED)
add_executable(monitor_status monitor_status.c)
target_link_libraries(monitor_status PRIVATE rata_rmp::rata_rmp)
```

```sh
cmake -S . -B build -DCMAKE_PREFIX_PATH=/opt/rata_rmp
cmake --build build
./build/monitor_status
```

CMake sets the rpath of a program it builds to the shared library's
folder. For the static library, link `rata_rmp::static` instead.

`find_package` can ask for a version: `find_package(rata_rmp X.Y.Z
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

The shared library is named by its interface version, `RMP_ABI_VERSION`:
`librata_rmp.so.1` is its SONAME on Linux, and `@rpath/librata_rmp.1.dylib`
its install name on macOS. A program records that name when it links, and
looks for it when it starts; a program built against version 1 runs with
any library that keeps the name.

- **Give the program an rpath** (`-Wl,-rpath,DIR`, DIR being the
  prefix's `lib`), as the Makefile and CMake do, or install the library
  where the system looks. On macOS, the `@rpath` name needs an rpath.
- **Link a service statically**, or with an rpath: rata starts a service
  with its own environment, so a library found through `LD_LIBRARY_PATH`
  or `DYLD_LIBRARY_PATH` in your shell isn't found under rata.

### Windows

The `.zip` holds `bin\rata_rmp.dll`; `lib\rata_rmp.lib`, its import
library; and `lib\rata_rmp_static.lib`, the static library. With MSVC,
link `rata_rmp.lib` and put `rata_rmp.dll` next to the program (or on
`PATH`), or link `rata_rmp_static.lib` and the system libraries that
`lib\pkgconfig\rata_rmp_static.pc` lists. The CMake targets do either
(`-DCMAKE_PREFIX_PATH=C:\rata_rmp`); with `rata_rmp::rata_rmp`, copy
the DLL next to the program yourself.

## Editors

Editors that use clangd (VS Code with its clangd extension, Vim, Emacs,
and others) need the compiler's flags to find `rata_rmp.h`:

- **With CMake**, `CMAKE_EXPORT_COMPILE_COMMANDS` (set in the example's
  `CMakeLists.txt`) writes `build/compile_commands.json`, where clangd
  looks for it.
- **With make**, write the flags to `compile_flags.txt` in the project's
  folder, one per line:

  ```sh
  pkg-config --cflags rata_rmp | tr ' ' '\n' > compile_flags.txt
  ```

## Versions

`rata_rmp.h` defines the version it comes from: `RATA_RMP_VERSION_MAJOR`,
`_MINOR`, `_PATCH`, and `RATA_RMP_VERSION_STRING` (such as `"X.Y.Z"`).
`rmp_version()` returns the version of the library the program runs
with, which can be newer when it is shared. `monitor_status --version`
prints both:

```text
$ ./monitor_status --version
built with 0.0.6, running 0.0.6
```

`rmp_abi_version()` returns the library's interface version, to compare
with the header's `RMP_ABI_VERSION`. The shared library's name already
carries it, so a program never loads a library of another interface
version.

## Where next

- [RMP in C](rmp.md): writing a service and its client, step by step.
- [Getting started with C++](../cpp/getting-started.md): the same
  library, through `rata_rmp.hpp`.

<!-- nav -->
[← 35. RMP in Rust](../rust/rmp.md) · [Contents](../../README.md) · [37. RMP in C →](rmp.md)
<!-- /nav -->
