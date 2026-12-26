# 5. Conventions

<!-- nav -->
[← 4. A rata install](install-layout.md) · [Contents](../README.md) · [Part II. Running services →](../services/README.md)
<!-- /nav -->

A few rules hold across all of rata: the same three levels, the same exit
codes, the same way of naming services, and the same way of writing
times, durations, and sizes. This chapter collects them.

## Levels

Everything rata judges gets one of three **levels**:

| Level | Meaning |
|---|---|
| `ok` | Fine |
| `warn` | Worth a look, but working |
| `error` | Broken, or about to be |

There are no others. A health check gives each item it watches a level;
the **system status** that `rata mon` shows first is the worst level of
all of them; a job has a level from its last runs; and a service that
serves RMP reports its own level through its `status` topic. Levels are
written in lowercase in config files and JSON, and in capitals (`WARN`)
on screen.

## Exit codes

rata's commands exit with the codes of the Nagios plugin convention, so
`rata mon -q` works as a Nagios or Icinga check, and scripts can test the
result:

| Code | Nagios | rata |
|---|---|---|
| 0 | OK | Success; for `mon` and `job`, every check is ok |
| 1 | WARNING | `mon`, `job`: a check is at warn |
| 2 | CRITICAL | `mon`: a check is at error, or the data is out of date; `status`: a service is not running; `job`: a job is at error |
| 3 | UNKNOWN | An action failed (a service didn't start or stop), or a config, environment, or usage error |

Commands that act on something, such as `start`, `stop`, and `install`,
return only 0 or 3. Any other code means rata crashed (101) or was
stopped by a signal (128 + the signal number; 130 for Ctrl-C). [Exit
codes](../reference/exit-codes.md) gives the rules for every command.

## Names

- **Service and job names** are made of letters, digits, and `_`, and
  don't start with a digit. By convention they are ALL CAPS: `WEB_API`,
  `ARCHIVE`.
- **Services that come with rata** start with `RATA_`: RATA_MONITOR and
  RATA_CRON.

rata enforces neither convention, and treats `RATA_` services like any
others. On the command line, a name ignores case when only one service
matches it, so `rata stop web_api` stops `WEB_API`.

## Paths

rata prints paths inside the install relative to `$RATA`, such as
`work/log/WEB_API_20261125_143207.0.log`. In config files, `${RATA}`
stands for the install's directory, and a relative path, such as an
archive rule's `path`, is relative to `$RATA`.

## The rata datetime format

Timestamps that rata writes, such as the `time` column of the CSV files,
the times in `rata mon`, and the lines of the monitor's log, use the rata
datetime format:

```text
YYYY-MM-DD HH:MM:SS.nnnnnnnnn ±HHMMf        2026-11-26 14:30:00.000000000 -0400s
```

The time is local, with nanoseconds, followed by the UTC offset in effect
and a flag: `s` when daylight saving time is in effect, a space when it is
standard time. The offset makes every value convertible to another time
zone, and unique even when clocks go back. A value in standard time ends
with a space:

```text
2026-11-26 14:30:00.000000000 -0500 
```

Spreadsheets read rata's CSV files directly, but treat this column as
text. To get a date and time, use a formula such as `=--LEFT(A2,19)`.

File names use a shorter, sortable local time instead:
`WEB_API_20261125_143207.0.log` is the log of a start at 14:32:07 on 25
November 2026. The number before `.log` starts at 0 and goes up when two
starts fall in the same second.

## Durations and sizes

Settings that take a **duration**, such as the monitor's
`startup_grace`, a job's `max_runtime`, or an RMP `request_timeout`, take
a whole number and a unit, as a string:

| Unit | Meaning | Example |
|---|---|---|
| `s` | seconds | `"30s"` |
| `m` | minutes | `"2m"` |
| `h` | hours | `"1h"` |
| `d` | days | `"1d"` |

`archive.toml` is the exception: its ages are calendar ages, with the
units `h`, `d`, `w` (weeks), `mo` (months), and `y` (years), such as
`"3d"` or `"6mo"`. There, `m` is an error, so that minutes and months
can't be confused (see [Archive rules](../archive/rules.md)).

**Sizes** use units of 1024: `KB`, `MB`, and `GB` are 1024, 1024², and
1024³ bytes, such as the RMP setting `max_message = "1MB"` or a health
check's `"> 5GB"`. rata shows sizes as `KiB`, `MiB`, `GiB`, and so on, to
say the same thing.

A few older settings take a plain number of seconds instead, such as a
service's `stop_timeout = 10` and the monitor's `interval = 30`; the
reference chapters say which.

<!-- nav -->
[← 4. A rata install](install-layout.md) · [Contents](../README.md) · [Part II. Running services →](../services/README.md)
<!-- /nav -->
