# 32. Connecting

<!-- nav -->
[← 31. The PRICES example](prices.md) · [Contents](../../README.md) · [33. Sending requests →](sending-requests.md)
<!-- /nav -->

A client connects to a service in one of two ways:

- **By name.** The program gives only the service's name, and the library
  reads the rest from the rata install in `$RATA`: where to reach the
  service, which certificate authorities to trust, and which secret file
  to prove. It works for every service in `service.toml` with a `port`,
  local or remote. This is the usual way: the settings live in one place,
  and a program needs no change when a service moves. [RMP services in a
  rata install](../../rmp/services.md) explains where the settings come
  from.
- **Directly.** The program gives the host, port, TLS trust, and secret
  itself. Use it for a service outside any rata install, or in tests.

A server takes its settings by name the same way: where to listen, TLS,
the secrets it accepts, and its limits.

## Connection lifetime

A connection is long-lived: connect once and send many requests over it.
Connecting costs a TCP connection, a TLS handshake, and a WebSocket
upgrade; a request on an open connection costs a fraction of a
millisecond.

## Threads

In most libraries a connection belongs to one thread at a time (or one
task, in async code): to share one, take turns with a lock, or give each
thread its own. The Java client can be shared between threads.

<!-- in-code -->
**In code:** [Rust](../languages/rust.md#connecting) · [C](../languages/c.md#connecting) · [C++](../languages/cpp.md#connecting) · [Python](../languages/python.md#connecting) · [JavaScript](../languages/js.md#connecting) · [Java](../languages/java.md#connecting)
<!-- /in-code -->

<!-- nav -->
[← 31. The PRICES example](prices.md) · [Contents](../../README.md) · [33. Sending requests →](sending-requests.md)
<!-- /nav -->
