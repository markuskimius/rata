# 90. Files and directories

<!-- nav -->
[← 89. cluster.toml](cluster-toml.md) · [Contents](../README.md) · [91. Environment variables →](environment.md)
<!-- /nav -->

Everything rata reads and writes is under the install's root, `$RATA`.
This chapter lists every file and directory there, and the format of
each file rata writes for you to read. The guide is
[The install's layout](../intro/install-layout.md).

## The layout

```text
$RATA/
├── core/cfg/              config sources: service.toml, monitor.toml, archive.toml, cron.toml
├── <package>/cfg/         config sources of an add-on package
├── <package>/include/     service.toml and cron.toml entries of an add-on package
├── <package>/private/     secrets (*.secret); owner-only
├── <package>/public/      certificates of authorities to trust (*.crt)
└── work/
    ├── cfg/               config rendered by rata install (read-only)
    │   ├── service.toml
    │   ├── monitor.toml   (optional)
    │   ├── archive.toml   (optional)
    │   ├── cron.toml      (optional)
    │   └── rmp.json
    ├── private/           secrets and this install's keys (owner-only)
    ├── public/            this install's ca.crt and the certificates to trust
    ├── log/               one log file per service start
    │   └── cron/          one log file per job run
    ├── monitor/           the monitor's CSV files
    ├── cron/              job-run CSV files
    │   └── state/         each job's latest run (JSON)
    └── run/               lock files
        ├── cron/          job locks and stop requests
        └── bin/           Windows: copies of rata's programs
```

`rata init` creates `core/cfg` and the `work` directories, and `rata
install` creates `work/cfg`, `work/private`, and `work/public`. rata
creates `work/log` and `work/run` when they are missing, the monitor
creates `work/monitor`, and `rata-cron` and the job runners create
`work/cron`, `work/cron/state`, `work/log/cron`, and `work/run/cron`.

A **package** is any top-level directory of `$RATA` other than `work` and
names starting with a dot; `core` is the one `rata init` writes. See
[Services from other packages](../services/packages.md).

## Config sources

| Path | What it holds |
|---|---|
| `<package>/cfg/*.toml` | Config sources, TOML templates that may use REX. `rata install` renders each into `work/cfg` under the same name; two packages with a file of the same name are an error |
| `<package>/include/service.toml` | `[[service]]` tables added to `service.toml` by the include at the end of core's source |
| `<package>/include/cron.toml` | `[[job]]` tables added to `cron.toml` the same way |
| `<package>/private/*.secret` | Secret files, merged into `work/private`. The folder and its files must be readable by the owner only (mode 700 and 600 on Unix; on Windows, no access for anyone but the owner, SYSTEM, and Administrators), or `rata install` refuses them |
| `<package>/public/*.crt` | Authority certificates to trust, merged into `work/public` |

The settings are in [service.toml](service-toml.md),
[monitor.toml](monitor-toml.md), [cron.toml](cron-toml.md), and
[archive.toml](archive-toml.md); templates are in
[TOML templates](../rex/templates.md).

## `work/cfg`

The rendered config, which every program reads. `rata install` writes it
and makes it read-only: edit the sources instead. Each file ends with a
footer line,

```text
#@ generated from core/cfg/service.toml by rata install 0.13.0 at 2026-11-26 14:30:00.000000000 -0500
```

and `#@` lines inside it name the source line (and the chain of includes)
of what follows. `rata install` refuses to replace a file without the
footer (`rata install --adopt` moves such files into `core/cfg`).

`rata install` builds the new files in `work/cfg.new`, then swaps it in
by renaming the old one to `work/cfg.old` and removing that. A leftover
`cfg.new` or `cfg.old` from an interrupted install is cleaned up by the
next one.

## `rmp.json`

`work/cfg/rmp.json`, written by `rata install`, holds every RMP service's
settings resolved, for programs that read them without a rata library,
and so need no TOML parser (every rata library, rata-dev included, reads
`service.toml` through the rata crate). It names secret files but holds
no secret.

| Field | Meaning |
|---|---|
| `version` | `1` |
| `root` | `$RATA` |
| `private`, `public` | The paths of `work/private` and `work/public` |
| `services` | An object with one entry per service that speaks RMP: local ones with a `port`, and remote ones |

Each service has `remote` (`true` or `false`), `connect` (how a client
connects: `host`, `port`, `tls` (`default`, `file`, or `off`), `cert`,
`secret`, `connect_timeout_ms`, `request_timeout_ms`, `max_message`, and
for a remote service `alternates`, its other `[host, port]` places, and
`want`, `"primary"` for one with several), and
`tuning` (`nodelay`, `quickack`, `keepalive_ms`, `user_timeout_ms`,
`send_buffer`, `recv_buffer`, `dscp`). A local service also has `serve`
(`listen`, a list of addresses; `tls`; `secrets`, the files it accepts;
`max_message`, `max_inflight`, `handshake_timeout_ms`, `ping_ms`,
`busy_poll`, `workers`, `cpu`, `realtime`, `lock_memory`).

## `cluster.json`

`rata install` writes `work/cfg/cluster.json` when there is a
`cluster.toml`: which node this install is, and where every node's
services are, so a client can find a service on another node even when
the nodes' base ports differ. Relative ports in `service.toml` (`"+N"`)
are resolved with the base ports in it.

```json
{"version": 1, "cluster": "PRICES", "this_node": "NY1", "base_port": 7700,
 "nodes": {"NY1": {"host": "ny1.example.com", "base_port": 7700, "port": 7769,
                   "default_role": "primary", "services": {"RATA_MONITOR": 7767, "PRICES": 7770}}}}
```

`port` is the node's cluster port. A `cluster.toml` without a `[[node]]`
writes only `base_port`.

## `work/private` and `work/public`

Built by `rata install` (and `rata cert new`) from every package's
`private/` and `public/` folders, plus this install's own certificates.
Services and clients read only these, never the packages' folders. They
are built as `private.new` and `public.new` and swapped in by rename,
like `work/cfg`.

| File | What it is |
|---|---|
| `work/private/*.secret` | The packages' secret files |
| `work/private/ca.key` | This install's certificate authority's private key |
| `work/private/ca.json` | A record of the authority: `name`, `created`, `expires`, `fingerprint` |
| `work/private/host.key` | The server certificate's private key |
| `work/private/host.crt` | The server certificate, which every local RMP service presents |
| `work/private/host.json` | A record of the server certificate: `names`, `issued`, `expires`, `ca`, `fingerprint` |
| `work/public/ca.crt` | The authority's certificate, to copy to other hosts (`rata cert --pem`) |
| `work/public/*.crt` | The packages' authority certificates, named in `cert` settings |

`work/private` and its files are owner-only. The six names above are
reserved: a package can't provide a file with one of them.

## Log files

| File | Written by |
|---|---|
| `work/log/<SERVICE>_YYYYMMDD_HHMMSS.n.log` | A service's standard output and error, one file per start |
| `work/log/cron/<JOB>_YYYYMMDD_HHMMSS.n.log` | A job run's output, with a first and last line from the runner |

The time is local, when the service or run started; `n` starts at 0 and
increases if the name is taken. A job run's id is its log file's name
without `.log`. The monitor's and RATA_CRON's own messages go to their
service logs, `RATA_MONITOR_...log` and `RATA_CRON_...log`.
`rata archive` may compress old logs to `.log.gz`.

## Monitor CSV files

The monitor appends to one file per kind of row per local day, in
`work/monitor`, named `<kind>_YYYYMMDD.csv`. If a new rata version
changes a file's columns during a day, it continues in
`<kind>_YYYYMMDD.1.csv` (then `.2`, and so on). The monitor never deletes
files and writes only today's; see [The CSV files](../monitoring/csv-files.md).

Every file starts with a header row. Values are separated by commas, and
quoted (`"`) only when they hold a comma, a quote, or a line break. Lines
end with LF. Sizes are bytes. An empty value means "not available". The
first column of every file is `time`, in the
[rata datetime format](#the-rata-datetime-format): for the monitor's
files, the sample's time.

### `system_YYYYMMDD.csv`

One row per sample (only with `system = true`).

| Column | Meaning |
|---|---|
| `time` | The sample's time |
| `cpu_pct` | CPU in use, % of the whole host |
| `load1`, `load5`, `load15` | The load averages. Empty on Windows |
| `cores` | Logical CPUs |
| `mem_total` | Memory, bytes |
| `mem_used` | `mem_total - mem_avail` |
| `mem_avail` | Memory available, bytes |
| `swap_total`, `swap_used` | Swap, bytes |
| `uptime_s` | Seconds since the host booted |

### `disk_YYYYMMDD.csv`

One row per filesystem per sample.

| Column | Meaning |
|---|---|
| `time` | The sample's time |
| `mount` | The mount point |
| `fs` | The filesystem type |
| `total`, `used`, `avail` | Space, bytes |
| `read`, `written` | Bytes read and written during the interval |

### `net_YYYYMMDD.csv`

One row per network interface per sample.

| Column | Meaning |
|---|---|
| `time` | The sample's time |
| `iface` | The interface |
| `rx_bytes`, `tx_bytes` | Bytes received and sent during the interval |
| `rx_packets`, `tx_packets` | Packets received and sent during the interval |
| `rx_errors`, `tx_errors` | Packets received damaged or malformed, and packets that could not be sent, during the interval |
| `rx_dropped`, `tx_dropped` | Packets discarded without an error (a full queue or buffer) during the interval |

### `service_YYYYMMDD.csv`

One row per configured local service per sample, running or not.

| Column | Meaning |
|---|---|
| `time` | The sample's time |
| `service` | The service's name |
| `state` | `running` or `stopped`; in a cluster, `held` for a stopped service whose `run_in` leaves out the node's role |
| `pid` | The PID of the first matching process |
| `procs` | Processes in the service's tree: the matching processes and their children |
| `cpu_pct` | CPU, % of one core, summed over the tree |
| `rss` | Resident memory, bytes, summed |
| `disk_read`, `disk_written` | Bytes read and written during the interval, summed |
| `uptime_s` | Seconds since the oldest matching process started |

A stopped or held service's row has only `time`, `service`, and `state`.

### `check_YYYYMMDD.csv`

One row per check item per sample.

| Column | Meaning |
|---|---|
| `time` | The sample's time |
| `check` | The check's `name`, or its metric |
| `metric` | The metric |
| `item` | The item: a mount point, interface, service, job, or the host |
| `level` | `ok`, `warn`, or `error` |
| `value` | The value tested |
| `threshold` | The threshold that goes with the level, if any |
| `message` | What `rata mon` shows, such as `/data disk 83.1% full (over 80%)` |

### `alert_YYYYMMDD.csv`

One row per level change.

| Column | Meaning |
|---|---|
| `time` | The sample's time |
| `check`, `metric`, `item` | As in `check_YYYYMMDD.csv` |
| `from` | The old level, or `unknown` (the item's first sample) |
| `to` | The new level |
| `value`, `threshold`, `message` | As in `check_YYYYMMDD.csv` |

### `node_YYYYMMDD.csv`

In a cluster, one row per change of the node's state
([Watching a cluster](../clusters/watching.md#history)).

| Column | Meaning |
|---|---|
| `time` | When the node entered the state |
| `node` | The node's name |
| `state`, `previous` | The new state, and the one before |
| `role` | The role the node has or is taking; empty when STOPPED or FAILED |
| `epoch` | The highest epoch the node knows |
| `reason` | Why the state changed |

The interval amounts (`read`, `written`, `rx_*`, `tx_*`, `disk_*`) are
empty in the first sample after the monitor starts, which covers less
than an interval.

## Job runs

`work/cron/run_YYYYMMDD.csv` has one row per run start, end, or skip, in
the same format as the monitor's files. A run that crosses midnight has
its `start` and `end` rows in different files.

| Column | Meaning |
|---|---|
| `time` | When it happened |
| `job` | The job's name |
| `event` | `start`, `end`, or `skip` |
| `run` | The run id (the log's name without `.log`). Empty on `skip` rows |
| `trigger` | The schedule entry that fired, or `manual` |
| `pid` | The job's PID |
| `exit_code` | The exit code (`end` rows): the job's own, 128 + n for a signal on Unix, or 127 if it could not start. Empty for a `lost` run |
| `signal` | The signal that ended the job, such as `TERM` (Unix) |
| `duration_s` | Seconds from start to end |
| `max_runtime_s` | The `max_runtime` in force when the run started, in seconds |
| `outcome` | `end` rows: `ok`, `failed`, `stopped` (by `rata job stop`), `timeout`, or `lost` (the runner ended before the job) |
| `message` | Why it was skipped, could not start, was stopped, or was lost |

## Job state files

`work/cron/state/<JOB>.json` holds each job's latest run. The runners
write it (to a temporary file first, then renamed); the monitor and
`rata job` read it, and `rata job --json` shows it as `state`.

| Field | Meaning |
|---|---|
| `job` | The job's name |
| `run` | Its latest run, or `null` |
| `last_end` | Its latest run that ended, or `null` |
| `skipped` | The last time a timed run was skipped because a run was going, or `null` |

A run has `run` (its id), `trigger`, `state` (`running` or `ended`),
`started`, `runner_pid`, `runner_started`, `pid`, `pid_started`,
`max_runtime_s`, `ended`, `exit_code`, `signal`, `duration_s`, `outcome`,
and `message`. Times are in the rata datetime format, except
`runner_started` and `pid_started`, which are seconds since the Unix
epoch.

## Locks and runtime files

| File | What it is |
|---|---|
| `work/run/rata.lock` | The install's lock, held by `start`, `stop`, `restart`, `install`, and `cert new` |
| `work/run/archive.lock` | Held by `rata archive` |
| `work/run/cron/<JOB>.lock` | Held by the runner of a job's run, so a job never runs twice at once |
| `work/run/cron/<JOB>.state.lock` | Held while a job's state file is updated |
| `work/run/cron/<JOB>.stop` | A request from `rata job stop` to the job's runner |
| `work/run/cron/<JOB>.<pid>.<n>.ready` | A runner's report to whoever started it. Removed once read |
| `work/run/service/<NAME>.json` | A run record: the processes of a service `rata start` started (PIDs and start times) and the boot time. A clean `rata stop` deletes it; a record whose processes are gone means the service crashed (see [Starting and stopping](../services/starting-and-stopping.md#rata-status)) |
| `work/run/bin/` | Windows only: copies of `rata-monitor.exe` and other programs installed next to `rata.exe` that services run, and versioned job runners (`rata-cron-0.13.0.exe`), so a running program never blocks an upgrade |

A lock is held through the operating system's file lock, so it is
released when its process ends, even if it crashed. The files stay.

`rata archive` writes `<name>.gz.rata-tmp` while compressing and
`<name>.rata-tmp` while moving across filesystems; the next run cleans up
after an interrupted one.

## The rata datetime format

Every timestamp rata writes (the CSV files, JSON, logs, and output)
uses this format:

```text
YYYY-MM-DD HH:MM:SS.nnnnnnnnn ±HHMMf        2026-11-26 14:30:00.000000000 -0400s
```

The time is local, with nanoseconds, then the UTC offset in effect, then
a flag: `s` when daylight saving time is in effect, a space when it is
standard time. The offset makes every value convertible to any time zone,
and unique even when clocks go back. File names use local time without
the offset.

<!-- nav -->
[← 89. cluster.toml](cluster-toml.md) · [Contents](../README.md) · [91. Environment variables →](environment.md)
<!-- /nav -->
