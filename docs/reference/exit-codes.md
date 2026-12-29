# 78. Exit codes

<!-- nav -->
[← 77. Environment variables](environment.md) · [Contents](../README.md) · [79. REX built-in functions →](rex-functions.md)
<!-- /nav -->

rata's programs use the exit codes of Nagios plugins, so `rata mon -q`
and `rata job -q` work as Nagios or Icinga checks:

| Code | Nagios | Meaning in rata |
|---|---|---|
| 0 | OK | Success, or everything checked is ok |
| 1 | WARNING | Something checked is at `warn` |
| 2 | CRITICAL | Something checked is at `error`, or a service is not running |
| 3 | UNKNOWN | The action failed, or nothing could be checked: a config, environment, or usage error, a lock held by another command, or a failure to start, stop, or handle something |

Any other code means the program crashed (101) or was stopped by a signal
(128 + the signal's number; 130 for Ctrl-C). Commands that report a
level (`status`, `mon`, `job status`) return 3 rather than a level when
they can't check anything: 3 wins over the levels. Commands that act on
something return only 0 or 3; a service that had to be force-killed after
its `stop_timeout` still counts as stopped (0).

## Codes of every command

| Command | 0 | 1 | 2 | 3 |
|---|---|---|---|---|
| `rata start` | every service is running | | | a service failed to start |
| `rata stop` | every service is stopped | | | a service could not be stopped |
| `rata restart` | every service stopped and started | | | a service failed to stop or start |
| `rata status` | every service shown is running or held | | a service shown is stopped or crashed | |
| `rata mon` | everything shown is ok | a warning | an error, or the data is out of date (the newest sample is older than two intervals, or the monitor isn't running) | |
| `rata mon --test-notify` | every notifier and the heartbeat worked | | | one failed |
| `rata job`, `rata job status` | every job is ok | a job is at warn | a job is at error | |
| `rata job start` | every job started | | | a job did not start, or was already running |
| `rata job start -w` | the job's own exit code | the job's own | the job's own | the job's own, or the run ended without one |
| `rata job stop` | every run stopped | | | a run could not be stopped |
| `rata job restart` | every job stopped and started | | | one did not |
| `rata job log` | printed | | | the job has no runs recorded |
| `rata archive` | every file was handled | | | a file could not be compressed, moved, or deleted, or another `rata archive` holds the lock |
| `rata init` | the install was set up | | | the directory isn't empty, or the install failed |
| `rata install` | every file was installed (with `--check`: is valid) | | | a file failed to render or check |
| `rata check` | the config is valid (warnings don't count) | | | it isn't |
| `rata cert`, `rata cert new` | done | | | no authority yet, or creating one failed |
| `rata secret` | done | | | an invalid name or file, or it couldn't be written |
| `rata help` | shown | | | an unknown command or subcommand |
| `rata-monitor`, `rata-cron` | stopped gracefully | | | could not start |
| `rmp test` | the reply's status is `ok` | the reply's status is `warn`: the request was not carried out | the reply's status is `error` | the request couldn't be made: connecting, TLS, the secret, a timeout, an abort, or content that isn't JSON |
| `rmp conformance` | every case passed | | a case failed | the cases couldn't run |
| `rmp conformance-server` | | | | it couldn't listen |

Every command also returns 3 for a usage error, a missing or invalid
`RATA`, or a config file it needs that is missing or invalid.
`rata job start -w` returns the job's exit code modulo 256: 128 + n for a
job ended by signal n on Unix, and 127 for a job that couldn't start.

## Notes

- With `rata mon NAME...`, the status line covers the whole system, but
  the exit code counts only the named services and their checks. A named
  service that is stopped is an error even when no check covers it.
- `rata status` returns 2 for a stopped or crashed service whatever the
  running ones report on their RMP `status` topic. A held service (one
  whose `run_in` leaves the node's role out) doesn't count.
- `rata archive --dry-run` takes no lock, so it never fails because
  another run holds it.
- `rata start`, `stop`, `restart`, `install`, and `cert new` return 3 if
  they can't get the install's lock within `RATA_LOCK_TIMEOUT` seconds
  (default 30).
- rata 0.4 and earlier used different codes; see the
  [upgrading notes](../upgrading.md).

<!-- nav -->
[← 77. Environment variables](environment.md) · [Contents](../README.md) · [79. REX built-in functions →](rex-functions.md)
<!-- /nav -->
