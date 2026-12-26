# 35. Running under rata

<!-- nav -->
[← 34. Testing](testing.md) · [Contents](../../README.md) · [Part VIII. RMP in your language →](../../rmp/languages/README.md)
<!-- /nav -->

A service becomes part of a rata install with an entry in
`$RATA/core/cfg/service.toml`:

```toml
[[service]]
name   = "PRICES"
start  = "${RATA}/bin/prices"       # how rata starts it
port   = 7770                       # serves RMP here; any free port
secret = "prices.secret"            # optional: clients must prove it
```

Then:

```text
$ rata secret $RATA/core/private/prices.secret   # only with secret =
$ rata install
$ rata start PRICES
$ rata status -v PRICES
PRICES  running  4120
    rmp        port 7770 on localhost; TLS; secret prices.secret
    status     OK     3 prices, changed 2s ago
```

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
  `rata check` lists near misses.
- **Output** goes to a new log file for each start, in `$RATA/work/log`.
- **Ports** must differ between services, and between installs on one
  machine. `rata init` gives RATA_MONITOR 7767 and RATA_CRON 7768.

Other hosts reach the service as a *remote service*: a `[[service]]`
entry without `start`, in their own `service.toml`, naming the host, the
port, the certificate to trust, and the secret to prove. Clients there
connect to it by name, the same way.

<!-- in-code -->
**In code:** [Rust](../../rmp/languages/rust.md#running-under-rata) · [C](../../rmp/languages/c.md#running-under-rata) · [C++](../../rmp/languages/cpp.md#running-under-rata) · [Python](../../rmp/languages/python.md#running-under-rata) · [JavaScript](../../rmp/languages/js.md#running-under-rata) · [Java](../../rmp/languages/java.md#running-under-rata)
<!-- /in-code -->

<!-- nav -->
[← 34. Testing](testing.md) · [Contents](../../README.md) · [Part VIII. RMP in your language →](../../rmp/languages/README.md)
<!-- /nav -->
