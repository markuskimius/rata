# 15. Jobs and schedules

<!-- nav -->
[← Part IV. Scheduled jobs](README.md) · [Contents](../README.md) · [16. How jobs run →](how-jobs-run.md)
<!-- /nav -->

Jobs are defined in `$RATA/core/cfg/cron.toml`. Like every config
source, it is rendered into `$RATA/work/cfg/cron.toml` by `rata install`
(see [Configuring services](../services/configuring.md)). RATA_CRON reads
the rendered file **when it starts**, so after a change:

```console
$ rata install
$ rata restart RATA_CRON
```

Restarting RATA_CRON never stops a job that is running (see
[How jobs run](how-jobs-run.md)). `rata job start` reads `cron.toml`
itself, so a manual run always uses the latest file.

## A job

```toml
version = 1

[[job]]
name         = "ARCHIVE"
description  = "Compress and prune old files"
schedule     = ["15 3 * * *", "@reboot"]
command      = "rata archive"
max_runtime  = "30m"
```

`rata init` writes this ARCHIVE job (from
[`docs/init.cron.toml`](../init.cron.toml)). It runs `rata archive` at
03:15 every night, and also whenever RATA_CRON starts, for machines that
are not always on at 03:15.

- **`name`** (required): letters, digits, and `_`, not starting with a
  digit; ALL CAPS by convention, as for services. On the command line, a
  name ignores case when only one job matches it.
- **`command`** (required): a string, split into words like a service's
  `start`, or an array of words. It runs without a shell, in `$RATA`, and
  `${RATA}` is replaced by the install's path. To use a shell, write
  `["sh", "-c", "..."]`. See [Commands and processes](../services/processes.md)
  for how a command line is split.
- **`schedule`** (optional): one entry or a list of them (see below).
  Without it, the job runs only when you start it with `rata job start`.
- **`description`** (optional): a short name.
- **`max_runtime`** (optional): a run that takes longer is reported by
  the monitor. The run is not stopped.
- **`timeout`** (optional): a run that takes longer is stopped.
- **`stop_timeout`** (optional, default `"10s"`): how long a stop waits
  before killing the job.
- **`ok_exit`** (optional, default `[0]`): the exit codes that count as
  success.

Durations are a whole number and `s`, `m`, `h`, or `d` (`"90s"`,
`"30m"`, `"2h"`). The full list of settings is in
[`cron.toml`](../reference/cron-toml.md).

A job that may run long, and must not run forever:

```toml
[[job]]
name         = "SYNC"
schedule     = "*/15 * * * *"
command      = ["${RATA}/bin/sync", "--all"]
max_runtime  = "15m"            # report a run longer than this
timeout      = "2h"             # stop a run longer than this
stop_timeout = "30s"
ok_exit      = [0, 3]           # 3 means "nothing to do"
```

`rata check` validates `cron.toml` and shows each job's next run and the
command it runs:

```console
$ rata check
...
cron work/cfg/cron.toml OK (2 jobs)
  ARCHIVE  15 3 * * *, @reboot  next 2026-11-29 03:15
           command  rata archive
  SYNC     */15 * * * *  next 2026-11-28 09:15
           command  /srv/rata/bin/sync --all
```

Packages can add jobs of their own in `<package>/include/cron.toml`,
without editing yours; see
[Services from other packages](../services/packages.md).

## Five-field cron

A schedule entry is most often a five-field cron expression, in **local
time**:

```text
┌───────── minute        0-59
│ ┌─────── hour          0-23
│ │ ┌───── day of month  1-31
│ │ │ ┌─── month         1-12 or jan-dec
│ │ │ │ ┌─ day of week   0-7 or sun-sat (0 and 7 are both Sunday)
│ │ │ │ │
15 3 * * *
```

Each field takes:

- `*`: every value;
- a number: `15`;
- a range: `1-5`, `mon-fri`;
- a list: `1,15`, `8,20`;
- a step: `*/15` (every 15th value), `0-30/10` (0, 10, 20, 30).

Some examples:

| Entry | Runs |
|---|---|
| `15 3 * * *` | 03:15 every day |
| `*/10 9-17 * * mon-fri` | every 10 minutes from 09:00 to 17:50, Monday to Friday |
| `0 8,20 * * *` | 08:00 and 20:00 |
| `0 0 1 * *` | midnight on the first of each month |
| `30 6 * * sun` | 06:30 on Sundays |

As in other crons, when both the day of the month and the day of the week
are restricted, a day matches when **either** does: `0 9 1 * mon` runs at
09:00 on the first of the month and on every Monday.

A schedule that can never match, like `0 0 30 2 *` (February 30th), is a
config error, as is an entry listed twice.

## `@` names

| Entry | Same as |
|---|---|
| `@hourly` | `0 * * * *` |
| `@daily`, `@midnight` | `0 0 * * *` |
| `@weekly` | `0 0 * * 0` |
| `@monthly` | `0 0 1 * *` |
| `@yearly`, `@annually` | `0 0 1 1 *` |

A job runs when **any** of its entries matches, so a list can combine
them: `["0 12 * * mon-fri", "@reboot"]`.

## `@reboot` and `@shutdown`

Two entries are not about the time:

- **`@reboot`** runs the job when RATA_CRON starts, including after
  `rata restart RATA_CRON`, not only when the machine boots.
- **`@shutdown`** runs the job when RATA_CRON is told to stop. That is
  reliable for `rata stop RATA_CRON`, but not when the operating system
  shuts down, which may not leave the job time to run.

Since a bare `rata stop` leaves RATA_CRON running (it sets
`explicit_stop`), `@shutdown` jobs run only when RATA_CRON is stopped by
name, with `--all`, or by the operating system.

An `@reboot` or `@shutdown` run that is skipped because the job is
already running is recorded, but not reported as a problem (see
[Skipped runs](how-jobs-run.md#one-run-at-a-time)).

## Time, and runs that are not made up

RATA_CRON wakes at the start of every local minute and starts the jobs
whose entries match that minute.

- **No catch-up.** Minutes that pass while RATA_CRON is not running, or
  while the machine sleeps, are not made up. A job due at 03:15 on a
  laptop that was asleep at 03:15 does not run until 03:15 the next day.
  Add `@reboot` if it should run at start instead.
- **Clocks going back** (the end of daylight saving time): a minute that
  already ran does not run again. During the repeated hour, an entry such
  as `*/15` runs only in the first pass.
- **Clocks going forward** (the start of daylight saving time): an entry
  whose time falls in the skipped hour, such as `30 2 * * *`, runs right
  after the change. This is the only time a run is made up.

<!-- nav -->
[← Part IV. Scheduled jobs](README.md) · [Contents](../README.md) · [16. How jobs run →](how-jobs-run.md)
<!-- /nav -->
