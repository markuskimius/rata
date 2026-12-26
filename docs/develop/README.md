# Part IV. Developing with Rata

<!-- nav -->
[← 30. Trying services with rmp test](../rmp/rmp-test.md) · [Contents](../README.md) · [31. The PRICES example →](rmp/prices.md)
<!-- /nav -->

This part is for programmers: people who write services that rata runs,
programs that talk to them, or Rust programs that use rata itself. It
assumes you know how to run services with rata ([Part I](../basics/README.md))
and what RMP is ([Part III](../rmp/README.md)).

It has two halves:

- **Programming with RMP** explains, once for every language, how to write
  programs that use RMP: connecting, sending requests, serving topics,
  warnings and errors, slow work, reporting status, testing, and running
  a service under rata. It starts with [the PRICES
  example](rmp/prices.md), the service every language builds.
- **A group per language**: Rust, C, C++, Python, JavaScript, and Java.
  Each has a chapter on RMP in that language. The six chapters are
  parallel: they have the same sections, in the same order, and build the
  same PRICES service and its client, so you can read an idea in
  Programming with RMP and its code in any language, or compare one
  language with another. Each idea's chapter links to its section in
  every language.

Rust has two more chapters, because only Rust links rata itself: [The
rata crate](rust/crate.md), for programs that read an install, start and
stop services, or read the monitor's data, and [Embedding
REX](rust/embedding-rex.md), for programs that evaluate REX themselves.

<!-- part-contents -->
*Programming with RMP*

- [31. The PRICES example](rmp/prices.md)
  <br>[How the chapters fit together](rmp/prices.md#how-the-chapters-fit-together) · [PRICES](rmp/prices.md#prices)
- [32. Connecting](rmp/connecting.md)
  <br>[Connection lifetime](rmp/connecting.md#connection-lifetime) · [Threads](rmp/connecting.md#threads)
- [33. Sending requests](rmp/sending-requests.md)
- [34. Serving topics](rmp/serving-topics.md)
- [35. Warnings and errors](rmp/warnings-and-errors.md)
- [36. Slow work](rmp/slow-work.md)
- [37. Reporting status](rmp/status.md)
  <br>[Answering](rmp/status.md#answering) · [Asking](rmp/status.md#asking)
- [38. Testing a service](rmp/testing.md)
- [39. Running your service under rata](rmp/running-under-rata.md)
  <br>[Deploying](rmp/running-under-rata.md#deploying) · [What the program must do](rmp/running-under-rata.md#what-the-program-must-do) · [On other hosts](rmp/running-under-rata.md#on-other-hosts)

*Rust*

- [40. RMP in Rust](languages/rust.md)
  <br>[Install](languages/rust.md#install) · [Quick start](languages/rust.md#quick-start) · [Connecting](languages/rust.md#connecting) · [Sending requests](languages/rust.md#sending-requests) · [Serving topics](languages/rust.md#serving-topics) · [Warnings and errors](languages/rust.md#warnings-and-errors) · [Slow work](languages/rust.md#slow-work) · [Status](languages/rust.md#status) · [TLS and secrets](languages/rust.md#tls-and-secrets) · [Testing](languages/rust.md#testing) · [Running under rata](languages/rust.md#running-under-rata) · [API summary](languages/rust.md#api-summary)
- [41. The rata crate](rust/crate.md)
  <br>[Adding it](rust/crate.md#adding-it) · [Features](rust/crate.md#features) · [What each module offers](rust/crate.md#what-each-module-offers) · [An example](rust/crate.md#an-example) · [REX](rust/crate.md#rex) · [RMP](rust/crate.md#rmp)
- [42. Embedding REX](rust/embedding-rex.md)
  <br>[An example](rust/embedding-rex.md#an-example) · [The environment](rust/embedding-rex.md#the-environment) · [Values](rust/embedding-rex.md#values) · [Templates](rust/embedding-rex.md#templates) · [Files, system functions, and limits](rust/embedding-rex.md#files-system-functions-and-limits) · [Errors](rust/embedding-rex.md#errors)

*C*

- [43. RMP in C](languages/c.md)
  <br>[Install](languages/c.md#install) · [Quick start](languages/c.md#quick-start) · [Connecting](languages/c.md#connecting) · [Sending requests](languages/c.md#sending-requests) · [Serving topics](languages/c.md#serving-topics) · [Warnings and errors](languages/c.md#warnings-and-errors) · [Slow work](languages/c.md#slow-work) · [Status](languages/c.md#status) · [TLS and secrets](languages/c.md#tls-and-secrets) · [Testing](languages/c.md#testing) · [Running under rata](languages/c.md#running-under-rata) · [API summary](languages/c.md#api-summary)

*C++*

- [44. RMP in C++](languages/cpp.md)
  <br>[Install](languages/cpp.md#install) · [Quick start](languages/cpp.md#quick-start) · [Connecting](languages/cpp.md#connecting) · [Sending requests](languages/cpp.md#sending-requests) · [Serving topics](languages/cpp.md#serving-topics) · [Warnings and errors](languages/cpp.md#warnings-and-errors) · [Slow work](languages/cpp.md#slow-work) · [Status](languages/cpp.md#status) · [TLS and secrets](languages/cpp.md#tls-and-secrets) · [Testing](languages/cpp.md#testing) · [Running under rata](languages/cpp.md#running-under-rata) · [API summary](languages/cpp.md#api-summary)

*Python*

- [45. RMP in Python](languages/python.md)
  <br>[Install](languages/python.md#install) · [Quick start](languages/python.md#quick-start) · [Connecting](languages/python.md#connecting) · [Sending requests](languages/python.md#sending-requests) · [Serving topics](languages/python.md#serving-topics) · [Warnings and errors](languages/python.md#warnings-and-errors) · [Slow work](languages/python.md#slow-work) · [Status](languages/python.md#status) · [TLS and secrets](languages/python.md#tls-and-secrets) · [Testing](languages/python.md#testing) · [Running under rata](languages/python.md#running-under-rata) · [API summary](languages/python.md#api-summary)

*JavaScript*

- [46. RMP in JavaScript](languages/js.md)
  <br>[Install](languages/js.md#install) · [Quick start](languages/js.md#quick-start) · [Connecting](languages/js.md#connecting) · [Sending requests](languages/js.md#sending-requests) · [Serving topics](languages/js.md#serving-topics) · [Warnings and errors](languages/js.md#warnings-and-errors) · [Slow work](languages/js.md#slow-work) · [Status](languages/js.md#status) · [TLS and secrets](languages/js.md#tls-and-secrets) · [Testing](languages/js.md#testing) · [Running under rata](languages/js.md#running-under-rata) · [API summary](languages/js.md#api-summary)

*Java*

- [47. RMP in Java](languages/java.md)
  <br>[Install](languages/java.md#install) · [Quick start](languages/java.md#quick-start) · [Connecting](languages/java.md#connecting) · [Sending requests](languages/java.md#sending-requests) · [Serving topics](languages/java.md#serving-topics) · [Warnings and errors](languages/java.md#warnings-and-errors) · [Slow work](languages/java.md#slow-work) · [Status](languages/java.md#status) · [TLS and secrets](languages/java.md#tls-and-secrets) · [Testing](languages/java.md#testing) · [Running under rata](languages/java.md#running-under-rata) · [API summary](languages/java.md#api-summary)
<!-- /part-contents -->

<!-- nav -->
[← 30. Trying services with rmp test](../rmp/rmp-test.md) · [Contents](../README.md) · [31. The PRICES example →](rmp/prices.md)
<!-- /nav -->
