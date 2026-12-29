# 87. cron.toml

<!-- nav -->
[← 86. monitor.toml](monitor-toml.md) · [Contents](../README.md) · [88. archive.toml →](archive-toml.md)
<!-- /nav -->

`$RATA/work/cfg/cron.toml` lists the jobs that `rata-cron`, the
`RATA_CRON` service, runs on their schedules, and that `rata job` runs by
hand. The file is optional; without it there are no jobs.

Edit the source, `$RATA/core/cfg/cron.toml`, and run `rata install`
(see [TOML templates](../rex/templates.md)). The source `rata init`
writes ends with `{% include glob("*/include/cron.toml") %}`, which adds
every package's `<package>/include/cron.toml`; such a file holds only
`[[job]]` tables (see [Services from other packages](../services/packages.md)).
RATA_CRON reads the file when it starts: run `rata restart RATA_CRON`
after a change. `rata job` and the job runners read it every time.

The guides are [Schedules](../jobs/schedules.md) and
[How jobs run](../jobs/how-jobs-run.md).

## Example

<!-- toml: cron -->
```toml
version = 1

[[job]]
name         = "ARCHIVE"
description  = "Compress and prune old files"
schedule     = ["15 3 * * *", "@reboot"]
command      = "rata archive"
max_runtime  = "30m"

[[job]]
name         = "REPORT"
schedule     = "0 8,20 * * mon-fri"
command      = ["${RATA}/bin/report", "--daily"]
max_runtime  = "15m"
timeout      = "1h"
stop_timeout = "30s"
ok_exit      = [0, 2]

[[job]]
name    = "REINDEX"                 # no schedule: only rata job start
command = "${RATA}/bin/reindex"
```

## Top-level keys

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `version` | integer | `1` | `1` | The format version. Only `1` is accepted |

## `[[job]]`

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `name` | string | required | `"ARCHIVE"` | The job's name: letters, digits, and `_`, not starting with a digit, at most 64 characters. Unique among jobs. ALL CAPS by convention |
| `description` | string | none | `"Compress and prune old files"` | A short name, on one line |
| `schedule` | string or array of strings | none | `["15 3 * * *", "@reboot"]` | When it runs: the job runs when any entry matches. See [Schedules](#schedules). Without it, the job runs only with `rata job start` |
| `command` | string or array of strings | required | `"rata archive"` | The command, written as a service's `start` (see [service.toml](service-toml.md#commands)) |
| `max_runtime` | duration | none | `"30m"` | A run longer than this is reported by the `job.runtime` check |
| `timeout` | duration | none | `"2h"` | Stop a run that takes longer than this; its outcome is `timeout` |
| `stop_timeout` | duration | `"10s"` | `"30s"` | How long a stop (`timeout`, `rata job stop`) waits after the graceful stop before killing the job. At most `"1h"` |
| `ok_exit` | array of integers | `[0]` | `[0, 2]` | Exit codes that count as success. At least one |
| `run_in` | array of strings | every state | `["primary"]` | The roles the job runs in, in a cluster: `"primary"`, `"secondary"`, `"tertiary"`. A run due while the node isn't in one is held: skipped and logged in RATA_CRON's log, which isn't an error. A run that is going when the node leaves its roles is stopped, as `rata job stop` stops it (and counts as failed). `rata job start` refuses a held job without `--force` |

Every duration must be more than 0. `rata check` warns when `timeout` is
not longer than `max_runtime`, since a run is then stopped before it is
reported as too long.

## Schedules

Each `schedule` entry is one of:

| Entry | Runs |
|---|---|
| `m h dom mon dow` | Five-field cron, in local time: minute (0-59), hour (0-23), day of month (1-31), month (1-12), day of week (0-7) |
| `@hourly` | `0 * * * *` |
| `@daily`, `@midnight` | `0 0 * * *` |
| `@weekly` | `0 0 * * 0` |
| `@monthly` | `0 0 1 * *` |
| `@yearly`, `@annually` | `0 0 1 1 *` |
| `@reboot` | When RATA_CRON starts (including `rata restart RATA_CRON`), not only when the machine boots |
| `@shutdown` | When RATA_CRON is told to stop. Reliable for `rata stop RATA_CRON`, not when the operating system shuts down |

Cron fields take `*`, numbers, ranges (`1-5`), lists (`1,15`), and steps
(`*/15`, `0-30/10`). Months and weekdays also take names: `jan` to `dec`,
`sun` to `sat`; `0` and `7` are both Sunday. Names ignore case. When both
day of month and day of week are restricted, a day matches when either
does.

These are errors: an entry that can never match (`0 0 30 2 *`), an
invalid field, a step without `*` or a range before it, and the same
entry listed twice.

**Time.** RATA_CRON wakes at the start of every local minute. Minutes that
pass while it isn't running are not made up. When clocks go back, a
minute that already ran doesn't run again; when they go forward, entries
in the skipped hour run right after the change.

## How a run sees the job

The command runs through a runner, without a shell, in `$RATA`, with its
standard output and error going to
`$RATA/work/log/cron/<JOB>_YYYYMMDD_HHMMSS.n.log`. Its environment is
RATA_CRON's (or, for `rata job start`, the caller's), plus:

| Variable | Value |
|---|---|
| `RATA` | The install's root |
| `RATA_JOB` | The job's name |
| `RATA_JOB_RUN` | The run's id, which is its log file's name without `.log`, such as `ARCHIVE_20261128_031500.0` |
| `RATA_JOB_TRIGGER` | The schedule entry that fired, such as `15 3 * * *` or `@reboot`, or `manual` |

A job runs at most once at a time: a run that comes due while the last is
going is skipped (and reported by `job.skipped`, except for `@reboot` and
`@shutdown`). Each run's start and end go to the run CSV and the job's
state file (see [Files and directories](files.md#job-runs)).

## Errors

An error names the file, line, and column: an unknown key, a value of
the wrong type, a `version` other than 1, a name that is invalid or used
twice, a `description` with a line break, a `command` that is empty or
can't be split, an invalid schedule entry, a duration that is invalid or
`0s`, a `stop_timeout` over an hour, or an empty `ok_exit`.

<!-- nav -->
[← 86. monitor.toml](monitor-toml.md) · [Contents](../README.md) · [88. archive.toml →](archive-toml.md)
<!-- /nav -->
