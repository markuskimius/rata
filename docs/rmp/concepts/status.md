# 32. Status

<!-- nav -->
[← 31. Slow work](slow-work.md) · [Contents](../../README.md) · [33. TLS and secrets →](tls-and-secrets.md)
<!-- /nav -->

By a rata convention, a service can answer the topic `status` with how it
judges its own health:

```json
{"level": "warn", "summary": "prices stale: no change for 75s", "symbols": 3, "age_secs": 75}
```

- `level` is `ok`, `warn`, or `error`.
- `summary` is one line for people: what is wrong, worst first, or a short
  "all is well".
- Any other fields are the service's own.

The reply's own status stays `ok`: the request was carried out, and the
health is in the content.

**Why answer it.** rata-monitor asks every local service with a port for
its `status` at each sample (the `service.status` check, see the README),
so the monitor's alerts, `rata mon`, and `rata status -v` all show it. A
service that doesn't answer `status` isn't judged; one that can't be
reached, or that answers without a valid `level`, is an `error`.

Every library has a `ServiceStatus` type (C: `rmp_service_status`), a way
to register the status handler, and a client `status()` call, which fails
with `unknown_topic` when the service has no `status` topic and
`invalid_status` when its answer has no valid `level`.

A status handler should be quick: the monitor waits a few seconds at most.
Keep the numbers it needs up to date as the service works, and have the
handler only read them.

<!-- in-code -->
**In code:** [Rust](../../rmp/languages/rust.md#status) · [C](../../rmp/languages/c.md#status) · [C++](../../rmp/languages/cpp.md#status) · [Python](../../rmp/languages/python.md#status) · [JavaScript](../../rmp/languages/js.md#status) · [Java](../../rmp/languages/java.md#status)
<!-- /in-code -->

<!-- nav -->
[← 31. Slow work](slow-work.md) · [Contents](../../README.md) · [33. TLS and secrets →](tls-and-secrets.md)
<!-- /nav -->
