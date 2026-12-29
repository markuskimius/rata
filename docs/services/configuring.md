# 6. Configuring services

<!-- nav -->
[← Services](README.md) · [Contents](../README.md) · [7. Commands and processes →](processes.md)
<!-- /nav -->

Services are listed in `$RATA/core/cfg/service.toml`, which `rata
install` renders into `$RATA/work/cfg/service.toml` (see [A rata
install](../intro/install-layout.md)). Edit the source, run `rata
install`, then `rata check`.

## A service

Each `[[service]]` table is one service. Two fields are required, `name`
and `start`:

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

- **`name`** identifies the service on the command line and everywhere
  rata reports it. It is made of letters, digits, and `_`, doesn't start
  with a digit, is at most 64 characters long, and is unique in the file.
  By convention it is ALL CAPS (see [Conventions](../intro/conventions.md#names)).
- **`description`** is a short name for people, shown by `rata status`.
  It must fit on one line; `rata check` warns when it is longer than 60
  characters.
- **`start`** is the command `rata start` runs: a string, or an array of
  arguments. `${RATA}` in it stands for the install's directory. [Commands
  and processes](processes.md) says how it is split and run.
- **`psline`** is the command line that identifies the running process,
  when it differs from `start`. rata finds a service's process by its
  command line, so most services don't need one; [Commands and
  processes](processes.md#how-rata-finds-a-services-process) says when
  you do.
- **`stop_timeout`** is how many seconds `rata stop` waits for the
  service to exit before it forces it to: 10 unless set, at most 3600.
- **`explicit_start`** and **`explicit_stop`** make `rata start` and
  `rata stop` without names skip the service (see
  [Starting and stopping](starting-and-stopping.md#explicit_start-and-explicit_stop)).

The order of the tables matters: `rata start` starts services in this
order, and `rata stop` stops them in the reverse order. Put a service
before the ones that need it.

## Two ways to write a command

A string is split into arguments the way a shell would (on Windows, the
way Windows programs split their command line):

```toml
start = '${RATA}/bin/api --port 8080 --name "Web API"'
```

An array is used exactly as written, one argument per element, which
avoids any doubt about quoting:

```toml
start = ["java", "-jar", "${RATA}/lib/worker.jar"]
```

No shell is involved either way. For pipes, `&&`, or redirection, run a
shell yourself, and set `psline` to the command the shell runs:

```toml
start  = ["sh", "-c", "exec ${RATA}/bin/proxy --config ${RATA}/etc/proxy.conf"]
psline = "${RATA}/bin/proxy --config ${RATA}/etc/proxy.conf"
```

## A full example

```toml
version = 1

[[service]]
name        = "WEB_API"
description = "Web API Server"
start       = "${RATA}/bin/api --port 8080"

[[service]]
name         = "WORKER"
description  = "Background Job Worker"
start        = ["java", "-jar", "${RATA}/lib/worker.jar"]
stop_timeout = 30                  # it finishes its current job first

[[service]]
name        = "PROXY"
description = "Reverse Proxy"
start       = ["sh", "-c", "exec ${RATA}/bin/proxy --config ${RATA}/etc/proxy.conf"]
psline      = "${RATA}/bin/proxy --config ${RATA}/etc/proxy.conf"

[[service]]
name           = "REPORTS"
description    = "Report Builder"
start          = "${RATA}/bin/reports"
explicit_start = true              # only when asked: rata start REPORTS
```

[`docs/service.example.toml`](../service.example.toml) is a commented
example of every field.

## The services rata brings

`rata init` puts two services of rata's own at the top of
`service.toml`:

```toml
[[service]]
name          = "RATA_MONITOR"
description   = "rata Monitor"
start         = "rata-monitor"
explicit_stop = true
port          = "+67"

[[service]]
name          = "RATA_CRON"
description   = "rata Scheduler"
start         = "rata-cron"
explicit_stop = true
port          = "+68"
```

`"+67"` is the install's base port plus 67: 7767 with the default base
port, 7700. A port can be a plain number too; the relative form lets two
installs on one machine differ by one line, `base_port` in
[`cluster.toml`](../reference/cluster-toml.md#ports).

They are ordinary services: rata starts, stops, and finds them the same
way as yours. `explicit_stop` keeps a bare `rata stop` from stopping
them, so the monitor records your services stopping and starting, and
the scheduler goes on running jobs. [Monitoring and
alerts](../monitoring/README.md) covers the monitor, and [Scheduled
jobs](../jobs/README.md) the scheduler.

## Services that serve RMP

A service with a `port` serves RMP, the rata messaging protocol, on that
port, and a `[[service]]` without `start` is a **remote service**: one on
another host, reached over RMP and never started by rata. Such a table
needs `host` and `port`:

```toml
[[service]]
name  = "PRICE_FEED"
start = "${RATA}/bin/feed"
port  = 7770                  # serves RMP here

[[service]]                   # no start: a remote service
name   = "PROD2_MONITOR"
host   = "prod2.example.com"
port   = 7767
```

Each port may be used by one service only, and two installs on one
machine need different ports. RMP settings such as `host`, `cert`, and
`secret` can go in a service, or, as defaults for every service, at the
top of the file, before the first `[[service]]`. A setting that doesn't
apply to an entry is an error.

rata's commands never start, stop, or watch a remote service; naming one
in `rata start` is an error. `rata status -v` lists them (see
[Starting and stopping](starting-and-stopping.md#rmp-status)).
[RMP services in a rata install](../rmp/services.md) and [TLS and
secrets](../rmp/tls-and-secrets.md) explain these settings, and
[service.toml](../reference/service-toml.md) lists them all.

## When the file is wrong

Unknown fields are errors, so a typo is caught rather than ignored, and
every error gives the line and column. `rata install` reports it against
the source file, and changes nothing:

```console
$ rata install
error: work/cfg/service.toml: TOML parse error at line 14, column 1
   |
14 | strat = "${RATA}/bin/api"
   | ^^^^^
unknown field `strat`, expected one of `name`, `description`, `start`, ...
  = source: core/cfg/service.toml:14

error: 1 of 4 files failed; work/cfg is unchanged
```

`rata check` validates the installed config and shows what each service
would run and what it matches now; see [Commands and
processes](processes.md#checking-with-rata-check).

<!-- nav -->
[← Services](README.md) · [Contents](../README.md) · [7. Commands and processes →](processes.md)
<!-- /nav -->
