# Appendix B. Design: health checks, system status, and alerts

<!-- nav -->
[← Appendix A. Upgrading](../upgrading.md) · [Contents](../README.md) · [Appendix C. Design: scheduled jobs (RATA_CRON) →](cron.md)
<!-- /nav -->

Status: built in rata 0.5.0 (2026-11-28). The rata book is the user
documentation (see [Monitoring and
alerts](../monitoring/README.md)); this records the design and why.

rata-monitor already records host and per-service stats every interval.
This adds:

- **checks**: thresholds on what it records, each giving a level;
- a **system status**: the worst level of all checks, shown by `rata mon`
  and returned as its exit code;
- **notifiers**: commands run when a check changes level;
- a **heartbeat**: a command run on a timer, so something outside the
  machine notices when the monitor stops.

The monitor stays simple. It keeps no state between runs, never deletes
files, and adds no dependencies.

## Levels

There are three levels, from best to worst:

| Level | Meaning |
|---|---|
| `ok` | Within its thresholds |
| `warn` | Past its `warn` threshold |
| `error` | Past its `error` threshold, or the monitor cannot verify it |

"Cannot verify" means one of three things, and each is an `error`:

- RATA_MONITOR is not running;
- it is running, but its newest sample is older than two intervals;
- an item a check names exactly (`match = "/data"`) is missing from the
  sample.

Items matched by a glob that disappear (an unplugged USB drive) are
dropped without a level.

The **system status** is the worst level of every check. A check whose
data is unavailable on this platform (`load` on Windows) or not recorded
here (host checks with `system = false`) is skipped, and `rata check` says so.

## Checks

The checks go in `monitor.toml`:

```toml
[[check]]
metric       = "disk.used_pct"
match        = "/data*"     # optional glob, or a list of them; the default is every item
exclude      = []           # optional globs
warn         = 80
error        = 95
warn_clear   = 75           # optional; warn clears only once the value is back past this (the default is `warn`)
error_clear  = 90           # optional; error clears only once the value is back past this (the default is `error`)
for          = "0s"         # optional; how long the value must stay past a threshold before the level rises
notify_grace = "2m"         # optional; overrides the notifier's setting for this check
name         = "data disks" # optional label for messages (the default is the metric)
```

A check has at least one of `warn` and `error`. Each item it matches (a
mount point, an interface, or a service) gets its own level.

### Thresholds

Each metric has a natural direction: higher is worse for `used_pct`, lower
is worse for `avail`. A bare number uses that direction, and the level
rises when the value goes past it. A string can state the direction and
take a unit: `"< 15"`, `"> 5GB"`, `"> 10MB/s"`.

Size units are `B`, `KB`, `MB`, `GB`, `TB`, all powers of 1024 (matching
how `rata mon` prints sizes). A rate adds `/s`.

### `warn_clear` and `error_clear`

A level is entered at its threshold and left at its clear value. With
`warn = 80, warn_clear = 75, error = 95, error_clear = 90`:

- the level enters `warn` above 80 and leaves it below 75;
- it enters `error` above 95 and leaves it below 90, dropping to `warn`
  (or to `ok`, if the value is also below 75).

Each one defaults to its threshold, which means no hysteresis. A clear
value stops a value sitting on a threshold from flapping. It uses the same
direction and units as its threshold, and must be on the better side of
it; `rata check` rejects `warn = 80, warn_clear = 85`.

### `for`

The value must stay past a threshold for this long before the level rises.
Drops are not delayed; use `warn_clear` and `error_clear` for those. The default is `0s`, so the
level changes on the first sample past the threshold.

### Durations

Durations are a number and a unit: `s`, `m`, `h`, or `d` (`"30s"`,
`"2m"`, `"1h"`). They are elapsed times, unlike `rata archive`'s calendar
ages, but use the same letters: archive spells months `mo`, so `m` here
cannot be mistaken for it.

### Metrics

| Metric | Item (`match`) | Unit | Worse when |
|---|---|---|---|
| `cpu.pct` | — | % of the host | higher |
| `load.per_core` | — | 1-minute load ÷ cores (not on Windows) | higher |
| `mem.avail_pct` | — | % | lower |
| `mem.avail` | — | bytes | lower |
| `swap.used_pct` | — | % (no item if there is no swap) | higher |
| `disk.used_pct` | mount point | % | higher |
| `disk.avail` | mount point | bytes | lower |
| `net.rx_rate`, `net.tx_rate` | interface | bytes/s | higher |
| `net.drop_rate` | interface | packets/s dropped, rx + tx | higher |
| `net.error_rate` | interface | packet errors/s, rx + tx | higher |
| `service.running` | service | true/false | false |
| `service.restarts` | service | restarts within `window` (default `1h`) | higher |
| `service.cpu_pct` | service | % of one core | higher |
| `service.rss` | service | bytes | higher |

- Host metrics need `system = true`.
- `service.restarts` counts samples where a running service's PID changed
  or its uptime went down. Counting starts when the monitor starts. A
  `rata restart` counts too.
- `service.running` only takes `error = false` (or `warn = false`).

### The built-in check

Even with no configuration, every service has a `service.running` check
(`error` when it is not running). Two kinds of service are left out:

- services that set `explicit_start`, because they are often stopped on
  purpose;
- the monitor itself, which is covered by "cannot verify" above.

Both are included when named (`rata mon NAME`), or when a `[[check]]` for
`service.running` matches them. A `[[check]]` for `service.running` takes
the place of the built-in one for the services it matches.

An intentionally stopped service is reported as an `error`. There are no
stop markers.

### `service.status` (added after 0.9)

A service that serves RMP (it has a `port`) judges its own health better
than the monitor can from outside. By a rata convention, its `status` topic
returns an object with `level` and `summary` (see `docs/reference/rmp-protocol.md`). The
monitor asks every local service with a port, other than itself, at each
sample, on threads that run while the sample is taken (at most a third of
the interval, and 5 s). The item's level is the `level` answered; its
message is `NAME <level>: <summary>`.

- `unknown_topic`: the service doesn't follow the convention; not judged.
- No connection, a timeout, or no valid `level`: `error`.
- Stopped, or running for less than 10 s: not judged (`service.running`
  covers the first; the second lets a service start listening).
- RATA_CRON's `level` is its jobs' worst level, which the job checks
  already report, so the built-in check leaves it out; a `[[check]]` that
  matches it puts it back.

It is a flag metric like the job checks: `warn = true` reports an `error`
as `warn`, and a `[[check]]` takes the built-in one's place for every
service its `match` names.

### Starting

The monitor starts clean every time. Every item starts as `unknown`, a
state that exists only inside the monitor and is never shown. The first
sample gives each item a real level.

```toml
startup_grace = "0s"   # while this lasts after a start, no level can rise
```

The default is 0: the status is right from the first sample.

## Files

Two more daily CSV categories, in the existing format (long format,
header row, written each sample, closed at midnight):

- `check_YYYYMMDD.csv`: `time, check, metric, item, level, value,
  threshold, message`, one row per item per sample.
- `alert_YYYYMMDD.csv`: `time, check, metric, item, from, to, value,
  threshold, message`, one row per level change, including the first
  `unknown → …` change.

The monitor only writes these. `rata mon` reads them, and `rata archive`
handles retention. Notifier runs and failures go to the monitor's log
(`work/log`), not to a CSV.

## Notifiers

```toml
[[notify]]
on           = ["error"]          # which changes run this notifier
notify_grace = "0s"               # how long a change must last before the notifier runs
command      = ["/usr/sbin/sendmail", "ops@example.com"]
input        = "mail"             # what goes to stdin: "json" (the default), "text", or "mail"
timeout      = "30s"
subject      = "[prod] {level} {host}: {summary}"   # optional; the default is "{level} {host}: {summary}"
```

### `on`

`on` lists changes:

- A bare level means entering that level from any other, including from
  `unknown` at start: `["error"]` or `["warn", "error", "ok"]`.
- A `from->to` pair names one change exactly: `["ok->error",
  "warn->error"]` excludes problems that are already there at start.
- `unknown->ok` never runs a notifier, so a healthy start is silent.
- The default is `["warn", "error", "ok"]`.

### `notify_grace`

Each notifier remembers, for every item, the last level it acted on. The
item is **due** when its level has differed from that remembered level
for `notify_grace`. Its current level then becomes the remembered level.
If the change from the old remembered level to the new one matches `on`,
the item goes into this run's batch.

- A change that reverts within the grace (`rata restart WEB`: ok → error →
  ok in 3 s) never runs the notifier.
- A value flapping between `warn` and `error` from an `ok` start is still
  reported after the grace, with whatever level it has then.
- A change `on` filters out still updates the remembered level. With `on =
  ["error"]`, the sequence ok → warn → error notifies only on entering
  error.
- Set it on `[[notify]]`; a `[[check]]` can override it for its items. The
  default is 0.

### Runs

- **One run per notifier per sample.** All the items that are due in that
  sample go into the same run.
- Commands run directly, never through a shell. On Windows, `.cmd` and
  `.bat` files need `["cmd", "/c", "script.cmd"]`.
- They run off the sampling loop. Each notifier has a queue, so a slow
  command delays its own later runs but never sampling, and no batch is
  dropped.
- If `timeout` passes, the command is killed. There is no retry.
- The exit status and any stderr go to the monitor log.

### Input

The command gets the batch on stdin, in the `input` format.

`json` (the default):

```json
{
  "host": "web1",
  "rata": "/srv/rata",
  "time": "2026-11-27 09:14:30.000000000 -0500 ",
  "status": "error",
  "test": false,
  "changes": [
    {
      "check": "data disks",
      "metric": "disk.used_pct",
      "item": "/data",
      "from": "warn",
      "to": "error",
      "value": 96.2,
      "threshold": 95,
      "message": "data disks: /data disk 96.2% full (over 95%)",
      "since": "2026-11-27 09:14:00.000000000 -0500 "
    }
  ]
}
```

- `status` is the system status at the time of the run.
- `from` can be `unknown` (the first sample after a start).

`text` is the same information as readable lines.

`mail` is `text` with a `Subject:` header first, so `sendmail <address>`
works without a script.

### The subject

The subject is meant to show how urgent a message is without opening it.
Phones show about 40 to 60 characters, so the level and host come first.
It is built automatically:

```
<LEVEL> <host>: <what changed>[, +N more][ (system still <STATUS>)]
```

| Batch | Subject |
|---|---|
| one new error | `ERROR web1: /data disk 96% full (over 95%)` |
| several changes | `ERROR web1: WEB not running, /data disk 96% full, +1 more` |
| a warning only | `WARN web1: memory available 12% (under 15%)` |
| a recovery, all clear | `OK web1: /data disk 74% full, recovered` |
| a recovery, still broken | `OK web1: /data disk 74% full, recovered (system still ERROR)` |
| already wrong at start | `ERROR web1: /data disk 96% full (at monitor start)` |
| `--test-notify` | `TEST web1: rata notifier test` |

- `<LEVEL>` is the worst new level in the batch.
- Items are listed worst first, then in config order. They are cut off
  with `+N more` before the subject passes about 78 characters.
- Each item is described by a short built-in phrase for its metric
  (`/data disk 96% full`, `memory available 12%`, `WEB not running`),
  after its check's `name` if set (`data disks: /data disk 96% full`).
- When every change is a problem found by the first sample after a start,
  "(at monitor start)" is added once, at the end.
- "(system still ...)" is added when the system status is worse than
  `<LEVEL>`, so a recovery is not mistaken for an all-clear.

The body lists every change in full, worst first: its value, threshold,
and since when. The system status comes last.

`subject` is optional and only needed to add wording, such as an
environment tag. It uses the `{...}` placeholders of `rata archive`'s
`move_to`:

| Placeholder | Value |
|---|---|
| `{level}` | the worst new level in the batch (`ERROR`, `WARN`, `OK`, `TEST`) |
| `{status}` | the system status now |
| `{host}` | the host name |
| `{summary}` | the automatic item list, with `+N more` and the "still" note |
| `{count}` | the number of changes |

`{host}` is the machine's host name. The optional top-level setting `host =
"prod-web1"` in `monitor.toml` replaces it everywhere: in subjects, in the
JSON, and in `RATA_ALERT_HOST`.

Every run also sets these environment variables:

| Variable | Value |
|---|---|
| `RATA_ALERT_STATUS` | the system status |
| `RATA_ALERT_LEVEL` | the worst `to` in the batch |
| `RATA_ALERT_COUNT` | the number of changes in the batch |
| `RATA_ALERT_SUBJECT` | the subject, for any notifier, not only mail |
| `RATA_ALERT_HOST` | the host name |
| `RATA_ALERT_TEST` | `1` for a test run |

## Heartbeat

```toml
[heartbeat]
every   = "30s"   # 1s or more, on its own timer
command = ["curl", "-fsS", "-m", "10", "--retry", "2", "https://hc-ping.com/<uuid>"]
timeout = "10s"   # the default is the smaller of `every` and 30s
```

- The first run is right after the first sample.
- `RATA_STATUS` is set to the system status, so a script can ping a
  different URL (such as healthchecks.io's `/fail`) on `error`.
- If the previous run is still going, the next one is skipped.
- Failures are logged.
- The heartbeat is meant for machines that run all the time. Leave it out
  on a workstation, and leave it out by default.

The listener is a dead man's switch service outside the machine, such as
healthchecks.io (hosted or self-hosted), Uptime Kuma push monitors, Better
Stack, Cronitor, or PagerDuty heartbeats. It alerts through its own
channels when pings stop.

## `rata mon`

A status line comes first, then a list of the items that are not ok, then
the existing sections:

```
System: ERROR  (1 error, 1 warning)
  ERROR  data disks: /data disk 96.2% full (over 95%)   since 09:14:30
  WARN   memory available 12% (under 15%)               since 08:02:00

Sampled ...
```

- When everything is ok, only `System: OK  (12 checks)` is shown.
- When the data cannot be verified, the line says why, for example
  `System: ERROR  RATA_MONITOR has not recorded a sample since 09:14`.
  The older levels are then listed, marked "as of 09:14", and are
  not counted.
- "Since" comes from today's and yesterday's `alert` files. A change
  before today shows its date.
- A monitor from before 0.5 writes no `check` files; then `rata mon`
  judges only whether services are running.
- With names (`rata mon WEB`), the status line still shows the whole
  system, with a note such as "(showing 1 of 5 services)". The exit code
  counts only what is shown: those services and their checks.
- `--json` adds `"status": {"level", "shown_level", "reason", "checks"}`.
  The existing `fresh` stays.
- `-w` / `--watch` redraws the same way.

### `rata mon --test-notify`

This runs every `[[notify]]` with a sample batch (`"test": true`) and runs
the heartbeat once. For each one it prints `ok` or why it failed. The exit
code is 0, or 3 if any failed.

### `rata check`

`rata check` also validates the checks, notifiers, and heartbeat:

- unknown metrics or fields;
- bad thresholds, units, or durations, and clear values on the wrong side
  of their threshold;
- unknown `subject` placeholders;
- `on` entries;
- an empty `command`.

It warns about:

- host checks with `system = false`;
- metrics this platform lacks;
- a command program that is not found on `PATH`.

## Exit codes (all commands)

This changes the meaning of the existing codes; see the CHANGELOG.

| Code | Meaning |
|---|---|
| 0 | ok / success |
| 1 | `mon`: warn |
| 2 | `mon`: error (including data that cannot be verified). `status`: a service is not running |
| 3 | action failed: `start`, `stop`, `restart`, `archive`, or `mon --test-notify` failed, or rata could not run at all (a config or environment error, a usage error, or another `rata archive` is running) |
| other | rata crashed (101) or was interrupted by a signal (128 + n; 130 for Ctrl-C) |

- For `mon` and `status`, 3 (action failed: nothing could be checked) beats the level.
  Otherwise the worst level shown wins.
- Commands that act on something return only 0 or 3.
- `--help`, `--version`, and `rata help` return 0.
- The codes match the Nagios plugin convention (0 OK, 1 WARNING, 2
  CRITICAL, 3 UNKNOWN), so `rata mon -q` works as a Nagios or Icinga check.

Compared with 0.4:

| | 0.4 | 0.5 |
|---|---|---|
| `start`/`stop`/`restart`/`archive` failed | 1 | 3 |
| config, environment, or usage error | 2 | 3 |
| `status`: a service is not running | 3 | 2 |
| `mon`: out of date, or a service is not running | 3 | 2 |

## Code layout

- `src/monitor/check.rs`:
  - the `[[check]]` config and its parsing;
  - `Level`;
  - a pure `evaluate(state, sample, now) -> (levels, changes)`, unit-tested
    like `archive::decide`.
- `src/monitor/notify.rs`:
  - `[[notify]]` and `[heartbeat]`;
  - the per-notifier remembered levels, grace, and `on` matching;
  - the queued runner with its timeout.
- `src/monitor/sample.rs`: `CheckRow` and `AlertRow`.
- `src/monitor/config.rs`: duration parsing (`s`/`m`/`h`/`d`) and the new
  sections.
- `src/cli/mon.rs`:
  - reading the status;
  - display, `--json`, and the exit code;
  - `--test-notify`.
- `src/cli/mod.rs`: the new exit codes, and mapping clap usage errors to 3.
- `examples/testsvc.rs`: a `sink <file>` mode that saves its stdin and
  environment, so the end-to-end notifier tests work without `sh` on
  Windows.
- Docs:
  - `docs/monitor.example.toml` gets commented checks (disk 80/95,
    memory, swap) and no notifier;
  - the README, `rata help`, CHANGELOG, and CLAUDE.md (exit codes) are
    updated.

## Build order

1. Exit codes (all commands).
2. Check config, evaluation, and the `check` and `alert` CSVs.
3. `rata mon` status display, `--json`, and the exit code.
4. Notifiers and `--test-notify`.
5. Heartbeat.
6. Template, README, `rata help`, CHANGELOG, CLAUDE.md. Release 0.5.0.

## Known limits

- A problem that is still there is notified again each time the monitor
  starts. A recovery that happens while the monitor is off is never
  notified.
- A stopped monitor cannot notify anyone. Use the heartbeat, or `rata mon
  -q` from cron.
- Services stopped on purpose are reported as `error`, unless they set
  `explicit_start`.
- `rata restart` counts toward `service.restarts`.

## Later

- `repeat` reminders while a level lasts;
- trend checks ("disk full within N days");
- silencing for maintenance;
- built-in SMTP or webhook notifiers;
- `rata mon --alerts`, for history.

<!-- nav -->
[← Appendix A. Upgrading](../upgrading.md) · [Contents](../README.md) · [Appendix C. Design: scheduled jobs (RATA_CRON) →](cron.md)
<!-- /nav -->
