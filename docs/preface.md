# Preface

<!-- nav -->
[Contents](README.md) · [Part I. Rata Basics →](basics/README.md)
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
  to them, or Rust programs that read a rata install. [Part IV](develop/README.md)
  is for you, and Parts II and III explain REX and RMP.

## How this book is organized

The book has five parts and some appendices.

| Part | What it covers |
|---|---|
| [I. Rata Basics](basics/README.md) | Installing rata and a tour; running services; the monitor, health checks, and alerts; scheduled jobs; archiving old files |
| [II. The Rata Expression Language (REX)](rex/README.md) | REX, which makes config files templates |
| [III. The Rata Messaging Protocol (RMP)](rmp/README.md) | What RMP is, the services that speak it in an install, the `status` topic, TLS and secrets, and `rmp test` |
| [IV. Developing with Rata](develop/README.md) | A group per language (Rust, C, C++, Python, JavaScript, Java): getting started, then the library's features, RMP among them, and for Rust the `rata` crate and embedding REX; then RMP in depth |
| [V. References](reference/README.md) | Every command, setting, file, variable, exit code, function, and error code, and the RMP protocol |

Parts I to IV are **guides**: they explain and show, with examples, and
leave out the rarely needed details. Parts I to III need no programming;
Part IV is for programmers. Part V is the **reference**: complete tables
for looking things up. The guides link to the reference wherever there
is more to know.

The appendices cover [upgrading](upgrading.md) from older versions of
rata, the design notes behind the monitor, the scheduler, REX, and RMP,
and [contributing](contributing.md). At the end are a
[glossary](glossary.md) of the terms the book uses and an
[index](term-index.md) of where each is explained.

## How to read it

- **New to rata?** Read [Getting started](intro/README.md), which ends
  with a running install, then the chapters you need next: usually
  [Services](services/README.md) to add your services, then
  [Monitoring and alerts](monitoring/README.md) to be told when they
  fail.
- **Writing config templates?** Read [Part II](rex/README.md).
- **Connecting services?** Read [Part III](rmp/README.md) for how RMP
  works in an install, and how to reach a service on another host.
- **Writing programs?** Read [Part IV](develop/README.md): its overview,
  then your language's Getting started chapter and the chapters after it.
  RMP in depth, at the end, explains each idea behind the RMP chapters.
- **Looking something up?** Go to [Part V](reference/README.md), the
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
`rata help`, `rata help COMMAND`, and `rata help COMMAND SUBCOMMAND`
describe every command.

<!-- nav -->
[Contents](README.md) · [Part I. Rata Basics →](basics/README.md)
<!-- /nav -->
