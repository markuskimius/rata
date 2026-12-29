# Appendix H. Glossary

<!-- nav -->
[← Appendix G. Contributing](contributing.md) · [Contents](README.md) · [Appendix I. Index →](term-index.md)
<!-- /nav -->

Terms used in this book, in alphabetical order. Each says where it is
explained; the [index](term-index.md) lists every place.

### Abort

A message a server sends when a problem ends the connection, such as a
wrong secret or the service stopping, just before it closes. A client
sees it as an error with the abort's code, such as `auth_invalid` or
`shutdown`. See [the protocol](reference/rmp-protocol.md#abort).

### Age

A calendar time since a file was last modified, such as `3d` or `6mo`, after which an archive rule acts. See [Archive rules](archive/rules.md#ages).

### Archive rule

A `[[rule]]` in `archive.toml`: one directory, file name patterns, and the ages at which to compress, move, or delete. See [Archive rules](archive/rules.md#a-rule).

### Base port

The port a node's relative ports add to (`"+70"` is the base port plus 70); 7700 unless `cluster.toml` sets another, per node if needed. See [Setting up a cluster](clusters/setting-up.md#ports-and-base-ports).

### Block (REX)

The `{% ... %}` lines in a template, holding REX constants and the statements `if`, `for`, and `include`. See [Templates](rex/templates.md#blocks).

### Built-in check

A check the monitor runs with no configuration: `service.running`, `service.status`, and the job checks. See [Health checks](monitoring/health-checks.md#services).

### Built-in topic

A topic every service answers, which no service can define itself: `info`
and `ping`. See [What RMP is](rmp/what-is-rmp.md#topics).

### Certificate authority

The issuer whose signature a TLS client checks on a server's certificate.
`rata install` creates one for each rata install and issues the
install's server certificate with it. See
[TLS and secrets](rmp/tls-and-secrets.md).

### Check

A rule that gives each item of one metric a level, from thresholds or a flag. See [Health checks](monitoring/health-checks.md).

### Checks

A library helper that collects a request's warnings and errors, then says
whether the request may go ahead or gives the reply to send. See
[Warnings and errors](develop/rmp/warnings-and-errors.md).

### Client

A program that connects to a service and sends it requests.

### Cluster

A group of rata installs, the nodes, that serve the same thing, so that one can take over when another fails: one PRIMARY, at most one SECONDARY, and any TERTIARY nodes. See [Clusters](clusters/README.md).

### Cluster port

The port on which the monitors of a cluster talk to each other, and the node's commands are served, with TLS and the cluster's secret (`"+69"`, 7769 by default). See [Setting up a cluster](clusters/setting-up.md#the-cluster-port).

### CMake package

The files that let a CMake project use librata with
`find_package(rata)` and the targets `rata::rata`, `rata::static`, and
`rata::cpp`. See [C](develop/c/getting-started.md#cmake).

### Code

A stable identifier for a problem, such as `unknown_symbol` or
`connect_failed`, that programs can test. Codes never change meaning;
messages, which are for people, may change. See
[Errors a client sees](reference/rmp-errors.md).

### Config source

A file in a package's `cfg/` folder, which `rata install` renders into `work/cfg`. See [A rata install](intro/install-layout.md#sources-and-rendered-config).

### Conformance suite

Scripted exchanges every RMP server must pass, played by `rmp
conformance`. It is for people writing an RMP library. See
[the protocol](reference/rmp-protocol.md#conformance).

### Connecting by name

Connecting to a service with the settings of a rata install (`$RATA`):
where it listens, which certificates to trust, and which secret to prove,
from the service's entry in `service.toml`. See
[RMP services in a rata install](rmp/services.md#settings-in-one-place)
and [Connecting](develop/rmp/connecting.md).

### Content

The payload of a request or a reply: any JSON value, or none.

### Crashed (service)

A service that rata started and that ended without a clean stop, as its run record shows. See [Starting and stopping](services/starting-and-stopping.md).

### Default role

The role a node starts in when `rata start` names none, from `cluster.toml`. See [Roles and states](clusters/roles-and-states.md#default-roles-and-ranks).

### Destructuring

Taking an array or object apart with a pattern, in `const`, a parameter, or `for`. See [Functions](rex/functions.md#destructuring).

### Document

The JSON a `--json` command prints (`rata status`, `rata mon`, `rata
job`), which the libraries also return, and RATA_MONITOR and RATA_CRON
serve on their `status` topic. See [The monitor and jobs
(C)](develop/c/monitor-and-jobs.md).

### Epoch

A counter the cluster raises each time a node becomes the primary; the higher epoch wins, so a primary that missed a failover stops when it hears of it. See [Roles and states](clusters/roles-and-states.md#epochs).

### Error

An issue that can't be overridden, or a reply whose status is `error`:
the request was not carried out. Also, a failed call in a client library,
which carries a code. See [Warnings and errors](develop/rmp/warnings-and-errors.md).

### Exact matching

How rata finds a service's process: its command line must equal the service's `psline` (or `start`). See [Commands and processes](services/processes.md#how-rata-finds-a-services-process).

### `explicit_start`

A service setting that makes `rata start` and `rata restart` without names skip the service (`explicit_stop` does the same for stopping). See [Starting and stopping](services/starting-and-stopping.md#explicit_start-and-explicit_stop).

### Failover

Making the secondary the primary: the old primary stops its services and goes to FAILED, the secondary takes over at the next epoch. See [Failing over](clusters/failover.md).

### File root

The folder relative paths in REX's `glob` and `include` start from; `$RATA` for `rata install`. See [REX functions](reference/rex-functions.md#files).

### Handler

The function a service runs to answer one topic. It gets the request and
returns the content of an `ok` reply, or a reply with issues. See
[Serving topics](develop/rmp/serving-topics.md).

### Heartbeat

A command the monitor runs on a timer, so an outside service notices when the pings stop. See [Notifications](monitoring/notifications.md#the-heartbeat).

### Held (service)

A service that isn't running because its `run_in` leaves out the node's role; not an error. See [Services and jobs in a cluster](clusters/services-and-jobs.md#which-services-run).

### Id

A string a client puts in a request, which the service copies into the
reply, so the client can match replies to requests. Libraries generate
one for each request unless the program gives its own. See
[Sending requests](develop/rmp/sending-requests.md).

### `ignore`

The list of warning codes a client sends with a request to override
those warnings. See [Warnings and errors](develop/rmp/warnings-and-errors.md).

### Import library

On Windows, the small `.lib` a program links against to use a DLL:
`rata.lib` for `rata.dll` (the static library is `rata_static.lib`).
See [C](develop/c/getting-started.md#windows).

### Include

A template statement that renders other template files in place; packages add services and jobs this way. See [Templates](rex/templates.md#include).

### Install

The folder named by `RATA`, holding one rata setup's configuration, logs, and data. See [A rata install](intro/install-layout.md).

### Issue

One problem in a reply: a level (`warn` or `error`), a code, a message,
and an optional detail. See
[What RMP is](rmp/what-is-rmp.md#requests-and-replies).

### Item

What a check judges: a mount point, a network interface, a service, a job, or the host. See [Health checks](monitoring/health-checks.md#levels).

### JNI library

A shared library a Java program loads to call native code, through the
Java Native Interface. rata-dev for Java is a jar around one, built from
rata's Rust code; the jar holds one for each platform it supports, and
loads the one for the machine it runs on. See [Getting started with
Java](develop/java/getting-started.md#the-native-libraries).

### Job

A command in `cron.toml`, run on a schedule or by hand. See [Schedules](jobs/schedules.md#a-job).

### Level

How serious something is: `ok`, `warn`, or `error`, the only levels rata uses. A check gives each item a level; an RMP issue and a service's status have one too. See [Conventions](intro/conventions.md#levels).

### librata

The C library of rata-dev (and, with `rata.hpp`, the C++ one): a C
interface, `rata.h`, over the Rust library, offering installs, services,
the monitor, jobs, REX, and RMP. It was `librata_rmp`, with RMP only, up
to 0.0.6. See [C](develop/c/getting-started.md) and
[C++](develop/cpp/getting-started.md).

### Line marker

A `#@` comment in `work/cfg` naming the source file and line of the next line, and the include chain. See [Templates](rex/templates.md#line-markers).

### Local service

A service in `service.toml` with `start`: rata starts, stops, and watches
it, and it serves RMP if it has a `port`. See
[RMP services in a rata install](rmp/services.md#local-and-remote-services).

### Lost run

A job run whose runner died before the job ended; it has no exit code. See [How jobs run](jobs/how-jobs-run.md#how-a-run-ends).

### `max_inflight`

How many requests may wait for replies at once on one connection (64 by
default); more get the error `busy`. See [Slow work](develop/rmp/slow-work.md).

### Native addon

A shared library Node loads as a module. rata-dev for JavaScript is one,
built from rata's Rust code with napi-rs; the npm package holds one for
each platform it supports (`native/rata.<platform>.node`), and loads the
one for the machine it runs on. See [Getting started with
JavaScript](develop/js/getting-started.md#installing).

### Near miss

A process running a service's program with different arguments, listed by `rata status -v` and `rata check`. See [Commands and processes](services/processes.md#near-misses).

### Node

One rata install in a cluster. See [Clusters](clusters/README.md).

### Node state

Where a node is, on the way into or out of a role: PRIMARY, STARTING_SECONDARY, FAILED, and so on, kept by its monitor. See [Roles and states](clusters/roles-and-states.md#the-states).

### Notifier

A `[[notify]]` command the monitor runs when levels change. See [Notifications](monitoring/notifications.md).

### `notify_grace`

How long a change must last before a notifier runs. See [Notifications](monitoring/notifications.md#waiting-notify_grace).

### Out-of-date data

The newest sample is older than two intervals, or the monitor is stopped, so the system status is `error`. See [rata mon](monitoring/rata-mon.md#the-system-status).

### Outcome

How a job run ended: `ok`, `failed`, `stopped`, `timeout`, or `lost`. See [How jobs run](jobs/how-jobs-run.md#how-a-run-ends).

### Package

A folder directly under `$RATA` (`core`, or an add-on) with `cfg/`, `include/`, `private/`, and `public/` folders. See [A rata install](intro/install-layout.md#packages).

### pkg-config

The tool (also `pkgconf`) that gives a C or C++ build the compiler and
linker flags for librata, from `rata.pc` (or `rata_static.pc`). See
[C](develop/c/getting-started.md#pkg-config).

### Predefined names

The names `rata install` defines in every template: `rata.root`, `rata.version`, `rata.file`, `rata.target`, and `rata.package`. See [Templates](rex/templates.md#predefined-names).

### PRICES

The example service every chapter builds: it keeps a table of prices,
with the topics `price`, `set`, `report`, and `status`. See
[The PRICES example](develop/rmp/prices.md#prices).

### Primary

The node that does the work; at most one in a cluster, and the only writable one. See [Roles and states](clusters/roles-and-states.md).

### Primary-only topic

A topic that answers `not_primary` on any node but the primary. See [Following the primary](develop/rmp/following-the-primary.md#topics-only-the-primary-serves).

### Program copy

On Windows, the copy in `work\run\bin` that `rata start` runs, so a running service never blocks an upgrade. See [Upgrading](upgrading.md#upgrading-on-windows).

### Promotion

Making a tertiary the secondary, with `rata promote`. See [Promoting a tertiary](clusters/promotion.md).

### `psline`

The command line by which rata recognizes a service's running process,
when it differs from `start`. See
[Running your service under rata](develop/rmp/running-under-rata.md#what-the-program-must-do).

### Rank

The order that breaks ties between nodes: default role first, then order in `cluster.toml`. See [Roles and states](clusters/roles-and-states.md#default-roles-and-ranks).

### RATA (environment variable)

The environment variable naming the install's root folder; `${RATA}` in a configuration file stands for it. See [A rata install](intro/install-layout.md#rata).

### rata datetime format

How rata writes times: local time with nanoseconds, the UTC offset, and a mark for daylight saving time. See [Conventions](intro/conventions.md#the-rata-datetime-format).

### rata-dev

rata's libraries for developers, released with rata, with the same
version (since 0.11.0). For C and C++ it is librata (`rata.h`,
`rata.hpp`), with archives `rata-dev-X.Y.Z-TARGET` on rata's GitHub
release and the Homebrew formula `rata-dev`; for Python it is the
`rata-dev` package on PyPI, imported as `rata`, for JavaScript the
`rata-dev` package on npm, and for Java `io.github.markuskimius:rata-dev`
on Maven Central (all three were `rata-rmp`, with RMP only, up to
0.0.6); Rust programs use the `rata` crate. See [Developing with
rata](develop/overview.md).

### Remote service

A service in `service.toml` without `start`: rata doesn't run it, but
clients connect to it by name. See
[RMP services in a rata install](rmp/services.md#local-and-remote-services).

### Reply

What a service sends back for each request: a status, and content or a
list of issues. See
[What RMP is](rmp/what-is-rmp.md#requests-and-replies).

### Report

What starting, stopping, or restarting services from a library returns:
an entry per service and action, with what happened, as `rata start`
says it. See [The install and its services
(C)](develop/c/install-and-services.md#starting-and-stopping).

### Request

What a client sends: a topic, an optional id, optional content, and an
optional `ignore` list. See [Sending requests](develop/rmp/sending-requests.md).

### REX

The rata expression language, which `rata install` evaluates in configuration sources to write `work/cfg`. See [REX](rex/README.md).

### REX error code

A stable identifier `rex.<category>.<kind>` for each REX error. See [REX error codes](reference/rex-errors.md).

### `rmp test`

A command that sends one request to a service, by name or address, and
prints the reply; its exit code follows the reply's status. See
[Trying services with rmp test](rmp/rmp-test.md).

### `rmp.json`

`work/cfg/rmp.json`, which `rata install` writes from `service.toml`: every
RMP service's settings, resolved, for programs that use no rata library
(rata's libraries read `service.toml` through the rata crate). It holds
no secret. See [Files and directories](reference/files.md#rmpjson).

### Role

The slot a node holds in its cluster: PRIMARY, SECONDARY, or TERTIARY. See [Roles and states](clusters/roles-and-states.md).

### rpath

A path recorded in a program where the system looks for its shared
libraries: librata is found through `@rpath` on macOS and the SONAME
on Linux. See [C](develop/c/getting-started.md#finding-the-shared-library).

### `run_in`

The roles a service or job runs in, in a cluster. See [Services and jobs in a cluster](clusters/services-and-jobs.md).

### Runner

The separate process that runs one job once, so RATA_CRON never runs a job itself. See [How jobs run](jobs/how-jobs-run.md#rata_cron-and-runners).

### Sample

One set of host and service statistics that rata-monitor records each interval. See [Configuring the monitor](monitoring/configuring.md#sampling).

### Secondary

The node ready to take over from the primary; at most one in a cluster. See [Roles and states](clusters/roles-and-states.md).

### Secret

A random value, in a `.secret` file, that a client proves it holds by
answering a one-time challenge; the secret itself never crosses the
network. See [TLS and secrets](rmp/tls-and-secrets.md).

### Service

A long-running program listed in `service.toml`, which rata starts, stops, and finds by its command line. A service with a `port` also serves RMP. See [Configuring services](services/configuring.md).

### ServiceStatus

The type of a service's status in every library (in C,
`rmp_service_status`): a level, a summary, and the service's own fields.
See [Reporting status](develop/rmp/status.md).

### Skipped run

A run that came due while the job was still running, and so didn't start. See [How jobs run](jobs/how-jobs-run.md#one-run-at-a-time).

### Slow handler

A handler that may wait (for a database, a file, another service), and so
runs on a worker thread instead of holding up other requests. See
[Slow work](develop/rmp/slow-work.md).

### SONAME

The name a Linux shared library records for itself, `librata.so.1`,
whose number is the library's ABI version; programs load the library by
it. See [C](develop/c/getting-started.md#finding-the-shared-library).

### Spread

`...` in REX, expanding an array or object into an array, a call, or an object. See [Functions](rex/functions.md#spread).

### `startup_grace`

The time after the monitor starts during which no level can rise. See [Health checks](monitoring/health-checks.md#when-the-monitor-starts).

### Status

Two things. A reply's status says whether the request was carried out
(`ok`, `warn`, or `error`). The `status` topic, a rata convention, gives
a service's own health. See [What RMP is](rmp/what-is-rmp.md#requests-and-replies)
and [The status topic](rmp/status.md).

### Stop signal

What `rata stop` sends a service: SIGTERM on Unix, CTRL_BREAK on Windows.
A service catches it to stop its server cleanly, so clients get
`shutdown`. See [Running your service under rata](develop/rmp/running-under-rata.md#what-the-program-must-do).

### `stop_timeout`

How long `rata stop` waits after SIGTERM (CTRL_BREAK on Windows) before forcing a service to stop. See [Starting and stopping](services/starting-and-stopping.md#stopping).

### Substitution

`{{ ... }}` in a template, replaced by its value written as TOML. See [Templates](rex/templates.md#substitutions).

### Summary

The one line for people in a service's status: what is wrong, worst
first, or a short "all is well". See [The status topic](rmp/status.md).

### System status

The worst level of every check item: the one word `rata mon` and the notifiers report first. See [Health checks](monitoring/health-checks.md#the-system-status).

### Template

A configuration source (or an included file): TOML with REX substitutions and blocks. See [Templates](rex/templates.md).

### Tertiary

A spare node, which `rata promote` can make the secondary. See [Promoting a tertiary](clusters/promotion.md).

### TLS

The encryption RMP uses by default, with the certificates of the rata
install. See [TLS and secrets](rmp/tls-and-secrets.md).

### Topic

What a request asks for, such as `price`: letters, digits, and `_`. Each
service has its own topics. See [Serving topics](develop/rmp/serving-topics.md).

### Trigger

What started a job run: its schedule entry, `@reboot`, `@shutdown`, or `manual`. See [How jobs run](jobs/how-jobs-run.md#the-environment).

### `want`

Which node's copy of a service a client wants, in a cluster: `primary`, `local`, or `any`. See [Following the primary](develop/rmp/following-the-primary.md#what-a-client-wants).

### Warning

An issue a client may override, by sending the request again with the
warning's code in `ignore`. A reply whose status is `warn` was not carried
out. See [Warnings and errors](develop/rmp/warnings-and-errors.md).

### Worker pool

The threads that run slow handlers (`workers`, 2 by default). See
[Slow work](develop/rmp/slow-work.md).

<!-- nav -->
[← Appendix G. Contributing](contributing.md) · [Contents](README.md) · [Appendix I. Index →](term-index.md)
<!-- /nav -->
