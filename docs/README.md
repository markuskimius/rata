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

*Programming with RMP*

- [31. The PRICES example](develop/rmp/prices.md)
- [32. Connecting](develop/rmp/connecting.md)
- [33. Sending requests](develop/rmp/sending-requests.md)
- [34. Serving topics](develop/rmp/serving-topics.md)
- [35. Warnings and errors](develop/rmp/warnings-and-errors.md)
- [36. Slow work](develop/rmp/slow-work.md)
- [37. Reporting status](develop/rmp/status.md)
- [38. Testing a service](develop/rmp/testing.md)
- [39. Running your service under rata](develop/rmp/running-under-rata.md)

*Rust*

- [40. RMP in Rust](develop/languages/rust.md)
- [41. The rata crate](develop/rust/crate.md)
- [42. Embedding REX](develop/rust/embedding-rex.md)

*C*

- [43. RMP in C](develop/languages/c.md)

*C++*

- [44. RMP in C++](develop/languages/cpp.md)

*Python*

- [45. RMP in Python](develop/languages/python.md)

*JavaScript*

- [46. RMP in JavaScript](develop/languages/js.md)

*Java*

- [47. RMP in Java](develop/languages/java.md)

**[Part V. References](reference/README.md)**

- [48. Commands](reference/commands.md)
- [49. service.toml](reference/service-toml.md)
- [50. monitor.toml](reference/monitor-toml.md)
- [51. cron.toml](reference/cron-toml.md)
- [52. archive.toml](reference/archive-toml.md)
- [53. Files and directories](reference/files.md)
- [54. Environment variables](reference/environment.md)
- [55. Exit codes](reference/exit-codes.md)
- [56. REX built-in functions](reference/rex-functions.md)
- [57. REX error codes](reference/rex-errors.md)
- [58. The RMP protocol](reference/rmp-protocol.md)
- [59. RMP errors a client sees](reference/rmp-errors.md)

**Appendices**

- [Appendix A. Upgrading](upgrading.md)
- [Appendix B. Design: health checks, system status, and alerts](design/alerts.md)
- [Appendix C. Design: scheduled jobs (RATA_CRON)](design/cron.md)
- [Appendix D. Design: rex and `rata install`](design/rex.md)
- [Appendix E. Design: RMP, the rata messaging protocol](design/rmp.md)
- [Appendix F. Contributing](contributing.md)
- [Appendix G. Glossary](glossary.md)
- [Appendix H. Index](term-index.md)
<!-- /toc -->
