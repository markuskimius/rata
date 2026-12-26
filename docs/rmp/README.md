# Programming with RMP

**RMP**, the rata messaging protocol, lets programs ask each other for
things: a client sends a request on a topic, and a service answers with a
reply. The messages are JSON over WebSocket, with TLS by default. rata's
own services speak it, the `rmp` command speaks it, and there is a library
for each of Rust, C, C++, Python, JavaScript, and Java.

This book is for people writing those programs: services that answer
requests, and clients that send them.

## How to read this book

- **New to RMP?** Read [Part I](#part-i-concepts) from the start. Its
  chapters are short, and they explain the ideas for every language.
- **Writing code?** Then read your language's chapter in
  [Part II](#part-ii-languages). Its sections match the chapters of Part I
  one for one, and each links back to the idea it shows.
- **Looking something up?** [Part III](#part-iii-reference) has the
  protocol and the error codes; the [glossary](glossary.md) defines the
  terms, and the [index](term-index.md) says where each is explained.

Every chapter builds the same example service, **PRICES**, which keeps a
table of prices, so you can compare one language's code with another's.

| Language | Chapter | Package |
|---|---|---|
| Rust | [Rust](languages/rust.md) | `rata` on crates.io (`rata::rmp`) |
| C | [C](languages/c.md) | `librata_rmp` (GitHub releases) |
| C++ | [C++](languages/cpp.md) | `librata_rmp` (`rata_rmp.hpp`) |
| Python | [Python](languages/python.md) | `rata-rmp` on PyPI |
| JavaScript | [JavaScript](languages/js.md) | `rata-rmp` on npm |
| Java | [Java](languages/java.md) | `io.github.markuskimius:rata-rmp` on Maven Central |

How a rata install configures RMP (ports, certificates, secrets, and the
other settings in `service.toml`) is in the rata
[README, under "Messaging"](../../README.md#messaging-rmp).

## Contents

<!-- toc -->
### Part I: Concepts

- [1. Introduction](concepts/introduction.md)
  <br>[Requests and replies](concepts/introduction.md#requests-and-replies)
- [2. Connecting](concepts/connecting.md)
- [3. Sending requests](concepts/sending-requests.md)
- [4. Serving topics](concepts/serving-topics.md)
- [5. Warnings and errors](concepts/warnings-and-errors.md)
- [6. Slow work](concepts/slow-work.md)
- [7. Status](concepts/status.md)
- [8. TLS and secrets](concepts/tls-and-secrets.md)
- [9. Testing](concepts/testing.md)
- [10. Running under rata](concepts/running-under-rata.md)

### Part II: Languages

- [11. Rust](languages/rust.md)
  <br>[Install](languages/rust.md#install) · [Quick start](languages/rust.md#quick-start) · [Connecting](languages/rust.md#connecting) · [Sending requests](languages/rust.md#sending-requests) · [Serving topics](languages/rust.md#serving-topics) · [Warnings and errors](languages/rust.md#warnings-and-errors) · [Slow work](languages/rust.md#slow-work) · [Status](languages/rust.md#status) · [TLS and secrets](languages/rust.md#tls-and-secrets) · [Testing](languages/rust.md#testing) · [Running under rata](languages/rust.md#running-under-rata) · [API summary](languages/rust.md#api-summary)
- [12. C](languages/c.md)
  <br>[Install](languages/c.md#install) · [Quick start](languages/c.md#quick-start) · [Connecting](languages/c.md#connecting) · [Sending requests](languages/c.md#sending-requests) · [Serving topics](languages/c.md#serving-topics) · [Warnings and errors](languages/c.md#warnings-and-errors) · [Slow work](languages/c.md#slow-work) · [Status](languages/c.md#status) · [TLS and secrets](languages/c.md#tls-and-secrets) · [Testing](languages/c.md#testing) · [Running under rata](languages/c.md#running-under-rata) · [API summary](languages/c.md#api-summary)
- [13. C++](languages/cpp.md)
  <br>[Install](languages/cpp.md#install) · [Quick start](languages/cpp.md#quick-start) · [Connecting](languages/cpp.md#connecting) · [Sending requests](languages/cpp.md#sending-requests) · [Serving topics](languages/cpp.md#serving-topics) · [Warnings and errors](languages/cpp.md#warnings-and-errors) · [Slow work](languages/cpp.md#slow-work) · [Status](languages/cpp.md#status) · [TLS and secrets](languages/cpp.md#tls-and-secrets) · [Testing](languages/cpp.md#testing) · [Running under rata](languages/cpp.md#running-under-rata) · [API summary](languages/cpp.md#api-summary)
- [14. Python](languages/python.md)
  <br>[Install](languages/python.md#install) · [Quick start](languages/python.md#quick-start) · [Connecting](languages/python.md#connecting) · [Sending requests](languages/python.md#sending-requests) · [Serving topics](languages/python.md#serving-topics) · [Warnings and errors](languages/python.md#warnings-and-errors) · [Slow work](languages/python.md#slow-work) · [Status](languages/python.md#status) · [TLS and secrets](languages/python.md#tls-and-secrets) · [Testing](languages/python.md#testing) · [Running under rata](languages/python.md#running-under-rata) · [API summary](languages/python.md#api-summary)
- [15. JavaScript](languages/js.md)
  <br>[Install](languages/js.md#install) · [Quick start](languages/js.md#quick-start) · [Connecting](languages/js.md#connecting) · [Sending requests](languages/js.md#sending-requests) · [Serving topics](languages/js.md#serving-topics) · [Warnings and errors](languages/js.md#warnings-and-errors) · [Slow work](languages/js.md#slow-work) · [Status](languages/js.md#status) · [TLS and secrets](languages/js.md#tls-and-secrets) · [Testing](languages/js.md#testing) · [Running under rata](languages/js.md#running-under-rata) · [API summary](languages/js.md#api-summary)
- [16. Java](languages/java.md)
  <br>[Install](languages/java.md#install) · [Quick start](languages/java.md#quick-start) · [Connecting](languages/java.md#connecting) · [Sending requests](languages/java.md#sending-requests) · [Serving topics](languages/java.md#serving-topics) · [Warnings and errors](languages/java.md#warnings-and-errors) · [Slow work](languages/java.md#slow-work) · [Status](languages/java.md#status) · [TLS and secrets](languages/java.md#tls-and-secrets) · [Testing](languages/java.md#testing) · [Running under rata](languages/java.md#running-under-rata) · [API summary](languages/java.md#api-summary)

### Part III: Reference

- [17. The protocol](reference/protocol.md)
  <br>[Connections](reference/protocol.md#connections) · [Messages](reference/protocol.md#messages) · [Authentication](reference/protocol.md#authentication) · [Requests and replies](reference/protocol.md#requests-and-replies) · [Issues](reference/protocol.md#issues) · [Error codes](reference/protocol.md#error-codes) · [Built-in topics](reference/protocol.md#built-in-topics) · [The `status` topic](reference/protocol.md#the-status-topic) · [Generated ids](reference/protocol.md#generated-ids) · [Limits](reference/protocol.md#limits) · [Reserved for later](reference/protocol.md#reserved-for-later) · [Conformance](reference/protocol.md#conformance)
- [18. Errors a client sees](reference/client-errors.md)

### Appendices

- [Appendix A. Glossary](glossary.md)
- [Appendix B. Index](term-index.md)
<!-- /toc -->

## About this book

Every code block in Part II is a region of an example program under
[`rmp/examples/`](../../rmp/examples), and CI runs those programs in every
language: each one's own tests, its quick start, and the PRICES service
started by rata, with its clients run against it. So the code in this
book runs as shown.

A code block is marked with the example file and region it comes from:

```text
<!-- example: rmp/examples/python/prices_server.py#price -->
```

and the region is delimited in that file by `[doc: price]` and `[/doc]`
comments. `cargo test --test docs` checks the book: that each block
matches its region and every region is shown, that the language chapters
have the same sections, that every link and anchor resolves, that the
glossary and index are in order, and that the contents, the chapter
numbers, and the links at the top and bottom of each chapter match the
book's outline (`BOOK` in `tests/docs.rs`). To add a chapter, add it there
and run `RATA_WRITE_DOCS=1 cargo test --test docs`, which rewrites the
code blocks, the contents, the numbers, and those links.
