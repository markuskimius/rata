# 39. Running your service under rata

<!-- nav -->
[← 38. Testing a service](testing.md) · [Contents](../../README.md) · [40. RMP in Rust →](../languages/rust.md)
<!-- /nav -->

A service becomes part of a rata install with an entry in
`$RATA/core/cfg/service.toml`. How rata runs services in general is in
[Configuring services](../../services/configuring.md); what a `port`
means, and how clients on this host and others find the service, is in
[RMP services in a rata install](../../rmp/services.md).

```toml
[[service]]
name   = "PRICES"
start  = "${RATA}/bin/prices"       # how rata starts it
port   = 7770                       # serves RMP here; any free port
secret = "prices.secret"            # optional: clients must prove it
```

## Deploying

```text
$ rata secret $RATA/core/private/prices.secret   # only with secret =
$ rata install
$ rata start PRICES
$ rata status -v PRICES
PRICES  running  4120
    rmp        port 7770 on localhost; TLS; secret prices.secret
    status     OK     3 prices, changed 2s ago
```

1. Make the secret, if the service requires one. `rata secret` writes a
   new random secret file; `rata install` copies it into `work/private`
   (see [TLS and secrets](../../rmp/tls-and-secrets.md#secrets)).
2. Run `rata install` to render the config.
3. Start the service, and check it with `rata status -v`, which also asks
   it for its `status`.

## What the program must do

- **Take the settings by name** (`for_service("PRICES")` or the like), so
  `service.toml` decides the port, TLS, and secrets.
- **Stop cleanly.** `rata stop` sends SIGTERM (on Windows, CTRL_BREAK),
  waits `stop_timeout` (10 s), then kills. Catch the signal and stop the
  server, so clients get `shutdown` rather than a dropped connection. Each
  language does it its own way: Rust with `rata::rmp::signal`; C and C++
  with `signal()` for SIGTERM (and SIGBREAK on Windows); Python with the
  `signal` module; JavaScript with `process.once('SIGTERM')` (and
  `SIGBREAK`); Java with a shutdown hook, plus `-Xrs` on Windows, where a
  JVM otherwise ignores CTRL_BREAK. Each language's "Running under rata"
  section shows it.
- **The process must match `start`.** rata finds a service's process by its
  exact command line. If the program re-launches itself under another
  name (Python on macOS does), set `psline` to what the process shows;
  `rata check` lists near misses (see [Commands and
  processes](../../services/processes.md#how-rata-finds-a-services-process)).
- **Log to its output.** What the service prints goes to a new log file
  for each start, in `$RATA/work/log`.
- **Use a port of its own.** Ports must differ between services, and
  between installs on one machine. `rata init` gives RATA_MONITOR 7767
  and RATA_CRON 7768.

## On other hosts

Other hosts reach the service as a remote service: a `[[service]]` entry
without `start` in their own `service.toml`, naming the host, the port,
the certificate to trust, and the secret to prove. Clients there connect
to it by name, the same way. [Connecting two
hosts](../../rmp/tls-and-secrets.md#connecting-two-hosts) gives the steps,
including letting the service listen beyond its own machine.

<!-- in-code -->
**In code:** [Rust](../languages/rust.md#running-under-rata) · [C](../languages/c.md#running-under-rata) · [C++](../languages/cpp.md#running-under-rata) · [Python](../languages/python.md#running-under-rata) · [JavaScript](../languages/js.md#running-under-rata) · [Java](../languages/java.md#running-under-rata)
<!-- /in-code -->

<!-- nav -->
[← 38. Testing a service](testing.md) · [Contents](../../README.md) · [40. RMP in Rust →](../languages/rust.md)
<!-- /nav -->
