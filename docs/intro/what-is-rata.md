# 1. What rata is

<!-- nav -->
[← Getting started](README.md) · [Contents](../README.md) · [2. Installing rata →](installing.md)
<!-- /nav -->

rata starts, stops, and monitors long-running services. It is a
command-line tool, `rata`, that manages the services listed in a TOML
config file, and a Rust library for programs that work with rata
installs.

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
```

Everything rata manages lives in one directory, the **install**, named by
the `RATA` environment variable. The install holds the config, the logs,
and the data rata records. Several installs can share a machine.

## Services

A **service** is a program that should keep running: a web server, a
queue worker, a price feed. You list your services in `service.toml`,
each with a name and the command that starts it, and rata does the rest:

- `rata start` starts the services that are not running, each with its own
  log file, and says which ones failed.
- `rata stop` asks them to stop, waits, and forces them if it must.
- `rata status` says which are running.

rata keeps no record of the processes it started. It finds a service's
process by its command line, every time, so a service started by hand is
found too, and nothing goes stale when a machine restarts.
[Services](../services/README.md) covers services.

## The monitor

The **monitor**, `rata-monitor`, runs as a service of its own,
`RATA_MONITOR`. Every 30 seconds it records the host's CPU, memory,
disks, and network, and each service's state, CPU, and memory, as CSV
files you can open in a spreadsheet. It checks the numbers against
thresholds you set, gives each check a level (`ok`, `warn`, or `error`),
and runs a command, to send an email for example, when a level changes.
`rata mon` shows the result:

```console
$ rata mon WEB_API WORKER
mbp.local  PRIMARY     since 09:30:02  this node · no cluster

System: WARN   (0 errors, 1 warning; showing 2 of 4 services)

Sampled 2026-11-26 14:30:00.000000000 -0500   12s ago, every 30s

SERVICE  STATE     PID  PROCS   CPU      RSS  UPTIME
WEB_API  running  4121      3  3.1%   82 MiB  2h 01m
WORKER   running  3010      1  0.4%  310 MiB  6d 03:10
```

`rata mon` exits with the Nagios plugin codes, so it also works as a
Nagios or Icinga check. [Monitoring and
alerts](../monitoring/README.md) covers the monitor.

## Scheduled jobs

The **scheduler**, `rata-cron`, runs as the service `RATA_CRON`. It runs
the **jobs** in `cron.toml` on cron schedules (and when it starts or
stops), gives each run its own log file, and records its exit code and how
long it took. The monitor reports runs that failed, ran too long, or were
skipped because the last run was still going. `rata job` lists the jobs
and runs them by hand. [Scheduled jobs](../jobs/README.md) covers jobs.

## Archiving

Logs and stats grow every day. `rata archive` compresses, moves, or
deletes old files, following rules in `archive.toml`. A new install
compresses logs and stats after 3 days and deletes them after 90, and
runs `rata archive` every night as a job. [Archiving](../archive/README.md)
covers archiving.

## REX: config files are templates

The config files you edit are **sources**: `rata install` renders them
into the files rata reads, and checks them before anything changes. A
source can be plain TOML, or a template that uses **REX**, the rata
expression language, to compute values and repeat entries:

<!-- toml: fragment -->
```toml
{% for [i, name] in enumerate(["W1", "W2", "W3"]) %}
[[service]]
name  = "{{ name }}"
start = "${RATA}/bin/worker --port {{ 8080 + i }}"
{% end %}
```

Templates also let other packages add their own services and jobs to an
install. [Part II](../rex/README.md) covers REX.

## RMP: services answer requests

**RMP**, the rata messaging protocol, lets programs ask each other for
things: a client sends a JSON request on a topic, and a service sends back
a reply, over WebSocket, with TLS by default. A service with a `port` in
`service.toml` serves RMP. rata's own services answer this way, so
`rmp test RATA_MONITOR status` returns what `rata mon --json` shows, and
the monitor asks each of your services for its own `status`. There are
RMP libraries for Rust, C, C++, Python, JavaScript, and Java.
[Part III](../rmp/README.md) covers RMP, and
[Part IV](../develop/README.md) programming with it.

## Who rata is for

rata is for people who run their own services on their own machines,
without a container platform or a system-wide service manager in between:

- **Developers and teams** with a handful of programs per host, who want
  one command to start them all and one to see what's wrong.
- **Operations** that want each service's output kept, its health
  checked, alerts sent, and old files cleaned up, with plain files they
  can read and copy.
- **Programmers** whose services should answer status requests, or talk
  to each other, in any of RMP's languages.

rata runs as an ordinary user. It needs no root or Administrator rights,
and it only sees and stops processes owned by the user who runs it.

## Platforms

rata runs on Linux, macOS, and Windows, on x86_64 and ARM64, with the
same config files on each. Where a platform behaves differently, such as
how a service is told to stop, the book says so.

<!-- nav -->
[← Getting started](README.md) · [Contents](../README.md) · [2. Installing rata →](installing.md)
<!-- /nav -->
