# 31. The PRICES example

<!-- nav -->
[← Part IV. Developing with Rata](../README.md) · [Contents](../../README.md) · [32. Connecting →](connecting.md)
<!-- /nav -->

The chapters of this group show how to write programs that use RMP: how
to connect to a service, send requests, serve topics, report problems,
do slow work, report status, test, and run a service under rata. They
explain each idea once, for every language. What RMP is, its requests,
replies, and issues, is in [What RMP is](../../rmp/what-is-rmp.md).

## How the chapters fit together

Each chapter here explains one idea and ends with an **In code** line,
which links to the same section of each language chapter: [Rust](../languages/rust.md),
[C](../languages/c.md), [C++](../languages/cpp.md),
[Python](../languages/python.md), [JavaScript](../languages/js.md), and
[Java](../languages/java.md). The language chapters have the same
sections, in the same order, and build the same example, so you can read
an idea here and the code there, or compare one language with another.
Every code block in them is part of an example program that CI runs.

## PRICES

The example is **PRICES**, a service that keeps a table of prices. It
starts with three symbols, and has four topics:

| Topic | Content | Returns |
|---|---|---|
| `price` | a symbol, `"AAPL"` | `{"symbol": "AAPL", "price": 187.5}`, or the error `unknown_symbol` |
| `set` | `{"symbol": "AAPL", "price": 250}` | the new price; the warning `big_move` for a change over 10%, `new_symbol` for a new symbol |
| `report` | none | `{"count": 3, "average": 242.25}`, slowly |
| `status` | none | its health; see [Reporting status](status.md) |

Like every service, it also answers the [built-in
topics](../../rmp/what-is-rmp.md#topics) `info` and `ping`.
`rmp test PRICES info` shows them.

Each topic shows something: `price` a plain request and an error, `set`
warnings and `ignore`, `report` work too slow for the network thread, and
`status` the status convention. Each language's example has a server, a
client, and tests.

<!-- nav -->
[← Part IV. Developing with Rata](../README.md) · [Contents](../../README.md) · [32. Connecting →](connecting.md)
<!-- /nav -->
