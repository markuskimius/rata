# 10. Watching with rata mon

<!-- nav -->
[← Monitoring and alerts](README.md) · [Contents](../README.md) · [11. Configuring the monitor →](configuring.md)
<!-- /nav -->

`rata mon` shows how the install is doing: the **system status** first,
then the newest sample the monitor recorded.

```console
$ rata mon
mbp.local  PRIMARY     since 09:30:02  this node · no cluster

System: ERROR  (1 error, 1 warning)
  ERROR  CACHE not running                         since 14:12:30
  WARN   /data disk 83.1% full (over 80%)          since 09:02:00

Sampled 2026-11-26 14:30:00   12s ago, every 30s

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

JOB      STATE  LAST  EXIT    TOOK  ENDED
ARCHIVE  idle   ok       0  1m 42s  03:16:42
```

`rata mon` measures nothing itself. It reads the newest sample from
`$RATA/work/monitor`, so what it shows is at most one interval old, and it
shows nothing until the monitor has taken its first sample.

The first line is this node: its name, its state, and since when. An
install without a cluster is always the primary; in a cluster, see
[Other nodes](#other-nodes) below.

## The system status

The first line is the worst level of every check: `OK`, `WARN`, or
`ERROR`. Below it, each item that is not ok is listed, worst first, with
the time it reached its level ("since"; a date is added when that was
before today). When everything is ok, the line is all there is:

```text
System: OK     (12 checks)
```

The checks are the ones you set in `monitor.toml` plus the built-in ones:
every service must be running, every service that serves RMP reports its
own status, and every job's last run is judged. They are explained in
[Health checks](health-checks.md).

**Out-of-date data.** The status can only be as good as the data. When
the newest sample is older than two intervals, or the monitor's service is
not running, the status is `ERROR` and the line says why:

```text
System: ERROR  latest sample is 4m 10s ago; RATA_MONITOR is not running (start it with: rata start RATA_MONITOR)
  ERROR  CACHE not running   (as of 14:26:00)
```

The levels last recorded are still listed, marked "as of" the newest
sample, but they are not counted. Other reasons are that no service in
`service.toml` runs `rata-monitor`, that the monitor is running but has
recorded nothing recently (its log says why), and that no sample has been
recorded yet (the first one comes a few seconds after the monitor starts;
see [Configuring the monitor](configuring.md#sampling)).

## The sections

- **HOST, CPU, MEMORY**: the host name, operating system, uptime, CPU use
  as a percentage of the whole host, the load averages (not on Windows),
  and memory and swap in use.
- **DISK**: each mounted filesystem, its size, use, and reads and writes
  per second.
- **NETWORK**: each interface's bytes received and sent per second, and
  its errors and dropped packets during the interval (receive and send
  summed; [The CSV files](csv-files.md) has them separately).
- **SERVICE**: each service in `service.toml`, its state, main PID, the
  number of processes in its tree, CPU, resident memory (RSS), and uptime.
  CPU here is a percentage of **one core**: a service using two full cores
  shows 200%. A service the sample does not cover yet shows `no data`.
- **JOB**: each job that has run (see [Scheduled jobs](../jobs/README.md)): its
  state (`idle`, `running` and for how long, or `lost`), the last run's
  outcome, exit code, run time, and when it ended. `rata job` shows the
  same jobs with their schedules.

Rates are per second, averaged over the interval. Sizes are in powers of
1024 (KiB, MiB, GiB).

The host sections are missing when the monitor does not record host stats
(`system = false`, see [Configuring the monitor](configuring.md)).

## Showing some services

Name services to show only them, without the host sections or jobs. Names
ignore case when only one service matches:

```console
$ rata mon web_api worker
mbp.local  PRIMARY     since 09:30:02  this node · no cluster

System: WARN   (0 errors, 1 warning; showing 2 of 4 services)

Sampled 2026-11-26 14:30:00   12s ago, every 30s

SERVICE  STATE     PID  PROCS   CPU      RSS  UPTIME
WEB_API  running  4121      3  3.1%   82 MiB  2h 01m
WORKER   running  3010      1  0.4%  310 MiB  6d 03:10
```

The status line still covers the whole system, but the exit status counts
only what is shown: those services and their checks. A named service that
is stopped is an error even if no check covers it, such as one that sets
`explicit_start`. So `rata mon -q WEB_API` answers "is WEB_API all
right?".

## Exit status and `-q`

| Code | Meaning |
|---|---|
| 0 | Everything shown is ok |
| 1 | The worst level shown is `warn` |
| 2 | The worst level shown is `error`, or the data is out of date, or the monitor is not running |
| 3 | Nothing could be checked (for example, `RATA` is not set or the config is invalid), or a `--test-notify` command failed |

`-q` (`--quiet`) prints nothing and only sets the exit status. These are
the Nagios plugin codes, so `rata mon -q` works as a Nagios or Icinga
check, and from cron it catches a monitor that has stopped. All of rata's
exit codes are in [Exit codes](../reference/exit-codes.md).

## `--watch`

`-w` (`--watch`) redraws the screen every second until you press Ctrl-C.
It reads the config again each time, so new services show up. It cannot
be combined with `-q`.

## `--json`

`--json` prints the same information as raw values, for programs: sizes
in bytes as integers, disk and network I/O as bytes during the interval
(not per second), and times in the
[rata datetime format](../intro/conventions.md). It has the system
status (`level` and `summary`), the sample's `time`, `age_secs`,
`interval_secs`, `fresh` (false when the data is out of date), the
monitor's state, `host`, `disks`, `net`, `services`, and `jobs`, and a
`status` object:

- `level`: the whole system;
- `shown_level`: the worst level of what is shown, which sets the exit
  status;
- `reason`: why the data is out of date, or `null`;
- `checks`: every item, with its `check`, `metric`, `item`, `level`,
  `value`, `threshold`, `message`, `since`, and `shown`.

The monitor serves the same document over RMP, as its `status` topic,
when its service has a `port` (`rata init` gives it 7767):

```console
$ rmp test RATA_MONITOR status
```

Another program, or another machine's tools, can ask for it the same way;
see [The status topic](../rmp/status.md).

## `--test-notify`

`rata mon --test-notify` runs every `[[notify]]` command once with a test
message (subject `TEST <host>: rata notifier test`), runs the heartbeat
command once, and says whether each worked:

```console
$ rata mon --test-notify
notify 1 (/usr/sbin/sendmail): ok
heartbeat (curl): ok
```

The exit status is 0 when every command worked and 3 when one failed. It
runs the commands from `rata mon` itself, so the monitor does not have to
be running. [Notifications and the heartbeat](notifications.md) explains
both.

## Other nodes

In a [cluster](../clusters/README.md), `rata mon` starts with the
cluster's name and epoch and an overview of every node, then shows each
node in a section under a rule: this node first, then the PRIMARY and the
SECONDARY, unless this node is one of them:

```console
$ rata mon
Cluster PRICES   epoch 7

NODE  STATE      SINCE     SYSTEM  DEFAULT            HOST             NOTE
NY1   FAILED     -         -       DEFAULT_PRIMARY    ny1.example.com
NY2   PRIMARY    09:30:02  WARN    DEFAULT_SECONDARY  ny2.example.com
NJ1   SECONDARY  09:31:10  OK      DEFAULT_TERTIARY   nj1.example.com  this node

━━ NJ1  SECONDARY ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━ this node ━━
System: OK     (14 checks)

Sampled 2026-12-28 14:30:05   10s ago, every 30s
...

━━ NY2  PRIMARY ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━ rata mon --node NY2 ━━
System: WARN   (0 errors, 1 warning)
  WARN   /data disk 83.1% full (over 80%)   since 09:02:00

Sampled 2026-12-28 14:30:00   15s ago, every 30s

SERVICE       STATE     PID  PROCS    CPU      RSS     UPTIME
RATA_MONITOR  running  2210      1   0.3%   14 MiB  12d 01:38
PRICES        running  8812      4  95.2%   12 GiB     4h 24m
```

The overview lists the nodes in `cluster.toml`'s order: each one's state,
since when, its system level, its default role, so a node out of its
default role stands out, and its host. SINCE and SYSTEM are known for
this node and, from what their monitors last reported, for the primary
and the secondary; a node this node can't reach is marked
`unreachable`. When no node is PRIMARY, a line under the overview says
so.

The other nodes' sections are shortened to their system status and
services, laid out as this node's; the rule names the command that
shows one in full. `--full` shows them in full, `--node NAME` shows one
node in full (any node, read from its cluster port), and `--local` shows
only this node, under a header line instead of the overview and rules.
A node this node can't reach shows its last data, marked "as of", under
`System: ERROR  no answer from NY1 since ...`, and its rule says since
when. With `--watch`, each rule is in its node's level's colour: green,
yellow, or red. The exit code is this node's own level.

<!-- nav -->
[← Monitoring and alerts](README.md) · [Contents](../README.md) · [11. Configuring the monitor →](configuring.md)
<!-- /nav -->
