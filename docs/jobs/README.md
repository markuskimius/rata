# Part IV. Scheduled jobs

<!-- nav -->
[← 14. The CSV files](../monitoring/csv-files.md) · [Contents](../README.md) · [15. Jobs and schedules →](schedules.md)
<!-- /nav -->

A **job** is a command that runs on a schedule, such as a nightly cleanup,
or only when you start it. rata runs jobs with its own scheduler,
**rata-cron**, which runs as the `RATA_CRON` service. `rata init` adds it
to `service.toml`:

```toml
[[service]]
name          = "RATA_CRON"
description   = "rata Scheduler"
start         = "rata-cron"
explicit_stop = true
port          = 7768
```

RATA_CRON runs the jobs in `cron.toml` on their schedules. Unlike a plain
cron, rata keeps track of every run:

- each run's output goes to its own log file;
- its start, end, exit code, and run time are recorded in a CSV file;
- a job never runs twice at once;
- rata-monitor reports a run that failed, ran past its `max_runtime`, or
  was skipped because the previous run was still going, through the same
  checks and notifiers as everything else
  ([Health checks](../monitoring/health-checks.md#jobs)).

```console
$ rata job
JOB      LEVEL  STATE            LAST    EXIT  TOOK     ENDED     NEXT              SCHEDULE
ARCHIVE  OK     idle             ok      0     1m 42s   03:16:42  2026-11-29 03:15  15 3 * * *, @reboot
REPORT   ERROR  idle             failed  1     14m 21s  08:14:21  20:00:00          0 8,20 * * *
SYNC     ERROR  running 21m 12s  ok      0     3m 05s   08:33:05  09:00:00          */15 * * * *

  ERROR  job REPORT failed (exit 1)
  ERROR  job SYNC running 21m 12s (max 15m)
```

`rata init` sets up one job, ARCHIVE, which runs `rata archive` every
night ([Part V](../archive/README.md)).

The design notes, with the reasons behind these choices, are in
[Appendix: scheduled jobs](../design/cron.md).

<!-- part-contents -->
- [15. Jobs and schedules](schedules.md)
  <br>[A job](schedules.md#a-job) · [Five-field cron](schedules.md#five-field-cron) · [`@` names](schedules.md#-names) · [`@reboot` and `@shutdown`](schedules.md#reboot-and-shutdown) · [Time, and runs that are not made up](schedules.md#time-and-runs-that-are-not-made-up)
- [16. How jobs run](how-jobs-run.md)
  <br>[RATA_CRON and runners](how-jobs-run.md#rata_cron-and-runners) · [The environment](how-jobs-run.md#the-environment) · [The log](how-jobs-run.md#the-log) · [One run at a time](how-jobs-run.md#one-run-at-a-time) · [How a run ends](how-jobs-run.md#how-a-run-ends) · [Run time](how-jobs-run.md#run-time) · [Stopping a run](how-jobs-run.md#stopping-a-run) · [The run CSV](how-jobs-run.md#the-run-csv) · [Monitoring](how-jobs-run.md#monitoring) · [Older installs and upgrades](how-jobs-run.md#older-installs-and-upgrades)
- [17. Managing jobs with rata job](rata-job.md)
  <br>[`rata job status`](rata-job.md#rata-job-status) · [`rata job start`](rata-job.md#rata-job-start) · [`rata job stop`](rata-job.md#rata-job-stop) · [`rata job restart`](rata-job.md#rata-job-restart) · [`rata job log`](rata-job.md#rata-job-log) · [Exit status](rata-job.md#exit-status)
<!-- /part-contents -->

<!-- nav -->
[← 14. The CSV files](../monitoring/csv-files.md) · [Contents](../README.md) · [15. Jobs and schedules →](schedules.md)
<!-- /nav -->
