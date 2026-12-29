# 67. Slow work

<!-- nav -->
[← 66. Warnings and errors](warnings-and-errors.md) · [Contents](../../README.md) · [68. Reporting status →](status.md)
<!-- /nav -->

A handler that waits for anything (a database, a file, another service,
a sleep) should be registered as **slow**. Slow handlers run on a pool of
worker threads (`workers`, 2 by default), so they never hold up other
requests. Fast handlers run where the request was read, which costs
nothing extra but makes other requests wait behind them. How much a fast
handler holds up depends on the library: in Rust, C, C++, and Python it
is every client of the service (one network thread serves them all); in
Java, too, it is every client (one dispatch thread runs the server's fast
handlers, one at a time); in JavaScript, everything (one event loop), so
a JavaScript handler returns a promise instead.

Each connection may have `max_inflight` requests (64 by default) waiting
at once; more get the error `busy` at once, without reaching a handler.
What waits depends on where handlers run. In Rust, C, C++, and Python,
it is requests on slow handlers, queued for a worker or running. In
JavaScript and Java, whose handlers run on threads of their own (the
event loop; the dispatch thread and the workers), it is every request on
the service's topics, from when rata's network thread hands it over until
its reply is given; that is what keeps the queue for those threads from
growing without bound when a client sends faster than they answer. The
built-in `ping` and `info` never count. So a client that sends many
requests before reading any replies should send at most `max_inflight` at
a time (the `info` topic reports it).

<!-- in-code -->
**In code:** [Rust](../rust/rmp.md#slow-work) · [C](../c/rmp.md#slow-work) · [C++](../cpp/rmp.md#slow-work) · [Python](../python/rmp.md#slow-work) · [JavaScript](../js/rmp.md#slow-work) · [Java](../java/rmp.md#slow-work)
<!-- /in-code -->

<!-- nav -->
[← 66. Warnings and errors](warnings-and-errors.md) · [Contents](../../README.md) · [68. Reporting status →](status.md)
<!-- /nav -->
