# Preface

<!-- nav -->
[Contents](README.md) · [Part I. Introducing rata →](intro/README.md)
<!-- /nav -->

This is the book of rata: what it does, how to set it up, how to run your
services with it, and how to write programs that work with it.

## Who this book is for

- **People who run services.** You have programs that should keep
  running on a server or a workstation, and you want to start and stop
  them with one command, see whether they are up, be told when they are
  not, run jobs on a schedule, and keep old logs from filling the disk.
  You need a terminal and a text editor; you don't need to program.
- **Programmers.** You write services that rata runs, programs that talk
  to them, or Rust programs that read a rata install. The parts on REX,
  RMP, and the Rust library are for you.

## How this book is organized

The book has ten parts and some appendices.

| Part | What it covers |
|---|---|
| [I. Introducing rata](intro/README.md) | What rata is, installing it, a tour, the layout of an install, and the conventions used everywhere |
| [II. Running services](services/README.md) | `service.toml`, how commands run, starting and stopping, services from other packages |
| [III. Monitoring and alerts](monitoring/README.md) | The monitor, `rata mon`, health checks, notifications, and the CSV files |
| [IV. Scheduled jobs](jobs/README.md) | RATA_CRON, schedules, how a job runs, and `rata job` |
| [V. Archiving](archive/README.md) | Compressing, moving, and deleting old files with `rata archive` |
| [VI. REX](rex/README.md) | The rata expression language, which makes config files templates |
| [VII. Messaging with RMP](rmp/README.md) | The ideas of RMP, the rata messaging protocol, for every language |
| [VIII. RMP in your language](rmp/languages/README.md) | The same ideas in Rust, C, C++, Python, JavaScript, and Java |
| [IX. rata as a Rust library](library/README.md) | Using the `rata` crate in your own programs |
| [X. Reference](reference/README.md) | Every command, setting, file, variable, exit code, function, and error code |

Parts I to IX are **guides**: they explain and show, with examples, and
leave out the rarely needed details. Part X is the **reference**: complete
tables for looking things up. The guides link to the reference wherever
there is more to know.

The appendices cover [upgrading](upgrading.md) from older versions of
rata, the design notes behind the monitor, the scheduler, REX, and RMP,
and [contributing](contributing.md). At the end are a
[glossary](glossary.md) of the terms the book uses and an
[index](term-index.md) of where each is explained.

## How to read it

- **New to rata?** Read [Part I](intro/README.md), which ends with a
  running install, then the part you need next: usually
  [Part II](services/README.md) to add your services, then
  [Part III](monitoring/README.md) to be told when they fail.
- **Writing programs?** Read [Part VI](rex/README.md) for templates in
  config files, [Parts VII](rmp/README.md) and
  [VIII](rmp/languages/README.md) for services that answer requests, and
  [Part IX](library/README.md) for the Rust library.
- **Looking something up?** Go to [Part X](reference/README.md), the
  [glossary](glossary.md), or the [index](term-index.md).

## Conventions used in this book

- **`$RATA`** is the root directory of a rata install, from the `RATA`
  environment variable (see [A rata install](intro/install-layout.md)).
  Paths such as `$RATA/work/log` are under it; rata itself prints them
  relative to it, as `work/log`.
- **Console blocks** show what you type after a `$` prompt, and what rata
  prints below it:

  ```console
  $ rata status WEB_API
  NAME     STATE    PID   DESCRIPTION
  WEB_API  running  4121  Web API Server
  ```

  Process ids, times, and host names will differ on your machine.
- **Placeholders** are in capitals: `rata start NAME` means a service's
  name, such as `rata start WEB_API`. In file paths, `<package>` stands
  for a directory name.
- **Commands for Linux and macOS** use `sh` syntax (`export RATA=...`).
  Where Windows differs, the PowerShell form is given too.
- **rata's own names** follow its [conventions](intro/conventions.md):
  service and job names are in capitals, and the services that come with
  rata start with `RATA_`.

## Getting help

rata is developed at
[github.com/markuskimius/rata](https://github.com/markuskimius/rata).
Report a bug or ask a question in its
[issues](https://github.com/markuskimius/rata/issues); the changes in each
release are in the [CHANGELOG](../CHANGELOG.md). On the command line,
`rata help` and `rata help COMMAND` describe every command.

<!-- nav -->
[Contents](README.md) · [Part I. Introducing rata →](intro/README.md)
<!-- /nav -->
