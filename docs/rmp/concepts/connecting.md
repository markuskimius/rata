# 2. Connecting

<!-- nav -->
[← 1. Introduction](introduction.md) · [Contents](../README.md) · [3. Sending requests →](sending-requests.md)
<!-- /nav -->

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

<!-- in-code -->
**In code:** [Rust](../languages/rust.md#connecting) · [C](../languages/c.md#connecting) · [C++](../languages/cpp.md#connecting) · [Python](../languages/python.md#connecting) · [JavaScript](../languages/js.md#connecting) · [Java](../languages/java.md#connecting)
<!-- /in-code -->

<!-- nav -->
[← 1. Introduction](introduction.md) · [Contents](../README.md) · [3. Sending requests →](sending-requests.md)
<!-- /nav -->
