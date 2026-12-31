# 84. Commands

<!-- nav -->
[← Part V. References](README.md) · [Contents](../README.md) · [85. service.toml →](service-toml.md)
<!-- /nav -->

Every command of the four programs rata installs: `rata`, `rata-monitor`,
`rata-cron`, and `rmp`. Each section gives the usage line exactly as the
program's help prints it, then every argument and option. Exit codes are
summarized here and listed in full in [Exit codes](exit-codes.md).

Every `rata` command except `init` and `help` needs `RATA` set to the
install's root (see [Environment variables](environment.md)). A command
that can't find or read its config exits with code 3.

## Common options

These work with every `rata` command:

| Option | What it does |
|---|---|
| `-q`, `--quiet` | Print errors only. With `rata mon` and `rata job`, print nothing: only the exit code says what was found |
| `-h`, `--help` | Show help for the command, then exit 0 |
| `-V`, `--version` | Show the version (`rata 0.13.0`), then exit 0. Only before a command: `rata -V` |

`rmp` takes `-h`, `--help` after any command, and `-V`, `--version` on
its own. `rata-monitor` and `rata-cron` take `-h`, `--help` and `-V`,
`--version` as their only argument.

A usage error (an unknown command or option, a missing argument, two
options that can't go together) prints a message and exits with code 3,
for every program.

**Names.** Commands that take service names (`start`, `stop`, `restart`,
`status`, `mon`) act on every configured service without names. A name
matches a service exactly, or else ignoring case when only one service
matches it, so `rata stop web_api` stops `WEB_API`. An unknown name, or
one that matches several services ignoring case, is an error (exit 3).
Job names in `rata job` work the same way. Services are handled in
config order, except that `stop` goes in reverse order.

**The lock.** `start`, `stop`, `restart`, `install` (except `--check`
and `--print`), and `cert new` take the install's lock,
`$RATA/work/run/rata.lock`, so only one runs at a time per install. The
others wait for it up to 30 seconds (`RATA_LOCK_TIMEOUT` changes this),
then fail with exit code 3. `status`, `mon`, `job`, and `check` never wait.
`archive` has its own lock.

## `rata start`

```text
rata start [OPTIONS] [NAME]...
```

Start services that are not already running.

| Argument or option | What it does |
|---|---|
| `NAME...` | Services to start. Default: every service except those that set `explicit_start`, in config order |
| `-a`, `--all` | Also start services that set `explicit_start`. Can't be used with names |
| `--primary` | In a cluster: start the node as the primary, or go to FAILED if another node holds PRIMARY |
| `--secondary` | In a cluster: start the node as the secondary, or go to FAILED if another node holds SECONDARY |
| `--tertiary` | In a cluster: start the node as a tertiary |
| `--force` | In a cluster: don't wait for peers that can't be reached (`prestart_timeout`); a starting node that is still waiting can be forced too |

A service whose `start` command (or `psline`) already matches a running
process is reported as already running and left alone. Each start runs
the command detached, in `$RATA`, with its output going to a new log file
in `$RATA/work/log`. A service whose process exits within 500 ms, or
whose process doesn't match its `psline` after 500 ms, is reported as
`FAILED`. Services skipped because of `explicit_start` are listed at the
end. See [Starting and stopping](../services/starting-and-stopping.md).

In a cluster, `rata start` without names starts the **node**: it starts
RATA_MONITOR if it isn't running, and asks it to start the node in its
default role (or the one an option gives). The monitor negotiates with
the other nodes, then starts the services that run in the node's role.
`rata start NAME` starts just those services, unless the node's role
holds them (`run_in`). See [Design: clusters](../design/cluster.md).

Exit code: 0 if every service is running, 3 if any failed to start (in a
cluster: if the node couldn't start in a role, including a role option
whose slot is taken).

## `rata stop`

```text
rata stop [OPTIONS] [NAME]...
```

Stop running services, in reverse config order.

| Argument or option | What it does |
|---|---|
| `NAME...` | Services to stop. Default: every service except those that set `explicit_stop`, in reverse config order |
| `-a`, `--all` | Also stop services that set `explicit_stop`. Can't be used with names |
| `-t`, `--timeout SECS` | Seconds to wait after the graceful stop before force-killing, 1 to 3600. Default: the service's `stop_timeout`, or 10 |
| `--failover` | In a cluster, on the primary: hand PRIMARY to the secondary first; the node then ends STOPPED |

Stops every process whose command line exactly matches the service's
`psline` (or `start`), including processes started without rata. The
graceful stop is SIGTERM on Linux and macOS and CTRL_BREAK on Windows;
the forced one is SIGKILL or `TerminateProcess`. A service rata started
is stopped with its child processes.

In a cluster, `rata stop` without names stops the **node**: the monitor
stops every service but the `explicit_stop` ones, and the node is
STOPPED. Stopping the primary leaves the cluster without a primary; the
command says so, and how to make the secondary the primary (`rata
failover` on it). `--all` then also stops the `explicit_stop` services,
the monitor included.

Exit code: 0 if every service is stopped (a forced kill after the timeout
still counts), 3 if any could not be stopped.

## `rata restart`

```text
rata restart [OPTIONS] [NAME]...
```

Stop, then start services.

| Argument or option | What it does |
|---|---|
| `NAME...` | Services to restart. Default: every service except those that set `explicit_start` or `explicit_stop` |
| `-a`, `--all` | Also restart services that set `explicit_start` or `explicit_stop`. Can't be used with names |
| `-t`, `--timeout SECS` | As for `rata stop` |

Stops the services in reverse config order, then starts them in config
order, including ones that weren't running. A service that fails to stop
is not started.

Exit code: 0 if every service stopped and started, 3 if not.

## `rata failover`

```text
rata failover [OPTIONS]
```

Make the secondary the primary. Run it on either node.

| Argument or option | What it does |
|---|---|
| `--force` | Go ahead when the other node can't be reached (or its state can't be determined), or despite the secondary's warnings |
| `--reason TEXT` | Why, recorded with the change (the state, its history, the monitor's log, the notifications) |

When the two nodes can reach each other, the primary stops its services,
then hands over; the secondary becomes the primary at the next epoch, and
the old primary is FAILED. If the last primary is stopped or failed (its
monitor answers), the secondary takes over without `--force`. With
`--force` and the primary out of reach, the secondary takes over alone;
on the primary with the secondary out of reach, the primary fails itself
without a handoff. See [Design: clusters](../design/cluster.md).

Exit code: 0 done, 1 stopped by the secondary's warnings (nothing
changed; `--force` goes ahead), 3 refused or failed.

## `rata promote`

```text
rata promote [OPTIONS]
```

Make this tertiary the secondary, with the primary's grant.

| Argument or option | What it does |
|---|---|
| `--force` | Take the slot without a grant when no primary can be reached |

Exit code: 0 done, 3 refused (the slot is taken, this node isn't a
tertiary) or failed.

## `rata node`

```text
rata node [OPTIONS]
```

Show the nodes of the cluster: each one's host and cluster port, state,
default role, and when it last answered this node's monitor.

| Argument or option | What it does |
|---|---|
| `--json` | Print `{"node": STATE, "nodes": [...]}`: this node's state document and a row per node |
| `-w`, `--watch` | Redraw every second until interrupted |

A standalone install is always the primary: PRIMARY, or STOPPED after a
bare `rata stop`.

Exit code: 0, or 3 if this node's monitor can't be reached.

## `rata status`

```text
rata status [OPTIONS] [NAME]...
```

Show whether each service is running.

| Argument or option | What it does |
|---|---|
| `NAME...` | Services to show. Default: all |
| `-v`, `--verbose` | Also show PIDs, command lines, the log file, near misses, and each service's RMP settings and status |
| `--json` | Print a JSON document instead of the table |

With `-v`, a service with a `port` also shows where it listens, whether
it uses TLS, and which secrets it accepts. Without names, remote services
(entries without `start`) are listed after the local ones. Each running
local service with a port, and each remote service, is asked for its RMP
`status` (all at once, waiting at most 3 seconds), and the level and
summary it reports are shown: `ERROR` and why if it can't be reached or
its answer has no `level`, `none` if it has no `status` topic.

`--json` prints `{"version": 1, "services": [...]}`. Each service has
`name`, `description`, `state` (`running`, `stopped`, `crashed`, or
`held`; see [Starting and stopping](../services/starting-and-stopping.md#rata-status)), `processes` and
`near_misses` (each with `pid` and `cmdline`, an array of arguments), and
`log` (the newest log file, or `null`). A running local service with a
port also has `rmp_status`: `{"result": "answered", "level", "summary",
"fields"}`, `{"result": "none"}`, or `{"result": "failed", "message"}`.
Remote services are not in the JSON.

Exit code: 0 if every service shown is running, 2 if any is stopped,
whatever the services report about themselves.

## `rata mon`

```text
rata mon [OPTIONS] [NAME]...
```

Show the system status and the newest sample that the monitor
(`rata-monitor`, the `RATA_MONITOR` service) recorded in
`$RATA/work/monitor`. It measures nothing itself.

| Argument or option | What it does |
|---|---|
| `NAME...` | Show only these services, without the host sections and the jobs. Default: everything |
| `--json` | Print a JSON document: raw values, bytes as integers, I/O as bytes during the interval, times in the rata datetime format. Can't be used with `--watch` |
| `-w`, `--watch` | Redraw every second until Ctrl-C. Can't be used with `--quiet` |
| `--test-notify` | Run every `[[notify]]` command with a test message, and the `[heartbeat]` command once, and say whether each worked. Can't be used with names, `--json`, or `--watch` |
| `--local` | In a cluster: only this node, not the primary and the secondary |
| `--node NAME` | In a cluster: one node, in full (read from its cluster port) |
| `--full` | In a cluster: the other nodes in full, not just their status and services |

Every install's `rata mon` starts with a header: this node's name, its
state and since when. In a cluster it starts instead with the cluster's
name and epoch and an overview of every node (state, since when, system
level, default role, host), then shows this node, the PRIMARY, and the
SECONDARY, each in a section under a rule (`━━ NY2  PRIMARY ━━━━`); the
other nodes are shortened to their system status and services, from
what this node's monitor last heard from them: a node it can't reach
shows its last data, marked "as of". With `--local`, this node's header
line (with its host and default role, `DEFAULT_PRIMARY`) replaces the
overview and the rules. The exit code is this node's own level. `--json` adds `node`, this node's state document, and in a
cluster `cluster`, the primary's and secondary's.

The first line is the system status: the worst level of every check,
then each item that is not ok, worst first, with when it reached its
level. The status is `ERROR` when the data is out of date: the newest
sample is older than two intervals, or the monitor is not running. With
names, the status line still covers the whole system, but the exit code
counts only the services named and their checks; a named service that is
stopped is an error even when no check covers it. See
[rata mon](../monitoring/rata-mon.md).

The `--json` document is the same one the monitor serves as its RMP
`status` topic: `version`, `level`, `summary`, `status` (`level`,
`shown_level`, `reason`, and `checks`, each with `check`, `metric`,
`item`, `level`, `value`, `threshold`, `message`, `since`, and `shown`),
`time`, `age_secs`, `interval_secs`, `fresh`, `monitor` (`running`,
`stopped`, or `not configured`), `host`, `disks`, `net`, `services`, and
`jobs`.

Exit code: 0 if everything shown is ok, 1 for a warning, 2 for an error
or out-of-date data, 3 if nothing could be checked. With `--test-notify`:
0 if every command worked, 3 if any failed.

## `rata job`

```text
rata job [status] [NAME]...
```

Show each job's level, state, last run, next run, and schedule, then the
items that are not ok. `rata job` and `rata job status` are the same.
See [The rata job command](../jobs/rata-job.md).

| Argument or option | What it does |
|---|---|
| `NAME...` | Jobs to show. Default: all |
| `--json` | Print a JSON document (also served as RATA_CRON's RMP `status` topic) |

The `--json` document has `version`, `level`, `summary`, and `jobs`. Each
job has `name`, `description`, `schedule` (a list), `command`,
`max_runtime_secs`, `timeout_secs`, `next` (the next timed run),
`running`, `running_secs`, `level` (`null` before the first run),
`checks` (each with `metric`, `level`, `value`, `threshold`, and
`message`), and `state` (the job's state file; see
[Files and directories](files.md#job-state-files)).

Exit code: 0 if every job is ok, 1 if one is at warn, 2 if one is at
error. A job's level comes from the checks `job.failed`, `job.runtime`,
and `job.skipped` (see [monitor.toml](monitor-toml.md#metrics)).

## `rata job status`

```text
rata job status [OPTIONS] [NAME]...
```

The same as `rata job`.

| Argument or option | What it does |
|---|---|
| `NAME...` | Jobs to show. Default: all |
| `--json` | Print a JSON document |

## `rata job start`

```text
rata job start [OPTIONS] <NAME>...
```

Run jobs now, whether or not RATA_CRON is running, each through its own
runner, with the trigger `manual`. The run has the same lock, log, run
CSV rows, and checks as a scheduled one.

| Argument or option | What it does |
|---|---|
| `NAME...` | Jobs to start. Required |
| `-w`, `--wait` | Show the run's output until it ends, and exit with the job's exit code. Takes exactly one job. Ctrl-C stops watching and leaves the job running |
| `--force` | Run a job whose `run_in` leaves out the node's role (without it, such a job is refused, exit 3) |

Exit code: 0 if every job started, 3 if any did not (one that is already
running is not started again). With `--wait`, the job's own exit code
(128 + n for a signal on Unix, modulo 256), or 3 if the run ended without
recording one.

## `rata job stop`

```text
rata job stop [OPTIONS] <NAME>...
```

Stop runs that are going, and wait until they have stopped: a graceful
stop (SIGTERM, or CTRL_BREAK on Windows), then a forced one after the
job's `stop_timeout`. A job that is not running is left alone. A stopped
run's outcome is `stopped`, which counts as failed.

| Argument | What it does |
|---|---|
| `NAME...` | Jobs to stop. Required |

Exit code: 0 if every run stopped, 3 if not.

## `rata job restart`

```text
rata job restart [OPTIONS] <NAME>...
```

Stop each job's run, if one is going, then start it again.

| Argument | What it does |
|---|---|
| `NAME...` | Jobs to restart. Required |

Exit code: 0 if every job stopped and started, 3 if not.

## `rata job log`

```text
rata job log [OPTIONS] <NAME>
```

Print a job's latest log, `$RATA/work/log/cron/<RUN>.log` (or its
compressed `.log.gz`).

| Argument or option | What it does |
|---|---|
| `NAME` | The job. Required |
| `-f`, `--follow` | If the run is still going, keep printing until it ends |
| `--path` | Print only the log file's path |

Exit code: 0, or 3 if the job has no runs recorded.

## `rata archive`

```text
rata archive [OPTIONS]
```

Compress, move, or delete old files, as `$RATA/work/cfg/archive.toml`
says. It never asks questions, so it can run from cron or RATA_CRON.
Without `archive.toml`, it does nothing. See
[archive.toml](archive-toml.md) and [Running rata archive](../archive/running.md).

| Option | What it does |
|---|---|
| `-n`, `--dry-run` | Show what would be done, without changing anything (and without taking the archive lock) |

Only one `rata archive` runs at a time per install: it takes
`$RATA/work/run/archive.lock` without waiting.

Exit code: 0 if every file was handled, 3 if any failed, for a config
error, or if another `rata archive` holds the lock.

## `rata init`

```text
rata init [OPTIONS] [DIR]
```

Set up a new install, then run `rata install`.

| Argument | What it does |
|---|---|
| `DIR` | The directory to set up. Default: `$RATA`. Must be an absolute path; it is created if missing. It must not exist or must be empty (files whose names start with a dot don't count) |

Writes the config sources in `core/cfg` (`service.toml` with
RATA_MONITOR and RATA_CRON, a commented `monitor.toml`, `archive.toml`,
and `cron.toml` with the ARCHIVE job), creates the `work` directories,
and renders the sources into `work/cfg`. It never changes an existing
install. See [Files and directories](files.md).

Exit code: 0, or 3 if the directory is not empty, `RATA` is not set and
no `DIR` is given, or the install failed.

## `rata install`

```text
rata install [OPTIONS]
```

Render the config sources, `$RATA/*/cfg/*.toml`, into `$RATA/work/cfg`,
and build `work/private`, `work/public`, and `work/cfg/rmp.json`. See
[TOML templates](../rex/templates.md) and
[Services from other packages](../services/packages.md).

| Option | What it does |
|---|---|
| `--check` | Render and check every file, but change nothing. Can't be used with `--print` or `--adopt` |
| `--print FILE` | Print one rendered file, such as `service.toml`, and change nothing. Can't be used with `--adopt` |
| `--adopt` | First move files in `work/cfg` that `rata install` did not write into `core/cfg`, then install |

Every file is rendered and checked first, with the same checks as `rata
check`. If any fails, nothing changes, and the error names the source
file and line. Otherwise the new files replace the old ones, a file whose
source is gone is removed, and `work/cfg` is made read-only. Two sources
with the same file name are an error, and so are files in `work/cfg` that
`rata install` did not write (use `--adopt`). It also creates this
install's certificate authority if there is none, and issues or renews
the server certificate (see [`rata cert`](#rata-cert)). Running services
are not restarted.

Exit code: 0 if every file was installed (with `--check`, is valid), 3
if not.

## `rata check`

```text
rata check [OPTIONS]
```

Validate `$RATA/work/cfg/service.toml`, `monitor.toml`, `archive.toml`,
and `cron.toml` (it takes no names: it checks every service), then show each job's schedule and next run, and each
service's `start` command and `psline` as rata splits them, the processes
matching right now, and near misses: processes running the same program
with different arguments. It warns about checks that will be skipped,
notifier and heartbeat programs that are not found, and job timeouts not
longer than `max_runtime`.

Exit code: 0 if the config is valid (warnings don't count), 3 if not.

## `rata cert`

```text
rata cert [OPTIONS] [COMMAND]
```

Show this install's certificate authority and server certificate: their
names, fingerprints, and expiry dates.

| Option | What it does |
|---|---|
| `--pem` | Print the authority's public certificate, `work/public/ca.crt`, to copy to other hosts |

`rata install` creates the authority once (valid 20 years), and issues
and renews the server certificate (valid 825 days) when it is missing,
when the host's names change, or when a third of its lifetime is left.
rata never replaces the authority by itself; it warns a year before it
expires. See [TLS and secrets](../rmp/tls-and-secrets.md).

Exit code: 0, or 3 if the install has no authority yet (run `rata
install`).

## `rata cert new`

```text
rata cert new [OPTIONS]
```

Create what is missing or due; with an option, replace it now.

| Option | What it does |
|---|---|
| `--host` | Issue a new server key and certificate under the same authority |
| `--ca` | Create a new authority, and a new server certificate. Every host that connects to this one needs the new `work/public/ca.crt`. Can't be used with `--host` |

Exit code: 0, or 3 if it failed.

## `rata secret`

```text
rata secret [OPTIONS] <FILE>
```

Create a secret file, or show the fingerprints of the secrets in one.
The secret itself is never shown: compare fingerprints to check that two
hosts hold the same one.

| Argument or option | What it does |
|---|---|
| `FILE` | The secret file, a path whose name ends in `.secret`. If it doesn't exist, it is created (with its directory, owner-only) holding one new secret. If it exists, its secrets' fingerprints are shown. `-` prints a new secret instead, and writes no file |
| `--rotate` | Add a new secret as the first line of an existing file, keeping the others. Clients prove the first secret; services accept every one |

Put secret files in a package's `private/` folder; `rata install` copies
them to `work/private`. See [TLS and secrets](../rmp/tls-and-secrets.md).

Exit code: 0, or 3 if the name doesn't end in `.secret`, the file isn't
a valid secret file, or it can't be written.

## `rata help`

```text
rata help [OPTIONS] [COMMAND]...
```

Show the overview of every command, or one command's help. `rata help
job start` shows the same help as `rata job start --help`.

| Argument | What it does |
|---|---|
| `COMMAND` | The command to show help for, such as `job`, then its subcommand, such as `job start` or `cert new` |

Exit code: 0, or 3 for an unknown command or subcommand.

## `rata-monitor`

```text
rata-monitor
```

The monitor. Run it as the `RATA_MONITOR` service (`rata init` sets this
up), not by hand. It takes a sample on the clock every `interval`
(default 30 seconds), appends it to the CSV files in `$RATA/work/monitor`,
evaluates the checks in `monitor.toml`, runs the `[[notify]]` and
`[heartbeat]` commands, and, with a `port`, serves its status over RMP as
the topic `status`. It reads `monitor.toml` when it starts and
`service.toml` before every sample. It stops on SIGTERM or CTRL_BREAK.
See [Configuring the monitor](../monitoring/configuring.md).

| Option | What it does |
|---|---|
| `-h`, `--help` | Show help |
| `-V`, `--version` | Show the version |

Exit code: 0 after a graceful stop, 3 if it could not start (`RATA` not
set, an invalid config, or its port taken).

## `rata-cron`

```text
rata-cron
```

The scheduler. Run it as the `RATA_CRON` service (`rata init` sets this
up), not by hand. It reads `cron.toml` when it starts, wakes at the start
of every local minute, and starts a runner for each job that is due; it
never runs a job itself, so stopping it never stops a job. With a
`port`, it serves the jobs' status over RMP as the topic `status`. See
[How jobs run](../jobs/how-jobs-run.md).

| Option | What it does |
|---|---|
| `-h`, `--help` | Show help |
| `-V`, `--version` | Show the version |

Exit code: 0 after a graceful stop, 3 if it could not start.

## `rmp`

```text
rmp <COMMAND>
```

Tools for RMP, the rata messaging protocol. See [Part
III](../rmp/README.md) and [Trying services with rmp
test](../rmp/rmp-test.md).

| Option | What it does |
|---|---|
| `-h`, `--help` | Show help |
| `-V`, `--version` | Show the version |

## `rmp test`

```text
rmp test [OPTIONS] <SERVICE> <TOPIC> [CONTENT]
```

Send one request and print the reply's content, formatted (or on one line
with `--json`). The reply's warnings and errors go to standard error as
`warning: MESSAGE (CODE)` and `error: MESSAGE (CODE)`.

| Argument or option | What it does |
|---|---|
| `SERVICE` | A service in `service.toml`, by name: a remote one, or a local one with a `port`. Its host, port, TLS, and secret come from there. Or `HOST:PORT` (`[::1]:7767` for IPv6), which connects with TLS, trusting the operating system's authorities and this install's own; this works without `RATA` |
| `TOPIC` | The topic, such as `status` or `info` |
| `CONTENT` | The request's content, as JSON, such as `'{"host":false}'`. `-` reads it from standard input. Default: no content |
| `--ignore CODE` | Go ahead despite this warning code. Repeat for several |
| `--timeout SECS` | Seconds to wait for the reply (at least 1). Default: the service's `request_timeout`, or 10 |
| `--partition LETTER` | The partition letter, `A` to `Z`, of the request's generated id. Default: `RMP_PARTITION`, or `A` |
| `--secret FILE` | Prove this secret file instead of the service's. A bare name is in `work/private`; a path is used as it is |
| `--cert FILE` | Trust only this authority certificate instead of the service's setting. A bare name is in `work/public`. Can't be used with `--plain` |
| `--plain` | Connect without TLS |
| `--want WHICH` | In a cluster: which node's copy of the service, `primary`, `local` (this node's only), or `any`, instead of the service's `want` |
| `--json` | Print the reply's content on one line, as received |
| `-v`, `--verbose` | Also print the connection (where, address, TLS, time to connect), the server's node and state in a cluster, whether a secret was asked for and proved, and the reply's status, time, and id, to standard error |

Exit code: 0 if the reply's status is `ok`; 1 if it is `warn` (the
request was not carried out: send it again with `--ignore CODE` for each
warning); 2 if it is `error`; 3 if the request couldn't be made
(connecting, TLS, the secret, a timeout, an abort, or content that isn't
JSON).

## `rmp conformance`

```text
rmp conformance [OPTIONS] <ADDR>
```

Run the conformance suite, the scripted exchanges in
`dev/conformance/cases`, against a server under test. The server must
offer the conformance topics (`echo`, `warn`, `slow`, `fail`) with the
conformance settings; see
[Conformance](rmp-protocol.md#conformance). Prints `ok`, `FAIL`, or `skip`
for each case, then a count.

| Argument or option | What it does |
|---|---|
| `ADDR` | The server that accepts no secret, as `HOST:PORT` |
| `--secret-addr ADDR` | The server that requires the conformance secret, as `HOST:PORT`. Without it, the cases that need it are skipped |
| `--case TEXT` | Only run the cases whose name contains this |

Exit code: 0 if every case passed, 2 if a case failed, 3 if the cases
couldn't run (an address that doesn't resolve, or no case matches).

## `rmp conformance-server`

```text
rmp conformance-server [OPTIONS]
```

Serve the conformance topics on two ports of `127.0.0.1`, for testing
RMP client libraries: `PORT` accepts no secret, and `PORT+1` requires the
conformance secret (the test vector in
[the protocol](rmp-protocol.md)). Its `PORT` also answers `status`. It
runs until stopped.

| Option | What it does |
|---|---|
| `--port PORT` | The port that accepts no secret. Default: 7780 |

Exit code: 3 if it can't listen on the ports.

## `rmp help`

```text
rmp help [COMMAND]
```

Show `rmp`'s help, or one command's help.

## Internal commands

`rata __ctrl-break`, `rata-cron __launch`, `rata-cron __run`, and
`rata-cron __ctrl-break` are hidden commands that rata runs itself:
Windows's graceful stop and the job runners. They are not for users, and
they may change in any release.

<!-- nav -->
[← Part V. References](README.md) · [Contents](../README.md) · [85. service.toml →](service-toml.md)
<!-- /nav -->
