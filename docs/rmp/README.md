# Part VII. Messaging with RMP

<!-- nav -->
[← 25. Errors](../rex/errors.md) · [Contents](../README.md) · [26. What RMP is →](concepts/introduction.md)
<!-- /nav -->

**RMP**, the rata messaging protocol, lets programs ask each other for
things: a client sends a request on a topic, and a service answers with a
reply. The messages are JSON over WebSocket, with TLS by default. rata's
own services speak it, the `rmp` command speaks it, and there is a library
for each of Rust, C, C++, Python, JavaScript, and Java.

This part explains the ideas, for every language: how to connect, send
requests, serve topics, report problems, and run a service under rata.
[Part VIII](languages/README.md) then shows each idea in each language,
section by section, and the protocol itself is in the
[Reference](../reference/rmp-protocol.md).

Every chapter builds the same example service, **PRICES**, which keeps a
table of prices, so you can compare one language's code with another's.

| Language | Chapter | Package |
|---|---|---|
| Rust | [Rust](languages/rust.md) | `rata` on crates.io (`rata::rmp`) |
| C | [C](languages/c.md) | `librata_rmp` (GitHub releases, Homebrew) |
| C++ | [C++](languages/cpp.md) | `librata_rmp` (`rata_rmp.hpp`) |
| Python | [Python](languages/python.md) | `rata-rmp` on PyPI |
| JavaScript | [JavaScript](languages/js.md) | `rata-rmp` on npm |
| Java | [Java](languages/java.md) | `io.github.markuskimius:rata-rmp` on Maven Central |

How a rata install configures RMP (ports, certificates, secrets) is in
[`service.toml`](../reference/service-toml.md).

<!-- part-contents -->
- [26. What RMP is](concepts/introduction.md)
  <br>[Requests and replies](concepts/introduction.md#requests-and-replies)
- [27. Connecting](concepts/connecting.md)
- [28. Sending requests](concepts/sending-requests.md)
- [29. Serving topics](concepts/serving-topics.md)
- [30. Warnings and errors](concepts/warnings-and-errors.md)
- [31. Slow work](concepts/slow-work.md)
- [32. Status](concepts/status.md)
- [33. TLS and secrets](concepts/tls-and-secrets.md)
  <br>[Certificates](concepts/tls-and-secrets.md#certificates) · [Connecting two hosts](concepts/tls-and-secrets.md#connecting-two-hosts) · [Secrets](concepts/tls-and-secrets.md#secrets)
- [34. Testing](concepts/testing.md)
- [35. Running under rata](concepts/running-under-rata.md)
<!-- /part-contents -->

<!-- nav -->
[← 25. Errors](../rex/errors.md) · [Contents](../README.md) · [26. What RMP is →](concepts/introduction.md)
<!-- /nav -->
