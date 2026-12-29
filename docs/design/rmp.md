# Appendix E. Design: RMP, the rata messaging protocol

<!-- nav -->
[← Appendix D. Design: rex and `rata install`](rex.md) · [Contents](../README.md) · [Appendix F. Design: clusters, roles, and failover →](cluster.md)
<!-- /nav -->

Why RMP is shaped the way it is. The protocol itself is in
[The RMP protocol](../reference/rmp-protocol.md), its ideas in
[Part III](../rmp/README.md), and programming with it in
[Part IV](../develop/README.md). Status:
implemented in rata and the RMP libraries; the protocol is a draft.

## Goals

- A client-server protocol for rata's services, starting with the
  monitor, which serves its status to other programs.
- Libraries in C, C++, Rust, Python, Java, and JavaScript.
- Fast enough for trading systems: latency as low as the network allows,
  and millions of messages per second, for tens of clients. Hundreds or
  thousands of clients must work, with lower performance.
- Messages simple enough that a support person can write one from memory.

## Wire format

- **JSON over WebSocket over TCP.** JSON is readable and works in every
  language and in browsers; WebSocket gives framing and works with
  browsers, proxies, and existing tools. The benchmark (`bench/rmp`)
  measured JSON at roughly 120 to 240 ns per message and WebSocket framing
  at a few tens of nanoseconds, small next to the network itself.
- **Room for a binary encoding later**, without implementing it now. The
  encoding is named in the subprotocol (`rmp.1+json`), handlers never see
  the encoding, and the message types have reserved numbers. The code keeps
  four seams: message model, codec, framing, event loop.
- **One `type` field, one plain word per type**, each unique to one
  protocol and one direction, so the type alone says what a message is.
  No `proto` field, no prefixes.
- **`topic` rather than `method`**: generic enough for later message
  types (a future `subscribe` would use the same topics). Topic names have
  no namespaces; built-in topics are reserved instead, and new ones only
  come with a new protocol version, so a service's own topic name can never
  be taken over.
- **The payload is always `content`**, last, so the envelope can be read
  without parsing it.
- **`id` is optional and unchecked.** It only matters when several
  requests on the same topic wait at once. The server copies it and tracks
  nothing, which also keeps a table operation off every request.
- **One answer type.** A request always gets a `reply`, with `status`
  (`ok`, `warn`, `error`). Routing only needs `type` and `id`. Issues go in
  `error`; the result goes in `content`.
- **Warnings stop a request** until the client resubmits with `ignore`.
  This is the "confirm before doing something unusual" pattern; the server
  keeps no state between attempts.
- **Error codes are plain identifiers** (`unknown_topic`), like types and
  topics.

## Authentication and encryption

- **Access is decided by where a service listens and by secrets.** The
  default listen address is `localhost`. A service with no secrets (the
  default) answers anyone who can reach it.
- **Secrets are never sent**, not even inside TLS: an HMAC challenge and
  response proves the client has one. That also keeps them safe on
  unencrypted sessions and from impostor servers.
- **Challenge and response only happen when secrets are involved.**
  Success is silent, so a client sends its requests right after its
  response, saving a round trip.
- **TLS is on by default**, with an authority per rata install, created by
  `rata install`. Only the authority's public certificate is copied to
  other hosts, and a remote service's `cert` setting names the one it
  trusts. Without `cert`, the operating system's trust store and this
  install's own authority are trusted. This keeps private keys on their
  hosts, renews server certificates without anyone else noticing, and ties
  each authority to the services that name it, so one compromised host
  can't pose as another.
- **rustls on aws-lc-rs.** rustls is memory-safe and behaves the same on
  every platform. Its `ring` backend is deprecated (no post-quantum key
  exchange); `aws-lc-rs` needs CMake to build.

## Performance

- **No async runtime.** Tokio's scheduler adds wake-up latency and jitter
  of several microseconds; RMP uses its own event loop, with sleeping
  (epoll, kqueue, IOCP) and optional busy-polling modes.
- **Each connection lives on one network thread.** No locks or handoffs
  on the fast path. Handlers run on that thread unless marked slow, in which
  case they go to a small worker pool. More network threads can be added
  later (`io_threads`): handlers must already be thread-safe, connection
  state stays on its thread, and one acceptor hands connections out.
- **Defaults that cost nothing**: `TCP_NODELAY`, batched writes, keepalive,
  no compression. Busy polling, CPU pinning, real-time priority, and
  memory locking are options, off by default. Kernel bypass needs no
  setting: run the service under `onload` (with `psline`).

## Libraries in other languages

- **Two families.** Rust, C, C++, Python, and JavaScript on Node share
  the Rust core: C through a C interface over `rata::rmp` (opaque
  handles, JSON as UTF-8 strings, `rmp_error` with code and message,
  thread-safe callbacks, an ABI version), C++ through a header-only
  wrapper, Python through a PyO3 extension (abi3 wheels, one per
  platform; its asyncio client sits on `rata::rmp::shared::SharedClient`,
  whose one thread, on a non-blocking socket (mio), sends what the event
  loop queued and completes each request's future, so the event loop
  never waits for a socket and closing takes a bounded time), Node
  through a napi-rs addon (one npm package holding the binaries for
  every platform; replies and requests reach the event loop through
  threadsafe functions, and handlers answer through
  `rata::rmp::server::Deferred`, so rata's threads never wait for
  JavaScript; each such request counts toward `max_inflight` until it is
  answered, which bounds what waits for the event loop), and Java through a JNI library written in Rust (one jar
  holding the library for every platform, extracted and loaded at first
  use; requests and async replies wait in queues that Java threads read
  with blocking native calls, so no rata thread is ever attached to the
  JVM, and handlers answer through `Deferred`). Python, Node, and Java
  were written natively at first, and moved onto the core with rata-dev,
  so that one implementation serves them; the browser client stays
  plain JavaScript, because browsers can't load native code.
- **aws-lc-rs only matters to the Rust family.** The browser client uses
  the browser's TLS, and only needs to
  match the wire: TLS 1.3, HMAC-SHA256, base64url, SHA-1 for the
  WebSocket handshake, JSON. AWS-LC's symbols are prefixed
  (`aws_lc_0_48_0_…`), so C and C++ programs that also link OpenSSL don't
  clash.
- **One API shape everywhere**: `connect` (later `connect_service` by
  name, from `$RATA`), `request`, `send`/`recv`, `Reply` with `status`,
  `content`, `error`; `Server` with `topic`, `slow_topic`; handlers get a
  `Request` with `checks()`.
- **Minimum versions**: C99, C++17, Python 3.10, Java 17, Node 22.
- **Java has its own small JSON reader** for documents and content
  (`io.github.markuskimius.rata.Json`), so the library has no dependency.
- **Browsers** get a client only, trust only the browser's certificate
  store (no per-service `cert`), and carry a small SHA-256 for pages not
  served over HTTPS, where `crypto.subtle` is unavailable.
- **Packages**: `rata` with feature `rmp` (crates.io `rmp` is taken),
  `librata` (rata-dev, which grew from `librata_rmp`) and headers in the
  GitHub release, `rata-dev` on PyPI (which grew from `rata-rmp`; it is
  imported as `rata`, though PyPI's `rata` is someone else's), `rata-dev`
  on npm (which grew from `rata-rmp`; `rmp` and `rata` are taken there),
  and `rata-dev` on Maven Central (under the owner's `io.github` group;
  it grew from `rata-rmp`).
- **Consistency**: `docs/reference/rmp-protocol.md` is the authority; a conformance suite
  (`dev/conformance/`, scripted frames and expected answers) runs against
  every server, every client runs against the Rust server, and a CI job
  pairs each language's client with each server.
- **C and C++** are in `dev/c/` (see its README; it was `rmp/c/`):
  opaque handles, JSON as strings, errors in `rmp_error`, handlers called
  from any thread.
- **Order**: configuration and tools (`rata cert`, `rata secret`,
  `rmp test`), the conformance suite, C and C++, Python, JavaScript, Java,
  then publishing for each registry.

## Deferred

- Ids unique across restarts, and where the counter is kept.
- What the generated id's four-character prefix encodes.
- Tapping, as its own protocol (`rmp tap`).
- Linux measurements on tuned machines.

<!-- nav -->
[← Appendix D. Design: rex and `rata install`](rex.md) · [Contents](../README.md) · [Appendix F. Design: clusters, roles, and failover →](cluster.md)
<!-- /nav -->
