# 36. Slow work

<!-- nav -->
[← 35. Warnings and errors](warnings-and-errors.md) · [Contents](../../README.md) · [37. Reporting status →](status.md)
<!-- /nav -->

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

<!-- in-code -->
**In code:** [Rust](../languages/rust.md#slow-work) · [C](../languages/c.md#slow-work) · [C++](../languages/cpp.md#slow-work) · [Python](../languages/python.md#slow-work) · [JavaScript](../languages/js.md#slow-work) · [Java](../languages/java.md#slow-work)
<!-- /in-code -->

<!-- nav -->
[← 35. Warnings and errors](warnings-and-errors.md) · [Contents](../../README.md) · [37. Reporting status →](status.md)
<!-- /nav -->
