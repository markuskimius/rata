# 33. What RMP is

<!-- nav -->
[← Part III. The Rata Messaging Protocol (RMP)](README.md) · [Contents](../README.md) · [34. RMP services in a rata install →](services.md)
<!-- /nav -->

**RMP**, the rata messaging protocol, lets programs ask each other for
things: a client sends a **request** on a **topic**, and a service answers
with a **reply**. Requests and replies are JSON, carried over WebSocket,
with TLS by default. rata's own services speak it, the `rmp` command
speaks it, and there is a library for each of Rust, C, C++, Python,
JavaScript, and Java.

This chapter explains the ideas: what a request and a reply hold, the
topics every service answers, and where rata itself uses RMP. Writing
programs that use it is [Part IV](../develop/README.md).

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

A warning is a question back to the client: the request could be carried
out, but probably shouldn't be without a second look. To go ahead, the
client sends the same request again and lists the warning's code in
`ignore`. With the example service PRICES, which keeps a table of prices
(it is built in [Part IV](../develop/rmp/prices.md)), a change of more
than 10% is a warning:

```console
$ rmp test PRICES set '{"symbol":"AAPL","price":250}'
warning: AAPL moves 33%, from 187.5 to 250 (big_move)
$ rmp test PRICES set '{"symbol":"AAPL","price":250}' --ignore big_move
{
  "price": 250.0,
  "symbol": "AAPL"
}
```

An unknown symbol is an error, which no `ignore` can get past:

```console
$ rmp test PRICES price '"IBM"'
error: no price for IBM (unknown_symbol)
```

A client can send many requests over one connection without waiting for
each reply; the replies may come back in any order, and each carries its
request's id.

## Topics

A service chooses its own topics, such as PRICES's `price`, `set`, and
`report`. Every service also answers two **built-in topics**:

- `info`: the service's name, its program and version, its limits, and
  its topics.
- `ping`: nothing; it only shows that the service answers.

```console
$ rmp test RATA_MONITOR info
{
  "max_inflight": 64,
  "max_message": 1048576,
  "server": "rata-monitor 0.12.0",
  "service": "RATA_MONITOR",
  "topics": [
    "info",
    "ping",
    "status"
  ]
}
```

By a rata convention, a service may also answer **`status`** with its own
judgment of its health: a level and a one-line summary. It is not a
built-in topic, but rata's own services answer it, and rata asks every
service that serves RMP for it; see [The status topic](status.md).

## Where rata uses RMP

- **The monitor and the scheduler serve their status.** RATA_MONITOR's
  `status` topic returns the same document as `rata mon --json`, and
  RATA_CRON's the same as `rata job --json`. `rata init` gives them ports
  7767 and 7768.
- **The monitor asks your services.** At each sample, rata-monitor asks
  every local service with a port for its `status` and reports the answer
  as the `service.status` check (see [Health
  checks](../monitoring/health-checks.md#the-servicestatus-check)).
- **`rata status -v`** shows where each service serves RMP, lists remote
  services, and shows the status each reports (see [RMP services in a
  rata install](services.md)).
- **`rmp test`** sends one request to any service and prints the reply
  (see [Trying services with rmp test](rmp-test.md)).
- **Your own programs** use the RMP libraries to serve topics and to ask
  other services, rata's included.

## Libraries

| Language | Chapter | Package |
|---|---|---|
| Rust | [RMP in Rust](../develop/rust/rmp.md) | `rata` on crates.io (`rata::rmp`) |
| C | [RMP in C](../develop/c/rmp.md) | rata-dev's `librata` (GitHub releases, Homebrew `rata-dev`) |
| C++ | [RMP in C++](../develop/cpp/rmp.md) | rata-dev's `librata` (`rata.hpp`) |
| Python | [RMP in Python](../develop/python/rmp.md) | `rata-dev` on PyPI (`rata.rmp`) |
| JavaScript | [RMP in JavaScript](../develop/js/rmp.md) | `rata-dev` on npm (and `rata-dev/browser`, for browsers) |
| Java | [RMP in Java](../develop/java/rmp.md) | `io.github.markuskimius:rata-rmp` on Maven Central |

All of them read a rata install's settings, so a program can reach a
service by its name; [Installing rata](../intro/installing.md#rmp-libraries)
says how to get them.

## Under the hood

RMP runs over TCP; its default port is 7767. Each connection is a
WebSocket, with TLS 1.3 unless a service turns it off, and every message
is one JSON object in one text frame. A service may also ask a client to
prove a **secret** before it answers (see [TLS and
secrets](tls-and-secrets.md)). The wire format, for people writing or
debugging a library, is in [The RMP protocol](../reference/rmp-protocol.md),
and the reasons behind it are in [Design: RMP](../design/rmp.md).

<!-- nav -->
[← Part III. The Rata Messaging Protocol (RMP)](README.md) · [Contents](../README.md) · [34. RMP services in a rata install →](services.md)
<!-- /nav -->
