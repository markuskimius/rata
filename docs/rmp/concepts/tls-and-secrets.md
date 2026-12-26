# 33. TLS and secrets

<!-- nav -->
[← 32. Status](status.md) · [Contents](../../README.md) · [34. Testing →](testing.md)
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

Connecting by name takes care of both: a program asks for a service by
name, and the install's settings say which certificates to trust and
which secret to prove.

## Certificates

`rata install` creates the install's certificate authority once, and
issues and renews the server certificate its services use. `rata cert`
shows both; `rata cert new --host` or `--ca` replaces them. rata never
replaces the authority by itself, and warns a year before it expires.
`cert = false` turns TLS off for a service.

## Connecting two hosts

Say a program on `prod1` needs `PROD2_MONITOR`, the monitor of another rata
install, on `prod2`:

1. On `prod2`, let other hosts reach the service: by default services
   listen on this machine only, so set `host` in its `service.toml` (for
   example `host = ["0.0.0.0", "::"]`, at the top for every service, or in
   the one `[[service]]`), and run `rata install`.
2. Copy `prod2`'s `work/public/ca.crt` (or the output of `rata cert
   --pem`) to `prod1`, into a package's `public/` folder, say as
   `ops/public/prod2.crt`.
3. If the service requires a secret, make one with `rata secret
   ops/private/monitoring.secret`, copy the file into a package's
   `private/` folder on both hosts, and name it in the service's `secret`
   on `prod2`.
4. On `prod1`, describe the remote service: a `[[service]]` without
   `start`, which rata never runs.

<!-- toml: service -->
```toml
[[service]]
name   = "PROD2_MONITOR"
host   = "prod2.example.com"
port   = 7767
cert   = "prod2.crt"          # trust only this authority
secret = "monitoring.secret"  # the secret to prove
```

Then run `rata install` on `prod1`. `rmp test PROD2_MONITOR status`
tries it, and `rata status -v` lists the remote service with the status
it reports.

## Secrets

A secret's file must stay private: `rata install` merges every package's
`private/` and `public/` folders into `work/private` and `work/public`,
which is all services and clients read, and it refuses a `private/`
folder or file that others can read, and says how to fix it (mode 700 and
600 on Unix; on Windows, no access for anyone but the owner, SYSTEM, and
Administrators). A service with no secrets answers anyone who can reach
it; where it listens (`host`) decides who that is.

Every RMP setting, with its default, is in
[`service.toml`](../../reference/service-toml.md#rmp-settings).

<!-- in-code -->
**In code:** [Rust](../../rmp/languages/rust.md#tls-and-secrets) · [C](../../rmp/languages/c.md#tls-and-secrets) · [C++](../../rmp/languages/cpp.md#tls-and-secrets) · [Python](../../rmp/languages/python.md#tls-and-secrets) · [JavaScript](../../rmp/languages/js.md#tls-and-secrets) · [Java](../../rmp/languages/java.md#tls-and-secrets)
<!-- /in-code -->

<!-- nav -->
[← 32. Status](status.md) · [Contents](../../README.md) · [34. Testing →](testing.md)
<!-- /nav -->
