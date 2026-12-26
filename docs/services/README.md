# Services

<!-- nav -->
[← 5. Conventions](../intro/conventions.md) · [Contents](../README.md) · [6. Configuring services →](configuring.md)
<!-- /nav -->

A service is a program that should keep running. These chapters of [Part
I](../basics/README.md) cover everything about running your own: describing
them in `service.toml`, how rata runs their commands and recognizes their
processes, what `rata start`, `stop`, `restart`, `status`, and `check` do,
and how an add-on package brings services and jobs of its own.

The commands and every field of `service.toml` are listed in full in
[Commands](../reference/commands.md) and
[service.toml](../reference/service-toml.md).

<!-- part-contents -->
- [6. Configuring services](configuring.md)
  <br>[A service](configuring.md#a-service) · [Two ways to write a command](configuring.md#two-ways-to-write-a-command) · [A full example](configuring.md#a-full-example) · [The services rata brings](configuring.md#the-services-rata-brings) · [Services that serve RMP](configuring.md#services-that-serve-rmp) · [When the file is wrong](configuring.md#when-the-file-is-wrong)
- [7. Commands and processes](processes.md)
  <br>[How commands run](processes.md#how-commands-run) · [How rata finds a service's process](processes.md#how-rata-finds-a-services-process) · [Checking with `rata check`](processes.md#checking-with-rata-check)
- [8. Starting and stopping](starting-and-stopping.md)
  <br>[Choosing services](starting-and-stopping.md#choosing-services) · [Starting](starting-and-stopping.md#starting) · [Stopping](starting-and-stopping.md#stopping) · [Restarting](starting-and-stopping.md#restarting) · [`explicit_start` and `explicit_stop`](starting-and-stopping.md#explicit_start-and-explicit_stop) · [`rata status`](starting-and-stopping.md#rata-status) · [RMP status](starting-and-stopping.md#rmp-status) · [One command at a time](starting-and-stopping.md#one-command-at-a-time) · [On Windows](starting-and-stopping.md#on-windows)
- [9. Services from other packages](packages.md)
  <br>[Services and jobs](packages.md#services-and-jobs) · [How it works](packages.md#how-it-works) · [Config files of its own](packages.md#config-files-of-its-own) · [Secrets and certificates](packages.md#secrets-and-certificates) · [Files rata install didn't write](packages.md#files-rata-install-didnt-write)
<!-- /part-contents -->

<!-- nav -->
[← 5. Conventions](../intro/conventions.md) · [Contents](../README.md) · [6. Configuring services →](configuring.md)
<!-- /nav -->
