# 50. Getting started with C++

<!-- nav -->
[← 49. RMP in C](../c/rmp.md) · [Contents](../../README.md) · [51. The install and its services →](install-and-services.md)
<!-- /nav -->

C++ programs use rata through `rata.hpp`, a header-only C++17 wrapper
over `librata`, the C library of rata-dev ([Getting started with
C](../c/getting-started.md)). It gives the library's objects RAII types,
returns `std::string` and `std::vector`, takes lambdas for handlers, and
throws exceptions for errors. This chapter installs it, writes and builds
a first program, and sets up a project. The chapters after it cover what
the library offers.

## The library

The library offers what the [rata crate](../rust/crate.md) offers Rust
programs:

- **A rata install and its services** (`rata::Install`): its
  configuration, which services are running, and starting, stopping,
  and restarting them ([The install and its
  services](install-and-services.md)).
- **The monitor and jobs**: the documents `rata mon --json` and `rata
  job --json` print, and starting and stopping jobs ([The monitor and
  jobs](monitor-and-jobs.md)).
- **The node in a cluster**: its state, waiting for it to change,
  reporting a failure, and the node's commands ([The node in a
  cluster](cluster.md)).
- **REX** (`rata::rex::Env`): expressions and TOML templates, and the
  rata datetime format (`rata::datetime`) ([Evaluating REX](rex.md)).
- **[RMP](../../rmp/what-is-rmp.md)** (`rata::rmp`), the rata messaging
  protocol: a blocking client and a server, TLS and secrets, connecting
  to a service by its name, and the [`status`
  topic](../../rmp/status.md) ([RMP in C++](rmp.md)).

About the wrapper:

- `rata.hpp` needs a C++17 compiler. Everything in it is in the
  namespace `rata`.
- It includes `rata.h` and calls `librata`, so a C++ program links the
  same static or shared library as a C program.
- Every call that can fail throws `rata::Error`, with a `code()` a
  program can test and a `message()` for people (`rata::rmp::Error` is
  the same class). RMP's `try_connect`, `try_request`, and `try_status`
  return a `Result` instead, for code that avoids exceptions.

It runs where the C library does: Linux (x86-64 and ARM64, with glibc or
musl), macOS 11 and later, and Windows (x86-64 and ARM64, with MSVC).

## Installing

`rata.hpp` comes with the C library. Install that, by any of the ways in
[the C chapter](../c/getting-started.md#installing):

- **A release archive** (`rata-dev-X.Y.Z-TARGET.tar.gz`, `.zip` on
  Windows) from rata's GitHub release `vX.Y.Z`. It is an install
  prefix: `include/` (`rata.h` and `rata.hpp`), `lib/` (the libraries,
  `pkgconfig/`, and `cmake/rata/`), `bin/` on Windows (`rata.dll`), and
  `share/doc/rata-dev/`. This book puts it in `/opt/rata-dev`.
- **Homebrew**: `brew trust --formula markuskimius/tap/rata-dev`, then
  `brew install markuskimius/tap/rata-dev`. Its prefix is `$(brew
  --prefix rata-dev)`.
- **From source**: `dev/c/package.sh /opt/rata-dev` in the rata
  repository makes the same prefix.

## A first program

`monitor_status` asks a service of your rata install for its status and
prints it: the monitor, RATA_MONITOR, unless you name another. It needs
`RATA` set to the install (the folder `rata init` made), with the service
running. It uses RMP; the next chapters read an install directly.

<!-- example: dev/examples/cpp/monitor_status.cpp#main -->
```cpp
#include <iostream>
#include <string>

#include "rata.hpp"

using namespace rata::rmp;

int main(int argc, char** argv) {
    std::string service = argc > 1 ? argv[1] : "RATA_MONITOR";
    if (service == "--version") {
        // The header's version, which the program was built with, and the
        // library's, which it runs with.
        std::cout << "built with " << RATA_VERSION_STRING << ", running " << rata::version() << "\n";
        return 0;
    }

    try {
        // Connect by name: the host, port, TLS, and secret come from the
        // settings `rata install` wrote in $RATA.
        Client client = Client::connect_service(service);
        // Ask for its status: a level (ok, warn, or error) and a summary.
        ServiceStatus st = client.status();
        std::cout << service << ": " << name(st.level) << "  " << st.summary << "\n";
    } catch (const Error& e) {
        std::cerr << service << ": " << e.message() << " (" << e.code() << ")\n";
        return 1;
    }
    return 0;
}
```

The program names a service, not a host, a port, a certificate, and a
secret: the library reads those from the install. The client closes its
connection when it goes out of scope.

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
[dev/examples/cpp](../../../dev/examples/cpp): `monitor_status.cpp`,
`Makefile`, and `CMakeLists.txt`. Copy the three into a folder of their
own to build them.

## Building

### pkg-config

The pkg-config packages are the C library's: `rata` for the shared
library, `rata_static` for the static one. Point `PKG_CONFIG_PATH`
at the prefix's `lib/pkgconfig`, unless it is a prefix pkg-config
already searches. The example's `Makefile`:

```make
# Builds monitor_status, the first program of
# docs/develop/cpp/getting-started.md, with pkg-config: `make` links the
# shared library, with an rpath so the program finds it when it runs;
# `make RATA_PKG=rata_static` links the static one.
RATA_PKG = rata
CXXFLAGS += -std=c++17 $(shell pkg-config --cflags $(RATA_PKG))
LDFLAGS  += -Wl,-rpath,$(shell pkg-config --variable=libdir $(RATA_PKG))
LDLIBS   += $(shell pkg-config --libs $(RATA_PKG))

monitor_status: monitor_status.cpp
```

```sh
export PKG_CONFIG_PATH=/opt/rata-dev/lib/pkgconfig
make                              # the shared library
make -B RATA_PKG=rata_static      # or the static one
```

Without make, the same in one line each:

```sh
c++ -std=c++17 monitor_status.cpp $(pkg-config --cflags --libs rata) -Wl,-rpath,/opt/rata-dev/lib -o monitor_status
c++ -std=c++17 monitor_status.cpp $(pkg-config --cflags --libs rata_static) -o monitor_status
```

### CMake

The prefix's CMake package, `rata`, has a target for the wrapper,
`rata::cpp`: it links the shared library (`rata::rata`) and asks for
C++17. The example's `CMakeLists.txt`:

```cmake
# Builds monitor_status, the first program of
# docs/develop/cpp/getting-started.md, with CMake:
#
#   cmake -S . -B build -DCMAKE_PREFIX_PATH=/opt/rata-dev
#   cmake --build build
cmake_minimum_required(VERSION 3.16)
project(monitor_status CXX)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)  # build/compile_commands.json, for clangd

find_package(rata REQUIRED)
add_executable(monitor_status monitor_status.cpp)
target_link_libraries(monitor_status PRIVATE rata::cpp)
```

```sh
cmake -S . -B build -DCMAKE_PREFIX_PATH=/opt/rata-dev
cmake --build build
./build/monitor_status
```

For a static build, link `rata::static` and ask for C++17 yourself:

```cmake
target_link_libraries(monitor_status PRIVATE rata::static)
target_compile_features(monitor_status PRIVATE cxx_std_17)
```

`find_package(rata X.Y.Z REQUIRED)` asks for a version, with
Cargo's rules before 1.0 ([the C chapter](../c/getting-started.md#cmake)
has them).

### Shared or static

The same choice as in C ([the C chapter](../c/getting-started.md#shared-or-static)
explains it, and how a program finds the shared library):

- **Link a service statically**, or with an rpath: rata starts a service
  with its own environment, so a shared library found through
  `LD_LIBRARY_PATH` or `DYLD_LIBRARY_PATH` in your shell isn't found under
  rata.
- **Windows:** link `lib\rata.lib` (the import library) and put
  `bin\rata.dll` next to the program, or link `lib\rata_static.lib`;
  the CMake targets do either.

## Editors

Editors that use clangd (VS Code with its clangd extension, Vim, Emacs,
and others) need the compiler's flags, C++17 included:

- **With CMake**, `CMAKE_EXPORT_COMPILE_COMMANDS` (set in the example's
  `CMakeLists.txt`) writes `build/compile_commands.json`, where clangd
  looks for it.
- **With make**, write the flags to `compile_flags.txt` in the project's
  folder, one per line:

  ```sh
  { echo -std=c++17; pkg-config --cflags rata | tr ' ' '\n'; } > compile_flags.txt
  ```

## Versions

`rata::version()` returns the version of the library the program runs
with (`rata_version()`), which can be newer than the header's when the
library is shared. The header's version is in the C header's macros:
`RATA_VERSION_STRING` (such as `"X.Y.Z"`), and `RATA_VERSION_MAJOR`,
`_MINOR`, and `_PATCH`. `rata::abi_version()` is the library's interface
version, `RATA_ABI_VERSION` the header's. `monitor_status
--version` prints both:

```text
$ ./monitor_status --version
built with 0.13.0, running 0.13.0
```

## Where next

- [The install and its services](install-and-services.md): an
  install's configuration, and its services' state.
- [The monitor and jobs](monitor-and-jobs.md): the system's health, and
  running jobs.
- [The node in a cluster](cluster.md): the node's state, failures, and
  failovers.
- [Evaluating REX](rex.md): expressions and templates in a program.
- [RMP in C++](rmp.md): writing a service and its client, step by step.

<!-- nav -->
[← 49. RMP in C](../c/rmp.md) · [Contents](../../README.md) · [51. The install and its services →](install-and-services.md)
<!-- /nav -->
