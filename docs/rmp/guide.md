# Programming with RMP

RMP, the rata messaging protocol, lets programs ask each other for things:
a client sends a **request** on a **topic**, and a service answers with a
**reply**. This guide explains the ideas, for every language. The guide
for your language shows the code:

| Language | Guide | Package |
|---|---|---|
| Rust | [rust.md](rust.md) | `rata` on crates.io (`rata::rmp`) |
| C | [c.md](c.md) | `librata_rmp` (GitHub releases) |
| C++ | [cpp.md](cpp.md) | `librata_rmp` (`rata_rmp.hpp`) |
| Python | [python.md](python.md) | `rata-rmp` on PyPI |
| JavaScript | [js.md](js.md) | `rata-rmp` on npm |
| Java | [java.md](java.md) | `io.github.markuskimius:rata-rmp` on Maven Central |

Every language guide has the same sections in the same order, and every
code block in them is taken from an example program that CI runs (see
[Keeping the guides honest](#keeping-the-guides-honest)). They all build
the same example: **PRICES**, a service that keeps a table of prices.

The wire format, for people writing a library or debugging one, is in
[the protocol reference](../rmp.md).

Contents:

- [Requests and replies](#requests-and-replies)
- [Connecting](#connecting)
- [Sending requests](#sending-requests)
- [Serving topics](#serving-topics)
- [Warnings and errors](#warnings-and-errors)
- [Slow work](#slow-work)
- [Status](#status)
- [TLS and secrets](#tls-and-secrets)
- [Testing](#testing)
- [Running under rata](#running-under-rata)
- [Errors a client sees](#errors-a-client-sees)

## Requests and replies

A request names a topic and may carry **content**, any JSON value. A reply
has a **status**:

| Status | Meaning | The reply carries |
|---|---|---|
| `ok` | The request was carried out | `content`, any JSON value (or none) |
| `warn` | **Not** carried out, because of warnings the client may override | a list of issues |
| `error` | Not carried out, and it can't be overridden | a list of issues |

An **issue** has a `level` (`warn` or `error`), a `code` (a stable
identifier, such as `unknown_symbol`, for programs to test), a `message`
(for people; it may change), and an optional `detail` (any JSON value).

PRICES has four topics:

| Topic | Content | Returns |
|---|---|---|
| `price` | a symbol, `"AAPL"` | `{"symbol": "AAPL", "price": 187.5}`, or the error `unknown_symbol` |
| `set` | `{"symbol": "AAPL", "price": 250}` | the new price; the warning `big_move` for a change over 10%, `new_symbol` for a new symbol |
| `report` | none | `{"count": 3, "average": 242.25}`, slowly |
| `status` | none | its health; see [Status](#status) |

Every service also answers two built-in topics: `info` (its name, program,
limits, and topics) and `ping` (nothing). `rmp test PRICES info` shows
them.

## Connecting

A client connects to a service in one of two ways:

- **By name.** The library reads the rata install in `$RATA`: for every
  service in `service.toml` with a `port`, local or remote, where to reach
  it, which certificate authorities to trust, and which secret file to
  prove. (Rust reads `service.toml` itself; the other libraries read
  `work/cfg/rmp.json`, which `rata install` writes from it.) So the
  program needs only the service's name and `$RATA`. This is the usual way: the settings live in
  one place, and a program needs no change when a service moves.
- **Directly.** The program gives the host, port, TLS trust, and secret
  itself. Use it for a service outside any rata install, or in tests.

A connection is long-lived: connect once and send many requests over it.
Connecting costs a TCP connection, a TLS handshake, and a WebSocket
upgrade; a request on an open connection costs a fraction of a
millisecond.

In most libraries a connection belongs to one thread at a time (or one
task, in async code): to share one, take turns with a lock, or give each
thread its own. The Java client can be shared between threads.

## Sending requests

There are two ways to send:

- **Request and wait.** The library makes up an id, sends the request, and
  returns its reply. This is what most code needs.
- **Send now, read later.** Send several requests without waiting, then
  read the replies. Replies may come back **in any order**, so give each
  request its own `id` and match the replies by it. Ids are any string up
  to 128 bytes; the service copies them into the reply and gives them no
  other meaning.

A client waits `request_timeout` (10 s by default) for a reply, then fails
with `timeout`.

## Serving topics

A service registers a **handler** for each topic. A handler gets the
request (its content, its `ignore` list, and the secret the client
proved, if any) and returns either a value, which becomes the content of
an `ok` reply, or a reply of its own, for warnings and errors.

- **Handlers run on several threads at once.** Anything they share needs a
  lock (or an atomic, or a channel).
- **A handler that fails** (an exception, a panic, a returned error)
  gives the client a reply with the code `handler_failed`. The service
  keeps running.
- **Topic names** are letters, digits, and `_`, case-sensitive. `info` and
  `ping` are taken.
- **Settings by name.** A server, like a client, can take its settings
  from the install: where to listen, its certificate, the secrets it
  accepts, and its limits. Then `service.toml` alone decides them.

When a service stops, it sends each client an abort with the code
`shutdown` and closes the connections. Clients see the error `shutdown`,
or, if the connection is reset before they read the abort (as can happen on
Windows), `closed` or `connect_failed`. Either way, connect again.

## Warnings and errors

Use an **error** for a request that can't be carried out: bad content, an
unknown symbol. Use a **warning** for a request that *could* be carried
out but probably shouldn't without a second look: a price that moves 33%,
a query over a year of data. A warning gives the client a choice:

```text
→ set {"symbol": "AAPL", "price": 250}
← warn   big_move: AAPL moves 33%, from 187.5 to 250
→ set {"symbol": "AAPL", "price": 250}   ignore ["big_move"]
← ok     {"symbol": "AAPL", "price": 250}
```

The client sends the request again with the warning's code in `ignore`.
The service keeps nothing between the two: the second request is checked
from the start, so a different warning still stops it.

Every library has a **checks** helper for this. Check everything first,
recording each problem as a warning or an error, then ask the helper
whether to go on. It returns nothing if the request may go ahead, or the
reply to send: every error and every warning not in `ignore`, errors
first, whatever order they were found in. So a client sees all the
problems at once, not one per attempt.

Codes are your own, except for the [standard ones](../rmp.md#error-codes):
use `invalid_content` for content that doesn't fit the topic.

## Slow work

A handler that waits for anything (a database, a file, another service,
a sleep) should be registered as **slow**. Slow handlers run on a pool of
worker threads (`workers`, 2 by default), so they never hold up other
requests. Fast handlers run where the request was read, which costs
nothing extra but makes other requests wait behind them. How much a fast
handler holds up depends on the library: in Rust, C, and C++ it is every
client of the service (one network thread serves them all); in Python and
Java, the other requests on its connection; in JavaScript, everything
(one event loop), so a JavaScript handler returns a promise instead.

Each connection may have `max_inflight` requests (64 by default) waiting
at once; more get the error `busy`.

## Status

By a rata convention, a service can answer the topic `status` with how it
judges its own health:

```json
{"level": "warn", "summary": "prices stale: no change for 75s", "symbols": 3, "age_secs": 75}
```

- `level` is `ok`, `warn`, or `error`.
- `summary` is one line for people: what is wrong, worst first, or a short
  "all is well".
- Any other fields are the service's own.

The reply's own status stays `ok`: the request was carried out, and the
health is in the content.

**Why answer it.** rata-monitor asks every local service with a port for
its `status` at each sample (the `service.status` check, see the README),
so the monitor's alerts, `rata mon`, and `rata status -v` all show it. A
service that doesn't answer `status` isn't judged; one that can't be
reached, or that answers without a valid `level`, is an `error`.

Every library has a `ServiceStatus` type (C: `rmp_service_status`), a way
to register the status handler, and a client `status()` call, which fails
with `unknown_topic` when the service has no `status` topic and
`invalid_status` when its answer has no valid `level`.

A status handler should be quick: the monitor waits a few seconds at most.
Keep the numbers it needs up to date as the service works, and have the
handler only read them.

## TLS and secrets

By default, a rata install's services use **TLS** with a certificate from
the install's own certificate authority, which `rata install` creates and
renews. A client trusts the operating system's authorities plus that
authority (`work/public/ca.crt`), or, with `cert = "prod2.crt"` in
`service.toml`, only the authorities in that file. A service with TLS also
accepts plain connections, but only from the same machine.

A service may also require a **secret**: a random value both ends hold,
in a `.secret` file made by `rata secret`. The client proves it holds the
secret by answering a one-time challenge; the secret itself never crosses
the network. A wrong secret fails with `auth_invalid`; none at all, with
`auth_required`. A handler can see which secret file the client proved,
to give different clients different rights.

Connecting by name takes care of both. The README, under "Messaging",
describes the settings, and how to connect two hosts.

## Testing

Test a service in two layers:

1. **In-process tests.** Start the server inside the test, listening on
   `127.0.0.1` port 0 (the system picks a free port) with no TLS and no
   secret, and connect a client to it directly. Test each topic through
   the client, as other programs will use it: content, warnings and
   `ignore`, errors, and `status`.
2. **By hand, against the running service.** `rmp test` sends one request
   to any service by name and prints the reply:

   ```text
   $ rmp test PRICES price '"AAPL"'
   $ rmp test PRICES set '{"symbol":"AAPL","price":250}' --ignore big_move
   $ rmp test PRICES status -v
   ```

   It exits 0, 1, or 2 for a reply whose status is `ok`, `warn`, or
   `error`, and 3 if the request couldn't be made, so scripts can use it
   too.

## Running under rata

A service becomes part of a rata install with an entry in
`$RATA/core/cfg/service.toml`:

```toml
[[service]]
name   = "PRICES"
start  = "${RATA}/bin/prices"       # how rata starts it
port   = 7770                       # serves RMP here; any free port
secret = "prices.secret"            # optional: clients must prove it
```

Then:

```text
$ rata secret $RATA/core/private/prices.secret   # only with secret =
$ rata install
$ rata start PRICES
$ rata status -v PRICES
PRICES  running  4120
    rmp        port 7770 on localhost; TLS; secret prices.secret
    status     OK     3 prices, changed 2s ago
```

- **Take the settings by name** (`for_service("PRICES")` or the like), so
  `service.toml` decides the port, TLS, and secrets.
- **Stop cleanly.** `rata stop` sends SIGTERM (on Windows, CTRL_BREAK),
  waits `stop_timeout` (10 s), then kills. Catch the signal and stop the
  server, so clients get `shutdown` rather than a dropped connection.
- **The process must match `start`.** rata finds a service's process by its
  exact command line. If the program re-launches itself under another
  name (Python on macOS does), set `psline` to what the process shows;
  `rata check` lists near misses.
- **Output** goes to a new log file for each start, in `$RATA/work/log`.
- **Ports** must differ between services, and between installs on one
  machine. `rata init` gives RATA_MONITOR 7767 and RATA_CRON 7768.

Other hosts reach the service as a *remote service*: a `[[service]]`
entry without `start`, in their own `service.toml`, naming the host, the
port, the certificate to trust, and the secret to prove. Clients there
connect to it by name, the same way.

## Errors a client sees

A library raises or returns an error with a code. Codes are stable; test
them, not the messages.

| Code | Meaning | What to do |
|---|---|---|
| `connect_failed` | No connection: wrong host or port, or the service isn't running | Check `rata status`; retry later |
| `tls_mismatch` | One end uses TLS and the other doesn't | Match `cert` on both ends |
| `untrusted_cert` | The server's certificate isn't from a trusted authority | Copy its `ca.crt` and name it in `cert` |
| `cert_name` | The certificate doesn't name the host connected to | Connect by a name in it, or add one with `cert_names` |
| `auth_required`, `auth_invalid` | No secret, or the wrong one | Copy the service's `.secret` file |
| `timeout` | No reply within `request_timeout` | The reply may still come later; to be safe, connect again |
| `closed`, `shutdown` | The connection is over | Connect again |
| `unknown_topic` | The service has no such topic | |
| `busy` | Too many requests waiting on this connection | Wait for replies before sending more |
| `handler_failed` | The service failed while handling the request | See the service's log |
| `invalid_status` | A `status` answer without a valid `level` | |

The first group fails the connection or the call; the last four come back
as replies with status `error` (from `status()`, as errors).

## Keeping the guides honest

Every code block in the language guides is marked with the example file
and region it comes from, like this:

```text
<!-- example: rmp/examples/python/prices_server.py#price -->
```

The region is delimited in the file by `[doc: price]` and `[/doc]`
comments. `cargo test --test docs` fails if a block differs from its
region, if a language guide's sections differ from the others', or if a
code block in a language guide has no marker. CI runs the example programs
in every language: each one's own tests, and the PRICES service started
by rata, with the clients run against it.
