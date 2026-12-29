# 34. RMP services in a rata install

<!-- nav -->
[← 33. What RMP is](what-is-rmp.md) · [Contents](../README.md) · [35. The status topic →](status.md)
<!-- /nav -->

In a rata install, `service.toml` says which services speak RMP and how
to reach them. Every program on the install, rata's commands, the
monitor, `rmp test`, and the RMP libraries, takes its RMP settings from
there, so they live in one place.

## Local and remote services

A service with a `port` serves RMP on that port. A `[[service]]` without
`start` is a **remote service**: a service on another host (or in
another install), reached over RMP and never started by rata. It needs
`host` and `port`:

<!-- toml: service -->
```toml
[[service]]
name   = "PRICES"
start  = "${RATA}/bin/prices"
port   = 7770                     # serves RMP here
secret = "prices.secret"          # clients must prove this secret

[[service]]                       # no start: a remote service
name   = "PROD2_MONITOR"
host   = "prod2.example.com"
port   = 7767
```

rata's commands never start, stop, or watch a remote service; naming one
in `rata start` is an error, and the monitor never checks it. It is there
so clients on this host can reach it by name, the same way as a local
service.

## Settings in one place

A program that wants PRICES asks for it by name. The library looks
`PRICES` up in the install's rendered `work/cfg/service.toml`, and finds
the host and port, which certificate authorities to trust, and which
secret file to prove. The Rust library reads `service.toml` itself, and
so does rata-dev for C, C++, Python, JavaScript, and Java, which is built
on it. For programs that use no rata library, `rata install` also writes
`work/cfg/rmp.json`, with every RMP service's settings resolved (see
[Files and directories](../reference/files.md#rmpjson)). `rmp.json` names
secret files but holds no secret.

So when a service moves to another port or host, or starts requiring a
secret, you change `service.toml` and run `rata install`; the programs
that use it need no change.

RMP settings such as `host`, `cert`, and `secret` can go in a service, or,
as defaults for every service, at the top of the file, before the first
`[[service]]`. Some apply only to local services and some only to remote
ones; a setting that doesn't apply to an entry is an error. A local
service takes `cert = false` (no TLS) but not a certificate file: it
always serves this install's own certificate.

## Ports and addresses

- **Each port is used by one service.** Two services can't share a port,
  and two installs on one machine need different ports. `rata init` gives
  RATA_MONITOR 7767, RMP's default port, and RATA_CRON 7768; pick others,
  such as 7770 and up, for your own services.
- **A taken port stops rata's own services.** If the monitor's or the
  scheduler's port is in use, it stops, and its log says why.
- **By default, services listen on this machine only**: `host` defaults
  to `localhost`, which means both `127.0.0.1` and `::1`. To let other
  hosts connect, set `host`, for example `host = ["0.0.0.0", "::"]` for
  every address. The loopback addresses are always included.

## Seeing them with `rata status -v`

`rata status -v` shows where each local service serves RMP, its TLS and
secrets, and the status it reports. Without names, it lists the remote
services after the local ones:

```text
NAME          STATE    PID    DESCRIPTION
RATA_MONITOR  running  4120   rata Monitor
    rmp        port 7767 on localhost; TLS; no secret
    status     OK     2 checks ok
PRICES        running  4121   Price table
    rmp        port 7770 on localhost; TLS; secret prices.secret
    status     OK     3 prices, changed 4s ago

REMOTE         ADDRESS                 DESCRIPTION
PROD2_MONITOR  prod2.example.com:7767  The monitor on prod2
    rmp        TLS, trusting prod2.crt; secret monitoring.secret
    status     OK     14 checks ok
```

The `status` lines are each service's answer to the `status` topic,
explained in [The status topic](status.md). More on `rata status` is in
[Starting and stopping](../services/starting-and-stopping.md#rmp-status).

## Going further

- To reach a service on another host, with the certificate to trust and a
  secret to prove, follow [Connecting two
  hosts](tls-and-secrets.md#connecting-two-hosts).
- To try a service by hand, use [`rmp test`](rmp-test.md).
- Every RMP setting, with its default, is in
  [`service.toml`](../reference/service-toml.md#rmp-settings): timeouts,
  message limits, TCP options, worker threads, and, on Linux, pinning to
  CPUs and real-time scheduling for the lowest latency.
- To run a service of your own under rata, see [Running your service
  under rata](../develop/rmp/running-under-rata.md).

<!-- nav -->
[← 33. What RMP is](what-is-rmp.md) · [Contents](../README.md) · [35. The status topic →](status.md)
<!-- /nav -->
