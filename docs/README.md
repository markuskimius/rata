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

*[Clusters](clusters/README.md)*

- [20. Roles and states](clusters/roles-and-states.md)
- [21. Setting up a cluster](clusters/setting-up.md)
- [22. Starting and stopping a node](clusters/starting-and-stopping.md)
- [23. Failing over](clusters/failover.md)
- [24. Promoting a tertiary](clusters/promotion.md)
- [25. Services and jobs in a cluster](clusters/services-and-jobs.md)
- [26. Watching a cluster](clusters/watching.md)

**[Part II. The Rata Expression Language (REX)](rex/README.md)**

- [27. A first look at REX](rex/tutorial.md)
- [28. Values and syntax](rex/values-and-syntax.md)
- [29. Operators, names, and scope](rex/operators-and-scope.md)
- [30. Functions](rex/functions.md)
- [31. TOML templates](rex/templates.md)
- [32. Errors](rex/errors.md)

**[Part III. The Rata Messaging Protocol (RMP)](rmp/README.md)**

- [33. What RMP is](rmp/what-is-rmp.md)
- [34. RMP services in a rata install](rmp/services.md)
- [35. The status topic](rmp/status.md)
- [36. TLS and secrets](rmp/tls-and-secrets.md)
- [37. Trying services with rmp test](rmp/rmp-test.md)

**[Part IV. Developing with Rata](develop/README.md)**

*Overview*

- [38. Developing with rata](develop/overview.md)

*Rust*

- [39. Getting started with Rust](develop/rust/getting-started.md)
- [40. The rata crate](develop/rust/crate.md)
- [41. The node in a cluster](develop/rust/cluster.md)
- [42. Embedding REX](develop/rust/embedding-rex.md)
- [43. RMP in Rust](develop/rust/rmp.md)

*C*

- [44. Getting started with C](develop/c/getting-started.md)
- [45. The install and its services](develop/c/install-and-services.md)
- [46. The monitor and jobs](develop/c/monitor-and-jobs.md)
- [47. The node in a cluster](develop/c/cluster.md)
- [48. Evaluating REX](develop/c/rex.md)
- [49. RMP in C](develop/c/rmp.md)

*C++*

- [50. Getting started with C++](develop/cpp/getting-started.md)
- [51. The install and its services](develop/cpp/install-and-services.md)
- [52. The monitor and jobs](develop/cpp/monitor-and-jobs.md)
- [53. The node in a cluster](develop/cpp/cluster.md)
- [54. Evaluating REX](develop/cpp/rex.md)
- [55. RMP in C++](develop/cpp/rmp.md)

*Python*

- [56. Getting started with Python](develop/python/getting-started.md)
- [57. The install and its services](develop/python/install-and-services.md)
- [58. The monitor and jobs](develop/python/monitor-and-jobs.md)
- [59. The node in a cluster](develop/python/cluster.md)
- [60. Evaluating REX](develop/python/rex.md)
- [61. RMP in Python](develop/python/rmp.md)

*JavaScript*

- [62. Getting started with JavaScript](develop/js/getting-started.md)
- [63. The install and its services](develop/js/install-and-services.md)
- [64. The monitor and jobs](develop/js/monitor-and-jobs.md)
- [65. The node in a cluster](develop/js/cluster.md)
- [66. Evaluating REX](develop/js/rex.md)
- [67. RMP in JavaScript](develop/js/rmp.md)

*Java*

- [68. Getting started with Java](develop/java/getting-started.md)
- [69. The install and its services](develop/java/install-and-services.md)
- [70. The monitor and jobs](develop/java/monitor-and-jobs.md)
- [71. The node in a cluster](develop/java/cluster.md)
- [72. Evaluating REX](develop/java/rex.md)
- [73. RMP in Java](develop/java/rmp.md)

*RMP in depth (all languages)*

- [74. The PRICES example](develop/rmp/prices.md)
- [75. Connecting](develop/rmp/connecting.md)
- [76. Sending requests](develop/rmp/sending-requests.md)
- [77. Serving topics](develop/rmp/serving-topics.md)
- [78. Warnings and errors](develop/rmp/warnings-and-errors.md)
- [79. Slow work](develop/rmp/slow-work.md)
- [80. Reporting status](develop/rmp/status.md)
- [81. Testing a service](develop/rmp/testing.md)
- [82. Running your service under rata](develop/rmp/running-under-rata.md)
- [83. Following the primary](develop/rmp/following-the-primary.md)

**[Part V. References](reference/README.md)**

- [84. Commands](reference/commands.md)
- [85. service.toml](reference/service-toml.md)
- [86. monitor.toml](reference/monitor-toml.md)
- [87. cron.toml](reference/cron-toml.md)
- [88. archive.toml](reference/archive-toml.md)
- [89. cluster.toml](reference/cluster-toml.md)
- [90. Files and directories](reference/files.md)
- [91. Environment variables](reference/environment.md)
- [92. Exit codes](reference/exit-codes.md)
- [93. REX built-in functions](reference/rex-functions.md)
- [94. REX error codes](reference/rex-errors.md)
- [95. The RMP protocol](reference/rmp-protocol.md)
- [96. RMP errors a client sees](reference/rmp-errors.md)
- [97. The monitor's topics](reference/monitor-topics.md)
- [98. The scheduler's topics](reference/cron-topics.md)
- [99. Messages between monitors](reference/cluster-messages.md)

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
