# 17. Managing jobs with rata job

<!-- nav -->
[← 16. How jobs run](how-jobs-run.md) · [Contents](../README.md) · [Part V. Archiving →](../archive/README.md)
<!-- /nav -->

`rata job` shows the jobs in `cron.toml` and runs, stops, and restarts
them by hand:

```text
rata job [status] [NAME]... [--json]
rata job start [-w] NAME...
rata job stop NAME...
rata job restart NAME...
rata job log [-f] [--path] NAME
```

A name ignores case when only one job matches it, so `rata job start
archive` starts `ARCHIVE`. `start`, `stop`, and `restart` need at least
one name; there is no "all jobs". `-q` (`--quiet`) prints only errors.
None of these need RATA_CRON to be running.

## `rata job status`

`rata job`, or `rata job status`, lists every job (or the ones named):

```console
$ rata job
JOB      LEVEL  STATE            LAST    EXIT  TOOK     ENDED     NEXT              SCHEDULE
ARCHIVE  OK     idle             ok      0     1m 42s   03:16:42  2026-11-29 03:15  15 3 * * *, @reboot
REPORT   ERROR  idle             failed  1     14m 21s  08:14:21  20:00:00          0 8,20 * * *
SYNC     ERROR  running 21m 12s  ok      0     3m 05s   08:33:05  09:00:00          */15 * * * *

  ERROR  job REPORT failed (exit 1)
  ERROR  job SYNC running 21m 12s (max 15m)
```

| Column | Shows |
|---|---|
| `LEVEL` | The worst of the job's three checks; `-` for a job that has never run |
| `STATE` | `idle`, or `running` and for how long |
| `LAST`, `EXIT`, `TOOK`, `ENDED` | The last run that ended: its outcome, exit code (with the signal, like `143 (TERM)`), run time, and end time |
| `NEXT` | The next time a schedule entry matches (a time today, else a date and time); `-` for a job without a timed entry |
| `SCHEDULE` | The job's schedule entries |

A SYNC run is going while its last ended run was `ok`: `LAST` keeps the
last result until the current run ends. Below the table, each problem is
listed, worst first.

The levels come from the same three checks the monitor uses
(`job.failed`, `job.runtime`, `job.skipped`; see
[Health checks](../monitoring/health-checks.md#jobs)), worked out from
the job's state file by the built-in rules. A `[[check]]` in
`monitor.toml` that changes a job check affects what the monitor reports,
but not `rata job`.

The exit status is 0 when every job is ok, 1 for a warning, and 2 for an
error, like `rata mon`, so `rata job -q` works as a health check.

**`--json`** prints, for each job, its settings (`name`, `description`,
`schedule`, `command`, `max_runtime_secs`, `timeout_secs`), `next`,
`running` and `running_secs`, `level`, its `checks`, and its state file
(`state`: the latest run and the latest ended run), with times in the
[rata datetime format](../intro/conventions.md). At the top are the
overall `level` and a one-line `summary`. RATA_CRON serves the same
document over RMP as its `status` topic, when its service has a `port`
(`rata init` gives it 7768):

```console
$ rmp test RATA_CRON status
```

## `rata job start`

```console
$ rata job start REPORT
REPORT  started           pid 51230  log work/log/cron/REPORT_20261128_101500.0.log
```

This runs the job now, with the trigger `manual`, through a runner like
any scheduled run: the same lock, log, run CSV, and monitoring (see
[How jobs run](how-jobs-run.md)). It returns as soon as the job has
started. A job that is already running is not started again: rata says
"already running", and the exit status is 3.

**`-w`** (`--wait`) stays with the run, for one job: it shows the run's
output as it is written, until the job ends, and then exits with **the
job's own exit code** (128 + n for a signal on Unix). That makes it handy
for trying a job out, and for scripts:

```console
$ rata job start -w REPORT
REPORT  started           pid 51230  log work/log/cron/REPORT_20261128_101500.0.log
2026-11-28 10:15:00.012390114 -0500  rata-cron: REPORT starting (manual): /srv/rata/bin/report
...
2026-11-28 10:29:21.400215507 -0500  rata-cron: REPORT exited 1 after 861.388s (failed)
$ echo $?
1
```

Ctrl-C stops watching and leaves the job running; use `rata job stop`
to stop it.

## `rata job stop`

```console
$ rata job stop SYNC
SYNC  stopped           exit 143 (TERM)
```

This stops the run that is going: a graceful stop first, then, after the
job's `stop_timeout`, a forced kill (see
[Stopping a run](how-jobs-run.md#stopping-a-run)). The run's outcome is
`stopped`, which **counts as failed**: the job's `job.failed` check is at
`error` until a later run ends `ok`.

A job that is not running is reported as `not running`, with exit status
0, as `rata stop` does for a stopped service. The exit status is 3 if a
run could not be stopped. With several names, every job is stopped even
if one fails.

## `rata job restart`

`rata job restart NAME` stops the job's run, if one is going, then starts
a new one, with the trigger `manual`. The exit status is 0 when both
worked, 3 otherwise.

## `rata job log`

`rata job log NAME` prints the latest run's log. Once `rata archive` has
compressed the log, it reads the `.log.gz` file.

- **`-f`** (`--follow`) keeps printing while the run is going, until it
  ends.
- **`--path`** prints only the log file's path, for use with other tools:

  ```console
  $ less "$(rata job log --path REPORT)"
  ```

The exit status is 3 when the job has never run.

## Exit status

| Command | 0 | 1 | 2 | 3 |
|---|---|---|---|---|
| `rata job [status]` | every job is ok | the worst is `warn` | the worst is `error` | the config or state could not be read |
| `start`, `stop`, `restart` | done | | | not done (already running, could not stop, unknown name) |
| `start -w` | the job's own exit code | | | |

`rata job start -w` is the one rata command whose exit status is not
rata's own. All of rata's exit codes are in
[Exit codes](../reference/exit-codes.md).

<!-- nav -->
[← 16. How jobs run](how-jobs-run.md) · [Contents](../README.md) · [Part V. Archiving →](../archive/README.md)
<!-- /nav -->
