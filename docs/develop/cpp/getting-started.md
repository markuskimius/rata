# 38. Getting started with C++

<!-- nav -->
[← 37. RMP in C](../c/rmp.md) · [Contents](../../README.md) · [39. RMP in C++ →](rmp.md)
<!-- /nav -->

C++ programs use rata through `rata_rmp.hpp`, a header-only C++17
wrapper over `librata_rmp`, the C library ([Getting started with
C](../c/getting-started.md)). It gives the library's objects RAII types,
takes lambdas for handlers, and throws exceptions for errors. This
chapter installs it, writes and builds a first program, and sets up a
project. [RMP in C++](rmp.md) then covers what the library offers.

## The library

Today the library offers one of rata's features:
[RMP](../../rmp/what-is-rmp.md), the rata messaging protocol. That
includes a blocking client and a server, TLS and secrets, connecting to a
service by its name in a rata install, and the [`status`
topic](../../rmp/status.md). A later release will cover more of rata, and
the library will get a new name then.

- `rata_rmp.hpp` needs a C++17 compiler. Everything in it is in the
  namespace `rata::rmp`.
- It includes `rata_rmp.h` and calls `librata_rmp`, so a C++ program links
  the same static or shared library as a C program.
- Every call that can fail throws `rata::rmp::Error`, with a `code()` a
  program can test and a `message()` for people. `try_connect`,
  `try_request`, and `try_status` return a `Result` instead, for code
  that avoids exceptions.

It runs where the C library does: Linux (x86-64 and ARM64, with glibc),
macOS 11 and later, and Windows (x86-64 and ARM64, with MSVC).

## Installing

`rata_rmp.hpp` comes with the C library. Install that, by any of the
ways in [the C chapter](../c/getting-started.md#installing):

- **A release archive** (`librata_rmp-X.Y.Z-TARGET.tar.gz`, `.zip` on
  Windows) from a GitHub release tagged `rmp-vX.Y.Z`. It is an install
  prefix: `include/` (`rata_rmp.h` and `rata_rmp.hpp`), `lib/` (the
  libraries, `pkgconfig/`, and `cmake/rata_rmp/`), `bin/` on Windows
  (`rata_rmp.dll`), and `share/doc/rata_rmp/`. This book puts it in
  `/opt/rata_rmp`.
- **Homebrew**, from the next RMP release: `brew install
  markuskimius/tap/librata-rmp`. Its prefix is `$(brew --prefix
  librata-rmp)`.
- **From source**: `rmp/c/package.sh /opt/rata_rmp` in the rata
  repository makes the same prefix.

## A first program

`monitor_status` asks a service of your rata install for its status and
prints it: the monitor, RATA_MONITOR, unless you name another. It needs
`RATA` set to the install (the folder `rata init` made), with the service
running.

<!-- example: rmp/examples/cpp/monitor_status.cpp#main -->
```cpp
#include <iostream>
#include <string>

#include "rata_rmp.hpp"

using namespace rata::rmp;

int main(int argc, char** argv) {
    std::string service = argc > 1 ? argv[1] : "RATA_MONITOR";
    if (service == "--version") {
        // The header's version, which the program was built with, and the
        // library's, which it runs with.
        std::cout << "built with " << RATA_RMP_VERSION_STRING << ", running " << version() << "\n";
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
[rmp/examples/cpp](../../../rmp/examples/cpp): `monitor_status.cpp`,
`Makefile`, and `CMakeLists.txt`. Copy the three into a folder of their
own to build them.

## Building

### pkg-config

The pkg-config packages are the C library's: `rata_rmp` for the shared
library, `rata_rmp_static` for the static one. Point `PKG_CONFIG_PATH`
at the prefix's `lib/pkgconfig`, unless it is a prefix pkg-config
already searches. The example's `Makefile`:

```make
# Builds monitor_status, the first program of
# docs/develop/cpp/getting-started.md, with pkg-config: `make` links the
# shared library, with an rpath so the program finds it when it runs;
# `make RATA_RMP=rata_rmp_static` links the static one.
RATA_RMP = rata_rmp
CXXFLAGS += -std=c++17 $(shell pkg-config --cflags $(RATA_RMP))
LDFLAGS  += -Wl,-rpath,$(shell pkg-config --variable=libdir $(RATA_RMP))
LDLIBS   += $(shell pkg-config --libs $(RATA_RMP))

monitor_status: monitor_status.cpp
```

```sh
export PKG_CONFIG_PATH=/opt/rata_rmp/lib/pkgconfig
make                              # the shared library
make -B RATA_RMP=rata_rmp_static  # or the static one
```

Without make, the same in one line each:

```sh
c++ -std=c++17 monitor_status.cpp $(pkg-config --cflags --libs rata_rmp) -Wl,-rpath,/opt/rata_rmp/lib -o monitor_status
c++ -std=c++17 monitor_status.cpp $(pkg-config --cflags --libs rata_rmp_static) -o monitor_status
```

### CMake

The prefix's CMake package, `rata_rmp`, has a target for the wrapper,
`rata_rmp::cpp`: it links the shared library (`rata_rmp::rata_rmp`) and
asks for C++17. The example's `CMakeLists.txt`:

```cmake
# Builds monitor_status, the first program of
# docs/develop/cpp/getting-started.md, with CMake:
#
#   cmake -S . -B build -DCMAKE_PREFIX_PATH=/opt/rata_rmp
#   cmake --build build
cmake_minimum_required(VERSION 3.16)
project(monitor_status CXX)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)  # build/compile_commands.json, for clangd

find_package(rata_rmp REQUIRED)
add_executable(monitor_status monitor_status.cpp)
target_link_libraries(monitor_status PRIVATE rata_rmp::cpp)
```

```sh
cmake -S . -B build -DCMAKE_PREFIX_PATH=/opt/rata_rmp
cmake --build build
./build/monitor_status
```

For a static build, link `rata_rmp::static` and ask for C++17 yourself:

```cmake
target_link_libraries(monitor_status PRIVATE rata_rmp::static)
target_compile_features(monitor_status PRIVATE cxx_std_17)
```

`find_package(rata_rmp X.Y.Z REQUIRED)` asks for a version, with
Cargo's rules before 1.0 ([the C chapter](../c/getting-started.md#cmake)
has them).

### Shared or static

The same choice as in C ([the C chapter](../c/getting-started.md#shared-or-static)
explains it, and how a program finds the shared library):

- **Link a service statically**, or with an rpath: rata starts a service
  with its own environment, so a shared library found through
  `LD_LIBRARY_PATH` or `DYLD_LIBRARY_PATH` in your shell isn't found under
  rata.
- **Windows:** link `lib\rata_rmp.lib` (the import library) and put
  `bin\rata_rmp.dll` next to the program, or link
  `lib\rata_rmp_static.lib`; the CMake targets do either.

## Editors

Editors that use clangd (VS Code with its clangd extension, Vim, Emacs,
and others) need the compiler's flags, C++17 included:

- **With CMake**, `CMAKE_EXPORT_COMPILE_COMMANDS` (set in the example's
  `CMakeLists.txt`) writes `build/compile_commands.json`, where clangd
  looks for it.
- **With make**, write the flags to `compile_flags.txt` in the project's
  folder, one per line:

  ```sh
  { echo -std=c++17; pkg-config --cflags rata_rmp | tr ' ' '\n'; } > compile_flags.txt
  ```

## Versions

`rata::rmp::version()` returns the version of the library the program
runs with (`rmp_version()`), which can be newer than the header's when the
library is shared. The header's version is in the C header's macros:
`RATA_RMP_VERSION_STRING` (such as `"X.Y.Z"`), and
`RATA_RMP_VERSION_MAJOR`, `_MINOR`, and `_PATCH`. `monitor_status
--version` prints both:

```text
$ ./monitor_status --version
built with 0.0.6, running 0.0.6
```

## Where next

- [RMP in C++](rmp.md): writing a service and its client, step by step.

<!-- nav -->
[← 37. RMP in C](../c/rmp.md) · [Contents](../../README.md) · [39. RMP in C++ →](rmp.md)
<!-- /nav -->
