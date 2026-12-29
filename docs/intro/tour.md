# 3. A tour of rata

<!-- nav -->
[← 2. Installing rata](installing.md) · [Contents](../README.md) · [4. A rata install →](install-layout.md)
<!-- /nav -->

This chapter sets up a new install, adds three services, starts them,
and looks at them the ways rata offers. It assumes rata is
[installed](installing.md). The output is from a real run; process ids,
times, and host details will differ on your machine.

## Choose a directory

A rata install is one directory. Choose where it goes and point the
`RATA` environment variable at it. It must be an absolute path:

```sh
export RATA=/opt/rata            # bash/zsh
```
```powershell
$env:RATA = "C:\rata"            # PowerShell
```

Every rata command reads `RATA` to find the install, so set it in your
shell's startup file too. Without it, rata says what to do:

```console
$ rata status
error: the RATA environment variable is not set
Set RATA to the root directory of your rata install, for example:
  export RATA=/opt/rata          (bash/zsh)
  $env:RATA = "C:\rata"          (PowerShell)
```

## Set it up

`rata init` creates the directory layout and the config **sources** in
`$RATA/core/cfg`: a `service.toml` that runs the rata monitor and
scheduler, a commented `monitor.toml`, an `archive.toml` (see
[Archiving](../archive/README.md)), and a `cron.toml` that runs `rata
archive` every night (see [Scheduled jobs](../jobs/README.md)). Then it
renders them into `$RATA/work/cfg`, where rata reads them (see
[A rata install](install-layout.md)):

```console
$ rata init
Created /opt/rata
  core/cfg/
  work/log/
  work/run/
  work/monitor/
  work/cron/
  work/log/cron/
  core/cfg/service.toml
  core/cfg/monitor.toml
  core/cfg/archive.toml
  core/cfg/cron.toml
  work/cfg/  (rendered from core/cfg by rata install)

Next steps:
  rata check
  rata start
```

`rata init /opt/rata` sets up a given directory instead of `$RATA`; it
then prints the `export RATA=...` line to run. Either way, the directory
must be new or empty.

## Add your services

Open `$RATA/core/cfg/service.toml`. It already has two services,
RATA_MONITOR and RATA_CRON, and a comment saying where to add yours. Add
a `[[service]]` table for each, with a name and the command that starts
it:

```toml
[[service]]
name        = "WEB_API"
description = "Web API Server"
start       = "${RATA}/bin/api --port 8080"

[[service]]
name        = "WORKER"
description = "Background Job Worker"
start       = "${RATA}/bin/worker"

[[service]]
name        = "CACHE"
description = "Cache Server"
start       = "${RATA}/bin/cache"
```

`${RATA}` stands for the install's directory. [Configuring
services](../services/configuring.md) explains every field, and
[`docs/service.example.toml`](../service.example.toml) shows them all.

You edited a source, so install it:

```console
$ rata install
Installed 4 files:
  core/cfg/archive.toml  ->  work/cfg/archive.toml
  core/cfg/cron.toml     ->  work/cfg/cron.toml
  core/cfg/monitor.toml  ->  work/cfg/monitor.toml
  core/cfg/service.toml  ->  work/cfg/service.toml
```

If a file has a mistake, `rata install` names the file and line and
changes nothing.

## Check the config

`rata check` validates every config file and shows, for each service,
the command it runs and the processes that match it:

```console
$ rata check
config  work/cfg/service.toml OK (5 services)

RATA_MONITOR  rata Monitor
  start      ["rata-monitor"]
  psline     (same as start)
  explicit   stop (only when named or with --all)
  matches    none (not running)

RATA_CRON  rata Scheduler
  start      ["rata-cron"]
  psline     (same as start)
  explicit   stop (only when named or with --all)
  matches    none (not running)

WEB_API  Web API Server
  start      ["/opt/rata/bin/api", "--port", "8080"]
  psline     (same as start)
  matches    none (not running)

WORKER  Background Job Worker
  start      ["/opt/rata/bin/worker"]
  psline     (same as start)
  matches    none (not running)

CACHE  Cache Server
  start      ["/opt/rata/bin/cache"]
  psline     (same as start)
  matches    none (not running)

monitor work/cfg/monitor.toml OK (every 30s, host stats on)
  0 checks plus the built-in service.running and job checks, 0 notifiers, heartbeat off

archive work/cfg/archive.toml OK (4 rules)
  work/log       *.log  compress after 3d, delete after 90d
  work/monitor   *.csv  compress after 3d, delete after 90d
  work/log/cron  *.log  compress after 3d, delete after 90d
  work/cron      *.csv  compress after 3d, delete after 90d

cron work/cfg/cron.toml OK (1 job)
  ARCHIVE  15 3 * * *, @reboot  next 2026-11-27 03:15
           command  rata archive
```

The command is split into arguments and `${RATA}` replaced, exactly as
`rata start` will run it.

## Start the services

```console
$ rata start
RATA_MONITOR  started           pid 4100  log work/log/RATA_MONITOR_20261126_142952.0.log
RATA_CRON     started           pid 4101  log work/log/RATA_CRON_20261126_142952.0.log
WEB_API       started           pid 4121  log work/log/WEB_API_20261126_142952.0.log
WORKER        started           pid 3010  log work/log/WORKER_20261126_142952.0.log
CACHE         FAILED            exited within 500ms (code 1), see work/log/CACHE_20261126_142952.0.log
```

Services start in the order of `service.toml`. Each start gets a new log
file in `$RATA/work/log` holding the service's output. rata waits half a
second and reports `FAILED` for a service that has already exited, as
CACHE has. Its log says why:

```console
$ cat $RATA/work/log/CACHE_20261126_142952.0.log
cache: cannot open /var/cache/data: Permission denied
```

`rata start` exits with 3 when a service fails to start, and 0 when all
are running. Running it again starts only what isn't running:

```console
$ rata start
RATA_MONITOR  already running   pid 4100
RATA_CRON     already running   pid 4101
WEB_API       already running   pid 4121
WORKER        already running   pid 3010
CACHE         FAILED            exited within 500ms (code 1), see work/log/CACHE_20261126_143004.0.log
```

## See what's running

```console
$ rata status
NAME          STATE    PID   DESCRIPTION
RATA_MONITOR  running  4100  rata Monitor
RATA_CRON     running  4101  rata Scheduler
WEB_API       running  4121  Web API Server
WORKER        running  3010  Background Job Worker
CACHE         stopped  -     Cache Server
```

`rata status` exits with 2 here, because a service is not running. Name
services to see only those; a name ignores case when only one service
matches it (`rata status web_api`). `-v` adds each service's command,
processes, latest log, and, for services that serve RMP, the status they
report:

```console
$ rata status -v RATA_MONITOR WEB_API
NAME          STATE    PID   DESCRIPTION
RATA_MONITOR  running  4100  rata Monitor
    match      rata-monitor
    pid 4100   rata-monitor
    log        work/log/RATA_MONITOR_20261126_142952.0.log
    rmp        port 7767 on localhost; TLS; no secret
    status     ERROR  CACHE not running
WEB_API       running  4121  Web API Server
    match      /opt/rata/bin/api --port 8080
    pid 4121   /opt/rata/bin/api --port 8080
    log        work/log/WEB_API_20261126_142952.0.log
```

## Watch them with the monitor

The monitor takes a sample every 30 seconds. `rata mon` shows the latest
one, starting with the system status, the worst level of every check:

```console
$ rata mon
mbp.local  PRIMARY     since 09:30:02  this node · no cluster

System: ERROR  (1 error, 0 warnings)
  ERROR  CACHE not running   since 14:30:00

Sampled 2026-11-26 14:30:30.075409000 -0500    11s ago, every 30s

HOST     build1   Ubuntu 24.04   up 9d 12:03
CPU      17.1%   load 4.23 3.67 3.47   10 cores
MEMORY   5.6 GiB of 16 GiB (35%)   swap 0 B of 0 B

DISK     SIZE     USED     FREE  USE%  READ/S  WRITE/S
/     460 GiB  309 GiB  151 GiB   67%  21 MiB  3.3 MiB

NETWORK    RX/S    TX/S  ERRORS  DROPPED
eth0     18 KiB  51 KiB       0        0

SERVICE       STATE      PID  PROCS   CPU       RSS  UPTIME
RATA_MONITOR  running   4100      1  0.4%    20 MiB     38s
RATA_CRON     running   4101      1  0.2%  10.0 MiB     38s
WEB_API       running   4121      1  0.0%   1.2 MiB     38s
WORKER        running   3010      1  0.0%   1.2 MiB     38s
CACHE         stopped      -      -     -         -       -

JOB      STATE  LAST  EXIT  TOOK  ENDED
ARCHIVE  idle   ok       0    0s  14:29:53
```

`rata mon --watch` (`-w`) redraws it as new samples arrive. It exits
with 2 here: a check is at error. [Watching with rata
mon](../monitoring/rata-mon.md) explains the screen, and [Health
checks](../monitoring/health-checks.md) and
[Notifications](../monitoring/notifications.md) set what counts as a
problem and who hears about it.

## Look at the jobs

`rata init` set up one job, ARCHIVE, which runs `rata archive` at 03:15
every night and when RATA_CRON starts (which is why it has already run):

```console
$ rata job
JOB      LEVEL  STATE  LAST  EXIT  TOOK  ENDED     NEXT              SCHEDULE
ARCHIVE  OK     idle   ok    0     0s    14:29:53  2026-11-27 03:15  15 3 * * *, @reboot
```

[Scheduled jobs](../jobs/README.md) shows how to add your own.

## Ask over RMP

The monitor and the scheduler serve their status over RMP. `rmp test`
sends one request and prints the reply, here the same JSON as `rata mon
--json` (shortened):

```console
$ rmp test RATA_MONITOR status
{
  "age_secs": 14,
  ...
  "level": "error",
  ...
  "summary": "CACHE not running",
  ...
}
```

[Part III](../rmp/README.md) explains RMP, and
[Part IV](../develop/README.md) shows how your own services can answer
requests like this.

## Stop the services

```console
$ rata stop
CACHE         not running
WORKER        stopped           pid 3010
WEB_API       stopped           pid 4121
RATA_MONITOR  skipped           explicit_stop; stop it with: rata stop RATA_MONITOR
RATA_CRON     skipped           explicit_stop; stop it with: rata stop RATA_CRON
```

Services stop in the reverse of their order in `service.toml`. The
monitor and the scheduler set `explicit_stop`, so a bare `rata stop`
leaves them running: the monitor goes on recording your services
stopping and starting, and the scheduler goes on running jobs. Name them,
or pass `--all`, to stop them too:

```console
$ rata stop --all
CACHE         not running
WORKER        not running
WEB_API       not running
RATA_CRON     stopped           pid 4101
RATA_MONITOR  stopped           pid 4100
```

## Where to go next

- [A rata install](install-layout.md) describes the directory you just
  created, and [Conventions](conventions.md) the levels, exit codes, and
  formats used everywhere.
- [Services](../services/README.md) covers services in full.
- [Monitoring and alerts](../monitoring/README.md) sets up health checks
  and alerts.

<!-- nav -->
[← 2. Installing rata](installing.md) · [Contents](../README.md) · [4. A rata install →](install-layout.md)
<!-- /nav -->
