# 14. The CSV files

<!-- nav -->
[← 13. Notifications and the heartbeat](notifications.md) · [Contents](../README.md) · [Part IV. Scheduled jobs →](../jobs/README.md)
<!-- /nav -->

Everything the monitor records is in plain CSV files in
`$RATA/work/monitor`. They are the monitor's only storage: `rata mon`
reads them, and so can a spreadsheet, a script, or any tool that reads
CSV. This chapter says which files there are and how they behave; every
column is listed in [Files and directories](../reference/files.md).

## One file per kind of row per day

The monitor appends to one file per kind of row per local day:

| File | One row per |
|---|---|
| `system_YYYYMMDD.csv` | sample: the host's CPU, load, memory, swap, and uptime |
| `disk_YYYYMMDD.csv` | filesystem, per sample |
| `net_YYYYMMDD.csv` | network interface, per sample |
| `service_YYYYMMDD.csv` | configured service, per sample, running or not |
| `check_YYYYMMDD.csv` | check item, per sample: its level, value, threshold, and message |
| `alert_YYYYMMDD.csv` | change of level |

The `system`, `disk`, and `net` files are written only when the monitor
records host stats (`system = true`, the default).

Every file starts with a header row, and every row starts with `time`, the
sample's time in the [rata datetime format](../intro/conventions.md). All
the rows of one sample have the same `time`, so rows from different files
can be joined on it:

```csv
time,service,state,pid,procs,cpu_pct,rss,disk_read,disk_written,uptime_s
2026-11-26 14:30:00.000000000 -0500 ,WEB_API,running,4121,3,3.1,85983232,0,4096,7260
2026-11-26 14:30:00.000000000 -0500 ,CACHE,stopped,,,,,,,
```

## Reading the values

- **Sizes are in bytes**, as integers.
- **Interval amounts** (`read` and `written` in `disk`, the `rx_*` and
  `tx_*` columns in `net`, and `disk_read` and `disk_written` in
  `service`) are amounts during the interval that ended at `time`, not
  running totals. They can be summed or charted directly; divide by the
  interval for a rate.
- **An empty value means "not available"**: for example, the load average
  on Windows, the interval amounts in the first sample after the monitor
  starts, or the PID of a stopped service.
- **A service row** sums the service's whole process tree: the matching
  processes and their children (on Windows, not counting the
  `conhost.exe` console host that rata gives each service). A stopped
  service gets a row too, with `state` set to `stopped`. Its `cpu_pct` is
  a percentage of one core.
- **`mem_used`** is `mem_total - mem_avail`.
- **Errors and dropped packets** are counted separately. `rx_errors` and
  `tx_errors` are the interface's error counters: packets received damaged
  or malformed (CRC, framing, or length errors, overruns), and packets
  that could not be sent. Dropped packets are in `rx_dropped` and
  `tx_dropped`: packets discarded without an error, such as when a queue
  or buffer was full. They come from `/sys/class/net/<iface>/statistics`
  on Linux, the interface's input and send queue drops on macOS, and
  `InDiscards` and `OutDiscards` on Windows. `rata mon` shows each pair
  summed, as `ERRORS` and `DROPPED`.
- **`check` and `alert` rows** name the check (its `name`, or its
  metric), the `metric`, and the `item`. An `alert` row has the old level
  (`from`, which is `unknown` after the monitor starts) and the new one
  (`to`). These are what [notifiers](notifications.md) are told about.

## Daily files

A file covers one local day, named by its date. Every sample is written
and flushed as it is taken, so a crash loses at most the sample in
progress.

The monitor writes only today's files. Once a day is over, its files never
change, so they are safe to copy, compress, archive, or delete. **The
monitor never deletes a file itself**; `rata archive` does that, by the
rules in `archive.toml` (by default it compresses them after 3 days and
deletes them after 90; see [Archive rules](../archive/rules.md)). Today's
files are never touched by `rata archive`, however old the rules say they
are.

If a new rata version changes a file's columns during a day, the monitor
does not rewrite the old file: it continues in `<name>_YYYYMMDD.1.csv`
(then `.2.csv`, and so on), with the new header. A program reading a day's
data should read `system_20261126.csv` and then any
`system_20261126.1.csv`, by header.

Scheduled jobs have a CSV file of their own, in the same format:
`$RATA/work/cron/run_YYYYMMDD.csv` (see
[How jobs run](../jobs/how-jobs-run.md#the-run-csv)).

## Opening them in a spreadsheet

Spreadsheets read the files directly. The `time` column has nanoseconds
and a UTC offset, so a spreadsheet treats it as text. To get a date and
time you can calculate with, use a formula such as:

```text
=--LEFT(A2,19)
```

`LEFT(A2,19)` takes `2026-11-26 14:30:00`, and `--` turns it into a
number, which you can format as a date and time. This is local time; the
offset after it says which UTC offset was in effect.

<!-- nav -->
[← 13. Notifications and the heartbeat](notifications.md) · [Contents](../README.md) · [Part IV. Scheduled jobs →](../jobs/README.md)
<!-- /nav -->
