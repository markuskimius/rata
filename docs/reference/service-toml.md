# 85. service.toml

<!-- nav -->
[← 84. Commands](commands.md) · [Contents](../README.md) · [86. monitor.toml →](monitor-toml.md)
<!-- /nav -->

`$RATA/work/cfg/service.toml` lists the services of an install: the ones
rata starts and stops, and remote ones it reaches over RMP. It is
required; every command that works on services reads it.

You don't edit `work/cfg`: edit the source, `$RATA/core/cfg/service.toml`
(or another package's `cfg/service.toml`), and run `rata install`, which
renders it into `work/cfg`. Sources are TOML templates that can use REX
(`{{ ... }}`, `{% ... %}`); see [TOML templates](../rex/templates.md).
The source `rata init` writes ends with
`{% include glob("*/include/service.toml") %}`, which adds every
package's `<package>/include/service.toml`; such a file holds only
`[[service]]` tables (see [Services from other packages](../services/packages.md)).
Everything below describes the rendered file.

The guide is [Configuring services](../services/configuring.md).

## Example

<!-- toml: service -->
```toml
version = 1
host    = ["0.0.0.0", "::"]      # RMP services listen beyond this machine
secret  = "*.secret"              # and accept these secrets

[[service]]
name           = "WEB_API"
description    = "Web API Server"
start          = "${RATA}/bin/api --port 8080"
stop_timeout   = 30

[[service]]
name    = "PROXY"
start   = ["sh", "-c", "exec ${RATA}/bin/proxy --config ${RATA}/etc/proxy.conf"]
psline  = "${RATA}/bin/proxy --config ${RATA}/etc/proxy.conf"

[[service]]
name          = "RATA_MONITOR"
description   = "rata Monitor"
start         = "rata-monitor"
explicit_stop = true
port          = 7767

[[service]]                        # no start: a remote service
name   = "PROD2_MONITOR"
host   = "prod2.example.com"
port   = 7767
cert   = "prod2.crt"
secret = "monitoring.secret"
```

## Top-level keys

These go before the first `[[service]]`. Every [RMP setting](#rmp-settings)
can go here too, as the default for every service.

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `version` | integer | `1` | `1` | The format version. Only `1` is accepted |
| `host` | string or array of strings | `"localhost"` | `["0.0.0.0", "::"]` | Addresses RMP services listen on, unless a service sets its own. `localhost` means `127.0.0.1` and `::1`; other names are looked up. The loopback addresses are always included |
| `cert_names` | array of strings | `[]` | `["rata.example.com"]` | Extra names and addresses for this install's server certificate, besides the ones rata finds: `localhost`, the loopback addresses, the host name (and its first label), and the addresses of every interface except link-local ones |
| `cert_exclude` | array of strings | `[]` | `["docker*", "utun*"]` | Interfaces (glob patterns) whose addresses stay out of the server certificate |

## `[[service]]`

One table per service, in the order services start (they stop in reverse
order).

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `name` | string | required | `"WEB_API"` | The service's name: letters, digits, and `_` (it may start with `_`, not with a digit), at most 64 characters. Unique among all services. ALL CAPS by convention, and `RATA_` for rata's own; neither is enforced |
| `description` | string | none | `"Web API Server"` | A short name shown by `rata status`, on one line |
| `start` | string or array of strings | none: a remote service | `"${RATA}/bin/api --port 8080"` | The command `rata start` runs. See [Commands](#commands) |
| `psline` | string or array of strings | `start` | `"${RATA}/bin/proxy --config ${RATA}/etc/proxy.conf"` | The command line that identifies the service's running process, when it differs from `start` |
| `stop_timeout` | integer | `10` | `30` | Seconds `rata stop` waits after the graceful stop before force-killing, 1 to 3600 |
| `explicit_start` | boolean | `false` | `true` | `rata start` and `rata restart` without names skip this service |
| `explicit_stop` | boolean | `false` | `true` | `rata stop` and `rata restart` without names skip this service |
| `port` | integer or `"+N"` | none | `7770` | The port the service serves RMP on (1 to 65535; RMP's default is 7767), or `"+N"`, the node's base port plus N (see [Ports](cluster-toml.md#ports)). For a remote service, the port to connect to. Two services can't share a port |
| `host` | string or array of strings | the top-level `host` | `"prod2.example.com"` | A local service: the addresses it listens on. A remote service: the host name or address to connect to; or, for a service in a [cluster](../clusters/README.md), every node's, as `HOST` or `HOST:PORT` (`[V6]:PORT`), such as `["ny1.example.com", "ny2.example.com"]`: a client then follows the primary among them (`want` defaults to `"primary"`) |
| `node` | string | none | `"NY2"` | Remote only. The cluster node the service runs on, from `cluster.toml`: a relative `port` (`"+N"`) is resolved against that node's base port |
| `run_in` | array of strings | every state | `["primary"]` | Local only. The roles the service runs in: `"primary"`, `"secondary"`, `"tertiary"`. In a cluster, the monitor starts and stops it as the node's role changes; a node that is stopped or failed runs only `explicit_stop` services without `run_in` |
| `on_state` | string or array of strings | none | `"${RATA}/bin/role-hook"` | Local only. A command the monitor runs (without a shell) on every change of the node's state, with `RATA_NODE_STATE` and the other `RATA_NODE_*` variables set |
| `state` | string | `"none"` | `"ack"` | Local only. How the service takes part in the node's changes: `"none"`, `"notify"` (it is told), or `"ack"` (the monitor waits for it to acknowledge, or for `on_state` to exit 0) |
| `close_on_role_change` | boolean | `true` | `false` | Local only. When the node leaves PRIMARY and this service keeps running, close its clients that want the primary, so they reconnect to the new one |

Every [RMP setting](#rmp-settings) can go in a `[[service]]` too, and
overrides the top-level one.

## Local and remote services

A `[[service]]` **with** `start` is local: rata starts, stops, and
watches it. It serves RMP only if it has a `port`; `host` and the RMP
settings need a `port`.

A `[[service]]` **without** `start` is remote: a service on another
machine (or another install), reached over RMP and never started. It
needs `host` (exactly one) and `port`, and can't set `psline`,
`stop_timeout`, `explicit_start`, `explicit_stop`, `run_in`,
`on_state`, `state`, or `close_on_role_change`. Remote services
are listed by `rata status -v` and reached by `rmp test` and the RMP
libraries; they are never checked by the monitor.

Some RMP settings apply to only one kind, and setting one on the other
kind is an error: [the table below](#rmp-settings) says which.

## RMP settings

Each can go at the top of the file, as the default for every service, or
in a `[[service]]`. "Local" settings apply only to services rata runs;
"remote" ones only to remote services. Durations and sizes are
[as below](#durations-and-sizes).

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `cert` | string or `false` | TLS; clients trust the OS's authorities and this install's | `"prod2.crt"` | Remote: a `.crt` file name in `work/public`, to trust only this authority when connecting (at the top, the default for remote services only). `false`: no TLS. A local service always serves this install's own certificate, so it takes only `false` |
| `secret` | string, array of strings, or `false` | `false` | `"*.secret"` | `.secret` file names in `work/private` (globs allowed). Local: the secrets the service accepts (clients on this install prove the first); with none, it answers anyone who can reach it. Remote: the one secret to prove (it must match exactly one file) |
| `max_message` | size | `"1MB"` | `"4MB"` | The largest message, either way |
| `max_inflight` | integer | `64` | `128` | Local. Requests that may wait per connection, 1 to 1048576 |
| `handshake_timeout` | duration | `"5s"` | `"10s"` | Local. Time a client has to upgrade and answer the challenge. More than 0 |
| `connect_timeout` | duration | `"5s"` | `"2s"` | Remote. Time to connect. More than 0 |
| `request_timeout` | duration | `"10s"` | `"30s"` | Remote. Time to wait for a reply. More than 0 |
| `ping` | duration | `"30s"` | `"10s"` | WebSocket ping while the connection is idle. `"0s"` turns it off |
| `keepalive` | duration | `"30s"` | `"60s"` | TCP keepalive idle time. `"0s"` turns it off |
| `user_timeout` | duration | `"30s"` | `"10s"` | Linux `TCP_USER_TIMEOUT`. `"0s"` leaves the system's default |
| `nodelay` | boolean | `true` | `false` | `TCP_NODELAY` |
| `quickack` | boolean | `false` | `true` | Linux `TCP_QUICKACK` |
| `send_buffer` | size | the system's | `"256KB"` | Socket send buffer size |
| `recv_buffer` | size | the system's | `"256KB"` | Socket receive buffer size |
| `dscp` | integer | none | `46` | The DSCP traffic class, 0 to 63 |
| `busy_poll` | boolean | `false` | `true` | Spin instead of sleeping while waiting for the network: the lowest latency, but it keeps a CPU core busy |
| `workers` | integer | `2` | `4` | Local. Threads for slow handlers, 0 to 1024 |
| `cpu` | integer or array of integers | none | `[2, 3]` | Local; Linux. Pin the network threads to these CPUs (0 to 1023), one per thread in order |
| `realtime` | integer or `false` | `false` | `50` | Local; Linux. Run the network thread under `SCHED_FIFO` at this priority, 1 to 99. Needs `CAP_SYS_NICE` or an `rtprio` limit |
| `lock_memory` | boolean | `false` | `true` | Local; Linux. Lock the service's memory so it is never paged out. Needs `CAP_IPC_LOCK` or a `memlock` limit |
| `want` | string | in a cluster: `"primary"` for a service with a `run_in` or a remote one with several hosts, `"local"` for one without `run_in` | `"local"` | Clients. In a [cluster](../clusters/README.md), which node's copy of the service a client by name connects to: `"primary"` (the PRIMARY node's, followed across failovers), `"local"` (this node's, whatever its state), or `"any"` (this node's if it is running, else another's). Sent to the server as `Rmp-Node-Want` |
| `reconnect_timeout` | duration | `"30s"` | `"10s"` | Clients. In a cluster, for a client that wants the primary: how long its new requests wait while it reconnects to the new primary, before they fail with `no_primary`. More than 0 |

`cpu`, `realtime`, and `lock_memory` are an error when the service starts
serving on other systems. `rata install` writes every RMP service's
settings, resolved, to `work/cfg/rmp.json` (see
[Files and directories](files.md#rmpjson)).

## Commands

`start` and `psline` are a string or an array of strings:

- `${RATA}` is replaced with the install's root. No other variable is
  expanded.
- A string is split into arguments with Unix shell quoting on Linux and
  macOS, and Windows quoting on Windows (where a backslash is literal). An
  array is used exactly as written.
- No shell runs the command. For pipes, `&&`, or redirection, run one
  yourself, such as `["sh", "-c", "..."]`, and set `psline`.
- The service runs in `$RATA`, with rata's environment plus `RATA`,
  standard input closed, and its output going to a new log file,
  `$RATA/work/log/<name>_YYYYMMDD_HHMMSS.n.log`.

A process belongs to the service when its command line exactly matches
`psline` (or `start`): the same arguments, with case mattering. A program
given as a path must match that path; a bare name (`java`) matches it in
any directory. On Windows, the program's name ignores case and `.exe`.
Only the current user's processes count. See
[Commands and processes](../services/processes.md).

## Durations and sizes

A **duration** is a string: a whole number and a unit, `s`, `m`, `h`, or
`d`, such as `"30s"`, `"2m"`, `"1h"`, `"1d"`.

A **size** is a whole number of bytes, or a string with a unit: `B`,
`KB`, `MB`, or `GB`, in powers of 1024, such as `"64KB"` or `"1MB"`. The
unit ignores case. It must be more than 0.

## Errors

The file is checked as a whole when a command reads it, by `rata check`,
and by `rata install` before it changes anything. An error names the file,
line, and column. These are errors:

- a key that isn't in the tables above (so typos are caught), or a value
  of the wrong type;
- a `version` other than 1;
- a name that is invalid or used twice;
- a `description` with a line break;
- a `start` or `psline` that is empty or can't be split;
- `stop_timeout` outside 1 to 3600, or a `port` outside 1 to 65535 or
  used by another service;
- a local service with `host` or an RMP setting but no `port`;
- a remote service without `host` or `port`, with more than one `host`,
  or with a key only local services take;
- an RMP setting on the wrong kind of service, or out of range;
- `cert` set to a file on a local service: it always serves this
  install's own certificate. Remove the line, or set `cert = false` for no
  TLS.

<!-- nav -->
[← 84. Commands](commands.md) · [Contents](../README.md) · [86. monitor.toml →](monitor-toml.md)
<!-- /nav -->
