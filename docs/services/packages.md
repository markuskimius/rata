# 9. Services from other packages

<!-- nav -->
[← 8. Starting and stopping](starting-and-stopping.md) · [Contents](../README.md) · [Part III. Monitoring and alerts →](../monitoring/README.md)
<!-- /nav -->

A **package** is a directory directly under `$RATA`: `core` is rata's
own, and any other is an add-on, such as a set of programs copied into
the install as `$RATA/foo`. An add-on package can bring its own services
and cron jobs, its own config files, and RMP secrets and certificates,
without anyone editing core's files.

## Services and jobs

A package puts its services in `$RATA/<package>/include/service.toml`
and its jobs in `$RATA/<package>/include/cron.toml`. `rata install` adds
them to `work/cfg/service.toml` and `work/cfg/cron.toml`:

```toml
# $RATA/foo/include/service.toml
[[service]]
name  = "FOO_SERVER"
start = "${RATA}/{{ rata.package }}/bin/server"
```

```toml
# $RATA/foo/include/cron.toml
[[job]]
name     = "FOO_CLEANUP"
schedule = "0 * * * *"
command  = "${RATA}/{{ rata.package }}/bin/cleanup"
```

```console
$ rata install
Installed 4 files:
  core/cfg/archive.toml  ->  work/cfg/archive.toml
  core/cfg/cron.toml     ->  work/cfg/cron.toml
    + foo/include/cron.toml
  core/cfg/monitor.toml  ->  work/cfg/monitor.toml
  core/cfg/service.toml  ->  work/cfg/service.toml
    + foo/include/service.toml
```

`rata install` lists the files each source included. Run it after adding
or removing a package; until then, rata knows nothing of the change.

- A package's file holds only `[[service]]` or `[[job]]` tables, with no
  `version` line.
- It may use REX. There, `rata.package` is the package's directory name
  (`foo`), and `rata.file` the included file's path, so the same file
  works whatever the package's directory is called.
- An error in it names its own file and line, and the source that
  included it:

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

Service and job names must still be unique across the install, so a
package should prefix its names, as `FOO_` here.

## How it works

This works because the sources `rata init` writes end with an
`include`:

<!-- toml: fragment -->
```toml
# at the end of $RATA/core/cfg/service.toml
{% include glob("*/include/service.toml") %}

# at the end of $RATA/core/cfg/cron.toml
{% include glob("*/include/cron.toml") %}
```

`glob` lists the matching files under `$RATA`, in order, and `include`
renders each one in place. So a package's services come after core's,
and start after them.

- **Keep the include at the end of the source.** A key after it would
  belong to the last table of the last package, so `rata install`
  rejects it. Add your own services above it.
- **`include` takes any path** relative to `$RATA` (or an absolute one),
  or an array of paths, so a source can include other files too. See
  [`include`](../rex/templates.md#include).
- An install set up before rata 0.8 doesn't have these lines; add them
  as [Upgrading](../upgrading.md#upgrading-to-rata-08) says.

## Config files of its own

A package can also have config sources of its own, in
`$RATA/<package>/cfg/`. `rata install` renders them into `work/cfg`
exactly like core's, under the same file name:

```console
$ rata install
...
  foo/cfg/foo.toml       ->  work/cfg/foo.toml
```

The package's programs then read `$RATA/work/cfg/foo.toml`. File names
must be unique across packages: a `foo/cfg/cron.toml` next to
`core/cfg/cron.toml` is an error, because both would be
`work/cfg/cron.toml`. To add jobs, use `include/cron.toml` instead.

## Secrets and certificates

A package's `private/` folder holds RMP secrets (`*.secret`), and its
`public/` folder the certificates of other hosts' authorities to trust
(`*.crt`). `rata install` merges every package's folders into
`work/private` and `work/public`, which are all that services and
clients read. A `private/` folder and its files must be readable by
their owner only, or `rata install` refuses them and says how to fix it.
[TLS and secrets](../rmp/concepts/tls-and-secrets.md) explains how to
use them.

## Files rata install didn't write

`rata install` owns `work/cfg`: it refuses to replace a file there that
it didn't write, such as a config file a package's setup script copied
straight into `work/cfg`, or one from an install older than rata 0.7.
`rata install --adopt` moves such files into `core/cfg`, as sources, and
installs them from there. If `core/cfg` already has a file of that name,
it stops and changes nothing. A package should ship its config in its
own `cfg/` folder instead.

<!-- nav -->
[← 8. Starting and stopping](starting-and-stopping.md) · [Contents](../README.md) · [Part III. Monitoring and alerts →](../monitoring/README.md)
<!-- /nav -->
