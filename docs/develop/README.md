# Part IV. Developing with Rata

<!-- nav -->
[← 30. Trying services with rmp test](../rmp/rmp-test.md) · [Contents](../README.md) · [31. Developing with rata →](overview.md)
<!-- /nav -->

This part is for programmers: people who write programs that use rata,
services that rata runs, or programs that talk to them. It assumes you
know how to run services with rata ([Part I](../basics/README.md)) and
what RMP is ([Part III](../rmp/README.md)).

It starts with an [overview](overview.md) of the library for each
language and what it offers. Then comes a group per language, in the same
shape for each:

1. **Getting started**: installing the library, setting up a project and
   its build, and a first program, which asks a service of your rata
   install for its status.
2. **The library's features**, one chapter each. In every language this
   includes RMP; Rust, whose library is rata itself, also has [the rata
   crate](rust/crate.md) and [embedding REX](rust/embedding-rex.md).

The RMP chapters of the six languages are parallel: they have the same
sections, in the same order, and build the same example service, PRICES,
so you can compare one language with another. **RMP in depth**, at the
end, explains each of those sections once, for every language, and links
to its code in each.

<!-- part-contents -->
*Overview*

- [31. Developing with rata](overview.md)
  <br>[The libraries](overview.md#the-libraries) · [What each one offers](overview.md#what-each-one-offers) · [The first program](overview.md#the-first-program) · [Where next](overview.md#where-next)

*Rust*

- [32. Getting started with Rust](rust/getting-started.md)
  <br>[The crate](rust/getting-started.md#the-crate) · [Requirements](rust/getting-started.md#requirements) · [A project](rust/getting-started.md#a-project) · [The rata install](rust/getting-started.md#the-rata-install) · [A first program](rust/getting-started.md#a-first-program) · [Building and running](rust/getting-started.md#building-and-running) · [Testing](rust/getting-started.md#testing) · [Editors](rust/getting-started.md#editors) · [Documentation](rust/getting-started.md#documentation) · [Next](rust/getting-started.md#next)
- [33. The rata crate](rust/crate.md)
  <br>[Adding it](rust/crate.md#adding-it) · [Features](rust/crate.md#features) · [What each module offers](rust/crate.md#what-each-module-offers) · [An example](rust/crate.md#an-example) · [REX](rust/crate.md#rex) · [RMP](rust/crate.md#rmp)
- [34. Embedding REX](rust/embedding-rex.md)
  <br>[An example](rust/embedding-rex.md#an-example) · [The environment](rust/embedding-rex.md#the-environment) · [Values](rust/embedding-rex.md#values) · [Templates](rust/embedding-rex.md#templates) · [Files, system functions, and limits](rust/embedding-rex.md#files-system-functions-and-limits) · [Errors](rust/embedding-rex.md#errors)
- [35. RMP in Rust](rust/rmp.md)
  <br>[A first service](rust/rmp.md#a-first-service) · [Connecting](rust/rmp.md#connecting) · [Sending requests](rust/rmp.md#sending-requests) · [Serving topics](rust/rmp.md#serving-topics) · [Warnings and errors](rust/rmp.md#warnings-and-errors) · [Slow work](rust/rmp.md#slow-work) · [Status](rust/rmp.md#status) · [TLS and secrets](rust/rmp.md#tls-and-secrets) · [Testing](rust/rmp.md#testing) · [Running under rata](rust/rmp.md#running-under-rata) · [API summary](rust/rmp.md#api-summary)

*C*

- [36. Getting started with C](c/getting-started.md)
  <br>[The library](c/getting-started.md#the-library) · [Installing](c/getting-started.md#installing) · [A first program](c/getting-started.md#a-first-program) · [Building](c/getting-started.md#building) · [Editors](c/getting-started.md#editors) · [Versions](c/getting-started.md#versions) · [Where next](c/getting-started.md#where-next)
- [37. RMP in C](c/rmp.md)
  <br>[A first service](c/rmp.md#a-first-service) · [Connecting](c/rmp.md#connecting) · [Sending requests](c/rmp.md#sending-requests) · [Serving topics](c/rmp.md#serving-topics) · [Warnings and errors](c/rmp.md#warnings-and-errors) · [Slow work](c/rmp.md#slow-work) · [Status](c/rmp.md#status) · [TLS and secrets](c/rmp.md#tls-and-secrets) · [Testing](c/rmp.md#testing) · [Running under rata](c/rmp.md#running-under-rata) · [API summary](c/rmp.md#api-summary)

*C++*

- [38. Getting started with C++](cpp/getting-started.md)
  <br>[The library](cpp/getting-started.md#the-library) · [Installing](cpp/getting-started.md#installing) · [A first program](cpp/getting-started.md#a-first-program) · [Building](cpp/getting-started.md#building) · [Editors](cpp/getting-started.md#editors) · [Versions](cpp/getting-started.md#versions) · [Where next](cpp/getting-started.md#where-next)
- [39. RMP in C++](cpp/rmp.md)
  <br>[A first service](cpp/rmp.md#a-first-service) · [Connecting](cpp/rmp.md#connecting) · [Sending requests](cpp/rmp.md#sending-requests) · [Serving topics](cpp/rmp.md#serving-topics) · [Warnings and errors](cpp/rmp.md#warnings-and-errors) · [Slow work](cpp/rmp.md#slow-work) · [Status](cpp/rmp.md#status) · [TLS and secrets](cpp/rmp.md#tls-and-secrets) · [Testing](cpp/rmp.md#testing) · [Running under rata](cpp/rmp.md#running-under-rata) · [API summary](cpp/rmp.md#api-summary)

*Python*

- [40. Getting started with Python](python/getting-started.md)
  <br>[The library](python/getting-started.md#the-library) · [Requirements](python/getting-started.md#requirements) · [Installing](python/getting-started.md#installing) · [The rata install](python/getting-started.md#the-rata-install) · [A first program](python/getting-started.md#a-first-program) · [A project](python/getting-started.md#a-project) · [Types and editors](python/getting-started.md#types-and-editors) · [Testing](python/getting-started.md#testing) · [Going further](python/getting-started.md#going-further)
- [41. RMP in Python](python/rmp.md)
  <br>[A first service](python/rmp.md#a-first-service) · [Connecting](python/rmp.md#connecting) · [Sending requests](python/rmp.md#sending-requests) · [Serving topics](python/rmp.md#serving-topics) · [Warnings and errors](python/rmp.md#warnings-and-errors) · [Slow work](python/rmp.md#slow-work) · [Status](python/rmp.md#status) · [TLS and secrets](python/rmp.md#tls-and-secrets) · [Testing](python/rmp.md#testing) · [Running under rata](python/rmp.md#running-under-rata) · [API summary](python/rmp.md#api-summary)

*JavaScript*

- [42. Getting started with JavaScript](js/getting-started.md)
  <br>[Requirements](js/getting-started.md#requirements) · [Installing](js/getting-started.md#installing) · [A first program](js/getting-started.md#a-first-program) · [The project](js/getting-started.md#the-project) · [ES modules and CommonJS](js/getting-started.md#es-modules-and-commonjs) · [TypeScript](js/getting-started.md#typescript) · [Browsers and bundlers](js/getting-started.md#browsers-and-bundlers) · [Testing](js/getting-started.md#testing) · [Where next](js/getting-started.md#where-next)
- [43. RMP in JavaScript](js/rmp.md)
  <br>[A first service](js/rmp.md#a-first-service) · [Connecting](js/rmp.md#connecting) · [Sending requests](js/rmp.md#sending-requests) · [Serving topics](js/rmp.md#serving-topics) · [Warnings and errors](js/rmp.md#warnings-and-errors) · [Slow work](js/rmp.md#slow-work) · [Status](js/rmp.md#status) · [TLS and secrets](js/rmp.md#tls-and-secrets) · [Testing](js/rmp.md#testing) · [Running under rata](js/rmp.md#running-under-rata) · [API summary](js/rmp.md#api-summary)

*Java*

- [44. Getting started with Java](java/getting-started.md)
  <br>[What you need](java/getting-started.md#what-you-need) · [Adding the library](java/getting-started.md#adding-the-library) · [In your IDE](java/getting-started.md#in-your-ide) · [RATA](java/getting-started.md#rata) · [A first program](java/getting-started.md#a-first-program) · [Testing](java/getting-started.md#testing) · [Where next](java/getting-started.md#where-next)
- [45. RMP in Java](java/rmp.md)
  <br>[A first service](java/rmp.md#a-first-service) · [Connecting](java/rmp.md#connecting) · [Sending requests](java/rmp.md#sending-requests) · [Serving topics](java/rmp.md#serving-topics) · [Warnings and errors](java/rmp.md#warnings-and-errors) · [Slow work](java/rmp.md#slow-work) · [Status](java/rmp.md#status) · [TLS and secrets](java/rmp.md#tls-and-secrets) · [Testing](java/rmp.md#testing) · [Running under rata](java/rmp.md#running-under-rata) · [API summary](java/rmp.md#api-summary)

*RMP in depth (all languages)*

- [46. The PRICES example](rmp/prices.md)
  <br>[How the chapters fit together](rmp/prices.md#how-the-chapters-fit-together) · [PRICES](rmp/prices.md#prices)
- [47. Connecting](rmp/connecting.md)
  <br>[Connection lifetime](rmp/connecting.md#connection-lifetime) · [Threads](rmp/connecting.md#threads)
- [48. Sending requests](rmp/sending-requests.md)
- [49. Serving topics](rmp/serving-topics.md)
- [50. Warnings and errors](rmp/warnings-and-errors.md)
- [51. Slow work](rmp/slow-work.md)
- [52. Reporting status](rmp/status.md)
  <br>[Answering](rmp/status.md#answering) · [Asking](rmp/status.md#asking)
- [53. Testing a service](rmp/testing.md)
- [54. Running your service under rata](rmp/running-under-rata.md)
  <br>[Deploying](rmp/running-under-rata.md#deploying) · [What the program must do](rmp/running-under-rata.md#what-the-program-must-do) · [On other hosts](rmp/running-under-rata.md#on-other-hosts)
<!-- /part-contents -->

<!-- nav -->
[← 30. Trying services with rmp test](../rmp/rmp-test.md) · [Contents](../README.md) · [31. Developing with rata →](overview.md)
<!-- /nav -->
