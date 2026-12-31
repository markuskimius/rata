# 12. Health checks

<!-- nav -->
[← 11. Configuring the monitor](configuring.md) · [Contents](../README.md) · [13. Notifications and the heartbeat →](notifications.md)
<!-- /nav -->

After each sample, the monitor runs its **checks**. A check looks at one
metric, such as how full each disk is, and gives every item it covers a
**level**: `ok`, `warn`, or `error`. The worst level of all the items is
the **system status**, which `rata mon` shows on its first line and which
[notifiers](notifications.md) report when it changes.

Some checks are built in. The rest you add to `monitor.toml` as
`[[check]]` tables. All of a check's settings are listed in
[`monitor.toml`](../reference/monitor-toml.md); this chapter explains
them.

## Levels

There are only three levels, from best to worst:

- `ok`: the item is within its thresholds.
- `warn`: it is past its `warn` threshold.
- `error`: it is past its `error` threshold, or the monitor cannot tell.

Each item a check covers has a level of its own. An item is a mount point
for a disk metric, an interface for a network metric, a service, a job,
or the host itself for host metrics such as `cpu.pct`.

## A first check

```toml
[[check]]
metric = "disk.used_pct"
warn   = 80
error  = 95
```

This check covers every disk the monitor records. A disk more than 80%
full is at `warn`, and more than 95% full at `error`. In `rata mon`:

```text
System: WARN   (0 errors, 1 warning)
  WARN   /data disk 83.1% full (over 80%)          since 09:02:00
```

A check needs `metric`, and a threshold-based metric like this one needs
at least one of `warn` and `error`. After changing checks, run `rata install` and `rata restart RATA_MONITOR`.

## Metrics

The metrics come in groups, by what their items are:

- **The host:** `cpu.pct` (% of the whole host), `load.per_core` (the
  1-minute load average divided by the number of cores; not on Windows),
  `mem.avail_pct` and `mem.avail` (memory available, as a percentage or in
  bytes), and `swap.used_pct` (skipped on a host without swap).
- **Disks** (mount points): `disk.used_pct` and `disk.avail` (bytes free).
- **Network interfaces:** `net.rx_rate` and `net.tx_rate` (bytes per
  second), `net.drop_rate` (dropped packets per second, received and sent
  together), and `net.error_rate` (errors per second, likewise).
- **Services:** `service.running`, `service.restarts`, `service.cpu_pct`
  (% of one core), `service.rss` (bytes), and `service.status` (what the
  service says about itself over RMP).
- **Jobs:** `job.failed`, `job.runtime`, and `job.skipped`.
- **Clusters:** `cluster.peer`, `cluster.primary`, and `node.state`.

Each metric has a natural direction. Higher is worse for most; lower is
worse for `mem.avail_pct`, `mem.avail`, and `disk.avail`. The full list,
with units, is in [`monitor.toml`](../reference/monitor-toml.md).

A check whose data is not recorded here is skipped: host metrics when the
monitor runs with `system = false`, and `load.per_core` on Windows.
`rata check` warns about such checks.

## Choosing items

Without `match`, a check covers every item of its kind. `match` narrows
it to the items whose names match a glob pattern (`*` and `?`), or any of
a list of them; `exclude` leaves some out:

```toml
[[check]]
metric  = "disk.avail"
match   = ["/data*", "/var"]
exclude = ["/data/scratch"]
error   = "< 5GB"
```

An item named exactly in `match` (with no `*` or `?`), like `/var` here,
is expected to be there: if it is missing from a sample, it is at `error`
("/var not found"). Items matched only by a glob that disappear, such as
an unplugged USB drive, are dropped without a level.

## Thresholds

A bare number uses the metric's direction: `warn = 80` on `disk.used_pct`
means "more than 80", and `warn = 15` on `mem.avail_pct` means "less than
15". The level rises when the value goes past the threshold.

A string can state the direction and a unit:

<!-- toml: fragment -->
```toml
error = "< 15"        # lower than 15
warn  = "> 5GB"       # more than 5 GiB
warn  = "> 10MB/s"    # a rate
```

Sizes are powers of 1024: `KB`, `MB`, `GB`, and `TB` mean KiB, MiB, GiB,
and TiB, as `rata mon` prints them (`KiB` and so on also work). A rate
adds `/s`.

**Keeping a level from flapping.** A value that sits right on a threshold
would go up and down from sample to sample. `warn_clear` and
`error_clear` set where a level is left, separately from where it is
entered:

```toml
[[check]]
metric      = "disk.used_pct"
match       = "/data*"
warn        = 80
warn_clear  = 75
error       = 95
error_clear = 90
name        = "data disks"
```

Here a disk enters `warn` above 80% and leaves it only below 75%; it
enters `error` above 95% and drops back below 90%. Each defaults to its
threshold. A clear value must be on the better side of its threshold;
`rata check` rejects `warn = 80, warn_clear = 85`.

**Waiting before raising a level.** `for` is how long a value must stay
past a threshold before the level rises, so a short spike is not
reported:

```toml
[[check]]
metric = "cpu.pct"
warn   = 90
for    = "5m"
```

Levels drop without waiting. Durations are a whole number and a unit:
`s`, `m`, `h`, or `d` (`"30s"`, `"5m"`).

`name` is a label for the check's messages: with it, the message above
reads `data disks: /data disk 96.2% full (over 95%)`.
`notify_grace` sets how long a change must last before it is notified;
see [Notifications](notifications.md#waiting-notify_grace).

## Services

**The built-in `service.running` check.** With no configuration, every
service in `service.toml` is checked for running: a stopped service is an
`error`. Two kinds of service are left out: services that set
`explicit_start`, which are often stopped on purpose, and the monitor
itself, whose absence shows up as out-of-date data instead (see
[Stale data](#stale-data)). In a [cluster](../clusters/README.md), a
service whose `run_in` leaves out the node's role is `held`, not stopped:
it is `ok` ([Services and jobs in a cluster](../clusters/services-and-jobs.md#which-services-run)).

A service you stopped on purpose is reported too: there is no way to mark
a stop as intended. To judge some services differently, write your own
`service.running` check; it takes the place of the built-in one for the
services it matches (a service it excludes keeps the built-in check):

```toml
[[check]]
metric = "service.running"
match  = "REPORTS"
warn   = false            # a stopped REPORTS is only a warning
```

`service.running` takes only `error = false` or `warn = false`: the level
to give a service that is not running. A `service.running` check also
covers the services it matches that the built-in check leaves out, such as
ones that set `explicit_start`.

**Restarts.** `service.restarts` counts how often a service restarted (a
new PID, or uptime going down) within `window` (default `"1h"`).
Counting starts when the monitor starts, and `rata restart` counts too:

```toml
[[check]]
metric = "service.restarts"
warn   = 2
error  = 5
window = "30m"
```

`service.cpu_pct` and `service.rss` judge a service's CPU (as a
percentage of one core) and memory while it runs.

## The `service.status` check

A service knows its own health better than the monitor can see from
outside. A service that serves RMP (it has a `port` in `service.toml`)
can answer the `status` topic with a `level` and a one-line `summary`
(see [The status topic](../rmp/status.md)). At each sample,
the monitor asks every local service with a port, other than itself, for
its `status`, and gives the service the `level` it answers, with its
summary in the message:

```text
System: WARN   (0 errors, 1 warning)
  WARN   PRICES warn: prices stale: no change for 75s   since 10:41:30
```

This is built in; it needs no configuration. The requests run while the
sample is taken, and each waits at most a third of the interval, and at
most 5 seconds.

- A service that does not offer `status` (it answers `unknown_topic`) is
  not checked.
- A service that cannot be reached, does not answer in time, or answers
  without a valid `level` is at `error`.
- A service that is stopped, or started less than 10 seconds ago, is not
  checked. `service.running` covers the first; the second gives a service
  time to start listening.
- RATA_CRON is left out, since its status is its jobs' levels, which the
  job checks already report.

A `[[check]]` for `service.status` replaces the built-in one for every
service its `match` names (all of them, without `match`), including those
it then excludes, so `exclude` is how to stop asking a service. It can set
`warn = true` to report a service's `error` as `warn`. Matching RATA_CRON
puts it back:

```toml
[[check]]
metric = "service.status"
match  = ["PRICES", "RATA_CRON"]
```

`rata status -v` shows each service's answer too.

## Jobs

Every job that has run gets three built-in checks, which need no
configuration:

- `job.failed` is `error` when the job's last run did not end `ok`: its
  exit code was not in `ok_exit`, or it was stopped, timed out, or lost.
  It clears on the next `ok` run.
- `job.runtime` is `error` while a run is past the job's `max_runtime`,
  and `warn` after a run that went past it, so you still see it later. It
  clears when the job next starts.
- `job.skipped` is `error` when a timed run was skipped because the
  previous one was still going. It clears when the job next starts.

[How jobs run](../jobs/how-jobs-run.md) explains these outcomes. The
messages read like `job REPORT failed (exit 1)` or
`job SYNC running 21m 12s (max 15m)`.

A `[[check]]` for a job metric replaces the built-in one for the jobs its
`match` names (every job, without `match`). It can set `exclude` (to stop
watching a job), `name`, `for`, and `notify_grace`, and for `job.failed`
and `job.skipped`, `warn = true` to report a warning instead of an error:

```toml
[[check]]
metric = "job.failed"
match  = "FLAKY_IMPORT"
warn   = true
```

`job.runtime` takes no thresholds: its limit is the job's `max_runtime`
in `cron.toml`. `rata job` shows each job's levels by the built-in rules
only; a `[[check]]` like the one above changes what the monitor reports
(and `rata mon` shows), not what `rata job` shows.


## Clusters

In a [cluster](../clusters/README.md), the monitor checks the cluster at
every sample, with three built-in checks that need no configuration:

- `cluster.peer` is `warn` for each other node whose monitor this node
  can't reach.
- `cluster.primary` is `error` when no node is PRIMARY, or two are, and
  `warn` when no node this node can reach is PRIMARY and some can't be
  reached.
- `node.state` is `error` when this node is FAILED, and `warn` when it
  has been starting for over twice the cluster's `transition_timeout`.

Any `[[check]]` can also set `failover = true`: in a cluster, when one of
its items reaches `error`, the node fails, and a primary fails over to
the secondary ([Failing over](../clusters/failover.md#failing-over-automatically)):

```toml
[[check]]
metric   = "disk.avail"
match    = "/data"
error    = "1GB"
failover = true
```

## The system status

The system status is the worst level of every item of every check. It is
`OK`, `WARN`, or `ERROR` on the first line of `rata mon`, `level` in
`rata mon --json` and the monitor's RMP `status`, and `RATA_ALERT_STATUS`
or `RATA_STATUS` for notifier and heartbeat commands.

Each sample's levels are written to `check_YYYYMMDD.csv`, and each change
of level to `alert_YYYYMMDD.csv` (see [The CSV files](csv-files.md)).
`rata mon` reads them to show the status and since when each item has had
its level.

## Stale data

A level is only as good as the sample behind it. When the monitor is not
running, or its newest sample is older than two intervals, `rata mon`
cannot verify anything: the status is `ERROR`, the line says why, and the
levels last recorded are shown "as of" that sample but not counted (see
[Watching with rata mon](rata-mon.md#the-system-status)). This is why
the built-in check leaves the monitor out.

A stopped monitor cannot notify anyone about itself. The
[heartbeat](notifications.md#the-heartbeat) covers that, and so does
`rata mon -q` run from cron, whose exit status is 2 when the data is out
of date.

## When the monitor starts

The monitor keeps no state between runs. Every item starts **unknown**,
and the item's first sample sets its level; until then it is not shown.
So:

- a healthy start is silent;
- a problem that is still there is notified again after each start (the
  change is `unknown->error`);
- a recovery that happened while the monitor was off is not notified.

`startup_grace`, at the top level of `monitor.toml`, holds levels down
for a while after the monitor starts:

```toml
startup_grace = "2m"
```

While it lasts, no level can rise: an item that is not ok stays unknown
until the grace is over. That suits a machine whose services take a
while to settle after a boot. The default is `"0s"`.

<!-- nav -->
[← 11. Configuring the monitor](configuring.md) · [Contents](../README.md) · [13. Notifications and the heartbeat →](notifications.md)
<!-- /nav -->
