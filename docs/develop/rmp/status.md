# 37. Reporting status

<!-- nav -->
[← 36. Slow work](slow-work.md) · [Contents](../../README.md) · [38. Testing a service →](testing.md)
<!-- /nav -->

A service can answer the topic `status` with how it judges its own
health: a `level` (`ok`, `warn`, or `error`), a one-line `summary`, and
fields of its own. What the document holds, and how the monitor and
`rata status` use it, is in [The status topic](../../rmp/status.md). This
chapter is about answering it, and asking for it.

PRICES warns when its prices have gone stale:

```json
{"level": "warn", "summary": "prices stale: no change for 75s", "symbols": 3, "age_secs": 75}
```

## Answering

Every library has a `ServiceStatus` type (C: `rmp_service_status`; never
`Status`, which is a reply's status) and a way to register the status
handler, which returns one. The library makes the reply: its own status
is `ok`, with the health in the content.

A status handler should be quick: the monitor waits a few seconds at most.
Keep the numbers it needs up to date as the service works, and have the
handler only read them.

## Asking

A client asks with `status()`, which returns the level, the summary, and
the other fields. It fails with `unknown_topic` when the service has no
`status` topic, and `invalid_status` when its answer has no valid
`level`.

<!-- in-code -->
**In code:** [Rust](../languages/rust.md#status) · [C](../languages/c.md#status) · [C++](../languages/cpp.md#status) · [Python](../languages/python.md#status) · [JavaScript](../languages/js.md#status) · [Java](../languages/java.md#status)
<!-- /in-code -->

<!-- nav -->
[← 36. Slow work](slow-work.md) · [Contents](../../README.md) · [38. Testing a service →](testing.md)
<!-- /nav -->
