# librata_rmp: RMP for C and C++

The C interface to RMP, the rata messaging protocol
([the protocol](https://github.com/markuskimius/rata/blob/main/docs/reference/rmp-protocol.md)), and a header-only
C++17 wrapper. It
wraps the Rust implementation in `rata::rmp`, so C and C++ programs get the
same client and server, TLS, and secrets as rata itself.

The [C](https://github.com/markuskimius/rata/blob/main/docs/develop/c/getting-started.md) and
[C++](https://github.com/markuskimius/rata/blob/main/docs/develop/cpp/getting-started.md) chapters of
[the RMP book](https://github.com/markuskimius/rata/blob/main/docs/rmp/README.md) build an example service and its client
step by step; the programs are in [rmp/examples/c](https://github.com/markuskimius/rata/tree/main/rmp/examples/c) and
[rmp/examples/cpp](https://github.com/markuskimius/rata/tree/main/rmp/examples/cpp).

## Install

Each GitHub release tagged `rmp-vX.Y.Z` has an archive for each platform,
laid out as an install prefix:

```text
include/            rata_rmp.h, rata_rmp.hpp
lib/                librata_rmp.a and the shared library (librata_rmp.so.1,
                    librata_rmp.1.dylib; Windows: rata_rmp.lib, the import
                    library, and rata_rmp_static.lib), pkgconfig/, cmake/rata_rmp/
bin/                rata_rmp.dll (Windows)
share/doc/rata_rmp/ this README and the licenses
```

```sh
export PKG_CONFIG_PATH=/opt/rata_rmp/lib/pkgconfig
cc app.c $(pkg-config --cflags --libs rata_rmp) -Wl,-rpath,/opt/rata_rmp/lib -o app  # shared
cc app.c $(pkg-config --cflags --libs rata_rmp_static) -o app                        # static
```

With CMake, `find_package(rata_rmp X.Y.Z REQUIRED)` gives the targets
`rata_rmp::rata_rmp` (shared), `rata_rmp::static`, and `rata_rmp::cpp`
(the C++17 wrapper). [Getting started
with C](https://github.com/markuskimius/rata/blob/main/docs/develop/c/getting-started.md) has the details: the
shared library's names, rpaths, Windows, and versions. The macOS
libraries support macOS 11 and later.

## Building

```sh
rmp/c/package.sh PREFIX            # build, and lay PREFIX out as a release archive is
rmp/c/package.sh --debug --target TRIPLE PREFIX
```

This needs Rust 1.89 or later and a C compiler (for the TLS library,
aws-lc; some platforms also need CMake). Link against the prefix, not
`target/release`: build.rs names the shared library by `RMP_ABI_VERSION`
(SONAME `librata_rmp.so.1` on Linux, install name
`@rpath/librata_rmp.1.dylib` on macOS), and only the prefix has files by
those names. The release workflow (`.github/workflows/rmp-publish.yml`)
archives what `package.sh` makes.

## Using it

```c
#include "rata_rmp.h"

rmp_error err;
rmp_client *c = rmp_client_connect_service("RATA_MONITOR", &err); /* settings from $RATA */
rmp_reply *r = c ? rmp_client_request(c, "status", NULL, NULL, 0, &err) : NULL;
if (r && rmp_reply_status(r) == RMP_STATUS_OK) puts(rmp_reply_content(r));
rmp_reply_free(r);
rmp_client_close(c);
```

Objects are opaque pointers released by their `_free` or `_close`
function; calls that can fail return -1 or NULL and fill in an
`rmp_error`; content is JSON text; handlers may run on several threads at
once. `rata_rmp.hpp` wraps it all in RAII classes, lambdas, and
exceptions (`namespace rata::rmp`). The chapters cover the rest, with an
API summary each.

## Testing

`cargo test` builds and runs C and C++ programs against the library (on Unix,
with `cc` and `c++`, or `CC` and `CXX`):

- a C server for the conformance topics, checked with the conformance suite
  (`rmp/conformance/`);
- a C client against it;
- a C++ server and client in one program;
- the C interface from Rust (`tests/api.rs`): `info`'s program name,
  stopping a server;
- the install prefix `package.sh` makes, as a release archive holds it
  (`tests/package.rs`): its layout, the shared library's SONAME or install
  name and its exports (only `rmp_*`), and the quick starts built with
  pkg-config (shared and static) and CMake (each target) and run. A
  variant whose tool isn't installed is skipped, with a note (or fails,
  with `RMP_REQUIRE_TOOLS=1`, as in CI);
- the guides' examples in `rmp/examples/c` and `rmp/examples/cpp`: each
  quick start, each set of in-process tests, and the PRICES service run
  by rata in a scratch install with its client against it. This uses the
  `rata` and `rmp` binaries (`RATA_BIN` and `RMP_BIN`, or else it builds
  them at the repository root).

It also checks that `include/rata_rmp.h` matches the code, and that its
version macros match `Cargo.toml` (`rmp/set-version.sh` sets them). After changing
the interface, update the header with:

```sh
RATA_RMP_WRITE_HEADER=1 cargo test --test header
```

cbindgen, which generates the header, is only a test dependency (it is
MPL-2.0 licensed); nothing of it is linked into the library.
