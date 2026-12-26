# Appendix C. Design: scheduled jobs (RATA_CRON)

<!-- nav -->
[← Appendix B. Design: health checks, system status, and alerts](alerts.md) · [Contents](../README.md) · [Appendix D. Design: rex and `rata install` →](rex.md)
<!-- /nav -->

Status: built in rata 0.6.0 (2026-11-28).
The rata book is the user documentation (see [Scheduled
jobs](../jobs/README.md)); this file records the
design and the reasons for it.

rata starts and stops long-running services, and the monitor watches them.
This design adds **jobs**: commands that run on a schedule, finish, and
exit. One example is `rata archive` every night. Each run:

- has its stdout and stderr saved to a log file for that run;
- has its exit code and run time recorded in a daily CSV;
- runs alone: a job never runs twice at once;
- is watched by rata-monitor, which reports a failed run, a run that goes
  past its `max_runtime`, and a run that was skipped because the last one
  was still going, and sends notifications through the existing
  `[[notify]]` setup.

You can start, stop, and restart a job by hand with `rata job`, and those
runs are logged and monitored the same way.

A **runner** is the small process that looks after one run of one job. It
is `rata-cron` started in a hidden mode. It takes the job's lock, opens the
run's log, starts the command, waits for it to end, records the exit code
and duration, and exits, which releases the lock. RATA_CRON only decides
when a job is due and starts a runner. It never runs a job itself, so
stopping or restarting RATA_CRON leaves runs that are going untouched.

## The service

- A new binary, `rata-cron`, run as the service `RATA_CRON`. Long-running
  services that ship with rata get their own binary.
- `rata init` writes it to `service.toml` after RATA_MONITOR, so the
  monitor starts first and stops last:

  ```toml
  # rata-cron runs the jobs in work/cfg/cron.toml; see them with `rata job`.
  # A bare `rata stop` leaves it running; stopping it never stops a job
  # that is running.
  [[service]]
  name          = "RATA_CRON"
  description   = "rata Scheduler"
  start         = "rata-cron"
  explicit_stop = true
  ```

- RATA_CRON only keeps time. Each run happens in its own **runner**
  process (see [Runs](#runs)), so stopping or restarting RATA_CRON never
  touches a job that is running and never loses its result.
- It reads `cron.toml` once, when it starts, as the monitor does with
  `monitor.toml`. After editing the file, run `rata restart RATA_CRON`.
  This runs the `@shutdown` jobs and then the `@reboot` jobs (see below).
- The existing built-in `service.running` check covers RATA_CRON itself:
  if it is not running, the monitor reports an error.

## Files

| Path | What |
|---|---|
| `work/cfg/cron.toml` | Job config (optional; without it, there are no jobs) |
| `work/cron/run_YYYYMMDD.csv` | One row per run start, end, or skip |
| `work/cron/state/<JOB>.json` | The job's latest run, rewritten in place |
| `work/log/cron/<JOB>_YYYYMMDD_HHMMSS.n.log` | One log per run, named by `logfile.rs` |
| `work/run/cron/<JOB>.lock` | Held for the whole run |
| `work/run/cron/<JOB>.stop` | Stop request from `rata job stop` |
| `work/log/RATA_CRON_*.log` | RATA_CRON's own log, as for any service |

## `cron.toml`

```toml
version = 1                              # optional; only 1 is accepted

[[job]]
name         = "ARCHIVE"                 # required; same rules as service names
description  = "Compress and prune old files"   # optional
schedule     = ["15 3 * * *", "@reboot"] # optional; a string or a list
command      = "rata archive"            # required; string or array, as `start`
max_runtime  = "30m"                     # optional; see job.runtime
timeout      = "2h"                      # optional; stop the run after this long
stop_timeout = "10s"                     # optional; how long a stop waits before killing
ok_exit      = [0]                       # optional; exit codes that count as success
```

- Job names follow the service name rules (letters, digits, `_`, not
  starting with a digit; ALL CAPS by convention). Each name must be unique
  in the file, and they are case-sensitive there. On the command line they
  match case-insensitively when only one job matches. A job may have the
  same name as a service; the two never mix, because jobs are only named
  by `rata job`.
- `command` is split and `${RATA}` is expanded the same way as a service's
  `start`. It runs without a shell, with `$RATA` as the working directory.
  To use a shell, write `command = ["sh", "-c", "..."]`.
- Durations use the monitor's format: a whole number and `s`, `m`, `h`, or
  `d`. (`stop_timeout` here is a duration string, not the bare seconds
  used in `service.toml`, so that every duration in the file is written
  the same way.)
- Every setting except `name` and `command` is optional. Without
  `max_runtime`, a run never goes into `job.runtime` error. Without
  `timeout`, a run is never stopped automatically.
- Unknown fields are rejected. Errors carry the line and column. `rata
  check` validates the file.

### Schedules

`schedule` takes one entry or a list of entries. A run starts whenever any
entry matches. If two entries match the same minute, they start one run
between them, not two.

| Entry | Runs |
|---|---|
| `m h dom mon dow` | Standard five-field cron, in local time |
| `@hourly`, `@daily` (`@midnight`), `@weekly`, `@monthly`, `@yearly` (`@annually`) | `0 * * * *`, `0 0 * * *`, `0 0 * * 0`, `0 0 1 * *`, `0 0 1 1 *` |
| `@reboot` | When RATA_CRON starts |
| `@shutdown` | When RATA_CRON is told to stop |

A job without `schedule` runs only when you start it with `rata job start`.

**Cron fields** follow Vixie cron:

- Each field is `*`, a number, a range (`1-5`), a list (`1,15`), or a step
  (`*/15`, `0-30/10`).
- Months and weekdays also take names (`jan`, `mon`), with case ignored.
  For weekdays, `0` and `7` both mean Sunday.
- When both day-of-month and day-of-week are restricted (neither is `*`),
  cron's own rule applies: the entry matches on **either** day.
- An entry that can never match, such as `0 0 30 2 *` (Feb 30), is a
  config error.

**`@reboot`** means "when RATA_CRON starts", not when the machine boots.
That includes `rata start RATA_CRON` and `rata restart RATA_CRON`. The
name is kept because cron users already know it.

**`@shutdown`** runs when RATA_CRON gets its stop signal (SIGTERM or
SIGINT, or CTRL_BREAK and the other console events on Windows). RATA_CRON
starts those runs, waits up to 5 seconds for each runner to take its lock
and start the job, then exits. The jobs keep running after that. `rata
stop` waits up to RATA_CRON's `stop_timeout` (10 s by default), which
covers this.

- It is reliable for `rata stop RATA_CRON` and `rata restart RATA_CRON`.
- It is **not** reliable when the operating system shuts down or the user
  logs off. Windows allows only a few seconds there, and Unix may kill
  everything at once. Such a job might not start, or might start and be
  killed.
- It never runs when RATA_CRON crashes or is killed.

### Time

- Schedules use local time, read through jiff each minute.
- RATA_CRON wakes at the start of every local minute and starts the jobs
  whose entries match that minute.
- **No catch-up.** Minutes that pass while RATA_CRON is not running are
  never made up. This also covers a sleeping laptop and a clock stepped
  forward. Each minute counts on its own; a run is never queued.
- **Clocks going back** (the end of daylight saving time, or the clock
  being corrected): a local minute that has already had its runs does not
  run them again. During the repeated hour, an entry such as `*/15` runs
  only in the first pass through that hour.
- **Clocks going forward** (the start of daylight saving time): an entry
  whose time falls in the skipped hour (`30 2 * * *`) runs once, right
  after the change. This is the only time a run is ever "made up", and it
  happens only for a daylight-saving change, not for any other clock jump.

## Runs

### The runner

Every run, whether scheduled, `@reboot`, `@shutdown`, or manual, happens
in a hidden runner process, `rata-cron __run <JOB> --trigger <T>`. Users
never type this; `rata job start` runs it for them.

**Launch.** The runner is started through a short-lived launcher process
that exits right away. As a result:

- the runner is not a child of RATA_CRON, so its job's CPU and memory are
  not added to RATA_CRON's row in `service_*.csv`;
- the Windows forced stop of RATA_CRON (`TerminateProcess` on the service
  and its descendants) cannot reach it;
- on Unix, the runner is in its own session (`setsid`), so the signals
  `rata stop` sends to RATA_CRON's process group do not reach it either.

The caller (RATA_CRON or `rata job start`) waits until the runner reports
that it has started the job, skipped the run, or could not start it. The
runner reports through a small "ready" file in `work/run/cron`, named by
the caller and written through a temporary file and a rename. A file works
the same way on every platform, and needs no pipe or handle to survive the
launcher. RATA_CRON waits up to 5 s for each runner it starts, so its log
says what happened; `rata job start` waits up to 10 s. RATA_CRON removes
ready files more than an hour old when it starts.

**The steps of a run:**

1. Take `work/run/cron/<JOB>.lock` with `File::try_lock`, without waiting.
   If the lock is held, the previous run is still going: write a `skip`
   row and exit.
2. Read `state/<JOB>.json`. If it says a run is still `running`, that run's
   runner died. Check whether its job process (PID plus start time) is
   still alive:
   - **alive:** the old job is still running without its runner. Write a
     `skip` row and exit, so two copies never run at once.
   - **gone:** write that run's `end` row with `outcome = lost` and an empty
     `exit_code`, then carry on.
3. Open the run's log file, and write `start` to the CSV and the state
   file.
4. Start the job with the log file as both stdout and stderr (stdin is
   null), in its own process group (Unix: its own process group; Windows:
   `CREATE_NEW_PROCESS_GROUP`, and the std handles are not inherited).
5. Wait for the job to exit. While waiting, watch for `timeout`, and for a
   `<JOB>.stop` file at least every 250 ms.
6. Write the `end` row and the state file, then release the lock by
   exiting.

**The environment the job gets.** The job inherits the environment of
whatever started the run (RATA_CRON, or the shell for `rata job start`),
plus:

| Variable | Value |
|---|---|
| `RATA` | The install |
| `RATA_JOB` | The job's name |
| `RATA_JOB_RUN` | The run id (the log file name without `.log`) |
| `RATA_JOB_TRIGGER` | The schedule entry that fired, or `manual` |

**The run's log.** rata adds a first line and a last line around the
job's own output, each with a time in the rata datetime format:

```text
2026-11-28 03:15:00.004120558 -0500  rata-cron: ARCHIVE starting (15 3 * * *): rata archive
...the job's output...
2026-11-28 03:16:42.500651311 -0500  rata-cron: ARCHIVE exited 0 after 102.497s (ok)
```

### One run at a time

The lock is the guarantee. The OS releases it when the runner exits for
any reason, so a lock can never be left stuck. If the runner dies while
its job is still alive, the state file check in step 2 keeps a second
copy from starting.

A run that is skipped because the job is still going writes a `skip` row.
For a timed entry (`15 3 * * *`, `@daily`, ...), `job.skipped` also goes
to error. An `@reboot` or `@shutdown` run that is skipped writes the `skip`
row (its `trigger` shows which) but sets no level, because those runs come
from starting or stopping RATA_CRON on purpose. For example, `rata restart
RATA_CRON` during a nightly run of a job that also has `@reboot` raises no
error. A manual `rata job start` of a job that is already running is
refused (exit 3, "already running"), and nothing is recorded, because
there was no scheduled run to miss.

### Stopping a run

`rata job stop`, and `timeout`, both stop the job the same way `rata stop`
stops a service:

1. a graceful signal to the job's process group (Unix SIGTERM; Windows
   CTRL_BREAK through the existing `rata __ctrl-break` helper);
2. after `stop_timeout`, a forced kill of the whole tree (SIGKILL, or
   `TerminateProcess`);
3. the runner records whatever exit code the job ends with. The `outcome`
   is `stopped` (from `rata job stop`) or `timeout`.

`rata job stop` asks the runner to stop by creating `<JOB>.stop`, rather
than by signalling it, because that works the same way on every platform.
It then waits until the lock is free, up to `stop_timeout` plus 5 s.

If the runner is gone but its job is still alive (the case from step 2),
`rata job stop` stops the job directly, by its PID and start time, and
writes the `lost` end row itself.

**Signals sent to the runner itself** (from the OS shutting down, or a
stray `kill`) are ignored, so that it can still record how the job ended.
When the job is killed by the same shutdown, its end row shows it (for
example, `exit_code 143`, `signal TERM`, `outcome failed`). If the runner
is killed outright, the next run, or `rata job stop`, records the run as
`lost`.

### Exit codes, always recorded

Every `end` row records an exit code, except a `lost` run, whose real exit
code can never be known:

| How the job ended | `exit_code` | `signal` |
|---|---|---|
| It exited | Its exit code | |
| Killed by a signal (Unix) | 128 + the signal number (`143`, `137`), as a shell shows it | Signal name (`TERM`, `KILL`) |
| Windows | Its raw exit code, as an unsigned number (CTRL_BREAK gives `3221225786`, which is `0xC000013A`) | |
| It could not be started (not found, not executable, ...) | `127` | |
| Lost (power cut, runner killed) | empty | |

When a job could not be started, `message` gives the reason.

### `outcome`

| Outcome | When | `job.failed` |
|---|---|---|
| `ok` | The exit code is in `ok_exit` | clears |
| `failed` | Any other exit code, including 127 | error |
| `stopped` | Stopped by `rata job stop` | error |
| `timeout` | Stopped because it ran past `timeout` | error |
| `lost` | The runner died before the job finished | error |

`job.failed` treats `stopped` as an error on purpose, in keeping with the
"no stop markers" decision for services: the job's work did not get done.

## `run_YYYYMMDD.csv`

This file uses the monitor's CSV format: a header row, the rata datetime
format, a new file each local day, each row flushed as it is written, and
a `.1.csv` file if the columns change during a day. It is written only by
runners (and by `rata job stop` for a `lost` row). The monitor never writes
it. Because each runner writes whole rows in append mode, rows from runs
happening at the same time never mix.

```csv
time,job,event,run,trigger,pid,exit_code,signal,duration_s,max_runtime_s,outcome,message
2026-11-28 03:15:00.004120558 -0500 ,ARCHIVE,start,ARCHIVE_20261128_031500.0,15 3 * * *,48211,,,,1800,,
2026-11-28 03:16:42.500651311 -0500 ,ARCHIVE,end,ARCHIVE_20261128_031500.0,15 3 * * *,48211,0,,102.497,1800,ok,
2026-11-28 08:00:00.002213870 -0500 ,REPORT,start,REPORT_20261128_080000.0,"0 8,20 * * *",48977,,,,600,,
2026-11-28 08:14:21.771200455 -0500 ,REPORT,end,REPORT_20261128_080000.0,"0 8,20 * * *",48977,1,,861.769,600,failed,
2026-11-28 09:00:00.001877421 -0500 ,SYNC,skip,,*/15 * * * *,,,,,,,previous run SYNC_20261128_084500.0 still running (pid 49120)
2026-11-28 09:05:12.330918004 -0500 ,SYNC,end,SYNC_20261128_084500.0,*/15 * * * *,49120,143,TERM,1212.329,900,stopped,stopped by rata job stop
2026-11-28 09:06:00.118220331 -0500 ,SYNC,start,SYNC_20261128_090600.0,manual,49388,,,,900,,
2026-11-28 09:06:00.120004121 -0500 ,BACKUP,end,BACKUP_20261128_090600.0,@reboot,,127,,0.001,,failed,cannot run /opt/bin/backup: No such file or directory
```

| Column | Meaning |
|---|---|
| `time` | When the event happened |
| `job` | The job's name |
| `event` | `start`, `end`, or `skip` |
| `run` | The run id, which is also the log file's name: `work/log/cron/<run>.log`. It ties a run's `start` and `end` rows together. It is empty on `skip` rows. |
| `trigger` | The schedule entry that fired, or `manual` |
| `pid` | The job's PID (not the runner's) |
| `exit_code`, `signal` | See [Exit codes](#exit-codes-always-recorded) |
| `duration_s` | Seconds from start to end, with milliseconds |
| `max_runtime_s` | The `max_runtime` in force when the run started (empty if not set), so a later config change does not rewrite history |
| `outcome` | See [`outcome`](#outcome) (end rows only) |
| `message` | Why a run was skipped, could not start, or was lost; or that it was stopped |

- A failed start writes only an `end` row, because there was no process.
- A run that crosses midnight has its `start` row in one day's file and its
  `end` row in the next. `run` links the two.
- The CSV is history only. The monitor and `rata job` read the state files
  instead, so they never search back through old days to find a weekly
  job's last run.

## State files

`work/cron/state/<JOB>.json` holds the job's latest run, and also the
last skip of a timed entry, if it happened after that run started:

```json
{
  "job": "SYNC",
  "run": {
    "run": "SYNC_20261128_084500.0",
    "trigger": "*/15 * * * *",
    "state": "running",
    "started": "2026-11-28 08:45:00.002117730 -0500 ",
    "runner_pid": 49118,
    "runner_started": 1795909500,
    "pid": 49120,
    "pid_started": 1795909500,
    "max_runtime_s": 900,
    "ended": null,
    "exit_code": null,
    "signal": null,
    "duration_s": null,
    "outcome": null,
    "message": null
  },
  "last_end": { "run": "SYNC_20261128_083000.0", "state": "ended", "outcome": "ok", "...": "..." },
  "skipped": "2026-11-28 09:00:00.001877421 -0500 "
}
```

- `run` is the latest run; `last_end` the latest run that ended (the same
  run once it ends), so `job.failed` keeps the last result while a new run
  is going. `state` is `running` or `ended`.
- **Liveness** is checked by PID and start time (seconds since the epoch,
  within 2 s), so a reused PID is never taken for the runner or the job.
- **Written atomically:** to a temporary file, then renamed over the old
  one. Rust opens files with every share flag on Windows, so a reader
  never blocks the rename; a failed rename is still retried for half a
  second.
- **Written by:** runners, `rata job stop` (for a lost run), and skips.
  Every write is a read-modify-write under a separate short lock,
  `work/run/cron/<JOB>.state.lock`, because a skip happens while another
  runner holds the run lock.
- **The JSON type** lives in `monitor::jobs`, not in `cron`, so the monitor
  needs neither the cron code nor `cron.toml` (`serde_json` is already a
  `monitor` dependency).
- **The run CSV** is appended under another short lock,
  `work/run/cron/csv.lock`, so two runners starting a new day's file never
  both write its header.
- **Cleanup:** at start, RATA_CRON deletes the state files of jobs that are
  no longer in `cron.toml`, unless that job is still running. The monitor
  never deletes files.

## Monitoring (rata-monitor)

Each sample, the monitor reads `work/cron/state/*.json`. Every file is an
item (the job), in a new `Job` scope with three built-in checks:

| Metric | Level | Clears to `ok` when |
|---|---|---|
| `job.failed` | `error` when the latest ended run's `outcome` is not `ok` | a run ends with `ok` |
| `job.runtime` | `error` while a run has gone past `max_runtime_s`; `warn` once a run that went past it has ended | the job next starts |
| `job.skipped` | `error` when a timed run was skipped because the last one was still going (`@reboot` and `@shutdown` skips set no level) | the job next starts |

Notes on the three checks:

- **`job.failed`** keeps the last ended run's result while a new run is
  going, so a failing job that runs every 15 minutes stays at error,
  instead of bouncing between error and ok with a notification each time.
  `lost` is reported as soon as the monitor sees that a `running` job's
  runner and job are both gone (by PID plus start time). It does not wait
  for the next run to write the row.
- **`job.runtime`** stays at `warn` after the long run has finished. That
  way, someone who looks at the monitor later still sees that it ran long
  and can raise `max_runtime` or make the job faster. A job without
  `max_runtime` is always `ok` here.
- **`job.skipped`:** the skip time in the state file is later than the
  current run's start. (`rata job start` on a running job is refused and
  is not a skip.)

**How these fit the existing machinery:**

- The three checks are built in for every job, the same way
  `service.running` is for services. They need no config.
- They feed `[[notify]]`, `notify_grace`, the subject line, `alert_*.csv`,
  `check_*.csv`, and the system status, with no changes to any of these.
  Example subjects: `ERROR host: job ARCHIVE failed (exit 1)`,
  `ERROR host: job SYNC running 32m (max 15m)`,
  `WARN host: job SYNC ran 21m (max 15m)`,
  `ERROR host: job SYNC skipped (previous run still going)`.
- **The monitor starts clean**, as with every other check. Each job starts
  as `unknown`, and the first sample sets its level from the state file.
  So, a job whose last run failed is notified as `unknown → error` when the
  monitor starts, and `on` pairs can leave that out.
- **A `[[check]]` with a job metric replaces the built-in check** for the
  jobs its `match` names (every job, without `match`), including the ones
  it then excludes: that is how a job is left out. It can set `match`,
  `exclude`, `name`, `notify_grace`, and `for`. For `job.failed` and `job.skipped`, it can
  also set `warn = true` instead of the default `error = true`, so that a
  job that is allowed to fail now and then is reported only as a warning.
  The levels of `job.runtime` are fixed, because its threshold is
  `max_runtime` in `cron.toml`. To stop watching a job, `exclude` it.
- **The monitor never reads `cron.toml`** and never works out schedules.
  Everything it needs, including `max_runtime`, is in the state file. That
  keeps all the schedule and time zone code in `rata-cron`.
- A job that has never run has no state file, so it is not an item.
  `rata job` still lists it.

`rata mon` gets a **JOBS** section (job, state, last outcome and exit code,
duration, and level), and `--json` gets a `jobs` array.

## `rata job`

```text
rata job [status] [NAME]...     list jobs
rata job start [-w] NAME...     run now
rata job stop NAME...           stop a run that is going
rata job restart NAME...        stop, then start
rata job log [-f] [--path] NAME print the latest run's log
```

- **`status`** (also bare `rata job`): one row per job in `cron.toml`,
  with its schedule, its next scheduled time, and whether it is running
  (and for how long). It also shows the latest run's outcome, exit code,
  duration, and when it ended, plus the job's level by the built-in rules.
  `--json` is supported.
- **`start`** launches the runner (trigger `manual`) and returns as soon
  as the job has started. Starting a job works whether or not RATA_CRON is
  running. If the job is already running, it says so and the exit code is
  3.
  - **`-w`/`--wait`** (one name only) stays attached: it follows the log
    until the job ends, then exits with the **job's** exit code (128 + n
    for a signal on Unix). That makes `rata job start -w` usable in
    scripts and handy for testing a job. Ctrl-C detaches and leaves the
    job running. To stop it, use `rata job stop`.
- **`stop`** is described in [Stopping a run](#stopping-a-run). A job that
  is not running is reported, with exit code 0, as `rata stop` does for a
  stopped service.
- **`restart`** = `stop`, then `start`. The new run's trigger is `manual`.
- **`log`** prints the latest run's log (`work/log/cron/<run>.log`, or
  `.log.gz` once `rata archive` has compressed it). `-f` follows a run that
  is going, until it ends. `--path` prints only the path.
- Names match case-insensitively when only one job matches, as for
  services. `start`, `stop`, and `restart` need at least one name; there is
  no "all jobs".

**Exit codes**, using the suite's convention:

| Command | 0 | 1 | 2 | 3 |
|---|---|---|---|---|
| `rata job [status]` | all ok | worst shown is warn | worst shown is error | cannot read config or state |
| `start`, `stop`, `restart` | done | | | not done (already running, could not stop in time, unknown name) |
| `start -w` | the job's own exit code | | | |

`start -w` is the one command whose exit code is not rata's, which is why
it is opt-in.

`rata job status` judges levels by the built-in rules only. A `[[check]]`
in `monitor.toml` that changes a job metric affects `rata mon` but not
`rata job`.

## `rata init`, `rata check`, and archiving

- `rata init` writes `work/cfg/cron.toml` from `docs/init.cron.toml`
  (`include_str!`, tested as valid):

  ```toml
  # Archive old logs and monitor data every night, and at start for
  # machines that are not always on at 03:15.
  [[job]]
  name        = "ARCHIVE"
  description = "Compress and prune old files"
  schedule    = ["15 3 * * *", "@reboot"]
  command     = "rata archive"
  max_runtime = "30m"
  ```

- `docs/init.archive.toml` gains rules for the new directories. Archive
  rules do not look in subdirectories, so each directory needs its own:

  ```toml
  [[rule]]
  path           = "work/log/cron"
  match          = ["*.log"]
  compress_after = "3d"
  delete_after   = "90d"

  [[rule]]
  path           = "work/cron"
  match          = ["*.csv"]
  compress_after = "3d"
  delete_after   = "90d"
  ```

  `state/` is not touched, because rules never look in subdirectories.
  The log of a run that is still going is protected like a service's live
  log: `current_logs` gets jobs' logs too.

- `rata check` validates `cron.toml` as well, and lists each job's next
  scheduled time.
- Existing installs: the CHANGELOG gives the `service.toml` entry, the
  `cron.toml` example, and the two archive rules to paste in.

## Windows

- **RATA_CRON itself** runs from the `work\run\bin` copy, like
  RATA_MONITOR (`bundled_copy`).
- **Runners** must not run from that same copy. A runner can outlive
  RATA_CRON, and while it runs it keeps the file open, which would make the
  next `rata start RATA_CRON` fail to replace the copy after an upgrade.
  So runners run from a copy with the version in its name,
  `work\run\bin\rata-cron-<version>.exe`, made when that file is missing.
  RATA_CRON, when it starts, removes the copies left by other versions,
  and skips any copy that is still in use (removing it fails).
- **Std handles:** the job's stdout and stderr are the log file. No other
  rata handle is inherited (`disinherit_std_handles`).
- **`TerminateProcess`** giving "access denied" on a job that is already
  exiting counts as stopped, as for services.
- **Limit:** a job whose `command` is a rata program (`rata archive`) runs
  that `rata.exe` directly (the runner's copy is in `work\run\bin`, where
  `bundled_copy` finds no `rata.exe`), so upgrading `rata.exe` fails while
  such a run is going. Archive runs are short, so this is accepted for now.

## Features and code layout

- **New feature `cron`**, which implies `monitor`: it uses the monitor's
  `store.rs` CSV writer, its duration parsing, and the state type in
  `monitor::jobs`. `cli` now includes `cron`. CI adds a `--features cron`
  build.
- `src/cron/config.rs`: `cron.toml`, with positions in errors.
- `src/cron/schedule.rs`: cron field parsing, the `@` names, `matches`,
  `next_after` (unit-tested across daylight-saving changes), and the pure
  `due_minutes`, which decides which local minutes a tick handles (no
  catch-up after more than 3 minutes; the DST gap; repeated minutes).
- `src/cron/launch.rs`: finding the runner program (and the Windows
  versioned copy), the launcher, and the ready-file wait.
- `src/cron/runner.rs`: the lock, the lost-run check, starting the job, the
  timeout and stop-file watch, recording the end, and the log's first and
  last lines.
- `src/cron/runs.rs`: `RunRow` and appending to the run CSV.
- `src/cron/control.rs`: `rata job stop`, including the orphan case.
- `src/cron/mod.rs`: RATA_CRON's minute loop, `@reboot`, `@shutdown`,
  tidying at start, and graceful stop (reusing `monitor::signal`).
- `src/bin/rata-cron.rs`: a thin `main`, with the hidden `__run`,
  `__launch`, and (Windows) `__ctrl-break` commands.
- `src/process/`: `spawn_background` (rata's own helper processes),
  `spawn_detached_with_env`, `start_times`, and `alive`.
- `src/monitor/jobs.rs`: the state files, and the job facts (level, value,
  text) for the three metrics. `check.rs` gains `Scope::Job`, the metrics,
  and the built-in job checks.
- `src/cli/job.rs`: `rata job`; `cli/mon.rs` gains the JOBS table.
- `tests/cli.rs`: end-to-end tests for runs by hand (`-w` exit codes, one
  run at a time, stop, levels, the CSV, the log), a timeout and a lost
  runner, and RATA_CRON with the monitor (`@reboot`, skips and
  `job.skipped`, `@shutdown`, and jobs surviving a stop). A hidden
  `RATA_CRON_TEST_TICK=<secs>` makes every tick a "minute", so tests never
  wait for real minutes.

## Build order

1. `schedule.rs` and `cron.toml` parsing, plus `rata check`.
2. The runner, state files, the run CSV, and `rata job start|stop|restart|log`.
3. RATA_CRON: the minute loop, `@reboot`, `@shutdown`, and `rata init`.
4. Monitor job items and the three metrics, `rata mon` JOBS, and `rata job
   status` levels.
5. Windows versioned runner copies.
6. Templates, README, `rata help`, CHANGELOG, CLAUDE.md. Release 0.6.0
   (new public API).

## Known limits

- **A stuck scheduler goes unnoticed.** Without `job.missed`, a RATA_CRON
  that is running but never starts anything is not detected. No run
  starts, so `max_runtime` and `job.skipped` never come into play, and
  every job keeps its last level. A RATA_CRON that has stopped is detected
  (by `service.running`). A stuck *job* is detected, by `job.runtime`
  going to error once the run passes `max_runtime`, and by `job.skipped`
  when its next run is due.
- **`@shutdown` is unreliable at OS shutdown** (see above).
- **No catch-up after downtime.** A daily job on a machine that is off at
  that time does not run that day, unless it also has `@reboot`.
- **Repeated hour:** during the hour repeated when daylight saving ends,
  frequent entries (`*/15`) run only once per local minute.
- **On Windows, a running job blocks upgrading the program it runs.**
- **Problems found when the monitor starts are notified again.** A job
  whose last run failed is notified again each time the monitor starts,
  as with every other check.

## Decided

- Cron syntax plus `@` names, including `@reboot` and `@shutdown`.
  `schedule` takes one entry or a list. There is no friendlier syntax.
- No catch-up after downtime.
- One run per job name at a time. A skipped timed run is an error; a
  skipped `@reboot` or `@shutdown` run is recorded but sets no level.
- `job.runtime`: error while a run is past `max_runtime`, warn after a run
  that went past it, clear at the next start.
- No `job.missed`.
- `rata stop RATA_CRON` leaves running jobs alone. `rata init` sets
  `explicit_stop` on RATA_CRON.
- `rata job start|stop|restart`. A job stopped this way counts as failed.
- An exit code is always recorded when a job ends.

## Chosen in this document, for review

- Runner per run, started through a launcher, so it is not a descendant of
  RATA_CRON.
- Stop requests by file (`<JOB>.stop`), not by signalling the runner.
- The runner ignores signals so that it can record how the job ended.
- Exit code 127 for a job that could not be started. `lost` runs have an
  empty exit code.
- `ok_exit`, `timeout` (with outcome `timeout`), and `stop_timeout` as
  durations.
- Each run's log has rata's first and last lines around the job's output.
- `RATA_JOB*` environment variables.
- State files are JSON. The monitor never reads `cron.toml`.
- `job.failed` clears on the next `ok` run, not the next start.
- `[[check]]` on job metrics can set match, exclude, name, notify_grace,
  and warn instead of error.
- `rata job` exit codes, including `start -w` returning the job's own
  code.
- `@shutdown` waits up to 5 s for its runners to start.
- Windows versioned runner copies.
- Release as 0.6.0.

## Later

- catching a stuck scheduler (planned separately);
- `catch_up = true`, for jobs that should run once after downtime;
- `rata job history NAME`, read from the run CSV;
- environment and working directory settings for each job;
- reloading `cron.toml` without a restart.

<!-- nav -->
[← Appendix B. Design: health checks, system status, and alerts](alerts.md) · [Contents](../README.md) · [Appendix D. Design: rex and `rata install` →](rex.md)
<!-- /nav -->
