# 28. The status topic

<!-- nav -->
[← 27. RMP services in a rata install](services.md) · [Contents](../README.md) · [29. TLS and secrets →](tls-and-secrets.md)
<!-- /nav -->

By a rata convention, a service that serves RMP can answer the topic
`status` with how it judges its own health. rata's own services answer
it, and rata asks every service for it, so a service's own view of its
health shows up next to what rata sees from outside: whether its process
is running.

## The status document

A `status` request takes no content. The answer is an object:

```json
{"level": "warn", "summary": "prices stale: no change for 75s", "symbols": 3, "age_secs": 75}
```

- `level` is `ok`, `warn`, or `error`, the same [levels](../intro/conventions.md#levels)
  rata uses everywhere.
- `summary` is one line for people: what is wrong, worst first, or a short
  "all is well".
- Any other fields are the service's own.

The reply's own status stays `ok`: the request was carried out, and the
health is in the content. `status` is not a built-in topic, so a service
need not offer it; the exact rules are in [the
protocol](../reference/rmp-protocol.md#the-status-topic).

`rmp test` shows a service's answer:

```console
$ rmp test PRICES status
{
  "age_secs": 0,
  "level": "ok",
  "summary": "3 prices, changed 0s ago",
  "symbols": 3
}
```

## Why a service should answer it

A process can be running and still be in trouble: its feed has stopped,
its queue is growing, a disk it writes to is full. Only the service knows.
When it answers `status`, rata-monitor asks for it at every sample, so the
monitor's alerts, `rata mon`, and `rata status -v` all show it. A service
that doesn't answer `status` isn't judged; one that can't be reached, or
that answers without a valid `level`, is an `error`.

## How the monitor uses it

At each sample, the monitor asks every local service with a port, other
than itself, for its `status`, and gives the service the `level` it
answers, with its summary in the message. This is the built-in
`service.status` check:

```text
System: WARN   (0 errors, 1 warning)
  WARN   PRICES warn: prices stale: no change for 75s   since 10:41:30
```

- A service that does not offer `status` (it answers `unknown_topic`) is
  not checked.
- A service that cannot be reached, does not answer in time, or answers
  without a valid `level` is at `error`.
- A stopped service, or one started less than 10 seconds ago, is not
  checked.
- RATA_CRON is left out, since its status is its jobs' levels, which the
  job checks already report.

Each request waits at most a third of the sampling interval, and at most
5 seconds. A `[[check]]` in `monitor.toml` can change which services are
asked, or report a service's `error` as `warn`; see [Health
checks](../monitoring/health-checks.md#the-servicestatus-check).

## How `rata status` uses it

`rata status -v` asks each running local service with a port, and each
remote service, for its `status`, all at once, waiting at most 3 seconds,
and shows the level and summary on a `status` line:

```text
PRICES        running  4121   Price table
    rmp        port 7770 on localhost; TLS; secret prices.secret
    status     OK     3 prices, changed 4s ago
```

A service that can't be reached, or whose answer has no `level`, shows
`ERROR` and why; one without a `status` topic shows `none`. The exit
status of `rata status` still says only whether services are running.

`rata status --json` asks the running local services with a port (remote
services aren't in the JSON) and gives each of them `rmp_status`:

```json
"rmp_status": {"result": "answered", "level": "warn", "summary": "price feed 4s behind", "fields": {"lag_ms": 4120}}
"rmp_status": {"result": "none"}
"rmp_status": {"result": "failed", "message": "does not answer on RMP: ..."}
```

A stopped service, or one without a port, has no `rmp_status`. See
[Starting and stopping](../services/starting-and-stopping.md#rmp-status).

## rata's own services

Both of rata's long-running services answer `status` with the same
document as their `--json` command:

- **The monitor** (RATA_MONITOR): the same document as `rata mon --json`,
  for all services; its `level` is the system status, and its `summary`
  the status line, such as `2 checks ok` or `CACHE not running`. The
  monitor builds it after each sample and brings its time-dependent parts
  (`age_secs`, `fresh`, `level`, `summary`) up to date once a second. See
  [Configuring the
  monitor](../monitoring/configuring.md#serving-the-status-over-rmp).
- **The scheduler** (RATA_CRON): the same document as `rata job --json`,
  for every job in the `cron.toml` it loaded; its `level` is the worst job
  level. It rebuilds it from the job state files once a second. See
  [`rata job status`](../jobs/rata-job.md#rata-job-status).

So a program on another host can watch a whole install by asking its
monitor for `status`, as [Connecting two
hosts](tls-and-secrets.md#connecting-two-hosts) sets up.

Writing a `status` handler for your own service is in [Reporting
status](../develop/rmp/status.md).

<!-- nav -->
[← 27. RMP services in a rata install](services.md) · [Contents](../README.md) · [29. TLS and secrets →](tls-and-secrets.md)
<!-- /nav -->
