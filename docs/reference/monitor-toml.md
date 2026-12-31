# 86. monitor.toml

<!-- nav -->
[← 85. service.toml](service-toml.md) · [Contents](../README.md) · [87. cron.toml →](cron-toml.md)
<!-- /nav -->

`$RATA/work/cfg/monitor.toml` configures `rata-monitor`, the
`RATA_MONITOR` service: how often it samples, what it records, the checks
that give items a level, the commands it runs when levels change, and its
heartbeat. The file is optional; without it every setting has its
default, and only the [built-in checks](#built-in-checks) run.

Edit the source, `$RATA/core/cfg/monitor.toml`, and run `rata install`
(see [TOML templates](../rex/templates.md)). The monitor reads the file
when it starts, so run `rata restart RATA_MONITOR` after a change; `rata
check` validates it and warns about checks that will be skipped and
commands that are not found. `rata mon` reads it too, for the interval.

The guides are [Configuring the monitor](../monitoring/configuring.md),
[Health checks](../monitoring/health-checks.md), and
[Notifications](../monitoring/notifications.md).

## Example

<!-- toml: monitor -->
```toml
version       = 1
interval      = 30
system        = true
host          = "prod-web1"
startup_grace = "1m"

[disks]
exclude = ["/Volumes/*"]

[net]
exclude = ["utun*", "docker*"]

[[check]]
metric       = "disk.used_pct"
match        = "/data*"
warn         = 80
error        = 95
warn_clear   = 75
notify_grace = "5m"
name         = "data disks"

[[check]]
metric = "mem.avail_pct"
warn   = 15
error  = 5

[[check]]
metric = "net.rx_rate"
match  = "eth0"
warn   = "> 50MB/s"
for    = "2m"

[[check]]
metric = "service.restarts"
warn   = 3
window = "1h"

[[check]]
metric = "job.failed"
match  = "FLAKY_IMPORT"
warn   = true

[[notify]]
on      = ["error", "ok"]
input   = "mail"
command = ["/usr/sbin/sendmail", "ops@example.com"]

[heartbeat]
every   = "30s"
command = ["curl", "-fsS", "-m", "10", "https://hc-ping.com/<uuid>"]
```

## Top-level keys

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `version` | integer | `1` | `1` | The format version. Only `1` is accepted |
| `interval` | integer | `30` | `60` | Seconds between samples, 5 to 3600. Samples are taken on the clock: with 30, at `:00` and `:30` past each minute |
| `system` | boolean | `true` | `false` | `false`: record per-service stats only, not the host's (CPU, memory, disks, network). With several installs on one machine, set it in all but one |
| `host` | string | the machine's host name | `"prod-web1"` | The name used for this host in notifications |
| `startup_grace` | duration | `"0s"` | `"2m"` | While this lasts after the monitor starts, no level can rise |

### `[disks]`

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `exclude` | array of strings | `[]` | `["/Volumes/*"]` | Mount points to leave out, as patterns with `*` and `?`. Pseudo filesystems (such as `tmpfs`, `devfs`, and macOS's `/System/Volumes/*`) are always left out |

### `[net]`

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `exclude` | array of strings | `[]` | `["utun*"]` | Network interfaces to leave out, as patterns with `*` and `?`. Loopback interfaces, and interfaces that have never sent or received anything, are always left out |

## `[[check]]`

A check gives each item it matches (a mount point, an interface, a
service, a job, or the host) a level, `ok`, `warn`, or `error`, at every
sample.

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `metric` | string | required | `"disk.used_pct"` | What to check; see [Metrics](#metrics) |
| `match` | string or array of strings | every item | `"/data*"` | The items to check, as patterns with `*` and `?`. An item named exactly (no `*` or `?`) that is missing from a sample is an `error`; items matched by a pattern that disappear are dropped. Not allowed for host metrics |
| `exclude` | string or array of strings | none | `["/data/scratch"]` | Items to leave out, as patterns |
| `warn` | number, string, or boolean | none | `80` | The threshold for `warn`; see [Thresholds](#thresholds) |
| `error` | number, string, or boolean | none | `95` | The threshold for `error`. At or past `warn`, in the same direction |
| `warn_clear` | number or string | `warn` | `75` | A `warn` clears only once the value is back past this. Needs `warn` |
| `error_clear` | number or string | `error` | `90` | An `error` clears only once the value is back past this. Needs `error` |
| `for` | duration | `"0s"` | `"2m"` | How long a value must stay past a threshold before the level rises |
| `notify_grace` | duration | the notifier's | `"5m"` | Overrides every notifier's `notify_grace` for this check's items |
| `window` | duration | `"1h"` | `"6h"` | `service.restarts` only: how far back restarts are counted. More than 0 |
| `name` | string | the metric | `"data disks"` | A label for this check in messages, `rata mon`, and the CSV files |
| `failover` | boolean | `false` | `true` | In a cluster: when an item of this check reaches `error`, the node fails. The primary fails over to the secondary (if the secondary agrees; otherwise it stays PRIMARY and alerts), any other node goes to FAILED. Not within the cluster's `failover_cooldown` of the last failover |

A check needs `warn`, `error`, or both, except as the table of metrics
says. A `[[check]]` for `service.running`, `service.status`, or a job
metric replaces the [built-in check](#built-in-checks) for its items, as
described there.

## Metrics

| Metric | Items | Value | Worse when |
|---|---|---|---|
| `cpu.pct` | the host | % of the host's CPU | higher |
| `load.per_core` | the host | the 1-minute load average ÷ cores. Not on Windows | higher |
| `mem.avail_pct` | the host | memory available, % of the total | lower |
| `mem.avail` | the host | memory available, bytes | lower |
| `swap.used_pct` | the host | swap used, %. Skipped without swap | higher |
| `disk.used_pct` | mount points | space used, % | higher |
| `disk.avail` | mount points | space free, bytes | lower |
| `net.rx_rate` | interfaces | bytes received per second | higher |
| `net.tx_rate` | interfaces | bytes sent per second | higher |
| `net.drop_rate` | interfaces | packets dropped per second, received and sent | higher |
| `net.error_rate` | interfaces | errors per second, received and sent | higher |
| `service.running` | services | running or not. Takes only `error = false` or `warn = false` | not running |
| `service.restarts` | services | restarts (a new PID, or uptime going down) within `window` | higher |
| `service.cpu_pct` | services | % of one core (a service using two cores is at 200), while running | higher |
| `service.rss` | services | resident memory, bytes, while running | higher |
| `service.status` | services with a `port` | the `level` the service reports on its RMP `status` topic. Takes no threshold, or `warn = true` to report an `error` as `warn` (or `error = true`, the default) | not `ok` |
| `job.failed` | jobs | `error` when the last run did not end `ok`: an exit code not in `ok_exit`, or stopped, timed out, or lost. Clears on the next `ok` run. Takes `warn = true` (report it as `warn`) or `error = true` (the default) | |
| `job.runtime` | jobs | `error` while a run is past the job's `max_runtime`; `warn` after a run that went past it. Clears when the job next starts. Takes no thresholds | |
| `job.skipped` | jobs | `error` when a timed run was skipped because the previous one was still going. Clears when the job next starts. Takes `warn = true` or `error = true` | |
| `cluster.peer` | the other nodes of the cluster | `warn` when the node's monitor can't reach the other node's. Takes `warn = true` or `error = true` | |
| `cluster.primary` | the cluster | `error` when no node is PRIMARY, or two are; `warn` when no node it can reach is PRIMARY and some can't be reached. Takes `warn = true` or `error = true` | |
| `node.state` | this node | `error` when the node is FAILED; `warn` when it has been starting for over twice the cluster's `transition_timeout`. Takes `warn = true` or `error = true` | |

A check whose data isn't recorded is skipped, and `rata check` says so:
host metrics with `system = false`, and `load.per_core` on Windows.

## Thresholds

A threshold is a number, or a string with a direction, a number, and a
unit:

| Written | Means |
|---|---|
| `80`, `2.5` | Past 80 in the metric's natural direction (the "Worse when" column) |
| `"> 80"`, `"< 15"` | Above 80, or below 15, whatever the metric's direction |
| `"> 5GB"`, `"< 500MB"` | With a size unit, for byte metrics |
| `"> 10MB/s"` | With a rate unit, for `net.rx_rate` and `net.tx_rate` |

The level rises when the value goes past the threshold. `warn` and
`error` must point the same way, and `error` must be at least as bad as
`warn`. `warn_clear` and `error_clear` must be on the good side of their
threshold, in the same direction.

| Metric's values | Units allowed |
|---|---|
| percentages | none, or `%` |
| bytes | none (bytes), `B`, `KB`, `MB`, `GB`, `TB`, also `K`, `M`, `G`, `T` and `KiB`, `MiB`, `GiB`, `TiB`; powers of 1024; case is ignored |
| bytes per second | the same, with an optional `/s` |
| per second | none, or `/s` |
| `load.per_core`, `service.restarts` | none |

## Built-in checks

These run without any configuration:

| Check | Items | Level |
|---|---|---|
| `service.running` | every service, except ones that set `explicit_start` and the monitor itself | `error` when stopped, including stopped on purpose. In a cluster, a service whose `run_in` leaves out the node's role is `held`: `ok`, with the message `NAME held` |
| `service.status` | every running service with a `port` that started at least 10 seconds ago, except RATA_CRON | the `level` it reports, with its `summary` as the message. `error` if it can't be reached or its answer has no `level`. Not checked if it doesn't offer `status` |
| `job.failed`, `job.runtime`, `job.skipped` | every job that has run | as in [Metrics](#metrics) |
| `cluster.peer`, `cluster.primary`, `node.state` | in a cluster: the other nodes, the cluster, and this node | as in [Metrics](#metrics) |

A `[[check]]` for one of these metrics replaces the built-in check:

- For `service.status` and the job metrics, it replaces it for every item
  its `match` names (every item, without `match`), including the ones it
  then leaves out with `exclude`: that is how an item stops being
  watched. A `service.status` check that matches RATA_CRON puts it back.
- For `service.running`, it replaces it only for the services it checks,
  after `exclude`; services it excludes keep the built-in check.

`rata job` always judges jobs by the built-in job checks: a `[[check]]`
for a job metric changes only what the monitor and `rata mon` report.

The monitor keeps no state between runs: every item starts unknown, and
its first sample sets its level.

## `[[notify]]`

A notifier runs a command when levels change. Every change due at a
sample goes to one run.

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `command` | array of strings | required | `["/usr/sbin/sendmail", "ops@example.com"]` | The program and its arguments. Run directly, with no shell (on Windows, use `["cmd", "/c", "script.cmd"]` for scripts) |
| `on` | array of strings | `["warn", "error", "ok"]` | `["error", "ok->warn"]` | The changes that run it. A level (`"error"`) is entering it from any other level, including at start. A pair (`"ok->error"`, `"unknown->error"`) is that one change. `unknown->ok` never runs a notifier |
| `notify_grace` | duration | `"0s"` | `"2m"` | A change runs the command only once the item has been away from the level the notifier last acted on for this long |
| `input` | string | `"json"` | `"mail"` | What the command gets on standard input: `"json"`, `"text"`, or `"mail"` |
| `timeout` | duration | `"30s"` | `"10s"` | Kill the command after this long. More than 0 |
| `subject` | string | `"{level} {host}: {summary}"` | `"[rata] {status} {host}: {summary}"` | The subject line; see [Subjects](#subjects) |

The command runs off the sampling loop, with the monitor's environment
plus the [variables below](#notifier-input-and-environment). There is no
retry; its output and failures go to the monitor's log. `rata mon
--test-notify` runs every notifier once with a test message.

## Notifier input and environment

With `input = "json"`, standard input is a JSON document:

| Field | Meaning |
|---|---|
| `host` | The host's name (`host`, or the machine's name) |
| `rata` | The install's root, `$RATA` |
| `time` | The sample's time, in the rata datetime format |
| `status` | The system status after the changes: `ok`, `warn`, or `error` |
| `test` | `true` for `rata mon --test-notify` |
| `changes` | One object per change, with `check` (the check's `name`, or its metric), `metric`, `item`, `from` (a level, or `unknown`), `to`, `value`, `threshold`, `message`, and `since` (when the item reached the new level) |

With `input = "text"`, it is the subject, a blank line, one line per
change (`ERROR  /data disk 96% full (over 95%)   (was warn, since ...)`),
and the system status, host, `RATA`, and time. `input = "mail"` puts
`Subject:`, `MIME-Version`, and `Content-Type` headers before the text,
for `sendmail ADDRESS`.

The command's environment also has:

| Variable | Value |
|---|---|
| `RATA_ALERT_STATUS` | The system status: `ok`, `warn`, or `error` |
| `RATA_ALERT_LEVEL` | The worst new level among the changes: `ok`, `warn`, or `error` (`test` for a test) |
| `RATA_ALERT_COUNT` | The number of changes |
| `RATA_ALERT_SUBJECT` | The subject line |
| `RATA_ALERT_HOST` | The host's name |
| `RATA_ALERT_TEST` | `1` for a test, else `0` |

## Subjects

`subject` may use these placeholders; any other `{...}` is an error:

| Placeholder | Value |
|---|---|
| `{level}` | The worst new level, in capitals: `ERROR`, `WARN`, `OK`, or `TEST` for a test |
| `{status}` | The system status, in capitals |
| `{host}` | The host's name |
| `{summary}` | The changes, shortened to fit about 78 characters in all, such as `WEB not running, /data disk 96% full, +1 more` |
| `{count}` | The number of changes |

## `[heartbeat]`

The heartbeat runs a command on a timer, so a service outside the machine
can tell you when the monitor stops.

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `every` | duration | required | `"30s"` | Time between runs, at least `1s`. The first run is right after the first sample |
| `command` | array of strings | required | `["curl", "-fsS", "https://hc-ping.com/<uuid>"]` | The program and its arguments, run with no shell |
| `timeout` | duration | the smaller of `every` and `"30s"` | `"10s"` | Kill the command after this long. More than 0 |

The command's environment has `RATA_STATUS`, the system status (`ok`,
`warn`, or `error`). A run still going when the next is due makes that
one skip.

## Durations

A duration is a string: a whole number and a unit, `s`, `m`, `h`, or
`d`, such as `"30s"`, `"2m"`, `"1h"`, `"1d"`.

## Errors

An error names the file, line, and column: an unknown key, a value of
the wrong type, a `version` other than 1, an `interval` outside 5 to
3600, an unknown metric, a check without thresholds (where it needs
them), thresholds in the wrong direction or order, a key a metric doesn't
use (`window` other than for `service.restarts`, `match` for host
metrics, a clear value for a flag metric), a notifier or heartbeat with
no program, an `on` entry that isn't a level or a change, an unknown
`input`, or an unknown placeholder in `subject`.

<!-- nav -->
[← 85. service.toml](service-toml.md) · [Contents](../README.md) · [87. cron.toml →](cron-toml.md)
<!-- /nav -->
