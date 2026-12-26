# 11. Configuring the monitor

<!-- nav -->
[← 10. Watching with rata mon](rata-mon.md) · [Contents](../README.md) · [12. Health checks →](health-checks.md)
<!-- /nav -->

The monitor works with no configuration. To change what it does, edit
`$RATA/core/cfg/monitor.toml`. `rata init` writes that file with every
setting commented out at its default (it is
[`docs/monitor.example.toml`](../monitor.example.toml)). Then render it and
restart the monitor:

```console
$ rata install
$ rata restart RATA_MONITOR
```

`rata install` checks the file and writes `$RATA/work/cfg/monitor.toml`,
which is what the monitor reads (see
[Configuring services](../services/configuring.md) for how sources and
`rata install` work). The monitor reads it only when it starts, hence the
restart. `service.toml`, on the other hand, it reads before every sample,
so a new service shows up without a restart.

The file is optional: without it, every default applies. This chapter
covers the settings for sampling; checks, notifiers, and the heartbeat go
in the same file and have chapters of their own
([Health checks](health-checks.md),
[Notifications and the heartbeat](notifications.md)). Every setting is
listed in [`monitor.toml`](../reference/monitor-toml.md).

## Sampling

```toml
version  = 1          # optional; only 1 is accepted
interval = 30         # seconds between samples, 5-3600
system   = true       # false: record per-service stats only
```

Samples are taken **on the clock**: with `interval = 30`, at `:00` and
`:30` past each minute, so samples from different machines line up. The
first sample is taken at the first of those times that is at least 5
seconds after the monitor starts.

The first sample covers less than a whole interval, so its interval
amounts (disk and network I/O, and each service's disk I/O) are left
empty. Everything else in it is recorded as usual.

A shorter interval gives finer data and quicker alerts, and more rows:
every sample adds a row per disk, interface, service, and check item.

## What is recorded

Each sample records:

- **The host**: CPU use, load averages (not on Windows), the number of
  cores, memory and swap, and uptime.
- **Disks**: each mounted filesystem's size, use, and the bytes read and
  written during the interval.
- **Network**: each interface's bytes, packets, errors, and dropped
  packets during the interval.
- **Services**: each service in `service.toml`, running or not: its state,
  main PID, number of processes, CPU, memory (RSS), disk I/O, and uptime.
  A service's numbers cover its whole process tree: the processes that
  match it and their children (on Windows, not counting the
  `conhost.exe` console host rata gives each service). How rata finds a
  service's processes is in [Commands and processes](../services/processes.md).
- **Checks**: the level of every item a check covers, and every change of
  level.

[The CSV files](csv-files.md) describes where each of these goes.

Some things are always left out: pseudo filesystems (such as `tmpfs`,
`devfs`, and macOS's `/System/Volumes/*`), loopback interfaces, and
interfaces that have never sent or received anything. To leave out more,
list mount points or interface names as glob patterns (`*` matches any
run of characters, `?` any one):

```toml
[disks]
exclude = ["/snap/*", "/boot*"]

[net]
exclude = ["docker*", "veth*"]
```

## Several installs on one machine

Each rata install runs its own monitor, and each would record the same
host. Set `system = false` in all but one of them, so the host is recorded
only once. The others still record their own services, checks, and jobs.
Host checks (such as `disk.used_pct`) are skipped where `system = false`.

Each install's monitor also needs its own RMP port, if it serves one (see
[below](#serving-the-status-over-rmp)).

## Checking the file

`rata check` validates `monitor.toml` along with the rest of the config:

```console
$ rata check
...
monitor work/cfg/monitor.toml OK (every 30s, host stats on)
  2 checks plus the built-in service.running and job checks, 1 notifier, heartbeat every 30s
```

An error names the line and column. It also warns about things that are
valid but will not work as you might expect: checks that will be skipped
(host checks with `system = false`, or a metric this platform lacks, like
`load.per_core` on Windows), and notifier or heartbeat commands whose
program is not found.

## Serving the status over RMP

When the monitor's service in `service.toml` has a `port`, the monitor
serves its status there over RMP: the `status` topic returns the same
document as `rata mon --json`. `rata init` gives RATA_MONITOR
`port = 7767`. For an install set up before that, add the line to
`core/cfg/service.toml`, run `rata install`, and restart the monitor:

```toml
[[service]]
name          = "RATA_MONITOR"
description   = "rata Monitor"
start         = "rata-monitor"
explicit_stop = true
port          = 7767
```

Two installs on one machine need different ports. If the port is taken,
the monitor stops, and its log says why. Ports, certificates, and secrets
are explained in [RMP services in a rata install](../rmp/services.md)
and [TLS and secrets](../rmp/tls-and-secrets.md).

## Where the files go, and for how long

The monitor writes to `$RATA/work/monitor`, one file per kind of row per
day. **It never deletes a file**, and it writes only today's files: once a
day is over, its files never change. Keeping the directory from growing
is the job of `rata archive`, whose default rules compress the files
after 3 days and delete them after 90 (see [Archive rules](../archive/rules.md)).

The monitor's own messages, including the output of notifier and
heartbeat commands, go to its service log in `$RATA/work/log`, like any
service's.

## Older installs and upgrades

**Adding the monitor to an install from rata 0.1.** Add the
`RATA_MONITOR` service shown above at the top of
`core/cfg/service.toml`, run `rata install`, then
`rata start RATA_MONITOR`. `monitor.toml` is optional; copy
[`docs/monitor.example.toml`](../monitor.example.toml) to
`core/cfg/monitor.toml` to change the defaults.

**After upgrading from rata 0.4 or earlier**, run
`rata restart RATA_MONITOR`, so the monitor starts writing check results.
Until then, `rata mon` judges only whether services are running. The exit
codes also changed in 0.5; check scripts that test for specific codes.

**After any upgrade**, run `rata restart RATA_MONITOR` to run the new
version. On Windows, a running program's file cannot be replaced. So that
a running monitor never blocks an upgrade, when a service's `start`
program is a bare name (no directory) of a program installed next to
`rata.exe`, such as `rata-monitor`, `rata start` copies it to
`$RATA\work\run\bin` and runs the copy. Linux and macOS need nothing like
this.

<!-- nav -->
[← 10. Watching with rata mon](rata-mon.md) · [Contents](../README.md) · [12. Health checks →](health-checks.md)
<!-- /nav -->
