# 8. TLS and secrets

<!-- nav -->
[← 7. Status](status.md) · [Contents](../README.md) · [9. Testing →](testing.md)
<!-- /nav -->

By default, a rata install's services use **TLS** with a certificate from
the install's own certificate authority, which `rata install` creates and
renews. A client trusts the operating system's authorities plus that
authority (`work/public/ca.crt`), or, with `cert = "prod2.crt"` in
`service.toml`, only the authorities in that file. A service with TLS also
accepts plain connections, but only from the same machine.

A service may also require a **secret**: a random value both ends hold,
in a `.secret` file made by `rata secret`. The client proves it holds the
secret by answering a one-time challenge; the secret itself never crosses
the network. A wrong secret fails with `auth_invalid`; none at all, with
`auth_required`. A handler can see which secret file the client proved,
to give different clients different rights.

Connecting by name takes care of both. The README, under "Messaging",
describes the settings, and how to connect two hosts.

<!-- in-code -->
**In code:** [Rust](../languages/rust.md#tls-and-secrets) · [C](../languages/c.md#tls-and-secrets) · [C++](../languages/cpp.md#tls-and-secrets) · [Python](../languages/python.md#tls-and-secrets) · [JavaScript](../languages/js.md#tls-and-secrets) · [Java](../languages/java.md#tls-and-secrets)
<!-- /in-code -->

<!-- nav -->
[← 7. Status](status.md) · [Contents](../README.md) · [9. Testing →](testing.md)
<!-- /nav -->
