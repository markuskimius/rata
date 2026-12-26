# Appendix A. Glossary

<!-- nav -->
[← 18. Errors a client sees](reference/client-errors.md) · [Contents](README.md) · [Appendix B. Index →](term-index.md)
<!-- /nav -->

Terms used in this book, in alphabetical order. Each says where it is
explained; the [index](term-index.md) lists every place.

### Abort

A message a server sends when a problem ends the connection, such as a
wrong secret or the service stopping, just before it closes. A client
sees it as an error with the abort's code, such as `auth_invalid` or
`shutdown`. See [the protocol](reference/protocol.md#abort).

### Built-in topic

A topic every service answers, which no service can define itself: `info`
and `ping`. See [Introduction](concepts/introduction.md#requests-and-replies).

### Certificate authority

The issuer whose signature a TLS client checks on a server's certificate.
`rata install` creates one for each rata install and issues the
install's server certificate with it. See
[TLS and secrets](concepts/tls-and-secrets.md).

### Checks

A library helper that collects a request's warnings and errors, then says
whether the request may go ahead or gives the reply to send. See
[Warnings and errors](concepts/warnings-and-errors.md).

### Client

A program that connects to a service and sends it requests.

### CMake package

The files that let a CMake project use librata_rmp with
`find_package(rata_rmp)` and the targets `rata_rmp::rata_rmp`,
`rata_rmp::static`, and `rata_rmp::cpp`. See [C](languages/c.md#cmake).

### Code

A stable identifier for a problem, such as `unknown_symbol` or
`connect_failed`, that programs can test. Codes never change meaning;
messages, which are for people, may change. See
[Errors a client sees](reference/client-errors.md).

### Conformance suite

Scripted exchanges every RMP server must pass, played by `rmp
conformance`. It is for people writing an RMP library. See
[the protocol](reference/protocol.md#conformance).

### Connecting by name

Connecting to a service with the settings of a rata install (`$RATA`):
where it listens, which certificates to trust, and which secret to prove,
from the service's entry in `service.toml`. See
[Connecting](concepts/connecting.md).

### Content

The payload of a request or a reply: any JSON value, or none.

### Error

An issue that can't be overridden, or a reply whose status is `error`:
the request was not carried out. Also, a failed call in a client library,
which carries a code. See [Warnings and errors](concepts/warnings-and-errors.md).

### Handler

The function a service runs to answer one topic. It gets the request and
returns the content of an `ok` reply, or a reply with issues. See
[Serving topics](concepts/serving-topics.md).

### Id

A string a client puts in a request, which the service copies into the
reply, so the client can match replies to requests. Libraries generate
one for each request unless the program gives its own. See
[Sending requests](concepts/sending-requests.md).

### `ignore`

The list of warning codes a client sends with a request to override
those warnings. See [Warnings and errors](concepts/warnings-and-errors.md).

### Import library

On Windows, the small `.lib` a program links against to use a DLL:
`rata_rmp.lib` for `rata_rmp.dll` (the static library is
`rata_rmp_static.lib`). See [C](languages/c.md#windows).

### Issue

One problem in a reply: a level (`warn` or `error`), a code, a message,
and an optional detail. See
[Introduction](concepts/introduction.md#requests-and-replies).

### Level

How serious something is: `ok`, `warn`, or `error`. An issue's level is
`warn` or `error`; a service's status has a level too.

### librata_rmp

The C library (and, with `rata_rmp.hpp`, the C++ one), built from the Rust
library. See [C](languages/c.md) and [C++](languages/cpp.md).

### `max_inflight`

How many requests may wait for replies at once on one connection (64 by
default); more get the error `busy`. See [Slow work](concepts/slow-work.md).

### pkg-config

The tool (also `pkgconf`) that gives a C or C++ build the compiler and
linker flags for librata_rmp, from `rata_rmp.pc`. See
[C](languages/c.md#pkg-config).

### PRICES

The example service every chapter builds: it keeps a table of prices,
with the topics `price`, `set`, `report`, and `status`. See
[Introduction](concepts/introduction.md#requests-and-replies).

### `psline`

The command line by which rata recognizes a service's running process,
when it differs from `start`. See
[Running under rata](concepts/running-under-rata.md).

### Remote service

A service in `service.toml` without `start`: rata doesn't run it, but
clients connect to it by name. See
[Running under rata](concepts/running-under-rata.md).

### Reply

What a service sends back for each request: a status, and content or a
list of issues. See
[Introduction](concepts/introduction.md#requests-and-replies).

### Request

What a client sends: a topic, an optional id, optional content, and an
optional `ignore` list. See [Sending requests](concepts/sending-requests.md).

### rpath

A path recorded in a program where the system looks for its shared
libraries: librata_rmp is found through `@rpath` on macOS and the SONAME
on Linux. See [C](languages/c.md#finding-the-shared-library).

### Secret

A random value, in a `.secret` file, that a client proves it holds by
answering a one-time challenge; the secret itself never crosses the
network. See [TLS and secrets](concepts/tls-and-secrets.md).

### Service

A program that serves RMP: it listens on a port and answers requests on
its topics. In a rata install, an entry in `service.toml` with a `port`.

### ServiceStatus

The type of a service's status in every library (in C,
`rmp_service_status`): a level, a summary, and the service's own fields.
See [Status](concepts/status.md).

### Slow handler

A handler that may wait (for a database, a file, another service), and so
runs on a worker thread instead of holding up other requests. See
[Slow work](concepts/slow-work.md).

### SONAME

The name a Linux shared library records for itself, `librata_rmp.so.1`,
whose number is the library's ABI version; programs load the library by
it. See [C](languages/c.md#finding-the-shared-library).

### Status

Two things. A reply's status says whether the request was carried out
(`ok`, `warn`, or `error`). The `status` topic, a rata convention, gives
a service's own health. See [Status](concepts/status.md).

### Stop signal

What `rata stop` sends a service: SIGTERM on Unix, CTRL_BREAK on Windows.
A service catches it to stop its server cleanly, so clients get
`shutdown`. See [Running under rata](concepts/running-under-rata.md).

### Summary

The one line for people in a service's status: what is wrong, worst
first, or a short "all is well". See [Status](concepts/status.md).

### TLS

The encryption RMP uses by default, with the certificates of the rata
install. See [TLS and secrets](concepts/tls-and-secrets.md).

### Topic

What a request asks for, such as `price`: letters, digits, and `_`. Each
service has its own topics. See [Serving topics](concepts/serving-topics.md).

### Warning

An issue a client may override, by sending the request again with the
warning's code in `ignore`. A reply whose status is `warn` was not carried
out. See [Warnings and errors](concepts/warnings-and-errors.md).

### Worker pool

The threads that run slow handlers (`workers`, 2 by default). See
[Slow work](concepts/slow-work.md).

<!-- nav -->
[← 18. Errors a client sees](reference/client-errors.md) · [Contents](README.md) · [Appendix B. Index →](term-index.md)
<!-- /nav -->
