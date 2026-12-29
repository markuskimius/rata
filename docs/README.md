# The rata book

rata starts, stops, and monitors long-running services. Its monitor
records stats and sends alerts, its scheduler runs jobs, `rata archive`
keeps old logs in check, REX makes its configuration files templates, and
RMP lets programs, rata's own and yours, ask each other for things.

This book explains all of it, in five parts: [Rata
Basics](basics/README.md), for running services with rata;
[REX](rex/README.md), the language of its config templates;
[RMP](rmp/README.md), its messaging protocol; [Developing with
Rata](develop/README.md), for programmers; and the
[References](reference/README.md). The [preface](preface.md) says how it is
organized and how to read it; [Getting started](intro/README.md) is the
place to start.

## Contents

<!-- toc -->
- [Preface](preface.md)

**[Part I. Rata Basics](basics/README.md)**

*[Getting started](intro/README.md)*

- [1. What rata is](intro/what-is-rata.md)
- [2. Installing rata](intro/installing.md)
- [3. A tour of rata](intro/tour.md)
- [4. A rata install](intro/install-layout.md)
- [5. Conventions](intro/conventions.md)

*[Services](services/README.md)*

- [6. Configuring services](services/configuring.md)
- [7. Commands and processes](services/processes.md)
- [8. Starting and stopping](services/starting-and-stopping.md)
- [9. Services from other packages](services/packages.md)

*[Monitoring and alerts](monitoring/README.md)*

- [10. Watching with rata mon](monitoring/rata-mon.md)
- [11. Configuring the monitor](monitoring/configuring.md)
- [12. Health checks](monitoring/health-checks.md)
- [13. Notifications and the heartbeat](monitoring/notifications.md)
- [14. The CSV files](monitoring/csv-files.md)

*[Scheduled jobs](jobs/README.md)*

- [15. Jobs and schedules](jobs/schedules.md)
- [16. How jobs run](jobs/how-jobs-run.md)
- [17. Managing jobs with rata job](jobs/rata-job.md)

*[Archiving](archive/README.md)*

- [18. Archive rules](archive/rules.md)
- [19. Running rata archive](archive/running.md)

**[Part II. The Rata Expression Language (REX)](rex/README.md)**

- [20. A first look at REX](rex/tutorial.md)
- [21. Values and syntax](rex/values-and-syntax.md)
- [22. Operators, names, and scope](rex/operators-and-scope.md)
- [23. Functions](rex/functions.md)
- [24. TOML templates](rex/templates.md)
- [25. Errors](rex/errors.md)

**[Part III. The Rata Messaging Protocol (RMP)](rmp/README.md)**

- [26. What RMP is](rmp/what-is-rmp.md)
- [27. RMP services in a rata install](rmp/services.md)
- [28. The status topic](rmp/status.md)
- [29. TLS and secrets](rmp/tls-and-secrets.md)
- [30. Trying services with rmp test](rmp/rmp-test.md)

**[Part IV. Developing with Rata](develop/README.md)**

*Overview*

- [31. Developing with rata](develop/overview.md)

*Rust*

- [32. Getting started with Rust](develop/rust/getting-started.md)
- [33. The rata crate](develop/rust/crate.md)
- [34. The node in a cluster](develop/rust/cluster.md)
- [35. Embedding REX](develop/rust/embedding-rex.md)
- [36. RMP in Rust](develop/rust/rmp.md)

*C*

- [37. Getting started with C](develop/c/getting-started.md)
- [38. The install and its services](develop/c/install-and-services.md)
- [39. The monitor and jobs](develop/c/monitor-and-jobs.md)
- [40. Evaluating REX](develop/c/rex.md)
- [41. RMP in C](develop/c/rmp.md)

*C++*

- [42. Getting started with C++](develop/cpp/getting-started.md)
- [43. The install and its services](develop/cpp/install-and-services.md)
- [44. The monitor and jobs](develop/cpp/monitor-and-jobs.md)
- [45. Evaluating REX](develop/cpp/rex.md)
- [46. RMP in C++](develop/cpp/rmp.md)

*Python*

- [47. Getting started with Python](develop/python/getting-started.md)
- [48. The install and its services](develop/python/install-and-services.md)
- [49. The monitor and jobs](develop/python/monitor-and-jobs.md)
- [50. Evaluating REX](develop/python/rex.md)
- [51. RMP in Python](develop/python/rmp.md)

*JavaScript*

- [52. Getting started with JavaScript](develop/js/getting-started.md)
- [53. The install and its services](develop/js/install-and-services.md)
- [54. The monitor and jobs](develop/js/monitor-and-jobs.md)
- [55. Evaluating REX](develop/js/rex.md)
- [56. RMP in JavaScript](develop/js/rmp.md)

*Java*

- [57. Getting started with Java](develop/java/getting-started.md)
- [58. The install and its services](develop/java/install-and-services.md)
- [59. The monitor and jobs](develop/java/monitor-and-jobs.md)
- [60. Evaluating REX](develop/java/rex.md)
- [61. RMP in Java](develop/java/rmp.md)

*RMP in depth (all languages)*

- [62. The PRICES example](develop/rmp/prices.md)
- [63. Connecting](develop/rmp/connecting.md)
- [64. Sending requests](develop/rmp/sending-requests.md)
- [65. Serving topics](develop/rmp/serving-topics.md)
- [66. Warnings and errors](develop/rmp/warnings-and-errors.md)
- [67. Slow work](develop/rmp/slow-work.md)
- [68. Reporting status](develop/rmp/status.md)
- [69. Testing a service](develop/rmp/testing.md)
- [70. Running your service under rata](develop/rmp/running-under-rata.md)

**[Part V. References](reference/README.md)**

- [71. Commands](reference/commands.md)
- [72. service.toml](reference/service-toml.md)
- [73. monitor.toml](reference/monitor-toml.md)
- [74. cron.toml](reference/cron-toml.md)
- [75. archive.toml](reference/archive-toml.md)
- [76. cluster.toml](reference/cluster-toml.md)
- [77. Files and directories](reference/files.md)
- [78. Environment variables](reference/environment.md)
- [79. Exit codes](reference/exit-codes.md)
- [80. REX built-in functions](reference/rex-functions.md)
- [81. REX error codes](reference/rex-errors.md)
- [82. The RMP protocol](reference/rmp-protocol.md)
- [83. RMP errors a client sees](reference/rmp-errors.md)

**Appendices**

- [Appendix A. Upgrading](upgrading.md)
- [Appendix B. Design: health checks, system status, and alerts](design/alerts.md)
- [Appendix C. Design: scheduled jobs (RATA_CRON)](design/cron.md)
- [Appendix D. Design: rex and `rata install`](design/rex.md)
- [Appendix E. Design: RMP, the rata messaging protocol](design/rmp.md)
- [Appendix F. Design: clusters, roles, and failover](design/cluster.md)
- [Appendix G. Contributing](contributing.md)
- [Appendix H. Glossary](glossary.md)
- [Appendix I. Index](term-index.md)
<!-- /toc -->
