# librata_rmp: RMP for C and C++

The C interface to RMP, the rata messaging protocol
([the protocol](../../docs/rmp/reference/protocol.md)), and a header-only
C++17 wrapper. It
wraps the Rust implementation in `rata::rmp`, so C and C++ programs get the
same client and server, TLS, and secrets as rata itself.

The [C](../../docs/rmp/languages/c.md) and
[C++](../../docs/rmp/languages/cpp.md) chapters of
[the RMP book](../../docs/rmp/README.md) build an example service and its client
step by step; the programs are in [rmp/examples/c](../examples/c) and
[rmp/examples/cpp](../examples/cpp).

| File | What |
|---|---|
| `include/rata_rmp.h` | The C interface (generated from `src/lib.rs` by cbindgen) |
| `include/rata_rmp.hpp` | The C++ wrapper |
| `librata_rmp.a`, `.so`, `.dylib`, `.lib`, `.dll` | The library, static and shared |

## From a release

Each GitHub release of the rata repository tagged `rmp-vX.Y.Z` has an
archive for each platform, holding `include/`,
`lib/` (the static and shared library), and `link-flags.txt`: the system
libraries a program needs when it links the static library.

```sh
# Shared library
cc app.c -I include -L lib -lrata_rmp -o app
# Static library
cc app.c -I include lib/librata_rmp.a $(cat link-flags.txt) -o app
```

On macOS that list is `-framework Security -framework CoreFoundation
-framework IOKit -liconv` (with the system's own `-lSystem -lc -lm`). The
macOS libraries support macOS 11 and later.

## Building

```sh
cd rmp/c
cargo build --release        # target/release/librata_rmp.{a,so,dylib}
```

This needs Rust 1.89 or later and a C compiler (for the TLS library,
aws-lc; some platforms also need CMake).

Link a program against it:

```sh
cc  app.c   -I rmp/c/include -L rmp/c/target/release -lrata_rmp -o app
c++ app.cpp -std=c++17 -I rmp/c/include -L rmp/c/target/release -lrata_rmp -o app
```

With the static library, also link the system libraries Rust needs; `cargo
rustc --release --lib --crate-type staticlib -- --print native-static-libs`
lists them for your platform (this is how the release makes
`link-flags.txt`).

## C

```c
#include "rata_rmp.h"
#include <stdio.h>

int main(void) {
    rmp_error err;
    rmp_client *c = rmp_client_connect_service("RATA_MONITOR", &err); /* from $RATA */
    if (!c) { fprintf(stderr, "%s: %s\n", err.code, err.message); return 1; }
    rmp_reply *r = rmp_client_request(c, "status", NULL, NULL, 0, &err);
    if (r && rmp_reply_status(r) == RMP_STATUS_OK) puts(rmp_reply_content(r));
    rmp_reply_free(r);
    rmp_client_close(c);
    return 0;
}
```

A server:

```c
static void hello(const rmp_request *req, rmp_response *res, void *user) {
    if (rmp_request_content(req) == NULL) rmp_response_warn(res, "empty", "no name given", NULL);
    if (rmp_response_proceed(res)) rmp_response_ok(res, "\"hello\"");
}

rmp_server_options *o = rmp_server_options_new("HELLO");
rmp_server_options_listen(o, "127.0.0.1:7768", &err);
rmp_server *s = rmp_server_new(o);              /* takes over the options */
rmp_server_topic(s, "hello", hello, NULL, 0, &err);
rmp_server_start(s, &err);
/* ... */
rmp_server_free(s);                             /* stops it */
```

The `status` topic (a rata convention, not a built-in topic: a `level`
and a one-line `summary`, next to fields of the service's own; rata-monitor
asks every local service with a port for it, see docs/rmp/reference/protocol.md):

```c
static void status(rmp_service_status *st, void *user) {
    rmp_service_status_set(st, RMP_STATUS_WARN, "price feed 4s behind");
    rmp_service_status_field(st, "lag_ms", "4120");   /* any JSON value */
}
rmp_server_status(s, status, NULL, 0, &err);    /* before rmp_server_start */

rmp_service_status *got = rmp_client_status(c, &err);
if (got) printf("%d %s %s\n", rmp_service_status_level(got), rmp_service_status_summary(got),
                rmp_service_status_fields(got));   /* fields as a JSON object */
rmp_service_status_free(got);
```

A status's level uses `RMP_STATUS_OK`, `_WARN`, and `_ERROR`, the same three
words as a reply's status. A handler starts at `RMP_STATUS_OK` with an empty
summary; a field that isn't JSON, or `rmp_service_status_fail`, gives the
client `handler_failed`. `rmp_client_status` fails with `unknown_topic` when
the service offers no `status`, and `invalid_status` when its answer has no
valid level.

`rmp_server_options_for_service("NAME", &err)` takes a service's port,
listen addresses, TLS, secrets, and other settings from the rata install in
`$RATA`, so a service started by rata can serve with one call.

Conventions:

- **Objects** are opaque pointers, released by their `_free` or `_close`
  function (NULL is fine).
- **Errors:** functions that can fail return -1 or NULL and fill in an
  `rmp_error` (its `code` is one of the codes in docs/rmp/reference/protocol.md, or
  `invalid_argument` or `internal`). The `rmp_error *` may be NULL.
- **Strings** are UTF-8 and NUL-terminated; those returned by an object
  stay valid until it is freed.
- **Content** is JSON text, so you use whatever JSON library you like.
  Content that isn't valid JSON is refused (`invalid_content`) on a
  client, and turns into `handler_failed` on a server.
- **Handlers** may run on several threads at once, so they and their
  `user_data` must be thread-safe. A handler marked slow (`slow = 1`) runs
  on a worker thread and doesn't hold up other clients. Add topics before
  `rmp_server_start`; after it, adding one fails with `invalid_argument`.
- **Warnings:** add warnings and errors with `rmp_response_warn` and
  `rmp_response_error`, then act only if `rmp_response_proceed` returns 1.
  The library applies the client's `ignore` list.
- **Compatibility:** compare `rmp_abi_version()` with `RMP_ABI_VERSION` to
  check that the library matches the header.

## C++

```cpp
#include "rata_rmp.hpp"
using namespace rata::rmp;

Server s(ServerOptions("HELLO").listen("127.0.0.1:7768"));
s.topic("hello", [](const Request& req, Response& res) {
    if (!req.content()) res.warn("empty", "no name given");
    if (res.proceed()) res.ok("\"hello\"");
});

s.status([](StatusResponse& st) { st.set(Status::Warn, "price feed 4s behind").field("lag_ms", "4120"); });
s.start();

auto c = Client::connect(ClientOptions("127.0.0.1", 7768).plain());
Reply r = c.request("hello", std::string("\"world\""));
ServiceStatus st = c.status();                  // level, summary, fields_json
```

Errors throw `rata::rmp::Error` (with `code()` and `message()`); `try_connect`,
`try_request`, and `try_status` return a `Result` instead. A handler that throws gets a
`handler_failed` reply with the exception's message.

## Testing

`cargo test` builds and runs C and C++ programs against the library (on Unix,
with `cc` and `c++`, or `CC` and `CXX`):

- a C server for the conformance topics, checked with the conformance suite
  (`rmp/conformance/`);
- a C client against it;
- a C++ server and client in one program;
- the guides' examples in `rmp/examples/c` and `rmp/examples/cpp`: each
  quick start, each set of in-process tests, and the PRICES service run
  by rata in a scratch install with its client against it. This uses the
  `rata` and `rmp` binaries (`RATA_BIN` and `RMP_BIN`, or else it builds
  them at the repository root).

It also checks that `include/rata_rmp.h` matches the code. After changing
the interface, update the header with:

```sh
RATA_RMP_WRITE_HEADER=1 cargo test --test header
```

cbindgen, which generates the header, is only a test dependency (it is
MPL-2.0 licensed); nothing of it is linked into the library.
