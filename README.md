# rata

Start, stop, and monitor long-running services.

`rata` is a command-line tool that manages the services listed in a TOML
config file, and a Rust library for programs that work with rata installs.
Its built-in monitor records host and per-service stats as CSV files you can
open in a spreadsheet, checks them against thresholds you set, and runs a
command (to send an email, for example) when something goes wrong. Its
built-in scheduler runs jobs on a cron schedule, logs each run, and
records its exit code and run time, and the monitor reports runs that
failed, ran too long, or were skipped. `rata archive` compresses, archives,
or deletes old logs and stats. It runs on Linux, macOS, and Windows, on
x86_64 and ARM64.

```console
$ rata start
WEB_API  started           pid 4121  log work/log/WEB_API_20261125_143207.0.log
WORKER   already running   pid 3010
CACHE    FAILED            exited within 500ms (code 1), see work/log/CACHE_20261125_143207.0.log

$ rata status
NAME          STATE    PID   DESCRIPTION
RATA_MONITOR  running  4100  rata Monitor
WEB_API       running  4121  Web API Server
WORKER        running  3010  Background Job Worker
CACHE         stopped  -     Cache Server

$ rata mon WEB_API WORKER
System: WARN   (0 errors, 1 warning; showing 2 of 4 services)

Sampled 2026-11-26 14:30:00.000000000 -0500   12s ago, every 30s

SERVICE  STATE     PID  PROCS   CPU      RSS  UPTIME
WEB_API  running  4121      3  3.1%   82 MiB  2h 01m
WORKER   running  3010      1  0.4%  310 MiB  6d 03:10
```

## Install

Prebuilt binaries for Linux, macOS, and Windows (x86_64 and ARM64) are on
[GitHub Releases](https://github.com/markuskimius/rata/releases). The
installers put `rata`, `rata-monitor`, and `rata-cron` in `~/.cargo/bin`:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/markuskimius/rata/releases/latest/download/rata-installer.sh | sh
```
```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/markuskimius/rata/releases/latest/download/rata-installer.ps1 | iex"
```

With [Homebrew](https://brew.sh) (macOS and Linux). Homebrew 7 and later
load a formula from a third-party tap only once you trust it:

```sh
brew trust --formula markuskimius/tap/rata
brew install markuskimius/tap/rata
```

Or build from source with Rust 1.89 or newer:

```sh
cargo install rata
```

## Quick start

1. Choose a root directory for your install and point `RATA` at it. It must
   be an absolute path.

   ```sh
   export RATA=/opt/rata            # bash/zsh
   ```
   ```powershell
   $env:RATA = "C:\rata"            # PowerShell
   ```

2. Set it up. `rata init` creates the directory layout and the config
   sources in `$RATA/core/cfg`: a `service.toml` that runs the rata monitor
   and scheduler, a commented `monitor.toml`, an `archive.toml` (see
   [Archiving](#archiving)), and a `cron.toml` that runs `rata archive`
   every night (see [Scheduled jobs](#scheduled-jobs)). Then it renders
   them into `$RATA/work/cfg`, where rata reads them (see
   [Config sources](#config-sources-and-rata-install)):

   ```sh
   rata init                        # or: rata init /opt/rata
   ```

3. Add your services to `$RATA/core/cfg/service.toml` (see
   [`docs/service.example.toml`](docs/service.example.toml)), then install
   the config:

   ```toml
   [[service]]
   name = "WEB_API"
   description = "Web API Server"
   start = "${RATA}/bin/api --port 8080"
   ```

   ```sh
   rata install
   ```

4. Check the config, start your services, and watch them:

   ```sh
   rata check
   rata start
   rata mon --watch
   ```

## Commands

| Command | What it does |
|---|---|
| `rata start [NAME]... [--all]` | Start services that are not already running |
| `rata stop [NAME]... [--all] [-t SECS]` | Stop running services (reverse config order) |
| `rata restart [NAME]... [--all] [-t SECS]` | Stop, then start services |
| `rata status [NAME]... [-v] [--json]` | Show whether each service is running |
| `rata mon [NAME]... [--json] [-w] [--test-notify]` | Show the system status and the latest host and service stats from the monitor |
| `rata job [status] [NAME]... [--json]` | Show each job's level, state, last run, and next run |
| `rata job start [-w] NAME...`, `stop NAME...`, `restart NAME...` | Run, stop, or restart jobs by hand |
| `rata job log [-f] [--path] NAME` | Print a job's latest log |
| `rata archive [-n]` | Compress, move, or delete old files, as `archive.toml` says |
| `rata check` | Validate the config and show what each service matches |
| `rata install [--check] [--print FILE] [--adopt]` | Render the config sources into `work/cfg` |
| `rata init [DIR]` | Set up a new install in an empty directory |
| `rata cert [--pem]`, `rata cert new [--host \| --ca]` | Show or replace this install's TLS certificates (see [Messaging](#messaging-rmp)) |
| `rata secret FILE [--rotate]`, `rata secret -` | Create a shared secret, or show a secret file's fingerprints |
| `rmp test SERVICE TOPIC [CONTENT]` | Send one RMP request and print the reply |
| `rmp conformance ADDR`, `rmp conformance-server` | Test an RMP server against the conformance suite, or serve what clients are tested against |
| `rata help [COMMAND]` | Show help (also `-h`, `--help`) |

Without names, a command acts on every configured service, except that
`start`, `stop`, and `restart` skip services that set `explicit_start` or
`explicit_stop` (see [Configuration](#configuration)); `--all` includes
them. A name ignores case when only one service matches it, so `rata stop
web_api` stops `WEB_API`. `-q`/`--quiet` prints errors only. `-V`/`--version`
shows the version.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | Success. `mon`, `job`: every check is ok |
| 1 | `mon`, `job`: a check is at warn |
| 2 | `mon`: a check is at error, the data is out of date, or the monitor is not running. `status`: one or more services are not running. `job`: a job is at error |
| 3 | Action failed: a service or job failed to start or stop (or a job was already running); `archive` could not compress, move, or delete a file; a notifier failed (`mon --test-notify`); a config, environment, or usage error (e.g. `RATA` not set, invalid `service.toml`, an unknown option); or another `rata archive` is running |

For `mon` and `status`, 3 (nothing could be checked) wins over the levels;
otherwise the worst level shown sets the code. Commands that act on
something (`start`, `stop`, `restart`, `archive`, `init`, `install`, `check`, and
`job start`, `stop`, and `restart`) return only 0 or 3. `rata job start
-w` returns the job's own exit code. These are the Nagios plugin codes (0 OK, 1 WARNING, 2
CRITICAL, 3 UNKNOWN), so `rata mon -q` works as a Nagios or Icinga check.
Any other code means rata crashed (101) or was stopped by a signal (128 +
the signal number; 130 for Ctrl-C). rata 0.4 and earlier used different
codes; see the [CHANGELOG](CHANGELOG.md).

## Config sources and `rata install`

rata reads its config from `$RATA/work/cfg`, but you edit the **sources**:
`$RATA/core/cfg/*.toml` (written by `rata init`), and `cfg/*.toml` in any
other directory under `$RATA`, such as an add-on package's. `rata install`
renders every source into `$RATA/work/cfg` with the same name:

- Every file is rendered and checked first, with the same checks as `rata
  check`. If any fails, nothing changes, and the error names the source
  file and line.
- Otherwise the new files replace the old ones, a file whose source is gone
  is removed, and `work/cfg` is made read-only, so it is not edited by
  mistake.
- Two sources with the same file name are an error.
- Running services are not restarted.

`rata install --check` renders and checks without changing anything, and
`rata install --print service.toml` prints one rendered file.

The sources are TOML templates that can use **rex**, the rata expression
language ([`docs/rex.md`](docs/rex.md)):

```toml
{%
  const base    = 8080;
  const workers = ["W1", "W2", "W3"];
%}
{% for [i, name] in enumerate(workers) %}
[[service]]
name  = "{{ name }}"
start = "${RATA}/bin/worker --id {{ lower(name) }} --port {{ base + i }}"
{% end %}
```

`{{ ... }}` writes a value. `{% ... %}` holds rex, which defines names,
and the statements `if`, `for`, and `include`, which choose, repeat, and
include lines; one block may hold several of them. Plain TOML is a valid
source, so a file without any of these is copied as it is. Each rendered
file ends with a `#@ generated from` line, and `#@` lines in it name the
source line of what follows, so you can find where a rendered line came
from.

### Jobs and services from other packages

An add-on package can bring its own cron jobs and services without
editing core's files: it puts them in
`$RATA/<package>/include/cron.toml` and
`$RATA/<package>/include/service.toml`, and `rata install` adds them to
`work/cfg/cron.toml` and `work/cfg/service.toml`. Run `rata install`
after adding or removing a package.

```toml
# $RATA/foo/include/cron.toml
[[job]]
name     = "FOO_CLEANUP"
schedule = "0 * * * *"
command  = "${RATA}/{{ rata.package }}/bin/cleanup"
```

This works because the sources `rata init` writes end with an include:

```toml
{% include glob("*/include/cron.toml") %}
```

- A package's file holds only `[[job]]` or `[[service]]` tables, with no
  `version` line. It may use rex; there, `rata.package` is the package's
  directory name (`foo`).
- Keep the include at the end of the source: a key after it would belong
  to the last table of the last package, so `rata install` rejects it.
- `rata install` lists the files each source included, and an error in
  one names its file and line.
- `include` takes any path relative to `$RATA` (or an absolute one), or
  an array of paths. See [Includes in docs/rex.md](docs/rex.md#include).

### Upgrading to rata 0.7

Installs set up by rata 0.6 and earlier have hand-edited files in
`work/cfg`. `rata install` refuses to replace them; run `rata install
--adopt` once to move them into `core/cfg` and install them from there.

### Upgrading to rata 0.8

To take jobs and services from other packages in an install set up
before rata 0.8, add the include lines to the end of your sources, then
run `rata install`:

```toml
# at the end of $RATA/core/cfg/cron.toml
{% include glob("*/include/cron.toml") %}

# at the end of $RATA/core/cfg/service.toml
{% include glob("*/include/service.toml") %}
```

A name `include` in rex is now an error: it is a keyword.

## Configuration

`$RATA/core/cfg/service.toml` (installed as `$RATA/work/cfg/service.toml`):

```toml
version = 1                                    # optional; only 1 is accepted

[[service]]
name           = "WEB_API"                     # required
description    = "Web API Server"              # optional
start          = "${RATA}/bin/api --port 8080" # required; string or array
psline         = "..."                         # optional; defaults to start
stop_timeout   = 10                            # optional; seconds (1-3600)
explicit_start = false                         # optional
explicit_stop  = false                         # optional
```

| Field | Rules |
|---|---|
| `name` | Letters, digits, and `_`, not starting with a digit; at most 64 characters; unique |
| `description` | A short name, on a single line |
| `start` | The command `rata start` runs: a string, or an array of arguments |
| `psline` | The command line that identifies the running process, if it differs from `start` |
| `stop_timeout` | Seconds to wait for a graceful stop before force-killing (default 10) |
| `explicit_start` | `true`: `rata start` and `rata restart` without names skip this service |
| `explicit_stop` | `true`: `rata stop` and `rata restart` without names skip this service |

Unknown fields are errors, so typos are caught. Errors include the line and
column.

By convention, service names are ALL CAPS, and services that come with rata
start with `RATA_`. rata does not enforce either convention.

A service with `explicit_start` or `explicit_stop` is included when you name
it (`rata stop RATA_MONITOR`) or pass `--all` (`rata stop --all`). A bare
command lists the services it skipped:

```console
$ rata stop
CACHE         not running
WEB_API       stopped           pid 4121
RATA_MONITOR  skipped           explicit_stop; stop it with: rata stop RATA_MONITOR
```

### How commands run

- `${RATA}` is replaced with the `RATA` directory. No other variables are
  expanded.
- A string is split into arguments using Unix shell quoting on Linux and
  macOS, and Windows quoting on Windows (a backslash is literal there). An
  array is used exactly as written.
- **No shell is involved.** For pipes, `&&`, or redirection, run a shell
  explicitly, such as `["sh", "-c", "..."]`, and set `psline`.
- Services run in `$RATA`, inherit rata's environment, have stdin closed, and
  write stdout and stderr to a new log file for every start:
  `$RATA/work/log/<name>_YYYYMMDD_HHMMSS.n.log` (local time; `n` starts at 0
  and increases if the name is taken).

### How rata finds a service's process

A process belongs to a service when its command line **exactly** matches the
service's `psline` (or `start`, if there is no `psline`). This works for
processes started by hand, too: rata detects them, and `rata stop` stops them.

- Only processes owned by the current user are considered.
- The arguments after the program must match exactly, with case mattering.
  Extra or missing arguments do not match.
- A program given as a path (`/opt/rata/bin/api`) must match that path exactly.
  A bare program name (`java`) matches any directory.
- On Windows, the program name ignores case and an optional `.exe` extension.
- For programs that rewrite their own process title (such as nginx), put the
  title in `psline`.

Writing `start` with a full path, such as `${RATA}/bin/api`, makes each
install's services distinct even when several installs share a machine.

When something is not detected, `rata status -v` and `rata check` list
**near misses**: processes running the same program with different
arguments, with their full command lines.

### Starting and stopping

- **Starting:** a service already running is skipped. Each new process is
  detached from the terminal. After 500ms, rata reports `FAILED` if the
  process has exited or if no process matches its `psline`.
- **Stopping:** rata sends SIGTERM (Windows: CTRL_BREAK), waits
  `stop_timeout`, then force-kills (SIGKILL / `TerminateProcess`). Services
  rata started are stopped together with their child processes. On Windows,
  a process started by hand in a shared console window is force-stopped
  directly, because a graceful signal would also reach the shell.
- Only one `start`, `stop`, or `restart` runs at a time per `RATA` directory.
  Others wait up to 30 seconds (`RATA_LOCK_TIMEOUT` overrides this, in
  seconds). `status`, `mon`, and `check` never wait.

## Monitoring

`rata-monitor` records host and per-service stats. `rata init` adds it to
`service.toml` as the `RATA_MONITOR` service:

```toml
[[service]]
name          = "RATA_MONITOR"
description   = "rata Monitor"
start         = "rata-monitor"
explicit_stop = true
```

With `explicit_stop`, a bare `rata stop` leaves the monitor running, so it
records your other services stopping and starting.

### `rata mon`

```console
$ rata mon
System: ERROR  (1 error, 1 warning)
  ERROR  CACHE not running                         since 14:12:30
  WARN   /data disk 83.1% full (over 80%)          since 09:02:00

Sampled 2026-11-26 14:30:00.000000000 -0500   12s ago, every 30s

HOST     mbp.local   macOS 15.6 Sequoia   up 6d 03:12
CPU      12.4%   load 1.82 1.64 1.55   10 cores
MEMORY   9.0 GiB of 16 GiB (56%)   swap 0 B of 2.0 GiB

DISK             SIZE     USED     FREE  USE%   READ/S  WRITE/S
/             494 GiB  212 GiB  282 GiB   43%  1.2 MiB  340 KiB

NETWORK     RX/S     TX/S  ERRORS  DROPPED
en0      1.6 KiB    412 B       0        0

SERVICE       STATE     PID  PROCS   CPU      RSS     UPTIME
RATA_MONITOR  running  4100      1  0.2%   12 MiB  6d 03:10
WEB_API       running  4121      3  3.1%   82 MiB     2h 01m
CACHE         stopped     -      -     -        -          -
```

| Option | What it does |
|---|---|
| `NAME...` | Show only these services (case ignored), without the host sections |
| `--json` | Raw values: bytes as integers, I/O as bytes during the interval, times in the [rata datetime format](#the-rata-datetime-format) |
| `-w`, `--watch` | Redraw every second until Ctrl-C |
| `-q`, `--quiet` | Print nothing; only set the exit status, for health checks |
| `--test-notify` | Run every `[[notify]]` with a test message, and the heartbeat once (see [Health checks and alerts](#health-checks-and-alerts)) |

`rata mon` reads the newest sample from `$RATA/work/monitor`; it does not
measure anything itself. CPU is a percentage of the whole host in the CPU
line, and of one core in the service table (a service using two full cores
shows 200%). Rates are per second, averaged over the interval.

The first line is the **system status**: the worst level of every check
(`OK`, `WARN`, or `ERROR`), then each item that is not ok, worst first, with
when it reached its level. When everything is ok, it shows `System: OK
(12 checks)`. The data is **out of date** when the newest sample is older
than two intervals or the monitor is not running. The status is then
`ERROR`, the line says why, and the last levels recorded are listed "as of"
the newest sample but not counted.

With names, the status line still covers the whole system, but the exit
status counts only what is shown: those services and their checks. A named
service that is stopped is an error even if no check covers it (such as one
that sets `explicit_start`). `--json` adds a `status` object: `level` (the
whole system), `shown_level`, `reason` (why the data is out of date, or
`null`), and `checks` (every item, with `level`, `value`, `threshold`,
`message`, `since`, and `shown`).

### `monitor.toml`

The optional `$RATA/work/cfg/monitor.toml`
([`docs/monitor.example.toml`](docs/monitor.example.toml)):

```toml
version  = 1          # optional; only 1 is accepted
interval = 30         # seconds between samples, 5-3600
system   = true       # false: record per-service stats only

[disks]
exclude = []          # mount points to leave out (glob patterns: * and ?)

[net]
exclude = []          # network interfaces to leave out (glob patterns)
```

- Samples are taken on the clock: with `interval = 30`, at `:00` and `:30`
  past each minute. The first sample is taken at the first of those times
  at least 5 seconds after the monitor starts. It covers less than a whole
  interval, so its interval amounts (disk and network I/O, and each
  service's disk I/O) are left empty; everything else is recorded as usual.
- Pseudo filesystems (such as `tmpfs`, `devfs`, and macOS's
  `/System/Volumes/*`) and loopback interfaces are always left out, as are
  interfaces that have never sent or received anything.
- **Several installs on one machine** each run a monitor. Set `system =
  false` in all but one of them, so the host is recorded only once.
- `rata check` validates the file, and warns about checks that will be
  skipped and commands that are not found. The monitor reads it when it
  starts, so run `rata restart RATA_MONITOR` after a change. It reads
  `service.toml` before every sample, so new services show up without a
  restart.

### Health checks and alerts

Checks, notifiers, and the heartbeat also go in `monitor.toml`. Durations
are a whole number and a unit: `s`, `m`, `h`, or `d` (`"30s"`, `"2m"`).

```toml
host          = "prod-web1"   # optional; the name used in notifications (default: the host name)
startup_grace = "0s"          # optional; while this lasts after a start, no level can rise

[[check]]
metric       = "disk.used_pct"
match        = "/data*"       # optional glob, or a list of them; the default is every item
exclude      = []             # optional globs
warn         = 80
error        = 95
warn_clear   = 75             # optional; warn clears only below this (the default is warn)
error_clear  = 90             # optional; error clears only below this (the default is error)
for          = "0s"           # optional; how long a value must stay past a threshold before the level rises
notify_grace = "2m"           # optional; overrides the notifiers' setting for this check
name         = "data disks"   # optional label for messages

[[check]]
metric = "mem.avail_pct"
warn   = 15                   # lower is worse for this metric
error  = 5

[[notify]]
on      = ["error"]           # the changes that run it; the default is ["warn", "error", "ok"]
input   = "mail"              # stdin: "json" (the default), "text", or "mail"
command = ["/usr/sbin/sendmail", "ops@example.com"]

[heartbeat]
every   = "30s"
command = ["curl", "-fsS", "-m", "10", "--retry", "2", "https://hc-ping.com/<uuid>"]
```

**Levels.** Each item a check matches (a mount point, an interface, a
service, or the host) is `ok`, `warn`, or `error`. A bare threshold uses
the metric's natural direction and the level rises when the value goes
past it; a string can state the direction and a unit: `"< 15"`, `"> 5GB"`,
`"> 10MB/s"`. Sizes are powers of 1024 (`KB`, `MB`, `GB`, `TB`; `KiB` and
so on also work). An item named exactly in `match` (no `*` or `?`) that is
missing from a sample is an `error`; items matched by a glob that disappear
are dropped. A check whose data is not recorded here (host metrics with
`system = false`, or `load.per_core` on Windows) is skipped.

| Metric | Items | Value | Worse when |
|---|---|---|---|
| `cpu.pct` | the host | % of the host's CPU | higher |
| `load.per_core` | the host | 1-minute load ÷ cores (not on Windows) | higher |
| `mem.avail_pct`, `mem.avail` | the host | memory available, % or bytes | lower |
| `swap.used_pct` | the host | % (skipped without swap) | higher |
| `disk.used_pct`, `disk.avail` | mount points | % used, or bytes free | higher, lower |
| `net.rx_rate`, `net.tx_rate` | interfaces | bytes/s | higher |
| `net.drop_rate`, `net.error_rate` | interfaces | dropped packets or errors per second, rx + tx | higher |
| `service.running` | services | `error = false` (or `warn = false`) | not running |
| `service.restarts` | services | restarts (a new PID, or uptime going down) within `window` (default `"1h"`) | higher |
| `service.cpu_pct`, `service.rss` | services | % of one core, or bytes, while running | higher |
| `service.status` | services with a `port` | the `level` the service reports on its RMP `status` topic; `warn = true` reports an `error` as `warn` | not `ok` |
| `job.failed`, `job.runtime`, `job.skipped` | jobs | see [Scheduled jobs](#scheduled-jobs) | |

**The built-in checks.** Every service is checked for running, with no
configuration: a stopped service is an `error`. Services that set
`explicit_start`, and the monitor itself, are left out. A `[[check]]` for
`service.running` replaces the built-in one for the services it matches. A
service stopped on purpose is reported too; `rata restart` also counts as a
restart for `service.restarts`.

Every service that serves RMP (it has a `port`) is also asked for its
[`status`](#messaging-rmp) at each sample, and gets the `level` it
reports, with its `summary` as the message. One that can't be reached or
whose answer has no `level` is an `error`; one that doesn't offer `status`
isn't checked, nor is one that started less than 10 seconds ago or is
stopped. RATA_CRON is left out, since its status is its jobs' levels, which
the job checks report; a `[[check]]` for `service.status` that matches it
puts it back. A `[[check]]` for `service.status` replaces the built-in one
for the services its `match` names (so `exclude` leaves them out).

**Starting.** The monitor keeps no state between runs. Every item starts
unknown, and its first sample sets its level; until then it is not shown.
So a healthy start is silent, a problem that is still there is notified
again after each start, and a recovery while the monitor was off is not
notified.

**Notifiers.** A `[[notify]]` runs its command only when levels change:

- `on` lists the changes. A level (`"error"`) means entering it from any
  other level, including at start; a pair (`"ok->error"`, `"warn->error"`)
  names one change, so you can leave out problems that are already there at
  start. `unknown->ok` never runs a notifier.
- `notify_grace` (default `"0s"`): a change runs the notifier only once the
  item has been away from the level the notifier last acted on for this
  long, so `rata restart WEB` (error for a few seconds) is never notified.
  A change `on` leaves out still counts as acted on.
- Every change due in the same sample goes to one run. The command runs
  directly (no shell; on Windows, use `["cmd", "/c", "script.cmd"]` for
  scripts), off the sampling loop, and is killed after `timeout` (default
  `"30s"`). There is no retry; its output and failures go to the monitor's
  log.
- stdin is `json` (`host`, `rata`, `time`, `status`, `test`, and `changes`,
  each with `check`, `metric`, `item`, `from`, `to`, `value`, `threshold`,
  `message`, and `since`), `text`, or `mail` (`text` after a `Subject:`
  header, for `sendmail <address>`).
- The environment has `RATA_ALERT_STATUS` (the system status),
  `RATA_ALERT_LEVEL` (the worst new level), `RATA_ALERT_COUNT`,
  `RATA_ALERT_SUBJECT`, `RATA_ALERT_HOST`, and `RATA_ALERT_TEST` (`1` for a
  test).

The subject shows the urgency first, within about 78 characters:

```text
ERROR web1: /data disk 96% full (over 95%)
ERROR web1: WEB not running, /data disk 96% full, +1 more
OK web1: /data disk 74% full, recovered (system still ERROR)
ERROR web1: WEB not running (at monitor start)
```

To add your own wording, set `subject` with the placeholders `{level}`,
`{status}`, `{host}`, `{summary}`, and `{count}`; the default is `"{level}
{host}: {summary}"`.

**The heartbeat.** A stopped monitor cannot notify anyone. The heartbeat
runs a command every `every` (1s or more), from right after the first
sample, with `RATA_STATUS` set to the system status. Point it at a "dead
man's switch" service outside the machine, such as healthchecks.io, Uptime
Kuma push monitors, Better Stack, or Cronitor, which alerts you when the
pings stop. A run still going when the next is due makes that one skip; the
`timeout` defaults to the smaller of `every` and 30s. Leave it out on a
machine that is not always on. On any machine, `rata mon -q` from cron also
reports an out-of-date monitor (exit status 2).

`rata mon --test-notify` runs every notifier with a test message (subject
`TEST <host>: rata notifier test`) and the heartbeat once, and says whether
each worked.

### The CSV files

The monitor appends to one file per kind of row per local day, in
`$RATA/work/monitor`:

| File | One row per | Columns after `time` |
|---|---|---|
| `system_YYYYMMDD.csv` | sample | `cpu_pct, load1, load5, load15, cores, mem_total, mem_used, mem_avail, swap_total, swap_used, uptime_s` |
| `disk_YYYYMMDD.csv` | filesystem | `mount, fs, total, used, avail, read, written` |
| `net_YYYYMMDD.csv` | network interface | `iface, rx_bytes, tx_bytes, rx_packets, tx_packets, rx_errors, tx_errors, rx_dropped, tx_dropped` |
| `service_YYYYMMDD.csv` | configured service | `service, state, pid, procs, cpu_pct, rss, disk_read, disk_written, uptime_s` |
| `check_YYYYMMDD.csv` | check item | `check, metric, item, level, value, threshold, message` |
| `alert_YYYYMMDD.csv` | level change | `check, metric, item, from, to, value, threshold, message` |

```csv
time,service,state,pid,procs,cpu_pct,rss,disk_read,disk_written,uptime_s
2026-11-26 14:30:00.000000000 -0500 ,WEB_API,running,4121,3,3.1,85983232,0,4096,7260
2026-11-26 14:30:00.000000000 -0500 ,CACHE,stopped,,,,,,,
```

- Each file starts with a header row. Values are separated by commas; sizes
  are in bytes. `read`, `written`, `rx_*`, `tx_*`, and `disk_*` are amounts
  during the interval that ended at `time`, so they can be summed or charted
  directly. An empty value means "not available" (for example, the load
  average on Windows, or the interval amounts in the first sample after the
  monitor starts).
- A service row sums the service's whole process tree: the matching
  processes and their children (on Windows, not counting the `conhost.exe`
  console host that rata gives each service). Stopped services get a row too, with
  `state` set to `stopped`.
- `mem_used` is `mem_total - mem_avail`.
- `rx_errors` and `tx_errors` are the interface's error counters: packets
  received damaged or malformed (CRC, framing, length errors, overruns)
  and packets that could not be sent. They do not include dropped packets,
  which are in `rx_dropped` and `tx_dropped`: packets discarded without an
  error, such as when a queue or buffer was full. These come from
  `/sys/class/net/<iface>/statistics` on Linux, the interface's input queue
  drops and send queue drops on macOS, and `InDiscards` and `OutDiscards` on
  Windows. `rata mon` shows each pair summed, as `ERRORS` and `DROPPED`.
- Every sample is written and flushed as it is taken, so a crash loses at
  most the sample in progress.
- **The monitor never deletes files.** It writes only today's files; once a
  day is over, its files never change, so it is safe to archive or delete
  them. If a new rata version changes a file's columns during a day, it
  continues in `<name>_YYYYMMDD.1.csv`.

Spreadsheets read the files directly, but treat the `time` column as text.
To get a date and time, use a formula such as `=--LEFT(A2,19)`.

### The rata datetime format

Timestamps that rata writes, such as the `time` column and the times in
`rata mon` and the monitor's log, use the rata datetime format:

```text
YYYY-MM-DD HH:MM:SS.nnnnnnnnn ±HHMMf        2026-11-26 14:30:00.000000000 -0400s
```

The time is local, with nanoseconds, followed by the UTC offset in effect
and a flag: `s` when daylight saving time is in effect, a space when it is
standard time. The offset makes every value convertible to another time
zone, and unique even when clocks go back.

### Upgrading on Windows

Windows does not let a running program's file be replaced. So that a
running monitor never blocks an upgrade, when a service's `start` program
is a bare name (no directory) of a program installed next to `rata.exe`,
such as `rata-monitor`, `rata start` copies it to `$RATA\work\run\bin` and
runs the copy. After an upgrade, `rata restart RATA_MONITOR` runs the new
version. Job runners run from a copy with the version in its name
(`rata-cron-0.6.0.exe`), so a long job never blocks upgrading rata-cron;
but a job that runs `rata` itself (such as `rata archive`) keeps `rata.exe`
in use while it runs. Linux and macOS need nothing like this.

### Upgrading to rata 0.5

The exit codes changed (see [Exit codes](#exit-codes)): check scripts that
test for specific codes. After upgrading, run `rata restart RATA_MONITOR` so
the monitor starts writing check results; until then, `rata mon` judges
only whether services are running.

### Upgrading an install from rata 0.1

`rata init` only sets up empty directories. To add the monitor to an
existing install, add the `RATA_MONITOR` service shown above at the top of
`service.toml`, then run `rata start RATA_MONITOR`. `monitor.toml` is
optional; copy [`docs/monitor.example.toml`](docs/monitor.example.toml) to
change the defaults.

## Scheduled jobs

The `RATA_CRON` service (the `rata-cron` program, set up by `rata init`)
runs the jobs in `$RATA/work/cfg/cron.toml` on their schedules. Each run's
output goes to its own log file, and its start, end, exit code, and run
time are recorded. rata-monitor reports a run that failed, ran past its
`max_runtime`, or was skipped because the previous run was still going.

```toml
version = 1

[[job]]
name         = "ARCHIVE"                    # required; letters, digits, and _; ALL CAPS by convention
description  = "Compress and prune old files"
schedule     = ["15 3 * * *", "@reboot"]    # optional; one entry or a list
command      = "rata archive"               # required; a string or an array, as a service's start
max_runtime  = "30m"                        # optional; longer is reported
timeout      = "2h"                         # optional; stop a run that takes longer
stop_timeout = "10s"                        # optional; how long a stop waits before killing (default 10s)
ok_exit      = [0]                          # optional; exit codes that count as success (default [0])
```

`rata init` writes this ARCHIVE job (without `timeout`, `stop_timeout`, and
`ok_exit`). Durations are a whole number and `s`, `m`, `h`, or `d`.

```console
$ rata job
JOB      LEVEL  STATE            LAST    EXIT  TOOK     ENDED     NEXT              SCHEDULE
ARCHIVE  OK     idle             ok      0     1m 42s   03:16:42  2026-11-29 03:15  15 3 * * *, @reboot
REPORT   ERROR  idle             failed  1     14m 21s  08:14:21  20:00:00          0 8,20 * * *
SYNC     ERROR  running 21m 12s  ok      0     3m 05s   08:33:05  09:00:00          */15 * * * *

  ERROR  job REPORT failed (exit 1)
  ERROR  job SYNC running 21m 12s (max 15m)
```

**Schedules.** Each `schedule` entry is one of:

| Entry | Runs |
|---|---|
| `m h dom mon dow` | Five-field cron, in local time: `15 3 * * *` is 03:15 every day, `*/10 9-17 * * mon-fri` every 10 minutes during working hours |
| `@hourly`, `@daily` (`@midnight`), `@weekly`, `@monthly`, `@yearly` (`@annually`) | `0 * * * *`, `0 0 * * *`, `0 0 * * 0`, `0 0 1 * *`, `0 0 1 1 *` |
| `@reboot` | When RATA_CRON starts (including `rata restart RATA_CRON`), not only when the machine boots |
| `@shutdown` | When RATA_CRON is told to stop. Reliable for `rata stop RATA_CRON`; not when the operating system shuts down, which may not leave time |

A job runs when any of its entries matches. A job without `schedule` runs
only when you start it with `rata job start`. Cron fields take `*`,
numbers, ranges (`1-5`), lists (`1,15`), and steps (`*/15`, `0-30/10`);
months and weekdays also take names (`jan`, `mon`); `0` and `7` are both
Sunday. As in other crons, when both day-of-month and day-of-week are
restricted, a day matches when either one does. A schedule that can never
match, like `0 0 30 2 *`, is a config error.

**Time.** RATA_CRON wakes at the start of every local minute. Minutes that
pass while it is not running (or the machine sleeps) are not made up. When
clocks go back, a minute that already ran does not run again; when they go
forward, entries in the skipped hour run right after the change.

**Runs.** RATA_CRON never runs a job itself. Each run has its own runner
process (`rata-cron`, started in a hidden mode) that takes the job's lock,
logs the output, waits, and records the end. So stopping or restarting
RATA_CRON never stops a job that is running, and `rata stop` without names
leaves RATA_CRON alone (`explicit_stop`). RATA_CRON reads `cron.toml` when
it starts: after a change, run `rata restart RATA_CRON`.

- **One run at a time.** A run that comes due while the job is still
  running is skipped, and a `skip` row is recorded. A skipped `@reboot` or
  `@shutdown` run is recorded but not reported.
- **Output** goes to `$RATA/work/log/cron/<JOB>_YYYYMMDD_HHMMSS.n.log`,
  with a first and last line from rata-cron. The command runs without a
  shell, in `$RATA`, with `RATA`, `RATA_JOB`, `RATA_JOB_RUN` (the run id,
  which is the log's name), and `RATA_JOB_TRIGGER` (the entry that fired,
  or `manual`) set. To use a shell, write `["sh", "-c", "..."]`.
- **The exit code** is always recorded: the job's own, 128 + n for a
  signal on Unix (`143` for SIGTERM), or 127 if it could not start. If the
  runner itself is killed before the job ends (a power cut), the run is
  recorded as `lost`, with no exit code.
- **Stopping.** `timeout`, and `rata job stop`, stop a run the way `rata
  stop` stops a service, and wait `stop_timeout` before killing it.

**Running jobs by hand.** `rata job start NAME` runs a job now, whether or
not RATA_CRON is running, with the same lock, log, and monitoring. `-w`
shows its output until it ends and exits with its exit code. `rata job
stop` and `rata job restart` stop and restart runs that are going; a
stopped run counts as failed. `rata job log NAME` prints the latest run's
log (`-f` follows a run that is going; `--path` prints only the path).

**Monitoring.** rata-monitor gives every job that has run three built-in
checks, which `rata mon` and `rata job` show:

| Metric | Level | Clears |
|---|---|---|
| `job.failed` | `error` when the last run did not end `ok`: an exit code not in `ok_exit`, or stopped, timed out, or lost | on the next `ok` run |
| `job.runtime` | `error` while a run is past `max_runtime`; `warn` after a run that went past it, so you can still see it later | when the job next starts |
| `job.skipped` | `error` when a timed run was skipped because the previous one was still going | when the job next starts |

Notifications work as for any check, for example `ERROR web1: job
REPORT failed (exit 1)`. A `[[check]]` for a job metric replaces the
built-in one for the jobs its `match` names; it can set `exclude` (to stop
watching a job), `name`, and `notify_grace`, and for `job.failed` and
`job.skipped`, `warn = true` to report a warning instead of an error.
`job.runtime` takes no thresholds: its limit is `max_runtime`.

```toml
[[check]]
metric = "job.failed"
match  = "FLAKY_IMPORT"
warn   = true
```

**The run CSV.** `$RATA/work/cron/run_YYYYMMDD.csv` has one row per start,
end, or skip, in the same format as the monitor's files:

```csv
time,job,event,run,trigger,pid,exit_code,signal,duration_s,max_runtime_s,outcome,message
2026-11-28 03:15:00.004120558 -0500 ,ARCHIVE,start,ARCHIVE_20261128_031500.0,15 3 * * *,48211,,,,1800,,
2026-11-28 03:16:42.500651311 -0500 ,ARCHIVE,end,ARCHIVE_20261128_031500.0,15 3 * * *,48211,0,,102.497,1800,ok,
2026-11-28 09:00:00.001877421 -0500 ,SYNC,skip,,*/15 * * * *,,,,,,,previous run SYNC_20261128_084500.0 still running (pid 49120)
2026-11-28 09:05:12.330918004 -0500 ,SYNC,end,SYNC_20261128_084500.0,*/15 * * * *,49120,143,TERM,1212.329,900,stopped,stopped by rata job stop
```

`run` ties a run's rows together; a run that crosses midnight has its
`start` and `end` rows in different files. `outcome` is `ok`, `failed`,
`stopped`, `timeout`, or `lost`. `max_runtime_s` is the limit in force
when the run started. Each job's latest run is also kept in
`$RATA/work/cron/state/<JOB>.json`, which the monitor and `rata job` read.

To add jobs to an install set up before rata 0.6, see the
[CHANGELOG](CHANGELOG.md).

## Archiving

`rata archive` applies the rules in `$RATA/work/cfg/archive.toml` to old
files. It never asks questions. `rata init` sets up an ARCHIVE job that runs
it every night (see [Scheduled jobs](#scheduled-jobs)); without RATA_CRON,
run it from the system's cron (or the Windows Task Scheduler):

```sh
0 3 * * *  RATA=/opt/rata /usr/local/bin/rata archive -q
```

`rata init` writes this `archive.toml`, which compresses service and job
logs, monitor files, and job-run files after 3 days and deletes them after
90:

```toml
version = 1

[[rule]]
path           = "work/log"
match          = ["*.log"]
compress_after = "3d"
delete_after   = "90d"

[[rule]]
path           = "work/monitor"
match          = ["*.csv"]
compress_after = "3d"
delete_after   = "90d"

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

```console
$ rata archive
compressed  work/log/WEB_API_20261120_101500.0.log -> WEB_API_20261120_101500.0.log.gz
deleted     work/log/WEB_API_20260801_090000.0.log.gz
compressed  work/monitor/net_20261123.csv -> net_20261123.csv.gz
2 compressed, 1 deleted
```

| Setting | Meaning |
|---|---|
| `path` | The directory (not its subdirectories). Relative paths are inside `$RATA`; `${RATA}` is replaced. `work/cfg` and `work/run` are not allowed. |
| `match` | File name patterns (see below). A pattern also matches the name with `.gz` added, so `"*.log"` covers `x.log.gz`. |
| `exclude` | Optional. File name patterns to leave out even when `match` matches them (also with `.gz` added). |
| `compress_after` | Optional. gzip files this old, in place: `x.log` becomes `x.log.gz`. |
| `delete_after` | Delete files this old from `path`, compressed or not. |
| `move_after`, `move_to` | Move files this old to `move_to`, a permanent archive. With `compress_after`, files are compressed first; without it, they are moved as they are. |

Every action applies only to files in the rule's `path`. A file leaves
`path` one way, so a rule sets `move_after` or `delete_after`, not both.
rata never changes or deletes anything it moved; manage the archive's
storage separately. `move_to` may use `{yyyy}`, `{mm}`, and `{dd}`, filled
from the date the file was last modified:

```toml
[[rule]]
path           = "work/log"
match          = ["*.log"]
compress_after = "3d"
move_after     = "30d"
move_to        = "${RATA}/archive/log/{yyyy}/{mm}"
```

To move files without compressing them, leave out `compress_after`. Here
`exclude` keeps the monitor's own log out:

```toml
[[rule]]
path       = "work/log"
match      = ["*.log"]
exclude    = ["RATA_MONITOR_*"]
move_after = "1mo"
move_to    = "/mnt/archive/rata/{yyyy}"
```

Ages count from when the file was last modified, which compressing and
moving keep. All but hours go by the calendar, in local time:

| Age | Meaning |
|---|---|
| `12h`, `12 hours` | 12 hours since the file was last modified |
| `3d`, `3 days` | 3 calendar days: a file last modified on the 24th is `3d` old on the 27th |
| `2w`, `2 weeks` | 14 calendar days |
| `6mo`, `6 months` | 6 calendar months: Mar 15 is `1mo` old on Apr 15, and Jan 31 on Feb 28 |
| `1y`, `1 year` | 1 calendar year |

There is no `m`, which could mean minutes or months: write `mo`. Ages that
can never come in order, like `compress_after = "2mo"` with
`delete_after = "40d"`, are config errors.

Patterns match the whole file name. Case matters.

| Pattern | Matches |
|---|---|
| `*` | any run of characters, including none |
| `?` | any one character |
| `[abc]`, `[a-z]` | one character from the set or range |
| `[!abc]`, `[^a-z]` | one character not in it |
| `{log,txt}` | any of the alternatives, which may hold patterns |
| `\*` | a literal `*` (or any other character after `\`) |

Each file is handled by the first rule that matches it. The current log of a
running service or job, and today's monitor and job-run files, are never
touched, however old.

`rata archive --dry-run` (`-n`) shows what would happen without changing
anything, and `rata check` validates `archive.toml`. Without `archive.toml`,
`rata archive` does nothing.

Every step is safe to interrupt, and the next run finishes the job.
Compressing writes `x.log.gz.rata-tmp`, renames it to `x.log.gz`, then
removes `x.log`. A move to another file system copies to a `.rata-tmp` file
first. A move never replaces a file: if `move_to` already has a different
file with that name, the move fails and the file stays where it is. Two
runs never overlap. A second run exits with code 3 while the first holds
`work/run/archive.lock`. `start` and `stop` use a different lock, so
archiving never holds them up.

To add archiving to an install set up before rata 0.4, copy
[`docs/init.archive.toml`](docs/init.archive.toml) to
`$RATA/core/cfg/archive.toml` and run `rata install`.

## Messaging (RMP)

RMP, the rata messaging protocol, carries JSON requests and replies over
WebSocket, with TLS by default. A service that sets a `port` serves RMP; a
`[[service]]` without `start` is a remote service, reached over RMP and never
started by rata. To write programs that use RMP, see
[the RMP book](docs/rmp/README.md), which also has
[the protocol](docs/rmp/reference/protocol.md) (a draft that may change).

rata's services serve their status this way: `rmp test RATA_MONITOR
status` returns the same document as `rata mon --json`, and `rmp test
RATA_CRON status` the same as `rata job --json`. `rata init` gives
RATA_MONITOR `port = 7767` and RATA_CRON `port = 7768`; for an existing
install, add those lines to `core/cfg/service.toml`, run `rata install`, and
restart both. Two installs on one machine need different ports.

**The `status` topic.** By convention, any RMP service can offer a
`status` topic that takes no content and returns an object with at least
`level` (`ok`, `warn`, or `error`: how the service judges its own health)
and `summary` (one line for people), next to any fields of its own. The
reply's own `status` stays `ok`: the request was carried out. The monitor
asks every local service with a port for it (see `service.status` under
[Health checks and alerts](#health-checks-and-alerts)), so your own services can report their
health by answering it:

```json
{"level": "warn", "summary": "price feed 4s behind", "lag_ms": 4120}
```

Every RMP library has a helper for it (a `ServiceStatus` type, a way to
register the handler, and a client `status()`); see each library's README
and [the protocol](docs/rmp/reference/protocol.md#the-status-topic). In Rust:

```rust
use rata::rmp::status::ServiceStatus;
topics.add_status(|| ServiceStatus::warn("price feed 4s behind").field("lag_ms", 4120))?;
```

```toml
# core/cfg/service.toml
host = ["0.0.0.0", "::"]      # listen beyond this machine (default: localhost)
secret = "*.secret"           # services accept these secrets (default: none)

[[service]]
name  = "PRICE_FEED"
start = "${RATA}/bin/feed"
port  = 7770                  # serves RMP here

[[service]]                   # no start: a remote service
name   = "PROD2_MONITOR"
host   = "prod2.example.com"
port   = 7767
cert   = "prod2.crt"          # trust only this authority (default: the OS's and this install's)
secret = "monitoring.secret"  # the secret to prove
```

**Certificates.** `rata install` creates this install's certificate
authority once, and issues and renews the server certificate its services
use. To let another host connect to this one, copy this host's
`work/public/ca.crt` (or `rata cert --pem`) into a package's `public/`
folder there, say as `prod2.crt`, and name it in `cert`. `cert = false`
turns TLS off for a service. `rata cert` shows both certificates; `rata cert
new --host` or `--ca` replaces them. rata never replaces the authority by
itself and warns a year before it expires.

**Secrets.** `rata secret ops/private/monitoring.secret` creates a secret.
Copy the file to the hosts on both ends, into a package's `private/` folder,
which must be readable by its owner only. A client proves it holds the secret
without sending it. A service with no secrets answers anyone who can reach it;
where it listens (`host`) decides who that is.

`rata install` merges every package's `private/` and `public/` into
`work/private` and `work/public`, which is all services and clients read.
A `private/` folder and its files must be owner-only, or `rata install`
refuses them and says how to fix it: mode 700 and 600 on Unix; on Windows,
no access for anyone but the owner, SYSTEM, and Administrators.
It also writes `work/cfg/rmp.json`, each RMP service's settings resolved,
for the RMP libraries in other languages (C and C++ in `rmp/c`, Python in
`rmp/python`, JavaScript in `rmp/js`, Java in `rmp/java`).

**Settings.** Each can go in a `[[service]]` or, as a default for all, at the
top of the file:

| Setting | Default | Meaning |
|---|---|---|
| `host` | `"localhost"` | Local: addresses to listen on (loopback is always included). Remote: where to connect |
| `port` | | The RMP port (7767 is RMP's default) |
| `cert` | OS trust store + own CA | A `.crt` in `work/public` to trust instead, or `false` for no TLS |
| `secret` | `false` | `.secret` files (globs allowed) a service accepts, or the one a remote service presents |
| `max_message` | `"1MB"` | Largest message |
| `max_inflight` | `64` | Requests waiting per connection (local) |
| `handshake_timeout` | `"5s"` | Time for a client to answer the challenge (local) |
| `connect_timeout`, `request_timeout` | `"5s"`, `"10s"` | Client timeouts (remote) |
| `ping` | `"30s"` | WebSocket ping when idle (`"0s"`: off) |
| `keepalive`, `user_timeout` | `"30s"` | TCP keepalive and Linux `TCP_USER_TIMEOUT` (`"0s"`: off) |
| `nodelay`, `quickack` | `true`, `false` | `TCP_NODELAY`, Linux `TCP_QUICKACK` |
| `send_buffer`, `recv_buffer` | system | Socket buffer sizes |
| `dscp` | | Traffic class, 0 to 63 |
| `busy_poll` | `false` | Spin instead of sleeping (lowest latency; uses a CPU core) |
| `workers` | `2` | Threads for slow handlers (local) |
| `cpu` | none | Pin the network thread to this CPU (a list: one per network thread, in order) (local; Linux) |
| `realtime` | `false` | Run the network thread under `SCHED_FIFO` at this priority, 1 to 99 (local; Linux; needs `CAP_SYS_NICE` or an `rtprio` limit) |
| `lock_memory` | `false` | Lock the service's memory so it is never paged out (local; Linux; needs `CAP_IPC_LOCK` or a `memlock` limit) |

A setting that doesn't apply to an entry is an error. Extra names for the
server certificate go in `cert_names`, and interfaces to leave out of it in
`cert_exclude` (both top-level).

**Trying it.** `rmp test SERVICE TOPIC [CONTENT]` sends one request:

```text
$ rmp test PROD2_MONITOR info -v
connected  prod2.example.com:7767 (10.0.0.6:7767)  TLS  3.2 ms
secret     asked for; proved
reply      ok in 0.21 ms (id MAIN00000001A)
{ "service": "RATA_MONITOR", ... }
```

It exits 0, 1, or 2 for a reply whose status is `ok`, `warn`, or `error`,
and 3 when the request couldn't be made. `--ignore CODE` resubmits past a
warning.

`rata status -v` shows where each local service serves RMP, and, without
names, lists the remote services after the local ones. It also asks each
running local service with a port, and each remote service, for its
[`status`](#messaging-rmp) (all at once, waiting at most 3 seconds) and
shows the level and summary it reports:

```text
RATA_MONITOR  running  4120  rata Monitor
    rmp        port 7767 on localhost; TLS; no secret
    status     WARN   /data disk 85% full (over 80%)

REMOTE         ADDRESS                 DESCRIPTION
PROD2_MONITOR  prod2.example.com:7767  The monitor on prod2
    rmp        TLS, trusting prod2.crt; secret monitoring.secret
    status     OK     14 checks ok
```

A service that can't be reached, or whose answer has no `level`, shows
`ERROR` and why; one without a `status` topic shows `none`. The exit
status still says only whether services are running.

`rata status --json` always asks the running local services with a port
(remote services aren't in the JSON) and gives each of them `rmp_status`:

```json
"rmp_status": {"result": "answered", "level": "warn", "summary": "price feed 4s behind", "fields": {"lag_ms": 4120}}
"rmp_status": {"result": "none"}
"rmp_status": {"result": "failed", "message": "does not answer on RMP: ..."}
```

A stopped service, or one without a port, has no `rmp_status`.

## Directory layout

```text
$RATA/
├── core/cfg/              config sources (edit these, then run rata install)
├── <package>/cfg/         config sources of add-on packages
├── <package>/include/     cron.toml and service.toml entries of add-on packages
├── <package>/private/     RMP secrets (*.secret; owner-only)
├── <package>/public/      CA certificates of hosts to trust (*.crt)
└── work/
    ├── cfg/               config rendered by rata install (read-only)
    ├── cfg/service.toml   service configuration
    ├── cfg/monitor.toml   monitor configuration (optional)
    ├── cfg/archive.toml   rules for rata archive (optional)
    ├── cfg/cron.toml      jobs for rata-cron (optional)
    ├── cron/              job runs (run_YYYYMMDD.csv) and state/ (each job's latest run)
    ├── log/               one log file per start
    ├── log/cron/          one log file per job run
    ├── monitor/           stats recorded by rata-monitor
    ├── private/           secrets and this install's keys (built by rata install; owner-only)
    ├── public/            this install's ca.crt and the trusted certificates (built by rata install)
    └── run/               lock files; cron/ for jobs; on Windows, bin/ with program copies
```

`rata init` creates all of it (`work/cfg` through `rata install`). rata creates `log/` and `run/` if they are
missing, the monitor creates `monitor/`, and rata-cron creates the rest.

## Using rata as a library

```toml
[dependencies]
rata = { version = "0.8", default-features = false, features = ["service"] }
```

| Feature | Provides |
|---|---|
| *(none)* | `env`, `config`, `cmdline`, `logfile`, `datetime`, `init`: paths, config parsing, command matching, the rata datetime format |
| `service` | `process`, `service`, `lock`: finding, starting, and stopping processes |
| `monitor` | `monitor` and the `rata-monitor` binary: sampling, the CSV files, `monitor.toml` (implies `service`) |
| `archive` | `archive`: `archive.toml` and compressing, moving, and deleting old files (implies `monitor`) |
| `cron` | `cron` and the `rata-cron` binary: `cron.toml`, schedules, runners, and the run CSV (implies `monitor`) |
| `rex` | `rex`: the rata expression language and its TOML templates; `install`: rendering config sources |
| `cli` *(default)* | The `rata` command-line interface (implies `service`, `monitor`, `archive`, `cron`, and `rex`) |

```rust,no_run
use rata::{Config, Rata};

fn main() -> rata::Result<()> {
    let rata = Rata::from_env()?;
    let config = Config::load(&rata)?;
    let services = config.select(&[])?;
    for s in rata::service::status(&rata, &services) {
        println!("{}: {:?}", s.name, s.state);
    }
    if let Some(sample) = rata::monitor::latest(&rata) {
        println!("latest sample: {}", sample.time);
    }
    Ok(())
}
```

With the `rex` feature, programs can evaluate rex themselves and add
functions of their own:

```rust,ignore
let mut env = rata::rex::Env::new();
env.register("mypkg.double", |args| match args {
    [rata::rex::Value::Int(n)] => Ok(rata::rex::Value::Int(n * 2)),
    _ => Err(rata::rex::Error::new("mypkg.arguments", "double takes one int")),
});
env.define("const base = 8080;", "defs")?;
let v = env.eval("mypkg.double(base)", "expr")?; // 16160
```

`rata::archive::protected_files` lists the files that may still be written
to (from `rata::monitor::live_files` and `rata::service::current_logs`).

The API may change between minor versions before 1.0.

## Development

```sh
cargo test                       # unit + end-to-end tests (builds examples/testsvc)
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt
```

Releases: update `version` in `Cargo.toml` and `CHANGELOG.md`, commit, then
push a `vX.Y.Z` tag. The tag runs `.github/workflows/release.yml`, which
does the following:
- Builds the binaries and creates the GitHub Release.
- Updates the Homebrew formula in
  [markuskimius/homebrew-tap](https://github.com/markuskimius/homebrew-tap).
- Publishes to crates.io using trusted publishing.

The workflow is generated by [`dist`](https://opensource.axo.dev/cargo-dist/).
To change it, edit `dist-workspace.toml` and run `scripts/dist-generate.sh`.

`examples/testsvc.rs` is a fake service used by the end-to-end tests, not a
usage example.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this work, as defined in the Apache-2.0 license,
shall be dual licensed as above, without any additional terms or conditions.
