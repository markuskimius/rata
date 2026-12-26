# Part V. Archiving

<!-- nav -->
[← 17. Managing jobs with rata job](../jobs/rata-job.md) · [Contents](../README.md) · [18. Archive rules →](rules.md)
<!-- /nav -->

rata writes a lot of files: service logs, job logs, the monitor's CSV
files, and the job-run files. It never deletes any of them while it runs.
Old files are handled by one command, **`rata archive`**, which applies
the rules in `archive.toml`: compress files after one age, then delete
them, or move them to a permanent archive, after another.

```console
$ rata archive
compressed  work/log/WEB_API_20261120_101500.0.log -> WEB_API_20261120_101500.0.log.gz
deleted     work/log/WEB_API_20260801_090000.0.log.gz
compressed  work/monitor/net_20261123.csv -> net_20261123.csv.gz
2 compressed, 1 deleted
```

A new install is set up to archive without any work from you. `rata init`
writes an `archive.toml` that compresses logs, monitor files, and job-run
files after 3 days and deletes them after 90, and an ARCHIVE job that
runs `rata archive` every night at 03:15
([Jobs and schedules](../jobs/schedules.md)).

Archiving is safe to run at any time. It never touches a file that may
still be written (the current log of a running service or job, and
today's monitor and job-run files), and every step can be interrupted:
the next run finishes the work.

<!-- part-contents -->
- [18. Archive rules](rules.md)
  <br>[A rule](rules.md#a-rule) · [Ages](rules.md#ages) · [Patterns](rules.md#patterns) · [Which rule handles a file](rules.md#which-rule-handles-a-file) · [Moving to an archive](rules.md#moving-to-an-archive) · [The default rules](rules.md#the-default-rules) · [Checking the rules](rules.md#checking-the-rules)
- [19. Running rata archive](running.md)
  <br>[Trying the rules first](running.md#trying-the-rules-first) · [When to run it](running.md#when-to-run-it) · [Safe to interrupt](running.md#safe-to-interrupt) · [The lock](running.md#the-lock) · [Exit status](running.md#exit-status)
<!-- /part-contents -->

<!-- nav -->
[← 17. Managing jobs with rata job](../jobs/rata-job.md) · [Contents](../README.md) · [18. Archive rules →](rules.md)
<!-- /nav -->
