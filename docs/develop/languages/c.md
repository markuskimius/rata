# 43. RMP in C

<!-- nav -->
[← 42. Embedding REX](../rust/embedding-rex.md) · [Contents](../../README.md) · [44. RMP in C++ →](cpp.md)
<!-- /nav -->

`librata_rmp`: a blocking client and a server for C, with the same
implementation, TLS, and secrets as rata itself (it wraps the Rust
library). This chapter builds the PRICES example service and its client;
the chapters of [Programming with RMP](../rmp/prices.md) explain the ideas
behind each section, and each section here links to its chapter there. For
C++, see [the C++ chapter](cpp.md).

The complete programs are in [rmp/examples/c](../../../rmp/examples/c):
`quickstart.c`, `prices.c` (the service's topics), `prices_server.c`,
`prices_client.c`, and `test_prices.c`. They use POSIX threads and
clocks, so they build on Linux and macOS as they are; on Windows, put a
`CRITICAL_SECTION` in place of the mutex and `Sleep` in place of
`nanosleep`.

## Install

Each GitHub release tagged `rmp-vX.Y.Z` has an archive for each platform,
`librata_rmp-X.Y.Z-TARGET.tar.gz` (`.zip` on Windows). It is an install
prefix: unpack it anywhere, or copy its folders into one such as
`/usr/local` or `/opt/rata_rmp`.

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

The pkg-config and CMake files find the rest relative to themselves, so
the folder works wherever it is. The macOS libraries support macOS 11 and
later.

### pkg-config

Point `PKG_CONFIG_PATH` at the prefix's `lib/pkgconfig` (unless it is a
prefix pkg-config already searches). `rata_rmp` links the shared
library; `rata_rmp_static` links the static one, with the system
libraries it needs:

```sh
export PKG_CONFIG_PATH=/opt/rata_rmp/lib/pkgconfig
# Shared: the program must find the library when it runs (see below).
cc app.c $(pkg-config --cflags --libs rata_rmp) -Wl,-rpath,/opt/rata_rmp/lib -o app
# Static: nothing to install next to the program.
cc app.c $(pkg-config --cflags --libs rata_rmp_static) -o app
```

`pkg-config --static --libs rata_rmp` lists the same system libraries
(its `Libs.private`), for a prefix that holds only the static library:
with both in one folder, the linker picks the shared one for
`-lrata_rmp`, which is why `rata_rmp_static` names the archive itself.

### CMake

```cmake
find_package(rata_rmp X.Y.Z REQUIRED)   # with -DCMAKE_PREFIX_PATH=/opt/rata_rmp
target_link_libraries(app PRIVATE rata_rmp::rata_rmp)   # the shared library
# or: target_link_libraries(app PRIVATE rata_rmp::static)  # the static one
```

`rata_rmp::static` brings the system libraries with it, and CMake sets
the rpath of a program it builds to the shared library's folder. Before
1.0, a version is compatible as Cargo's are: `find_package(rata_rmp
0.0.7)` accepts only 0.0.7, and `0.2.1` accepts 0.2.1 and later 0.2
releases; from 1.0, the same major version.

### Finding the shared library

The shared library is named by its interface version, `RMP_ABI_VERSION`:
`librata_rmp.so.1` is its SONAME on Linux, and `@rpath/librata_rmp.1.dylib`
its install name on macOS. A program records that name when it links, and
looks for it when it starts; a program built against version 1 runs with
any library that keeps the name.

- **Give the program an rpath** (`-Wl,-rpath,DIR`, DIR being the
  prefix's `lib`), or install the library where the system looks. On
  macOS, the `@rpath` name needs an rpath.
- **Link a service statically**, or with an rpath: rata starts a service
  with its own environment, so a library found through `LD_LIBRARY_PATH`
  or `DYLD_LIBRARY_PATH` in your shell isn't found under rata.

### Windows

The `.zip` holds `bin\rata_rmp.dll`; `lib\rata_rmp.lib`, its import
library; and `lib\rata_rmp_static.lib`, the static library. Link
`rata_rmp.lib` and put `rata_rmp.dll` next to the program (or on `PATH`),
or link `rata_rmp_static.lib` and the system libraries that
`rata_rmp_static.pc` lists. CMake's targets do either.

### Versions

`rata_rmp.h` defines `RATA_RMP_VERSION_MAJOR`, `_MINOR`, `_PATCH`, and
`RATA_RMP_VERSION_STRING` (such as `"X.Y.Z"`), the version it comes from;
`rmp_version()` returns the library's. `rmp_abi_version()` returns the
interface version, to compare with `RMP_ABI_VERSION`.

### From source

With Rust 1.89 or later, a C compiler, and on some platforms CMake (for
the TLS library), `package.sh` builds the library and makes the same
prefix as a release archive:

```sh
rmp/c/package.sh /opt/rata_rmp        # a release build for this machine
rmp/c/package.sh --target x86_64-unknown-linux-gnu /tmp/rata_rmp
```

Use the prefix rather than `rmp/c/target/release`: the libraries there
have cargo's names, not the ones a program records. The examples here
need `-pthread`. To build them:

```sh
cd rmp/examples/c
export PKG_CONFIG_PATH=/opt/rata_rmp/lib/pkgconfig
cc prices.c prices_server.c -pthread $(pkg-config --cflags --libs rata_rmp_static) -o prices_server
cc prices_client.c $(pkg-config --cflags --libs rata_rmp_static) -o prices_client
```

To connect to services by name, set `RATA` to the rata install (the
folder `rata init` made).

## Quick start

A service with one topic, run by hand:

<!-- example: rmp/examples/c/quickstart.c#server -->
```c
#include "rata_rmp.h"

/* Content is JSON text. A name arrives as a string, "world" with its
 * quotes, so the reply goes inside them: "hello, world". */
static void hello(const rmp_request *req, rmp_response *res, void *user_data) {
    (void)user_data;
    const char *name = rmp_request_content(req);
    if (!name || name[0] != '"') {
        rmp_response_error(res, "invalid_content", "send a name", NULL);
        return;
    }
    size_t len = strlen(name) + 8;
    char *reply = malloc(len);
    snprintf(reply, len, "\"hello, %s", name + 1);
    rmp_response_ok(res, reply); /* copies it */
    free(reply);
}

static rmp_server *serve(const char *addr, rmp_error *err) {
    rmp_server_options *o = rmp_server_options_new("HELLO");
    if (rmp_server_options_listen(o, addr, err) != 0) {
        rmp_server_options_free(o);
        return NULL;
    }
    rmp_server *s = rmp_server_new(o); /* takes over the options */
    if (rmp_server_topic(s, "hello", hello, NULL, 0, err) != 0 || rmp_server_start(s, err) != 0) {
        rmp_server_free(s);
        return NULL;
    }
    return s; /* serves on its own threads until rmp_server_free */
}
```

And a client for it:

<!-- example: rmp/examples/c/quickstart.c#client -->
```c
rmp_client_options *o = rmp_client_options_new("127.0.0.1", (uint16_t)port);
rmp_client *client = rmp_client_connect(o, &err);
rmp_client_options_free(o);
rmp_reply *reply = client ? rmp_client_request(client, "hello", "\"world\"", NULL, 0, &err) : NULL;
if (!reply) {
    fprintf(stderr, "%s (%s)\n", err.message, err.code);
    return 1;
}
if (rmp_reply_status(reply) == RMP_STATUS_OK)
    printf("ok %s\n", rmp_reply_content(reply)); /* ok "hello, world" */
rmp_reply_free(reply);
rmp_client_close(client);
```

Content is **JSON text**, both ways: the client sends `"\"world\""`, a
JSON string, and the reply's content is `"hello, world"`, quotes and all.
librata_rmp checks that it is valid JSON, and leaves reading and writing
it to you, with whatever JSON library you like. The PRICES examples carry
a small reader, [json_lite.h](../../../rmp/examples/c/json_lite.h), so they
need nothing else; it is not part of the library.

The conventions, for every call:

- **Objects** are opaque pointers, released by their `_free` or `_close`
  function; NULL is fine to release.
- **Errors:** a call that can fail returns -1 or NULL and fills in an
  `rmp_error` (`code`, one of the codes in [the
  guide](../../reference/rmp-errors.md) or `invalid_argument`, and
  `message`). The `rmp_error *` may be NULL.
- **Strings** are UTF-8 and NUL-terminated. Those an object returns stay
  valid until it is freed; the library copies the ones you pass it.

The rest of this chapter builds something closer to a real service.

## Connecting

([The ideas](../rmp/connecting.md).) By name, with the settings `rata
install` wrote for PRICES:

<!-- example: rmp/examples/c/prices_client.c#connect -->
```c
/* Connect to PRICES with its settings from the rata install in $RATA:
 * host, port, TLS, and the secret to prove. */
static rmp_client *connect_by_name(rmp_error *err) {
    return rmp_client_connect_service("PRICES", err);
}
```

Directly, with the options written out. This connects to the same
service; the TLS and secret settings are what connecting by name would
have used:

<!-- example: rmp/examples/c/prices_client.c#connect-direct -->
```c
/* A client proves the first secret in a .secret file: its first line that
 * isn't blank or a # comment. */
static int first_secret(const char *path, char *out, size_t len) {
    FILE *f = fopen(path, "r");
    char line[256];
    int found = -1;
    while (f && found != 0 && fgets(line, sizeof line, f)) {
        char *s = line;
        size_t n;
        while (*s == ' ' || *s == '\t') s++;
        for (n = strlen(s); n > 0 && strchr(" \t\r\n", s[n - 1]); n--) s[n - 1] = '\0';
        if (n > 0 && *s != '#' && n < len) {
            memcpy(out, s, n + 1);
            found = 0;
        }
    }
    if (f) fclose(f);
    return found;
}

/* The same connection, with the options written out. */
static rmp_client *connect_direct(unsigned short port, rmp_error *err) {
    const char *rata = getenv("RATA");
    char public_dir[1024], secret_file[1024], secret[128];
    if (!rata) {
        snprintf(err->code, sizeof err->code, "invalid_argument");
        snprintf(err->message, sizeof err->message, "RATA is not set");
        return NULL;
    }
    snprintf(public_dir, sizeof public_dir, "%s/work/public", rata);
    snprintf(secret_file, sizeof secret_file, "%s/work/private/prices.secret", rata);
    if (first_secret(secret_file, secret, sizeof secret) != 0) {
        snprintf(err->code, sizeof err->code, "invalid_argument");
        snprintf(err->message, sizeof err->message, "no secret in %.200s", secret_file);
        return NULL;
    }

    rmp_client_options *o = rmp_client_options_new("localhost", port);
    rmp_client *client = NULL;
    /* TLS: the OS's authorities, plus ca.crt in this install's own folder. */
    if (rmp_client_options_trust_default(o, public_dir, err) == 0 &&
        rmp_client_options_secret(o, secret, err) == 0) {
        rmp_client_options_timeouts(o, 0, 5000); /* the reply timeout, in ms; 0 keeps the default */
        client = rmp_client_connect(o, err);
    }
    rmp_client_options_free(o); /* the client keeps what it needs */
    return client;
}
```

`rmp_client_options_new(host, port)` starts with no TLS and no secret.
Then: `rmp_client_options_trust_default(o, own_dir, err)` (TLS, trusting
the system's authorities and `ca.crt` in `own_dir`, which may be NULL),
`_trust_file(o, ca_file, err)` (TLS, trusting only that file's
authorities), `_plain(o)`, `_secret(o, text, err)` (the secret's text,
`rmp1_…`), `_timeouts(o, connect_ms, request_ms)` (5000 and 10000; 0
keeps a value), and `_partition(o, letter)` (for generated ids). The
client copies what it needs, so free the options after connecting.

`rmp_client_close` closes the connection and frees the client. Use a
client from one thread at a time.

## Sending requests

([The ideas](../rmp/sending-requests.md).) `rmp_client_request(c, topic,
content, ignore, n_ignore, err)` sends a request and waits for its reply.
`content` is JSON text, or NULL to send none; `ignore` is an array of
`n_ignore` warning codes (NULL and 0 for none).

<!-- example: rmp/examples/c/prices_client.c#price -->
```c
static void print_issues(const char *what, const rmp_reply *reply) {
    for (size_t i = 0; i < rmp_reply_issue_count(reply); i++) {
        rmp_issue issue;
        rmp_reply_issue(reply, i, &issue);
        printf("%s: %s: %s (%s)\n", what, rmp_level_name(issue.level), issue.message,
               issue.code);
    }
}

/* 0, or -1 if there was no reply (err says why). */
static int show_price(rmp_client *client, const char *symbol, rmp_error *err) {
    char content[64];
    double price;
    json_quote(symbol, content, sizeof content); /* AAPL as JSON: "AAPL" */
    rmp_reply *reply = rmp_client_request(client, "price", content, NULL, 0, err);
    if (!reply) return -1;
    if (rmp_reply_status(reply) == RMP_STATUS_OK &&
        json_number(json_field(rmp_reply_content(reply), "price"), &price) == 0) {
        printf("%s: %.15g\n", symbol, price);
    } else {
        print_issues(symbol, reply);
    }
    rmp_reply_free(reply);
    return 0;
}
```

A reply has `rmp_reply_status` (`RMP_STATUS_OK`, `_WARN`, or `_ERROR`),
`rmp_reply_content` (JSON text, or NULL if there is none),
`rmp_reply_issue_count` and `rmp_reply_issue(r, i, &issue)` (an
`rmp_issue`: `level`, `code`, `message`, `detail_json`, which may be
NULL), `rmp_reply_topic`, and `rmp_reply_id`. Its strings belong to it:
copy what you keep before `rmp_reply_free`.

To have several requests in flight, `rmp_client_send` them, then
`rmp_client_recv` the replies, which come back in any order. Each request
gets an id of its own; here, the symbol:

<!-- example: rmp/examples/c/prices_client.c#pipeline -->
```c
/* Send every request first, then read the replies. They may come back in
 * any order, so each request gets its own id: the symbol. */
static int show_prices(rmp_client *client, const char *const *symbols, size_t n, rmp_error *err) {
    char content[64];
    for (size_t i = 0; i < n; i++) {
        json_quote(symbols[i], content, sizeof content);
        if (rmp_client_send(client, "price", symbols[i], content, NULL, 0, err) != 0) return -1;
    }
    double *prices = calloc(n, sizeof *prices);
    for (size_t got = 0; got < n; got++) {
        rmp_reply *reply = rmp_client_recv(client, err);
        if (!reply) {
            free(prices);
            return -1;
        }
        for (size_t i = 0; i < n; i++)
            if (rmp_reply_id(reply) && strcmp(rmp_reply_id(reply), symbols[i]) == 0)
                json_number(json_field(rmp_reply_content(reply), "price"), &prices[i]);
        rmp_reply_free(reply);
    }
    for (size_t i = 0; i < n; i++) printf("%s%s %.15g", i ? ", " : "", symbols[i], prices[i]);
    printf("\n");
    free(prices);
    return 0;
}
```

Anything that keeps a request from getting a reply (no connection, a
wrong secret, a timeout, the service stopping) returns NULL (or -1) with
the error's code in `err`; see [Errors a client sees](../../reference/rmp-errors.md).
Replies with status `warn` or `error` are not failures: they are answers.
The client's `main`:

<!-- example: rmp/examples/c/prices_client.c#main -->
```c
int main(int argc, char **argv) {
    int confirmed = 0, direct = 0;
    for (int i = 1; i < argc; i++) {
        if (strcmp(argv[i], "--yes") == 0) confirmed = 1;
        if (strcmp(argv[i], "--direct") == 0 && i + 1 < argc) direct = atoi(argv[++i]);
    }
    static const char *const symbols[] = {"AAPL", "MSFT", "NVDA"};
    rmp_error err;
    rmp_client *client = direct ? connect_direct((unsigned short)direct, &err) : connect_by_name(&err);
    rmp_reply *report = NULL;
    int ok = client && show_price(client, "AAPL", &err) == 0 && show_price(client, "XYZ", &err) == 0 &&
             set_price(client, "AAPL", 250.0, confirmed, &err) == 0 && show_prices(client, symbols, 3, &err) == 0 &&
             (report = rmp_client_request(client, "report", NULL, NULL, 0, &err)) != NULL;
    if (ok) {
        printf("report: %s\n", rmp_reply_content(report));
        ok = show_status(client, &err) == 0;
    }
    rmp_reply_free(report);
    rmp_client_close(client);
    if (!ok) {
        fprintf(stderr, "PRICES: %s (%s)\n", err.message, err.code);
        return 1;
    }
    return 0;
}
```

## Serving topics

([The ideas](../rmp/serving-topics.md).) The service's state, which every
handler shares, has its own lock, because handlers run on several threads
at once:

<!-- example: rmp/examples/c/prices.h#state -->
```c
/* The service's state. Handlers run on several threads at once, so every
 * use of it holds the lock. */
struct prices {
    pthread_mutex_t lock;
    size_t count;
    struct {
        char symbol[SYMBOL_MAX];
        double price;
    } table[PRICES_MAX];
    double changed; /* when the table last changed: now_secs() */
};
```

A server takes an `rmp_server_options`. In the service, they come from
`rata install`'s settings, by name (`rmp_server_options_for_service`, see
[Running under rata](#running-under-rata)); in tests, they are written out
(`rmp_server_options_new`, then `_listen`). `rmp_server_new` takes the
options over, and `rmp_server_topic` registers a handler for a topic,
with a `user_data` pointer it passes along; here, the state:

<!-- example: rmp/examples/c/prices.c#server -->
```c
rmp_server *make_server(rmp_server_options *options, struct prices *p, rmp_error *err) {
    /* What `info` reports as the program. */
    if (rmp_server_options_program(options, "prices-example 1.0", err) != 0) {
        rmp_server_options_free(options);
        return NULL;
    }
    rmp_server *server = rmp_server_new(options); /* takes over the options */
    if (rmp_server_topic(server, "price", price, p, 0, err) != 0 ||
        rmp_server_topic(server, "set", set_price, p, 0, err) != 0 ||
        rmp_server_topic(server, "report", report, p, 1, err) != 0 || /* slow */
        rmp_server_status(server, status, p, 0, err) != 0) {
        rmp_server_free(server);
        return NULL;
    }
    return server;
}
```

A handler gets the `rmp_request` (`rmp_request_content`, JSON text or
NULL; `rmp_request_id`; `rmp_request_ignored(req, code)`;
`rmp_request_secret`: the name of the secret file the client proved, or
NULL) and fills in the `rmp_response`: `rmp_response_ok(res, json)` for an
`ok` reply (NULL for no content), or `rmp_response_error(res, code,
message, detail_json)` for an error. Both copy their arguments.

<!-- example: rmp/examples/c/prices.c#price -->
```c
static void price(const rmp_request *req, rmp_response *res, void *user_data) {
    struct prices *p = user_data;
    char symbol[SYMBOL_MAX], out[256];
    /* The content is JSON text: here, a string such as "AAPL", quotes and all. */
    if (json_string(rmp_request_content(req), symbol, sizeof symbol) != 0) {
        rmp_response_error(res, "invalid_content", "send a symbol, such as \"AAPL\"", NULL);
        return;
    }
    pthread_mutex_lock(&p->lock);
    int row = find(p, symbol);
    double value = row < 0 ? 0 : p->table[row].price;
    pthread_mutex_unlock(&p->lock);
    if (row < 0) {
        char message[SYMBOL_MAX + 32], quoted[6 * SYMBOL_MAX + 3], detail[sizeof quoted + 16];
        snprintf(message, sizeof message, "no price for %s", symbol);
        json_quote(symbol, quoted, sizeof quoted);
        snprintf(detail, sizeof detail, "{\"symbol\":%s}", quoted);
        rmp_response_error(res, "unknown_symbol", message, detail);
        return;
    }
    price_json(symbol, value, out, sizeof out);
    rmp_response_ok(res, out);
}
```

- A handler that fills in nothing answers `ok` with no content.
- Content or a detail that isn't valid JSON gives the client
  `handler_failed`, and the server goes on.
- A handler must return: there are no exceptions to catch, and a crash in
  a handler crashes the service.

`rmp_server_start` listens and returns; the server runs on its own
threads until `rmp_server_stop` or `rmp_server_free` stops it (stop
leaves the server to free later; a stopped server can't start again).
Register every topic before starting (afterwards, it fails with
`invalid_argument`).

`make_server` also sets what `info` reports as the program, with
`rmp_server_options_program(options, "prices-example 1.0", err)`; by
default it is `rata-rmp X.Y.Z (c)`, the library's version. It works on
options from `rmp_server_options_for_service` too.

## Warnings and errors

([The ideas](../rmp/warnings-and-errors.md).) The `rmp_response` is the
checks helper: add each problem with `rmp_response_warn` or
`rmp_response_error`, then go ahead only if `rmp_response_proceed`
returns 1 (no errors, and the client ignored every warning). The library
replies with every error, and every warning the client didn't ignore.

<!-- example: rmp/examples/c/prices.c#set -->
```c
static void set_price(const rmp_request *req, rmp_response *res, void *user_data) {
    struct prices *p = user_data;
    const char *content = rmp_request_content(req); /* NULL if there is none */
    char symbol[SYMBOL_MAX], message[256], out[256];
    double value;
    if (json_string(json_field(content, "symbol"), symbol, sizeof symbol) != 0 ||
        json_number(json_field(content, "price"), &value) != 0 || !(value > 0)) {
        rmp_response_error(res, "invalid_content", "send {\"symbol\": ..., \"price\": ...} with a positive price", NULL);
        return;
    }
    pthread_mutex_lock(&p->lock);
    int row = find(p, symbol);
    if (row < 0 && p->count == PRICES_MAX) {
        rmp_response_error(res, "table_full", "no room for another symbol", NULL);
    } else if (row < 0) {
        snprintf(message, sizeof message, "%s has no price yet", symbol);
        rmp_response_warn(res, "new_symbol", message, NULL);
    } else {
        double old = p->table[row].price, move = (value - old) / old;
        if (move < 0) move = -move;
        if (move > 0.10) {
            snprintf(message, sizeof message, "%s moves %.0f%%, from %.15g to %.15g", symbol, move * 100, old, value);
            rmp_response_warn(res, "big_move", message, NULL);
        }
    }
    /* 1 if there are no errors, and the client ignored every warning. */
    if (rmp_response_proceed(res)) {
        if (row < 0) {
            row = (int)p->count++;
            snprintf(p->table[row].symbol, SYMBOL_MAX, "%s", symbol);
        }
        p->table[row].price = value;
        p->changed = now_secs();
        price_json(symbol, value, out, sizeof out);
        rmp_response_ok(res, out);
    }
    pthread_mutex_unlock(&p->lock);
}
```

The client shows the warnings and, if the user agrees, sends the request
again with their codes in `ignore`:

<!-- example: rmp/examples/c/prices_client.c#set -->
```c
static int set_price(rmp_client *client, const char *symbol, double price, int confirmed, rmp_error *err) {
    char quoted[64], content[128];
    json_quote(symbol, quoted, sizeof quoted);
    snprintf(content, sizeof content, "{\"symbol\":%s,\"price\":%.15g}", quoted, price);
    rmp_reply *reply = rmp_client_request(client, "set", content, NULL, 0, err);
    if (reply && rmp_reply_status(reply) == RMP_STATUS_WARN) {
        /* Not carried out. If the user agrees, send it again, ignoring the warnings. */
        print_issues(symbol, reply);
        if (!confirmed) {
            rmp_reply_free(reply);
            return 0;
        }
        const char *ignore[8];
        size_t n = 0;
        rmp_issue issue;
        for (; n < 8 && rmp_reply_issue(reply, n, &issue) == 0; n++) ignore[n] = issue.code;
        rmp_reply *again = rmp_client_request(client, "set", content, ignore, n, err);
        rmp_reply_free(reply); /* the codes in `ignore` belong to it: free it after */
        reply = again;
    }
    if (!reply) return -1;
    double now;
    if (rmp_reply_status(reply) == RMP_STATUS_OK && json_number(json_field(rmp_reply_content(reply), "price"), &now) == 0)
        printf("%s: set to %.15g\n", symbol, now);
    else
        print_issues(symbol, reply);
    rmp_reply_free(reply);
    return 0;
}
```

## Slow work

([The ideas](../rmp/slow-work.md).) One network thread reads every
connection, and runs a handler there unless it is registered slow (`slow`
= 1 in `rmp_server_topic`); slow handlers run on a pool of worker threads
(2 by default, `rmp_server_options_workers` to change it). A fast handler
that waits holds up every client of the service, so register anything
that waits as slow:

<!-- example: rmp/examples/c/prices.c#report -->
```c
static void report(const rmp_request *req, rmp_response *res, void *user_data) {
    (void)req;
    struct prices *p = user_data;
    struct timespec nap = {0, 200 * 1000 * 1000};
    nanosleep(&nap, NULL); /* stands for slow work: a database, a file, another service */
    pthread_mutex_lock(&p->lock);
    size_t count = p->count;
    double sum = 0;
    for (size_t i = 0; i < count; i++) sum += p->table[i].price;
    pthread_mutex_unlock(&p->lock);
    double average = count ? (double)(long long)(sum / (double)count * 100 + 0.5) / 100 : 0;
    char out[128];
    snprintf(out, sizeof out, "{\"count\":%zu,\"average\":%.15g}", count, average);
    rmp_response_ok(res, out);
}
```

## Status

([The ideas](../rmp/status.md).) `rmp_server_status(server, handler,
user_data, slow, err)` registers the status handler. It gets an
`rmp_service_status`, which starts at `RMP_STATUS_OK` with an empty
summary: `rmp_service_status_set(st, level, summary)` sets both, and
`rmp_service_status_field(st, name, json)` adds a field of the service's
own, as JSON text.

<!-- example: rmp/examples/c/prices.c#status -->
```c
static void status(rmp_service_status *st, void *user_data) {
    struct prices *p = user_data;
    pthread_mutex_lock(&p->lock);
    size_t count = p->count;
    double age = now_secs() - p->changed;
    pthread_mutex_unlock(&p->lock);
    char summary[128], number[32];
    if (age > STALE_AFTER) {
        snprintf(summary, sizeof summary, "prices stale: no change for %.0fs", age);
        rmp_service_status_set(st, RMP_STATUS_WARN, summary);
    } else {
        snprintf(summary, sizeof summary, "%zu prices, changed %.0fs ago", count, age);
        rmp_service_status_set(st, RMP_STATUS_OK, summary);
    }
    snprintf(number, sizeof number, "%zu", count);
    rmp_service_status_field(st, "symbols", number); /* any JSON value */
    snprintf(number, sizeof number, "%.0f", age);
    rmp_service_status_field(st, "age_secs", number);
}
```

A field that isn't JSON, or `rmp_service_status_fail(st, message)`, gives
the client `handler_failed`.

`rmp_client_status` returns the service's `rmp_service_status`
(`rmp_service_status_level`, `_summary`, and `_fields`, a JSON object), to
release with `rmp_service_status_free`; or NULL, with `unknown_topic` if
the service has no `status` topic, `invalid_status` if its answer has no
valid level. `rmp_status_name(level)` gives the level's name (`ok`,
`warn`, or `error`), as `rmp_level_name` does an issue's.

<!-- example: rmp/examples/c/prices_client.c#status -->
```c
static int show_status(rmp_client *client, rmp_error *err) {
    rmp_service_status *st = rmp_client_status(client, err);
    if (!st) {
        if (strcmp(err->code, "unknown_topic") != 0) return -1;
        printf("PRICES has no status topic\n");
        return 0;
    }
    printf("status: %s %s %s\n", rmp_status_name(rmp_service_status_level(st)), rmp_service_status_summary(st),
           rmp_service_status_fields(st));
    rmp_service_status_free(st);
    return 0;
}
```

## TLS and secrets

([The ideas](../../rmp/tls-and-secrets.md).) By name, both come from `rata
install`'s settings, on both ends. Written out:

- Client: `rmp_client_options_trust_default(o, own_dir, err)` trusts the
  system's authorities and `ca.crt` in `own_dir`;
  `rmp_client_options_trust_file(o, "/path/ca.crt", err)` trusts only that
  file's; with neither, or after `rmp_client_options_plain(o)`, there is
  no TLS. `rmp_client_options_secret(o, text, err)` takes the secret's
  text (the first one in the file; see `first_secret` under
  [Connecting](#connecting)).
- Server: `rmp_server_options_tls_files(o, cert_file, key_file, err)` (PEM
  files) and `rmp_server_options_secret(o, name, text, err)`, once per
  secret accepted; `name` is what `rmp_request_secret` reports.
- `rmp_new_secret(buf, len)` writes a new secret's text (at least 49
  bytes).

## Testing

([The ideas](../rmp/testing.md).) `test_prices.c` starts the server for
each test, on a free port with no TLS or secret, and checks each topic
through a client:

<!-- example: rmp/examples/c/test_prices.c#test -->
```c
struct fixture {
    struct prices prices;
    rmp_server *server;
    rmp_client *client;
};

/* Port 0: the system picks a free port. No TLS and no secret. */
static int set_up(struct fixture *f) {
    rmp_error err;
    prices_init(&f->prices);
    rmp_server_options *o = rmp_server_options_new("PRICES");
    rmp_server_options_listen(o, "127.0.0.1:0", &err);
    f->server = make_server(o, &f->prices, &err);
    if (!f->server || rmp_server_start(f->server, &err) != 0) return -1;
    rmp_client_options *co = rmp_client_options_new("127.0.0.1", rmp_server_port(f->server, 0));
    f->client = rmp_client_connect(co, &err);
    rmp_client_options_free(co);
    return f->client ? 0 : -1;
}

static void tear_down(struct fixture *f) {
    rmp_client_close(f->client);
    rmp_server_free(f->server);
    pthread_mutex_destroy(&f->prices.lock);
}

/* The reply's status and first issue's code ("" if none), for checks. */
static rmp_status ask(struct fixture *f, const char *topic, const char *content, const char *ignore, char *code,
                      char *body, size_t body_len) {
    rmp_reply *r = rmp_client_request(f->client, topic, content, &ignore, ignore ? 1 : 0, NULL);
    rmp_issue issue;
    rmp_status st = r ? rmp_reply_status(r) : RMP_STATUS_ERROR;
    snprintf(code, 32, "%s", r && rmp_reply_issue(r, 0, &issue) == 0 ? issue.code : "");
    if (body) snprintf(body, body_len, "%s", r && rmp_reply_content(r) ? rmp_reply_content(r) : "");
    rmp_reply_free(r);
    return st;
}

static double price_of(struct fixture *f, const char *symbol_json) {
    char code[32], body[256];
    double price = -1;
    ask(f, "price", symbol_json, NULL, code, body, sizeof body);
    json_number(json_field(body, "price"), &price);
    return price;
}

static void test_price(struct fixture *f) {
    char code[32], body[256];
    CHECK(ask(f, "price", "\"AAPL\"", NULL, code, body, sizeof body) == RMP_STATUS_OK);
    CHECK(strcmp(body, "{\"symbol\":\"AAPL\",\"price\":187.5}") == 0);
}

static void test_unknown_symbol(struct fixture *f) {
    char code[32];
    CHECK(ask(f, "price", "\"XYZ\"", NULL, code, NULL, 0) == RMP_STATUS_ERROR);
    CHECK(strcmp(code, "unknown_symbol") == 0);
}

static void test_big_move_needs_confirming(struct fixture *f) {
    const char *change = "{\"symbol\": \"AAPL\", \"price\": 250}";
    char code[32];
    CHECK(ask(f, "set", change, NULL, code, NULL, 0) == RMP_STATUS_WARN);
    CHECK(strcmp(code, "big_move") == 0);
    CHECK(price_of(f, "\"AAPL\"") == 187.5); /* unchanged */

    CHECK(ask(f, "set", change, "big_move", code, NULL, 0) == RMP_STATUS_OK);
    CHECK(price_of(f, "\"AAPL\"") == 250);
}

static void test_status(struct fixture *f) {
    rmp_service_status *st = rmp_client_status(f->client, NULL);
    CHECK(st && rmp_service_status_level(st) == RMP_STATUS_OK);
    rmp_service_status_free(st);

    pthread_mutex_lock(&f->prices.lock);
    f->prices.changed = now_secs() - STALE_AFTER - 1;
    pthread_mutex_unlock(&f->prices.lock);
    st = rmp_client_status(f->client, NULL);
    CHECK(st && rmp_service_status_level(st) == RMP_STATUS_WARN);
    CHECK(st && strstr(rmp_service_status_summary(st), "stale") != NULL);
    rmp_service_status_free(st);
}
```

```sh
cd rmp/examples/c
cc prices.c test_prices.c -pthread $(pkg-config --cflags --libs rata_rmp_static) -o test_prices
./test_prices
```

`make_server` builds the server without starting it or reading `$RATA`,
which is what lets the tests run it with their own options and state.
Freeing the server (`rmp_server_free`) waits for its threads, so a test
can free its state right after.

## Running under rata

([The ideas](../rmp/running-under-rata.md).) The program takes its settings
by name, starts the server, and waits for `rata stop`:

<!-- example: rmp/examples/c/prices_server.c#main -->
```c
static volatile sig_atomic_t stopping = 0;

static void on_stop(int sig) {
    (void)sig;
    stopping = 1;
}

int main(void) {
    static struct prices prices;
    rmp_error err;
    prices_init(&prices);
    rmp_server_options *options = rmp_server_options_for_service("PRICES", &err); /* settings from $RATA */
    rmp_server *server = options ? make_server(options, &prices, &err) : NULL;
    if (!server || rmp_server_start(server, &err) != 0) {
        fprintf(stderr, "PRICES: %s (%s)\n", err.message, err.code);
        rmp_server_free(server);
        return 1;
    }

    signal(SIGTERM, on_stop); /* `rata stop` on Unix */
    signal(SIGINT, on_stop);  /* Ctrl-C */
#ifdef SIGBREAK
    signal(SIGBREAK, on_stop); /* `rata stop` on Windows */
#endif

    printf("PRICES serving on port %u\n", (unsigned)rmp_server_port(server, 0));
    fflush(stdout); /* the log is a file, so stdout is buffered */
    struct timespec nap = {0, 200 * 1000 * 1000};
    while (!stopping) nanosleep(&nap, NULL);

    rmp_server_free(server); /* stops it: clients get an abort with `shutdown` */
    printf("PRICES stopped\n");
    return 0;
}
```

A signal handler may only set a flag, so the main thread checks it every
200 ms. A signal also cuts `nanosleep` short, so the wait is shorter
still.

In `$RATA/core/cfg/service.toml`, with the program copied to
`$RATA/bin`:

```toml
[[service]]
name   = "PRICES"
start  = "${RATA}/bin/prices_server"
port   = 7770
secret = "prices.secret"
```

Then `rata secret $RATA/core/private/prices.secret`, `rata install`, and
`rata start PRICES`. `rmp test PRICES status` and `rata status -v PRICES`
show its status:

```text
$ rata status -v PRICES
PRICES  running  20125
    match      /home/me/rata/bin/prices_server
    pid 20125  /home/me/rata/bin/prices_server
    log        work/log/PRICES_20261225_223756.0.log
    rmp        port 7770 on localhost; TLS; secret prices.secret
    status     OK     3 prices, changed 1s ago
```

- **stdout is a file** under rata (the service's log), so C buffers it:
  `fflush(stdout)` after a line you want to see now.
- **The shared library** must be found without your shell's environment;
  see [Install](#install).

## API summary

| | |
|---|---|
| `rmp_client_connect(opts, err)`, `rmp_client_connect_service(name, err)` | Connect directly, or by name from `$RATA` |
| `rmp_client_request(c, topic, json, ignore, n, err)` | Send and wait: an `rmp_reply *` |
| `rmp_client_send(c, topic, id, json, ignore, n, err)`, `rmp_client_recv(c, err)` | Several in flight; replies in any order |
| `rmp_client_status(c, err)` | The service's `rmp_service_status *` |
| `rmp_client_close(c)` | Close and free |
| `rmp_reply_status`, `_content`, `_issue_count`, `_issue`, `_id`, `_topic`, `rmp_reply_free` | A reply |
| `rmp_client_options_new(host, port)`, `_trust_default`, `_trust_file`, `_plain`, `_secret`, `_timeouts`, `_partition`, `_free` | How to connect |
| `rmp_server_new(opts)`, `rmp_server_start(s, err)`, `rmp_server_port(s, i)`, `rmp_server_stop(s, err)`, `rmp_server_free(s)` | Run a server; stop, or free, stops it |
| `rmp_server_topic(s, name, handler, user_data, slow, err)` | Register a handler: `(req, res, user_data)` |
| `rmp_server_status(s, handler, user_data, slow, err)` | Register the status handler: `(st, user_data)` |
| `rmp_server_options_new(service)`, `_for_service(name, err)`, `_listen`, `_program`, `_tls_files`, `_secret`, `_limits`, `_workers`, `_busy_poll`, `_handshake_timeout`, `_free` | How to serve |
| `rmp_request_content`, `_id`, `_topic`, `_secret`, `_ignored(req, code)` | The request, in a handler |
| `rmp_response_warn(res, code, msg, detail)`, `_error(…)`, `_proceed(res)`, `_ok(res, json)` | Collect problems; answer |
| `rmp_service_status_set(st, level, summary)`, `_field(st, name, json)`, `_fail(st, msg)` | A status, in its handler |
| `rmp_service_status_level`, `_summary`, `_fields`, `_free` | A status a client got |
| `rmp_error` (`code`, `message`) | Every failure |
| `rmp_new_secret(buf, len)` | A new secret's text |
| `rmp_status_name(status)`, `rmp_level_name(level)` | `"ok"`, `"warn"`, `"error"` |
| `rmp_version()`, `RATA_RMP_VERSION_STRING`, `_MAJOR`, `_MINOR`, `_PATCH` | The library's version, and the header's |
| `rmp_abi_version()`, `RMP_ABI_VERSION` | Check the library matches the header |

<!-- nav -->
[← 42. Embedding REX](../rust/embedding-rex.md) · [Contents](../../README.md) · [44. RMP in C++ →](cpp.md)
<!-- /nav -->
