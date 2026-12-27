# 4. A rata install

<!-- nav -->
[← 3. A tour of rata](tour.md) · [Contents](../README.md) · [5. Conventions →](conventions.md)
<!-- /nav -->

Everything rata manages for a set of services is in one directory, the
**install**. This chapter describes what is in it, which parts you edit,
and how your edits reach rata.

## `$RATA`

The `RATA` environment variable names the install's root directory. It
must be an absolute path to an existing directory. Every rata command
reads it, and every service rata starts inherits it and runs in it. A
machine can have several installs, each with its own `RATA`; a shell
works with one at a time.

In config files, `${RATA}` stands for the same directory, so a command
such as `${RATA}/bin/api` works wherever the install is.

## Sources and rendered config

rata reads its config from `$RATA/work/cfg`, but you don't edit those
files. You edit the **sources**:

- `$RATA/core/cfg/*.toml`, written by `rata init`, and
- `cfg/*.toml` in any other directory directly under `$RATA`, such as an
  add-on package's `$RATA/foo/cfg/`.

`rata install` **renders** every source into `$RATA/work/cfg`, under the
same file name: `core/cfg/service.toml` becomes `work/cfg/service.toml`.

| File | What it configures | Covered in |
|---|---|---|
| `service.toml` | The services, and their RMP settings | [Services](../services/README.md) |
| `monitor.toml` | The monitor: sampling, health checks, notifications (optional) | [Monitoring and alerts](../monitoring/README.md) |
| `cron.toml` | Scheduled jobs (optional) | [Scheduled jobs](../jobs/README.md) |
| `archive.toml` | Rules for `rata archive` (optional) | [Archiving](../archive/README.md) |

A source can be plain TOML, which is copied as it is, or a template that
uses REX, the rata expression language. `{{ ... }}` writes a value, and
`{% ... %}` holds REX code and the statements `if`, `for`, and
`include`:

<!-- toml: fragment -->
```toml
{%
  const base    = 8080;
  const workers = ["W1", "W2", "W3"];
%}
{% for [i, name] in enumerate(workers) %}
[[service]]
name  = "{{ name }}"
start = "${RATA}/bin/worker --id {{ lower(name) }} --port {{ base + i }}"
{% end %}
```

[TOML templates](../rex/templates.md) covers templates, and
[Part II](../rex/README.md) the language.

## `rata install`

```console
$ rata install
Installed 4 files:
  core/cfg/archive.toml  ->  work/cfg/archive.toml
  core/cfg/cron.toml     ->  work/cfg/cron.toml
  core/cfg/monitor.toml  ->  work/cfg/monitor.toml
  core/cfg/service.toml  ->  work/cfg/service.toml
```

- **Everything is checked first.** Every source is rendered and checked,
  with the same checks as `rata check`. If any fails, nothing changes,
  and the error names the source file and line, even for a line that
  came from an included file:

  ```console
  $ rata install
  error: work/cfg/service.toml: TOML parse error at line 68, column 1
     |
  68 | strat = 1
     | ^^^^^
  unknown field `strat`, expected one of `name`, `description`, `start`, ...
     = source: foo/include/service.toml:4
     = included from core/cfg/service.toml:63

  error: 1 of 4 files failed; work/cfg is unchanged
  ```

- **Then all of it changes at once.** The new files replace the old
  ones, a file whose source is gone is removed, and `work/cfg` is made
  read-only, so it is not edited by mistake.
- **Two sources with the same file name are an error**, such as
  `core/cfg/cron.toml` and `foo/cfg/cron.toml`: rename one of them.
- **Running services are not restarted.** `rata start`, `rata stop`, and
  the other commands use the new config straight away, and the monitor
  picks up the list of services at its next sample. But the monitor reads
  `monitor.toml`, and the scheduler `cron.toml`, only when they start, so
  after changing those run `rata restart RATA_MONITOR` or `rata restart
  RATA_CRON`. A change to a service's own entry, such as its `start`
  command, takes effect when that service is next started.

`rata install --check` renders and checks without changing anything, and
`rata install --print service.toml` prints one rendered file. Every
rendered file ends with a `#@ generated from` line, and `#@` lines in it
name the source line of what follows, so you can find where a rendered
line came from:

```console
$ rata install --print cron.toml
...
#@ begin foo/include/cron.toml, included from core/cfg/cron.toml:54 [foo/include/cron.toml:1]
[[job]]
name     = "FOO_CLEANUP"
schedule = "0 * * * *"
command  = "${RATA}/foo/bin/cleanup"
#@ end foo/include/cron.toml                         [core/cfg/cron.toml:55]
#@ generated from core/cfg/cron.toml by rata install 0.11.0 at 2026-11-26 14:30:00.000000000 -0500 
```

`rata install` refuses to replace a file in `work/cfg` that it did not
write (one without the `#@ generated from` line), which is how installs
from before rata 0.7 kept their config. `rata install --adopt` moves such
files into `core/cfg`, as sources, and installs them from there (see
[Upgrading](../upgrading.md#upgrading-to-rata-07)).

`rata install` also does the RMP bookkeeping: it creates the install's
certificate authority the first time, issues and renews the server
certificate its services use, merges the packages' `private/` and
`public/` folders into `work/private` and `work/public`, and writes
`work/cfg/rmp.json`, each RMP service's settings resolved, for programs
that read them without a rata library. It holds no secret. Running RMP services
pick up new secrets and certificates at their next connection, without a
restart. [TLS and secrets](../rmp/tls-and-secrets.md) explains
these.

## `rata init`

`rata init` sets up a new install in a directory that does not exist yet
or is empty (hidden files, whose names start with `.`, don't count). It
creates the directory layout and the sources in `core/cfg`, then runs
`rata install`. Without an argument it uses `$RATA`; `rata init DIR`
uses `DIR`, which must be absolute.

The sources it writes come from the templates in rata's repository:
[`init.service.toml`](../init.service.toml),
[`monitor.example.toml`](../monitor.example.toml),
[`init.archive.toml`](../init.archive.toml), and
[`init.cron.toml`](../init.cron.toml). They are commented, so read
them: each says what it does and how to change it.

## Packages

A **package** is a directory directly under `$RATA`, such as `core` or
`foo`. `core` is rata's own; the others are add-ons: a set of programs
with their config, copied into the install as one directory. A package
may have:

| Folder | Holds |
|---|---|
| `<package>/cfg/` | Config sources, rendered into `work/cfg` like core's |
| `<package>/include/` | `service.toml` and `cron.toml` entries, added to core's (see [Services from other packages](../services/packages.md)) |
| `<package>/private/` | RMP secrets (`*.secret`); must be readable by its owner only |
| `<package>/public/` | Certificates of other hosts' authorities to trust (`*.crt`) |

Nothing reads a package's folders while services run: `rata install`
copies what is needed into `work/`. So run `rata install` after adding,
changing, or removing a package. A `private/` folder and its files must
be owner-only, or `rata install` refuses them and says how to fix it:
mode 700 and 600 on Unix; on Windows, no access for anyone but the owner,
SYSTEM, and Administrators.

## Directory layout

```text
$RATA/
├── core/cfg/              config sources (edit these, then run rata install)
├── <package>/cfg/         config sources of add-on packages
├── <package>/include/     cron.toml and service.toml entries of add-on packages
├── <package>/private/     RMP secrets (*.secret; owner-only)
├── <package>/public/      CA certificates of hosts to trust (*.crt)
└── work/
    ├── cfg/               config rendered by rata install (read-only)
    ├── cfg/service.toml   service configuration
    ├── cfg/monitor.toml   monitor configuration (optional)
    ├── cfg/archive.toml   rules for rata archive (optional)
    ├── cfg/cron.toml      jobs for rata-cron (optional)
    ├── cfg/rmp.json       RMP settings, resolved, for programs of your own
    ├── cron/              job runs (run_YYYYMMDD.csv) and state/ (each job's latest run)
    ├── log/               one log file per start
    ├── log/cron/          one log file per job run
    ├── monitor/           stats recorded by rata-monitor
    ├── private/           secrets and this install's keys (built by rata install; owner-only)
    ├── public/            this install's ca.crt and the trusted certificates (built by rata install)
    └── run/               lock files; cron/ for jobs; on Windows, bin/ with program copies
```

`rata init` creates all of it (`work/cfg`, `work/private`, and
`work/public` through `rata install`). If some of it goes missing, rata
creates `log/` and `run/` again when it needs them, the monitor creates
`monitor/`, and rata-cron creates the rest. Where your own programs live,
such as `$RATA/bin` in this book's examples, is up to you.

[Files and directories](../reference/files.md) lists every file rata
writes, with its format.

<!-- nav -->
[← 3. A tour of rata](tour.md) · [Contents](../README.md) · [5. Conventions →](conventions.md)
<!-- /nav -->
