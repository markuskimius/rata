# Appendix A. Upgrading

<!-- nav -->
[← 72. RMP errors a client sees](reference/rmp-errors.md) · [Contents](README.md) · [Appendix B. Design: health checks, system status, and alerts →](design/alerts.md)
<!-- /nav -->

To upgrade rata, install the new version the way you installed the old
one (see [Installing rata](intro/installing.md)), such as `brew upgrade
rata` or `cargo install rata`. An install keeps working: `rata init` is
only for new installs. Then:

1. Do the steps below for every version you skipped, **oldest first**.
2. Restart rata's own services, so they run the new version:

   ```sh
   rata restart RATA_MONITOR RATA_CRON
   ```

   Your own services don't need a restart. Restarting RATA_CRON never
   stops a job that is running.

The steps are listed newest first. Since rata 0.7 you edit the config
sources in `$RATA/core/cfg` and then run `rata install` (see [A rata
install](intro/install-layout.md)); the steps for older versions are
written that way too, so on an install older than 0.7, do the
[0.7 step](#upgrading-to-rata-07) first. Every change is also in the
[CHANGELOG](../CHANGELOG.md).

## Upgrading C and C++ programs to rata-dev

The C and C++ library `librata_rmp` (up to 0.0.6) is now `librata`, part
of rata-dev, and offers all of rata, not only RMP ([Getting started with
C](develop/c/getting-started.md)). A program that used it needs these
changes, and nothing else; RMP's functions keep their names:

| Before | Now |
|---|---|
| `#include "rata_rmp.h"`, `"rata_rmp.hpp"` | `#include "rata.h"`, `"rata.hpp"` |
| `-lrata_rmp`; pkg-config `rata_rmp`, `rata_rmp_static` | `-lrata`; pkg-config `rata`, `rata_static` |
| CMake `find_package(rata_rmp)`, `rata_rmp::rata_rmp`, `rata_rmp::static`, `rata_rmp::cpp` | `find_package(rata)`, `rata::rata`, `rata::static`, `rata::cpp` |
| `librata_rmp.so.1`, `librata_rmp.1.dylib`, `rata_rmp.dll` | `librata.so.1`, `librata.1.dylib`, `rata.dll` |
| `rmp_version()`, `rmp_abi_version()` | `rata_version()`, `rata_abi_version()` |
| `RATA_RMP_VERSION_*`, `RMP_ABI_VERSION` | `RATA_VERSION_*`, `RATA_ABI_VERSION` |
| C++ `rata::rmp::version()` | `rata::version()` |
| Homebrew `librata-rmp`; archives `librata_rmp-X.Y.Z-TARGET` | `rata-dev`; `rata-dev-X.Y.Z-TARGET` |

`rmp_error` is now another name for `rata_error`, which has the same
`code` and `message` fields (longer), plus `source`, `line`, and
`column`; in C++, `rata::rmp::Error` is `rata::Error`. Rebuild the
program: the new library has another name, so a program built against
the old one keeps using the old one until it is rebuilt.

## Upgrading to rata 0.10

RATA_CRON serves its status over RMP, as RATA_MONITOR does:
`rmp test RATA_CRON status` returns the same document as `rata job
--json`. `rata init` gives it `port = 7768`; for an existing install, add
that line to RATA_CRON in `core/cfg/service.toml`, run `rata install`,
and restart it:

```toml
[[service]]
name          = "RATA_CRON"
description   = "rata Scheduler"
start         = "rata-cron"
explicit_stop = true
port          = 7768
```

Two installs on one machine need different ports.

The monitor now asks every local service with a port for its `status`
(the built-in check `service.status`; see [Health
checks](monitoring/health-checks.md)). A service of yours that has a
port but doesn't serve RMP is reported as an error; give it no port, or
let it answer.

## Upgrading to rata 0.9

RMP arrived. To have the monitor serve its status over RMP (`rmp test
RATA_MONITOR status`, the same document as `rata mon --json`), add
`port = 7767` to RATA_MONITOR in `core/cfg/service.toml`, run `rata
install`, and restart the monitor. A port already in use stops the
monitor, so `rata start` reports it; choose another.

`rata install` now also creates the install's certificate authority and
server certificate, in `work/private` and `work/public`; run it once
after upgrading.

- A `[[service]]` without `start` is no longer an error: it is a remote
  service, and needs `host` and `port`.
- Building from source (`cargo install rata`) now needs a C compiler, and
  on some platforms CMake, for the TLS library, aws-lc.

## Upgrading to rata 0.8

To take jobs and services from other packages (see [Services from other
packages](services/packages.md)) in an install set up before rata 0.8,
add the include lines to the end of your sources, then run `rata
install`:

<!-- toml: fragment -->
```toml
# at the end of $RATA/core/cfg/cron.toml
{% include glob("*/include/cron.toml") %}

# at the end of $RATA/core/cfg/service.toml
{% include glob("*/include/service.toml") %}
```

Two changes in REX may affect templates you wrote:

- A name `include` is now an error: it is a keyword.
- A template statement's header ends at the end of its line unless the
  line break is inside brackets, so a condition wrapped onto a second
  line now needs parentheses around it.

For Rust programs: the glob module moved from `rata::archive::glob` to
`rata::glob` (the old path still works).

## Upgrading to rata 0.7

Installs set up by rata 0.6 and earlier have hand-edited files in
`work/cfg`. `rata install` refuses to replace them; run `rata install
--adopt` once to move them into `core/cfg` and install them from there.
From then on, edit `core/cfg` and run `rata install`; `work/cfg` is
read-only.

`rata archive` now refuses rules on any `*/cfg` directory.

## Upgrading to rata 0.6

To add scheduled jobs to an existing install, add RATA_CRON to
`core/cfg/service.toml`, create `core/cfg/cron.toml` (copy
[`init.cron.toml`](init.cron.toml), which runs `rata archive` nightly as
the ARCHIVE job), run `rata install`, and then `rata start RATA_CRON`:

```toml
[[service]]
name          = "RATA_CRON"
description   = "rata Scheduler"
start         = "rata-cron"
explicit_stop = true
```

Add these rules to `core/cfg/archive.toml` so job logs and run files are
archived too:

```toml
[[rule]]
path           = "work/log/cron"
match          = ["*.log"]
compress_after = "3d"
delete_after   = "90d"

[[rule]]
path           = "work/cron"
match          = ["*.csv"]
compress_after = "3d"
delete_after   = "90d"
```

If you ran `rata archive` from the system's cron, you can move it to an
ARCHIVE job instead. See also [How jobs
run](jobs/how-jobs-run.md#older-installs-and-upgrades).

## Upgrading to rata 0.5

**The exit codes changed**: they now follow the Nagios plugin convention
(see [Exit codes](reference/exit-codes.md)). Check scripts that test for
specific codes:

| | 0.4 | 0.5 |
|---|---|---|
| `start`, `stop`, `restart`, or `archive` failed | 1 | 3 |
| config, environment, or usage error; `archive` already running | 2 | 3 |
| `status`: a service is not running | 3 | 2 |
| `mon`: out-of-date data, or a service is not running | 3 | 2 |
| `mon`: a check is at warn | - | 1 |

Scripts that only test for zero keep working. After upgrading, run
`rata restart RATA_MONITOR` so the monitor starts writing check results;
until then, `rata mon` judges only whether services are running.

## Upgrading to rata 0.4

To add archiving to an existing install, copy
[`init.archive.toml`](init.archive.toml) to `core/cfg/archive.toml` and
run `rata install`. It compresses logs and monitor files after 3 days
and deletes them after 90 (see [Archive rules](archive/rules.md)).

## Upgrading to rata 0.3

Network stats gained dropped-packet columns. A `net_YYYYMMDD.csv` written
by an older monitor on the same day continues in `net_YYYYMMDD.1.csv`
(see [The CSV files](monitoring/csv-files.md)). For Rust programs,
`monitor::sample::NetRow` has two new fields, `rx_dropped` and
`tx_dropped`.

## Upgrading an install from rata 0.1

rata 0.1 had no monitor, and `rata init` only sets up new, empty
directories. To add the monitor to an existing install, add the
`RATA_MONITOR` service at the top of `core/cfg/service.toml`, run `rata
install`, then run `rata start RATA_MONITOR`:

```toml
[[service]]
name          = "RATA_MONITOR"
description   = "rata Monitor"
start         = "rata-monitor"
explicit_stop = true
```

`monitor.toml` is optional; copy
[`monitor.example.toml`](monitor.example.toml) to `core/cfg/monitor.toml`
and run `rata install` to change the defaults (see [Configuring the
monitor](monitoring/configuring.md#older-installs-and-upgrades)).

## Upgrading on Windows

Windows does not let a running program's file be replaced. So that a
running monitor never blocks an upgrade, when a service's `start` program
is a bare name (no directory) of a program installed next to `rata.exe`,
such as `rata-monitor`, `rata start` copies it to `$RATA\work\run\bin` and
runs the copy. After an upgrade, `rata restart RATA_MONITOR` runs the new
version. Job runners run from a copy with the version in its name
(`rata-cron-0.6.0.exe`), so a long job never blocks upgrading rata-cron;
but a job that runs `rata` itself (such as `rata archive`) keeps `rata.exe`
in use while it runs. Linux and macOS need nothing like this.

<!-- nav -->
[← 72. RMP errors a client sees](reference/rmp-errors.md) · [Contents](README.md) · [Appendix B. Design: health checks, system status, and alerts →](design/alerts.md)
<!-- /nav -->
