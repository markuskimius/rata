# 16. How jobs run

<!-- nav -->
[← 15. Jobs and schedules](schedules.md) · [Contents](../README.md) · [17. Managing jobs with rata job →](rata-job.md)
<!-- /nav -->

This chapter follows one run from start to end: who starts it, where its
output goes, what is recorded, and how it can be stopped.

## RATA_CRON and runners

**RATA_CRON never runs a job itself.** When a job is due, it starts a
**runner**: a separate `rata-cron` process, in a hidden mode, that runs
that one job once. The runner takes the job's lock, starts the command,
logs its output, waits for it to end, and records the end. `rata job
start` starts a runner the same way, so a run started by hand is
handled exactly like a scheduled one.

The runner is not a child of RATA_CRON, so:

- **stopping or restarting RATA_CRON never stops a job that is running**;
  the run carries on and is recorded as usual;
- a job's CPU and memory are not counted in RATA_CRON's row of the
  monitor's `service` file;
- `rata stop` without names leaves RATA_CRON alone anyway, because it sets
  `explicit_stop`.

A job runs whether or not RATA_CRON is running when you start it by hand.
Scheduled runs need RATA_CRON.

## The environment

The command runs without a shell, in the `$RATA` directory, with no
input (stdin is empty). It inherits the environment of whatever started
the run (RATA_CRON, or your shell for `rata job start`), plus:

| Variable | Value |
|---|---|
| `RATA` | The install's path |
| `RATA_JOB` | The job's name |
| `RATA_JOB_RUN` | The run id, which is also the log's name: `ARCHIVE_20261128_031500.0` |
| `RATA_JOB_TRIGGER` | The schedule entry that fired (`15 3 * * *`, `@reboot`), or `manual` |

## The log

Each run's output, standard output and standard error together, goes to
its own file:

```text
$RATA/work/log/cron/<JOB>_YYYYMMDD_HHMMSS.n.log
```

named like a service's log (see
[Starting and stopping](../services/starting-and-stopping.md)). rata-cron
adds a first and a last line, each with a time in the
[rata datetime format](../intro/conventions.md):

```text
2026-11-28 03:15:00.004120558 -0500  rata-cron: ARCHIVE starting (15 3 * * *): rata archive
...the job's own output...
2026-11-28 03:16:42.500651311 -0500  rata-cron: ARCHIVE exited 0 after 102.497s (ok)
```

`rata job log NAME` prints the latest run's log (see
[Managing jobs with rata job](rata-job.md#rata-job-log)). `rata archive`
compresses and deletes old job logs (by default after 3 and 90 days), but
never the log of a run that is still going.

## One run at a time

A job never runs twice at once. Each runner takes the job's lock,
`$RATA/work/run/cron/<JOB>.lock`, before it starts the command, and the
operating system releases the lock when the runner exits, so a lock is
never left stuck.

A run that comes due while the job is still running is **skipped**: the
runner records a `skip` row and exits. For a timed entry (`15 3 * * *`,
`@daily`, ...) this is a problem, since a run you expected did not
happen: the job's `job.skipped` check goes to `error`. A skipped `@reboot`
or `@shutdown` run is recorded but not reported, because those runs come
from starting or stopping RATA_CRON on purpose. For example,
`rata restart RATA_CRON` during a long nightly run of a job that also has
`@reboot` raises no error.

`rata job start` on a job that is already running is refused ("already
running", exit status 3), and nothing is recorded.

## How a run ends

When a run ends, the runner records its **exit code**, always:

- the job's own exit code;
- on Unix, 128 + n when the job was killed by signal n, as a shell shows
  it: `143` for SIGTERM, `137` for SIGKILL (the signal's name is recorded
  too);
- on Windows, the raw exit code as an unsigned number;
- `127` if the command could not be started (not found, not executable);
  the log and the run's `message` say why.

The run's **outcome** is one of:

| Outcome | When |
|---|---|
| `ok` | The exit code is in the job's `ok_exit` (default `[0]`) |
| `failed` | Any other exit code, including 127 |
| `stopped` | Stopped by `rata job stop` |
| `timeout` | Stopped because it ran past its `timeout` |
| `lost` | The runner itself was killed before the job ended, such as by a power cut |

A `lost` run has no exit code: it can never be known. It is noticed and
recorded by the next run of the job, by `rata job stop`, or by the
monitor, which checks whether the runner and the job are still alive.

Every outcome other than `ok` puts the job's `job.failed` check at
`error` until a later run ends `ok`. That includes `stopped`: the job's
work did not get done.

## Run time

`max_runtime` and `timeout` are both limits on how long a run takes, with
different effects:

- **`max_runtime`** only reports. While a run is past it, the job's
  `job.runtime` check is at `error`; after such a run ends, it stays at
  `warn` until the job next starts, so you can still see that it ran long.
- **`timeout`** stops the run (outcome `timeout`).

## Stopping a run

`rata job stop NAME`, and `timeout`, stop a run the way `rata stop` stops
a service (see [Starting and stopping](../services/starting-and-stopping.md)):

1. a graceful stop to the job's process group: SIGTERM on Unix,
   CTRL_BREAK on Windows;
2. after `stop_timeout` (default 10 s), a forced kill of the whole process
   tree;
3. the runner records whatever exit code the job ends with.

The outcome is `stopped` or `timeout`, whatever the exit code. The runner
itself ignores signals, such as those sent when the operating system shuts
down, so it can still record how the job ended.

## The run CSV

Every start, end, and skip is a row in `$RATA/work/cron/run_YYYYMMDD.csv`,
in the same format as the monitor's [CSV files](../monitoring/csv-files.md):

```csv
time,job,event,run,trigger,pid,exit_code,signal,duration_s,max_runtime_s,outcome,message
2026-11-28 03:15:00.004120558 -0500 ,ARCHIVE,start,ARCHIVE_20261128_031500.0,15 3 * * *,48211,,,,1800,,
2026-11-28 03:16:42.500651311 -0500 ,ARCHIVE,end,ARCHIVE_20261128_031500.0,15 3 * * *,48211,0,,102.497,1800,ok,
2026-11-28 09:00:00.001877421 -0500 ,SYNC,skip,,*/15 * * * *,,,,,,,previous run SYNC_20261128_084500.0 still running (pid 49120)
2026-11-28 09:05:12.330918004 -0500 ,SYNC,end,SYNC_20261128_084500.0,*/15 * * * *,49120,143,TERM,1212.329,900,stopped,stopped by rata job stop
```

- `event` is `start`, `end`, or `skip`.
- `run` ties a run's rows together. A run that crosses midnight has its
  `start` and `end` rows in different files.
- `outcome` is `ok`, `failed`, `stopped`, `timeout`, or `lost`.
- `max_runtime_s` is the limit in force when the run started.

Each job's latest run is also kept in `$RATA/work/cron/state/<JOB>.json`,
which the monitor and `rata job` read. You should not need to read it
yourself: `rata job --json` gives the same information. The columns and
the state file are described in [Files and directories](../reference/files.md).

## Monitoring

The monitor reads the state files at each sample and gives every job that
has run three checks, `job.failed`, `job.runtime`, and `job.skipped`.
They show in `rata mon`, `rata job`, and the system status, and changes
are notified like any other check, for example:

```text
ERROR web1: job REPORT failed (exit 1)
```

[Health checks](../monitoring/health-checks.md#jobs) explains the three
checks and how to change them in `monitor.toml`. A job that has never run
has no levels.

## Older installs and upgrades

**To add jobs to an install set up before rata 0.6**, add RATA_CRON to
`core/cfg/service.toml`, as shown in the [part's introduction](README.md),
create `core/cfg/cron.toml` (copy
[`docs/init.cron.toml`](../init.cron.toml)), run `rata install`, and
then `rata start RATA_CRON`. Add archive rules for the job logs and run
files too (see [Archive rules](../archive/rules.md#the-default-rules)).
If you ran `rata archive` from the system's cron, you can move it to an
ARCHIVE job instead. The [CHANGELOG](../../CHANGELOG.md) has the details.

**On Windows**, runners run from a copy of `rata-cron` with the version in
its name (such as `rata-cron-0.6.0.exe`), so a long job never blocks an
upgrade of rata-cron. But a job that runs `rata` itself, such as
`rata archive`, keeps `rata.exe` in use while it runs. After an upgrade,
run `rata restart RATA_CRON` to run the new version.

<!-- nav -->
[← 15. Jobs and schedules](schedules.md) · [Contents](../README.md) · [17. Managing jobs with rata job →](rata-job.md)
<!-- /nav -->
