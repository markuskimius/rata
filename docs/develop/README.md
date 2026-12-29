# Part IV. Developing with Rata

<!-- nav -->
[← 37. Trying services with rmp test](../rmp/rmp-test.md) · [Contents](../README.md) · [38. Developing with rata →](overview.md)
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

- [38. Developing with rata](overview.md)
  <br>[The libraries](overview.md#the-libraries) · [What each one offers](overview.md#what-each-one-offers) · [The first program](overview.md#the-first-program) · [Where next](overview.md#where-next)

*Rust*

- [39. Getting started with Rust](rust/getting-started.md)
  <br>[The crate](rust/getting-started.md#the-crate) · [Requirements](rust/getting-started.md#requirements) · [A project](rust/getting-started.md#a-project) · [The rata install](rust/getting-started.md#the-rata-install) · [A first program](rust/getting-started.md#a-first-program) · [Building and running](rust/getting-started.md#building-and-running) · [Testing](rust/getting-started.md#testing) · [Editors](rust/getting-started.md#editors) · [Documentation](rust/getting-started.md#documentation) · [Next](rust/getting-started.md#next)
- [40. The rata crate](rust/crate.md)
  <br>[Adding it](rust/crate.md#adding-it) · [Features](rust/crate.md#features) · [What each module offers](rust/crate.md#what-each-module-offers) · [Errors](rust/crate.md#errors) · [An example](rust/crate.md#an-example) · [REX](rust/crate.md#rex) · [RMP](rust/crate.md#rmp)
- [41. The node in a cluster](rust/cluster.md)
  <br>[The node's state](rust/cluster.md#the-nodes-state) · [Where a service runs](rust/cluster.md#where-a-service-runs) · [Waiting for a change](rust/cluster.md#waiting-for-a-change) · [Reporting a failure](rust/cluster.md#reporting-a-failure) · [The node's commands](rust/cluster.md#the-nodes-commands) · [The program](rust/cluster.md#the-program) · [API summary](rust/cluster.md#api-summary)
- [42. Embedding REX](rust/embedding-rex.md)
  <br>[An example](rust/embedding-rex.md#an-example) · [The environment](rust/embedding-rex.md#the-environment) · [Values](rust/embedding-rex.md#values) · [Templates](rust/embedding-rex.md#templates) · [Files, system functions, and limits](rust/embedding-rex.md#files-system-functions-and-limits) · [Errors](rust/embedding-rex.md#errors)
- [43. RMP in Rust](rust/rmp.md)
  <br>[A first service](rust/rmp.md#a-first-service) · [Connecting](rust/rmp.md#connecting) · [Sending requests](rust/rmp.md#sending-requests) · [Serving topics](rust/rmp.md#serving-topics) · [Warnings and errors](rust/rmp.md#warnings-and-errors) · [Slow work](rust/rmp.md#slow-work) · [Status](rust/rmp.md#status) · [TLS and secrets](rust/rmp.md#tls-and-secrets) · [Testing](rust/rmp.md#testing) · [Running under rata](rust/rmp.md#running-under-rata) · [In a cluster](rust/rmp.md#in-a-cluster) · [API summary](rust/rmp.md#api-summary)

*C*

- [44. Getting started with C](c/getting-started.md)
  <br>[The library](c/getting-started.md#the-library) · [Installing](c/getting-started.md#installing) · [A first program](c/getting-started.md#a-first-program) · [Building](c/getting-started.md#building) · [Editors](c/getting-started.md#editors) · [Versions](c/getting-started.md#versions) · [Where next](c/getting-started.md#where-next)
- [45. The install and its services](c/install-and-services.md)
  <br>[Opening an install](c/install-and-services.md#opening-an-install) · [Services and remote services](c/install-and-services.md#services-and-remote-services) · [Which services are running](c/install-and-services.md#which-services-are-running) · [Starting and stopping](c/install-and-services.md#starting-and-stopping) · [The program](c/install-and-services.md#the-program) · [API summary](c/install-and-services.md#api-summary)
- [46. The monitor and jobs](c/monitor-and-jobs.md)
  <br>[The system's health](c/monitor-and-jobs.md#the-systems-health) · [Timestamps](c/monitor-and-jobs.md#timestamps) · [Jobs](c/monitor-and-jobs.md#jobs) · [Running a job](c/monitor-and-jobs.md#running-a-job) · [Stopping a job](c/monitor-and-jobs.md#stopping-a-job) · [The program](c/monitor-and-jobs.md#the-program) · [API summary](c/monitor-and-jobs.md#api-summary)
- [47. The node in a cluster](c/cluster.md)
  <br>[The node's state](c/cluster.md#the-nodes-state) · [Where a service runs](c/cluster.md#where-a-service-runs) · [Waiting for a change](c/cluster.md#waiting-for-a-change) · [Reporting a failure](c/cluster.md#reporting-a-failure) · [The node's commands](c/cluster.md#the-nodes-commands) · [The program](c/cluster.md#the-program) · [API summary](c/cluster.md#api-summary)
- [48. Evaluating REX](c/rex.md)
  <br>[An environment](c/rex.md#an-environment) · [Evaluating an expression](c/rex.md#evaluating-an-expression) · [Rendering a template](c/rex.md#rendering-a-template) · [Errors](c/rex.md#errors) · [Files, system functions, and limits](c/rex.md#files-system-functions-and-limits) · [The program](c/rex.md#the-program) · [API summary](c/rex.md#api-summary)
- [49. RMP in C](c/rmp.md)
  <br>[A first service](c/rmp.md#a-first-service) · [Connecting](c/rmp.md#connecting) · [Sending requests](c/rmp.md#sending-requests) · [Serving topics](c/rmp.md#serving-topics) · [Warnings and errors](c/rmp.md#warnings-and-errors) · [Slow work](c/rmp.md#slow-work) · [Status](c/rmp.md#status) · [TLS and secrets](c/rmp.md#tls-and-secrets) · [Testing](c/rmp.md#testing) · [Running under rata](c/rmp.md#running-under-rata) · [In a cluster](c/rmp.md#in-a-cluster) · [API summary](c/rmp.md#api-summary)

*C++*

- [50. Getting started with C++](cpp/getting-started.md)
  <br>[The library](cpp/getting-started.md#the-library) · [Installing](cpp/getting-started.md#installing) · [A first program](cpp/getting-started.md#a-first-program) · [Building](cpp/getting-started.md#building) · [Editors](cpp/getting-started.md#editors) · [Versions](cpp/getting-started.md#versions) · [Where next](cpp/getting-started.md#where-next)
- [51. The install and its services](cpp/install-and-services.md)
  <br>[Opening an install](cpp/install-and-services.md#opening-an-install) · [Services and remote services](cpp/install-and-services.md#services-and-remote-services) · [Which services are running](cpp/install-and-services.md#which-services-are-running) · [Starting and stopping](cpp/install-and-services.md#starting-and-stopping) · [The program](cpp/install-and-services.md#the-program) · [API summary](cpp/install-and-services.md#api-summary)
- [52. The monitor and jobs](cpp/monitor-and-jobs.md)
  <br>[The system's health](cpp/monitor-and-jobs.md#the-systems-health) · [Timestamps](cpp/monitor-and-jobs.md#timestamps) · [Jobs](cpp/monitor-and-jobs.md#jobs) · [Running a job](cpp/monitor-and-jobs.md#running-a-job) · [Stopping a job](cpp/monitor-and-jobs.md#stopping-a-job) · [The program](cpp/monitor-and-jobs.md#the-program) · [API summary](cpp/monitor-and-jobs.md#api-summary)
- [53. The node in a cluster](cpp/cluster.md)
  <br>[The node's state](cpp/cluster.md#the-nodes-state) · [Where a service runs](cpp/cluster.md#where-a-service-runs) · [Waiting for a change](cpp/cluster.md#waiting-for-a-change) · [Reporting a failure](cpp/cluster.md#reporting-a-failure) · [The node's commands](cpp/cluster.md#the-nodes-commands) · [The program](cpp/cluster.md#the-program) · [API summary](cpp/cluster.md#api-summary)
- [54. Evaluating REX](cpp/rex.md)
  <br>[An environment](cpp/rex.md#an-environment) · [Evaluating an expression](cpp/rex.md#evaluating-an-expression) · [Rendering a template](cpp/rex.md#rendering-a-template) · [Errors](cpp/rex.md#errors) · [Files, system functions, and limits](cpp/rex.md#files-system-functions-and-limits) · [The program](cpp/rex.md#the-program) · [API summary](cpp/rex.md#api-summary)
- [55. RMP in C++](cpp/rmp.md)
  <br>[A first service](cpp/rmp.md#a-first-service) · [Connecting](cpp/rmp.md#connecting) · [Sending requests](cpp/rmp.md#sending-requests) · [Serving topics](cpp/rmp.md#serving-topics) · [Warnings and errors](cpp/rmp.md#warnings-and-errors) · [Slow work](cpp/rmp.md#slow-work) · [Status](cpp/rmp.md#status) · [TLS and secrets](cpp/rmp.md#tls-and-secrets) · [Testing](cpp/rmp.md#testing) · [Running under rata](cpp/rmp.md#running-under-rata) · [In a cluster](cpp/rmp.md#in-a-cluster) · [API summary](cpp/rmp.md#api-summary)

*Python*

- [56. Getting started with Python](python/getting-started.md)
  <br>[The library](python/getting-started.md#the-library) · [Requirements](python/getting-started.md#requirements) · [Installing](python/getting-started.md#installing) · [The rata install](python/getting-started.md#the-rata-install) · [A first program](python/getting-started.md#a-first-program) · [A project](python/getting-started.md#a-project) · [Types and editors](python/getting-started.md#types-and-editors) · [Testing](python/getting-started.md#testing) · [Where next](python/getting-started.md#where-next)
- [57. The install and its services](python/install-and-services.md)
  <br>[Opening an install](python/install-and-services.md#opening-an-install) · [Services and remote services](python/install-and-services.md#services-and-remote-services) · [Which services are running](python/install-and-services.md#which-services-are-running) · [Starting and stopping](python/install-and-services.md#starting-and-stopping) · [The program](python/install-and-services.md#the-program) · [API summary](python/install-and-services.md#api-summary)
- [58. The monitor and jobs](python/monitor-and-jobs.md)
  <br>[The system's health](python/monitor-and-jobs.md#the-systems-health) · [Timestamps](python/monitor-and-jobs.md#timestamps) · [Jobs](python/monitor-and-jobs.md#jobs) · [Running a job](python/monitor-and-jobs.md#running-a-job) · [Stopping a job](python/monitor-and-jobs.md#stopping-a-job) · [The program](python/monitor-and-jobs.md#the-program) · [API summary](python/monitor-and-jobs.md#api-summary)
- [59. The node in a cluster](python/cluster.md)
  <br>[The node's state](python/cluster.md#the-nodes-state) · [Where a service runs](python/cluster.md#where-a-service-runs) · [Waiting for a change](python/cluster.md#waiting-for-a-change) · [Reporting a failure](python/cluster.md#reporting-a-failure) · [The node's commands](python/cluster.md#the-nodes-commands) · [The program](python/cluster.md#the-program) · [API summary](python/cluster.md#api-summary)
- [60. Evaluating REX](python/rex.md)
  <br>[An environment](python/rex.md#an-environment) · [Evaluating an expression](python/rex.md#evaluating-an-expression) · [Rendering a template](python/rex.md#rendering-a-template) · [Errors](python/rex.md#errors) · [Files, system functions, and limits](python/rex.md#files-system-functions-and-limits) · [The program](python/rex.md#the-program) · [API summary](python/rex.md#api-summary)
- [61. RMP in Python](python/rmp.md)
  <br>[A first service](python/rmp.md#a-first-service) · [Connecting](python/rmp.md#connecting) · [Sending requests](python/rmp.md#sending-requests) · [Serving topics](python/rmp.md#serving-topics) · [Warnings and errors](python/rmp.md#warnings-and-errors) · [Slow work](python/rmp.md#slow-work) · [Status](python/rmp.md#status) · [TLS and secrets](python/rmp.md#tls-and-secrets) · [Testing](python/rmp.md#testing) · [Running under rata](python/rmp.md#running-under-rata) · [In a cluster](python/rmp.md#in-a-cluster) · [API summary](python/rmp.md#api-summary)

*JavaScript*

- [62. Getting started with JavaScript](js/getting-started.md)
  <br>[The library](js/getting-started.md#the-library) · [Requirements](js/getting-started.md#requirements) · [Installing](js/getting-started.md#installing) · [A first program](js/getting-started.md#a-first-program) · [The project](js/getting-started.md#the-project) · [ES modules and CommonJS](js/getting-started.md#es-modules-and-commonjs) · [TypeScript](js/getting-started.md#typescript) · [Browsers and bundlers](js/getting-started.md#browsers-and-bundlers) · [Testing](js/getting-started.md#testing) · [Where next](js/getting-started.md#where-next)
- [63. The install and its services](js/install-and-services.md)
  <br>[Opening an install](js/install-and-services.md#opening-an-install) · [Services and remote services](js/install-and-services.md#services-and-remote-services) · [Which services are running](js/install-and-services.md#which-services-are-running) · [Starting and stopping](js/install-and-services.md#starting-and-stopping) · [The program](js/install-and-services.md#the-program) · [API summary](js/install-and-services.md#api-summary)
- [64. The monitor and jobs](js/monitor-and-jobs.md)
  <br>[The system's health](js/monitor-and-jobs.md#the-systems-health) · [Timestamps](js/monitor-and-jobs.md#timestamps) · [Jobs](js/monitor-and-jobs.md#jobs) · [Running a job](js/monitor-and-jobs.md#running-a-job) · [Stopping a job](js/monitor-and-jobs.md#stopping-a-job) · [The program](js/monitor-and-jobs.md#the-program) · [API summary](js/monitor-and-jobs.md#api-summary)
- [65. The node in a cluster](js/cluster.md)
  <br>[The node's state](js/cluster.md#the-nodes-state) · [Where a service runs](js/cluster.md#where-a-service-runs) · [Waiting for a change](js/cluster.md#waiting-for-a-change) · [Reporting a failure](js/cluster.md#reporting-a-failure) · [The node's commands](js/cluster.md#the-nodes-commands) · [The program](js/cluster.md#the-program) · [API summary](js/cluster.md#api-summary)
- [66. Evaluating REX](js/rex.md)
  <br>[An environment](js/rex.md#an-environment) · [Evaluating an expression](js/rex.md#evaluating-an-expression) · [Rendering a template](js/rex.md#rendering-a-template) · [Errors](js/rex.md#errors) · [Files, system functions, and limits](js/rex.md#files-system-functions-and-limits) · [The program](js/rex.md#the-program) · [API summary](js/rex.md#api-summary)
- [67. RMP in JavaScript](js/rmp.md)
  <br>[A first service](js/rmp.md#a-first-service) · [Connecting](js/rmp.md#connecting) · [Sending requests](js/rmp.md#sending-requests) · [Serving topics](js/rmp.md#serving-topics) · [Warnings and errors](js/rmp.md#warnings-and-errors) · [Slow work](js/rmp.md#slow-work) · [Status](js/rmp.md#status) · [TLS and secrets](js/rmp.md#tls-and-secrets) · [Testing](js/rmp.md#testing) · [Running under rata](js/rmp.md#running-under-rata) · [In a cluster](js/rmp.md#in-a-cluster) · [API summary](js/rmp.md#api-summary)

*Java*

- [68. Getting started with Java](java/getting-started.md)
  <br>[The library](java/getting-started.md#the-library) · [Requirements](java/getting-started.md#requirements) · [Adding the library](java/getting-started.md#adding-the-library) · [The native libraries](java/getting-started.md#the-native-libraries) · [RATA](java/getting-started.md#rata) · [A first program](java/getting-started.md#a-first-program) · [Modules](java/getting-started.md#modules) · [In your IDE](java/getting-started.md#in-your-ide) · [Testing](java/getting-started.md#testing) · [Where next](java/getting-started.md#where-next)
- [69. The install and its services](java/install-and-services.md)
  <br>[Opening an install](java/install-and-services.md#opening-an-install) · [Services and remote services](java/install-and-services.md#services-and-remote-services) · [Which services are running](java/install-and-services.md#which-services-are-running) · [Starting and stopping](java/install-and-services.md#starting-and-stopping) · [The program](java/install-and-services.md#the-program) · [API summary](java/install-and-services.md#api-summary)
- [70. The monitor and jobs](java/monitor-and-jobs.md)
  <br>[The system's health](java/monitor-and-jobs.md#the-systems-health) · [Timestamps](java/monitor-and-jobs.md#timestamps) · [Jobs](java/monitor-and-jobs.md#jobs) · [Running a job](java/monitor-and-jobs.md#running-a-job) · [Stopping a job](java/monitor-and-jobs.md#stopping-a-job) · [The program](java/monitor-and-jobs.md#the-program) · [API summary](java/monitor-and-jobs.md#api-summary)
- [71. The node in a cluster](java/cluster.md)
  <br>[The node's state](java/cluster.md#the-nodes-state) · [Where a service runs](java/cluster.md#where-a-service-runs) · [Waiting for a change](java/cluster.md#waiting-for-a-change) · [Reporting a failure](java/cluster.md#reporting-a-failure) · [The node's commands](java/cluster.md#the-nodes-commands) · [The program](java/cluster.md#the-program) · [API summary](java/cluster.md#api-summary)
- [72. Evaluating REX](java/rex.md)
  <br>[An environment](java/rex.md#an-environment) · [Evaluating an expression](java/rex.md#evaluating-an-expression) · [Rendering a template](java/rex.md#rendering-a-template) · [Errors](java/rex.md#errors) · [Files, system functions, and limits](java/rex.md#files-system-functions-and-limits) · [The program](java/rex.md#the-program) · [API summary](java/rex.md#api-summary)
- [73. RMP in Java](java/rmp.md)
  <br>[A first service](java/rmp.md#a-first-service) · [Connecting](java/rmp.md#connecting) · [Sending requests](java/rmp.md#sending-requests) · [Serving topics](java/rmp.md#serving-topics) · [Warnings and errors](java/rmp.md#warnings-and-errors) · [Slow work](java/rmp.md#slow-work) · [Status](java/rmp.md#status) · [TLS and secrets](java/rmp.md#tls-and-secrets) · [Testing](java/rmp.md#testing) · [Running under rata](java/rmp.md#running-under-rata) · [In a cluster](java/rmp.md#in-a-cluster) · [API summary](java/rmp.md#api-summary)

*RMP in depth (all languages)*

- [74. The PRICES example](rmp/prices.md)
  <br>[How the chapters fit together](rmp/prices.md#how-the-chapters-fit-together) · [PRICES](rmp/prices.md#prices)
- [75. Connecting](rmp/connecting.md)
  <br>[Connection lifetime](rmp/connecting.md#connection-lifetime) · [Threads](rmp/connecting.md#threads)
- [76. Sending requests](rmp/sending-requests.md)
- [77. Serving topics](rmp/serving-topics.md)
- [78. Warnings and errors](rmp/warnings-and-errors.md)
- [79. Slow work](rmp/slow-work.md)
- [80. Reporting status](rmp/status.md)
  <br>[Answering](rmp/status.md#answering) · [Asking](rmp/status.md#asking)
- [81. Testing a service](rmp/testing.md)
- [82. Running your service under rata](rmp/running-under-rata.md)
  <br>[Deploying](rmp/running-under-rata.md#deploying) · [What the program must do](rmp/running-under-rata.md#what-the-program-must-do) · [On other hosts](rmp/running-under-rata.md#on-other-hosts)
- [83. Following the primary](rmp/following-the-primary.md)
  <br>[What a client wants](rmp/following-the-primary.md#what-a-client-wants) · [What a server says](rmp/following-the-primary.md#what-a-server-says) · [Reconnecting](rmp/following-the-primary.md#reconnecting) · [Topics only the primary serves](rmp/following-the-primary.md#topics-only-the-primary-serves)
<!-- /part-contents -->

<!-- nav -->
[← 37. Trying services with rmp test](../rmp/rmp-test.md) · [Contents](../README.md) · [38. Developing with rata →](overview.md)
<!-- /nav -->
