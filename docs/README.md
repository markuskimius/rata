# The rata book

rata starts, stops, and monitors long-running services. Its monitor
records stats and sends alerts, its scheduler runs jobs, `rata archive`
keeps old logs in check, REX makes its configuration files templates, and
RMP lets programs, rata's own and yours, ask each other for things.

This book explains all of it. The [preface](preface.md) says how it is
organized and how to read it; [Part I](intro/README.md) is the place to
start.

## Contents

<!-- toc -->
- [Preface](preface.md)

**[Part I. Introducing rata](intro/README.md)**

- [1. What rata is](intro/what-is-rata.md)
- [2. Installing rata](intro/installing.md)
- [3. A tour of rata](intro/tour.md)
- [4. A rata install](intro/install-layout.md)
- [5. Conventions](intro/conventions.md)

**[Part II. Running services](services/README.md)**

- [6. Configuring services](services/configuring.md)
- [7. Commands and processes](services/processes.md)
- [8. Starting and stopping](services/starting-and-stopping.md)
- [9. Services from other packages](services/packages.md)

**[Part III. Monitoring and alerts](monitoring/README.md)**

- [10. Watching with rata mon](monitoring/rata-mon.md)
- [11. Configuring the monitor](monitoring/configuring.md)
- [12. Health checks](monitoring/health-checks.md)
- [13. Notifications and the heartbeat](monitoring/notifications.md)
- [14. The CSV files](monitoring/csv-files.md)

**[Part IV. Scheduled jobs](jobs/README.md)**

- [15. Jobs and schedules](jobs/schedules.md)
- [16. How jobs run](jobs/how-jobs-run.md)
- [17. Managing jobs with rata job](jobs/rata-job.md)

**[Part V. Archiving](archive/README.md)**

- [18. Archive rules](archive/rules.md)
- [19. Running rata archive](archive/running.md)

**[Part VI. REX, the rata expression language](rex/README.md)**

- [20. A first look at REX](rex/tutorial.md)
- [21. Values and syntax](rex/values-and-syntax.md)
- [22. Operators, names, and scope](rex/operators-and-scope.md)
- [23. Functions](rex/functions.md)
- [24. TOML templates](rex/templates.md)
- [25. Errors](rex/errors.md)

**[Part VII. Messaging with RMP](rmp/README.md)**

- [26. What RMP is](rmp/concepts/introduction.md)
- [27. Connecting](rmp/concepts/connecting.md)
- [28. Sending requests](rmp/concepts/sending-requests.md)
- [29. Serving topics](rmp/concepts/serving-topics.md)
- [30. Warnings and errors](rmp/concepts/warnings-and-errors.md)
- [31. Slow work](rmp/concepts/slow-work.md)
- [32. Status](rmp/concepts/status.md)
- [33. TLS and secrets](rmp/concepts/tls-and-secrets.md)
- [34. Testing](rmp/concepts/testing.md)
- [35. Running under rata](rmp/concepts/running-under-rata.md)

**[Part VIII. RMP in your language](rmp/languages/README.md)**

- [36. Rust](rmp/languages/rust.md)
- [37. C](rmp/languages/c.md)
- [38. C++](rmp/languages/cpp.md)
- [39. Python](rmp/languages/python.md)
- [40. JavaScript](rmp/languages/js.md)
- [41. Java](rmp/languages/java.md)

**[Part IX. rata as a Rust library](library/README.md)**

- [42. The rata crate](library/crate.md)

**[Part X. Reference](reference/README.md)**

- [43. Commands](reference/commands.md)
- [44. service.toml](reference/service-toml.md)
- [45. monitor.toml](reference/monitor-toml.md)
- [46. cron.toml](reference/cron-toml.md)
- [47. archive.toml](reference/archive-toml.md)
- [48. Files and directories](reference/files.md)
- [49. Environment variables](reference/environment.md)
- [50. Exit codes](reference/exit-codes.md)
- [51. REX built-in functions](reference/rex-functions.md)
- [52. REX error codes](reference/rex-errors.md)
- [53. The RMP protocol](reference/rmp-protocol.md)
- [54. RMP errors a client sees](reference/rmp-errors.md)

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
