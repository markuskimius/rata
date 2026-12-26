# 26. What RMP is

<!-- nav -->
[← Part VII. Messaging with RMP](../../rmp/README.md) · [Contents](../../README.md) · [27. Connecting →](connecting.md)
<!-- /nav -->

RMP, the rata messaging protocol, lets programs ask each other for things:
a client sends a **request** on a **topic**, and a service answers with a
**reply**. The requests and replies are JSON, carried over WebSocket, with
TLS by default. rata's own services speak it, the `rmp` command speaks it,
and there is a library for each of Rust, C, C++, Python, JavaScript, and
Java.

This part of the book explains the ideas, for every language. Each
chapter in [Part II](../languages/README.md) shows the same ideas
in one language, section by section, so you can read the idea here and
the code there.

All the chapters build one example: **PRICES**, a service that keeps a
table of prices.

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
| `status` | none | its health; see [Status](status.md) |

Every service also answers two built-in topics: `info` (its name, program,
limits, and topics) and `ping` (nothing). `rmp test PRICES info` shows
them.

<!-- nav -->
[← Part VII. Messaging with RMP](../../rmp/README.md) · [Contents](../../README.md) · [27. Connecting →](connecting.md)
<!-- /nav -->
