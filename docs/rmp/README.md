# Part III. The Rata Messaging Protocol (RMP)

<!-- nav -->
[← 25. Errors](../rex/errors.md) · [Contents](../README.md) · [26. What RMP is →](what-is-rmp.md)
<!-- /nav -->

**RMP**, the rata messaging protocol, lets programs ask each other for
things: a client sends a request on a topic, and a service answers with a
reply. The messages are JSON over WebSocket, with TLS by default. rata's
own services speak it, the `rmp` command speaks it, and there is a library
for each of Rust, C, C++, Python, JavaScript, and Java.

This part is about RMP in a rata install, for the people who run one: no
programming. It explains what RMP is, how `service.toml` describes the
services that speak it, the `status` topic through which a service
reports its own health, how TLS and secrets protect the connections, and
how to try any service by hand with `rmp test`.

Writing programs that serve or use RMP is [Part IV](../develop/README.md),
and the wire format is in [The RMP protocol](../reference/rmp-protocol.md).
Every RMP setting of `service.toml` is in
[`service.toml`](../reference/service-toml.md#rmp-settings).

<!-- part-contents -->
- [26. What RMP is](what-is-rmp.md)
  <br>[Requests and replies](what-is-rmp.md#requests-and-replies) · [Topics](what-is-rmp.md#topics) · [Where rata uses RMP](what-is-rmp.md#where-rata-uses-rmp) · [Libraries](what-is-rmp.md#libraries) · [Under the hood](what-is-rmp.md#under-the-hood)
- [27. RMP services in a rata install](services.md)
  <br>[Local and remote services](services.md#local-and-remote-services) · [Settings in one place](services.md#settings-in-one-place) · [Ports and addresses](services.md#ports-and-addresses) · [Seeing them with `rata status -v`](services.md#seeing-them-with-rata-status--v) · [Going further](services.md#going-further)
- [28. The status topic](status.md)
  <br>[The status document](status.md#the-status-document) · [Why a service should answer it](status.md#why-a-service-should-answer-it) · [How the monitor uses it](status.md#how-the-monitor-uses-it) · [How `rata status` uses it](status.md#how-rata-status-uses-it) · [rata's own services](status.md#ratas-own-services)
- [29. TLS and secrets](tls-and-secrets.md)
  <br>[Certificates](tls-and-secrets.md#certificates) · [Connecting two hosts](tls-and-secrets.md#connecting-two-hosts) · [Secrets](tls-and-secrets.md#secrets)
- [30. Trying services with rmp test](rmp-test.md)
  <br>[Asking a service](rmp-test.md#asking-a-service) · [Warnings and errors](rmp-test.md#warnings-and-errors) · [Which service](rmp-test.md#which-service) · [Seeing the connection](rmp-test.md#seeing-the-connection) · [In scripts](rmp-test.md#in-scripts)
<!-- /part-contents -->

<!-- nav -->
[← 25. Errors](../rex/errors.md) · [Contents](../README.md) · [26. What RMP is →](what-is-rmp.md)
<!-- /nav -->
