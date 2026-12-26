# 19. Running rata archive

<!-- nav -->
[← 18. Archive rules](rules.md) · [Contents](../README.md) · [Part II. The Rata Expression Language (REX) →](../rex/README.md)
<!-- /nav -->

`rata archive` applies the rules in `archive.toml` once and exits:

```console
$ rata archive
compressed  work/log/WEB_API_20261120_101500.0.log -> WEB_API_20261120_101500.0.log.gz
deleted     work/log/WEB_API_20260801_090000.0.log.gz
compressed  work/monitor/net_20261123.csv -> net_20261123.csv.gz
2 compressed, 1 deleted
```

It prints a line for each step (`compressed`, `moved`, `deleted`) and
the totals, or `nothing to archive`. A rule whose directory does not
exist is skipped, with a note. `-q` (`--quiet`) prints only errors.

`rata archive` never asks questions, so it can run unattended.

## Trying the rules first

`--dry-run` (`-n`) shows what would happen, without changing anything:

```console
$ rata archive -n
would compress  work/log/WEB_API_20261120_101500.0.log -> WEB_API_20261120_101500.0.log.gz
would delete    work/log/WEB_API_20260801_090000.0.log.gz
dry run: 1 to compress, 1 to delete; nothing was changed
```

Run it after changing the rules, before the next real run. `rata check`
validates `archive.toml` without looking at any files (see
[Checking the rules](rules.md#checking-the-rules)).

## When to run it

**As a job.** `rata init` sets up an ARCHIVE job that runs
`rata archive` at 03:15 every night, and whenever RATA_CRON starts (for
machines that are not always on at 03:15):

```toml
[[job]]
name        = "ARCHIVE"
description = "Compress and prune old files"
schedule    = ["15 3 * * *", "@reboot"]
command     = "rata archive"
max_runtime = "30m"
```

Each run's output goes to the job's log, and a failed run is reported by
the monitor like any job's ([Scheduled jobs](../jobs/README.md)). To archive now,
run `rata job start ARCHIVE`, or `rata archive` directly.

**From the system's scheduler.** Without RATA_CRON, run it from the
system's cron (or the Windows Task Scheduler), with `RATA` set:

```sh
0 3 * * *  RATA=/opt/rata /usr/local/bin/rata archive -q
```

How often to run it depends on the rules: ages are counted in hours or
days, so once a day is enough for most.

## Safe to interrupt

Every step is safe to interrupt, and the next run finishes the job:

- Compressing writes `x.log.gz.rata-tmp`, renames it to `x.log.gz`, then
  removes `x.log`. The compressed file keeps the original's modified time
  and permissions.
- A move within one file system is a rename. A move to another file
  system copies to a `.rata-tmp` file in `move_to` first, then renames it.
- A `.rata-tmp` file left by an interrupted run is removed by the next
  one; the original is still in place.
- A move never replaces a file. If `move_to` already has a different file
  with the same name, that file fails and stays where it is.

Files that may still be written are never touched, however old: the
current log of each running service and job, and today's monitor and
job-run files.

## The lock

Two runs never overlap. A run takes `$RATA/work/run/archive.lock` without
waiting: a second `rata archive` started while the first is going exits
at once with code 3 ("another rata archive is running"). A dry run takes
no lock.

`rata start` and `rata stop` use a different lock (`rata.lock`), so a
long archive never holds them up, and they never hold it up.

## Exit status

| Code | Meaning |
|---|---|
| 0 | Every file was handled, or there was nothing to do (including when there is no `archive.toml`) |
| 3 | A file could not be compressed, moved, or deleted, or a directory could not be read; a config error; or another `rata archive` is running |

A failure with one file does not stop the run: the other files are still
handled, each failure is printed on standard error with `FAILED`, and the
totals count it. All of rata's exit codes are in
[Exit codes](../reference/exit-codes.md).

On Windows, a job that runs `rata archive` keeps `rata.exe` in use while
it runs, so upgrade rata when the ARCHIVE job is not running.

<!-- nav -->
[← 18. Archive rules](rules.md) · [Contents](../README.md) · [Part II. The Rata Expression Language (REX) →](../rex/README.md)
<!-- /nav -->
