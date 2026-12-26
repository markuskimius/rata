# 29. Serving topics

<!-- nav -->
[← 28. Sending requests](sending-requests.md) · [Contents](../../README.md) · [30. Warnings and errors →](warnings-and-errors.md)
<!-- /nav -->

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

<!-- in-code -->
**In code:** [Rust](../../rmp/languages/rust.md#serving-topics) · [C](../../rmp/languages/c.md#serving-topics) · [C++](../../rmp/languages/cpp.md#serving-topics) · [Python](../../rmp/languages/python.md#serving-topics) · [JavaScript](../../rmp/languages/js.md#serving-topics) · [Java](../../rmp/languages/java.md#serving-topics)
<!-- /in-code -->

<!-- nav -->
[← 28. Sending requests](sending-requests.md) · [Contents](../../README.md) · [30. Warnings and errors →](warnings-and-errors.md)
<!-- /nav -->
