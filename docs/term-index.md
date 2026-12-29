# Appendix I. Index

<!-- nav -->
[← Appendix H. Glossary](glossary.md) · [Contents](README.md)
<!-- /nav -->

Where each term is explained. Terms in the [glossary](glossary.md) are
defined there too.

## A

- **Abort**: [Serving topics](develop/rmp/serving-topics.md), [protocol](reference/rmp-protocol.md#abort), [glossary](glossary.md#abort)
- **`--adopt`**: [A rata install](intro/install-layout.md#rata-install), [Packages](services/packages.md#files-rata-install-didnt-write)
- **Age**: [glossary](glossary.md#age)
- **API summary**: [Rust](develop/rust/rmp.md#api-summary), [C](develop/c/rmp.md#api-summary), [C++](develop/cpp/rmp.md#api-summary), [Python](develop/python/rmp.md#api-summary), [JavaScript](develop/js/rmp.md#api-summary), [Java](develop/java/rmp.md#api-summary)
- **Archive rule**: [glossary](glossary.md#archive-rule)
- **`archive.lock`**: [Running rata archive](archive/running.md#the-lock)
- **`archive.toml`**: [Archive rules](archive/rules.md)
- **asyncio**: [Python](develop/python/rmp.md#asyncio)
- **`auth_invalid`, `auth_required`**: [TLS and secrets](rmp/tls-and-secrets.md), [Errors a client sees](reference/rmp-errors.md), [protocol](reference/rmp-protocol.md#error-codes)

## B

- **Base port**: [Setting up a cluster](clusters/setting-up.md#ports-and-base-ports), [cluster.toml](reference/cluster-toml.md#ports), [glossary](glossary.md#base-port)
- **Block (REX)**: [glossary](glossary.md#block-rex)
- **Browsers**: [JavaScript](develop/js/rmp.md#browsers)
- **Built-in check**: [glossary](glossary.md#built-in-check)
- **Built-in topic**: [What RMP is](rmp/what-is-rmp.md#topics), [protocol](reference/rmp-protocol.md#built-in-topics), [glossary](glossary.md#built-in-topic)
- **`busy`**: [Slow work](develop/rmp/slow-work.md), [Errors a client sees](reference/rmp-errors.md)

## C

- **`cert_name`**: [Errors a client sees](reference/rmp-errors.md)
- **Certificate authority**: [TLS and secrets](rmp/tls-and-secrets.md), [glossary](glossary.md#certificate-authority)
- **Challenge**: [protocol](reference/rmp-protocol.md#challenge-and-response)
- **Check**: [glossary](glossary.md#check)
- **Checks**: [Warnings and errors](develop/rmp/warnings-and-errors.md), [glossary](glossary.md#checks)
- **Client**: [Connecting](develop/rmp/connecting.md), [Sending requests](develop/rmp/sending-requests.md), [glossary](glossary.md#client)
- **Close codes**: [protocol](reference/rmp-protocol.md#close-codes)
- **`closed`**: [Errors a client sees](reference/rmp-errors.md)
- **Cluster**: [Clusters](clusters/README.md), [design](design/cluster.md), [glossary](glossary.md#cluster)
- **Cluster port**: [Setting up a cluster](clusters/setting-up.md#the-cluster-port), [Messages between monitors](reference/cluster-messages.md), [glossary](glossary.md#cluster-port)
- **`cluster.json`**: [Files and directories](reference/files.md#clusterjson)
- **`cluster.peer`, `cluster.primary`**: [Watching a cluster](clusters/watching.md#health-checks), [monitor.toml](reference/monitor-toml.md#metrics)
- **`cluster.toml`**: [Setting up a cluster](clusters/setting-up.md), [reference](reference/cluster-toml.md)
- **CMake package**: [C](develop/c/getting-started.md#cmake), [C++](develop/cpp/getting-started.md#cmake), [glossary](glossary.md#cmake-package)
- **Code**: [Errors a client sees](reference/rmp-errors.md), [protocol](reference/rmp-protocol.md#error-codes), [glossary](glossary.md#code)
- **Config source**: [glossary](glossary.md#config-source)
- **Conformance suite**: [protocol](reference/rmp-protocol.md#conformance), [glossary](glossary.md#conformance-suite)
- **`connect_failed`**: [Errors a client sees](reference/rmp-errors.md)
- **Connecting**: [Connecting](develop/rmp/connecting.md), [Rust](develop/rust/rmp.md#connecting), [C](develop/c/rmp.md#connecting), [C++](develop/cpp/rmp.md#connecting), [Python](develop/python/rmp.md#connecting), [JavaScript](develop/js/rmp.md#connecting), [Java](develop/java/rmp.md#connecting)
- **Connecting by name**: [RMP services in a rata install](rmp/services.md#settings-in-one-place), [Connecting](develop/rmp/connecting.md), [glossary](glossary.md#connecting-by-name)
- **`const`, `fn`**: [Operators and scope](rex/operators-and-scope.md), [Functions](rex/functions.md)
- **Content**: [What RMP is](rmp/what-is-rmp.md#requests-and-replies), [protocol](reference/rmp-protocol.md#request), [glossary](glossary.md#content)
- **Crashed (service)**: [glossary](glossary.md#crashed-service)
- **Cron expressions**: [Schedules](jobs/schedules.md#five-field-cron)
- **`cron.toml`**: [Schedules](jobs/schedules.md)
- **CSV files**: [CSV files](monitoring/csv-files.md)

## D

- **Daylight saving time**: [Schedules](jobs/schedules.md#time-and-runs-that-are-not-made-up), [Conventions](intro/conventions.md#the-rata-datetime-format)
- **Deep equality**: [Operators and scope](rex/operators-and-scope.md#comparison)
- **Default role**: [Roles and states](clusters/roles-and-states.md#default-roles-and-ranks), [glossary](glossary.md#default-role)
- **Destructuring**: [glossary](glossary.md#destructuring)
- **Document**: [The monitor and jobs (C)](develop/c/monitor-and-jobs.md), [(C++)](develop/cpp/monitor-and-jobs.md), [(Python)](develop/python/monitor-and-jobs.md), [(JavaScript)](develop/js/monitor-and-jobs.md), [glossary](glossary.md#document)
- **`--dry-run`**: [Running rata archive](archive/running.md#trying-the-rules-first)
- **Durations and sizes**: [Conventions](intro/conventions.md#durations-and-sizes)

## E

- **Embedding REX**: [Embedding REX](develop/rust/embedding-rex.md), [in C](develop/c/rex.md), [in C++](develop/cpp/rex.md), [in Python](develop/python/rex.md), [in JavaScript](develop/js/rex.md)
- **`Env` (REX)**: [Embedding REX](develop/rust/embedding-rex.md#the-environment)
- **`env`, `os`**: [REX functions](reference/rex-functions.md#system)
- **Epoch**: [Roles and states](clusters/roles-and-states.md#epochs), [Following the primary](develop/rmp/following-the-primary.md), [glossary](glossary.md#epoch)
- **Error**: [Warnings and errors](develop/rmp/warnings-and-errors.md), [glossary](glossary.md#error)
- **Error codes**: [Errors a client sees](reference/rmp-errors.md), [protocol](reference/rmp-protocol.md#error-codes)
- **`error`, `assert`**: [REX functions](reference/rex-functions.md#errors), [REX errors](rex/errors.md)
- **Exact matching**: [glossary](glossary.md#exact-matching)
- **Exit codes**: [Conventions](intro/conventions.md#exit-codes)
- **`explicit_start`**: [glossary](glossary.md#explicit_start)

## F

- **Failover**: [Failing over](clusters/failover.md), [glossary](glossary.md#failover)
- **`failover = true`**: [Failing over](clusters/failover.md#failing-over-automatically), [monitor.toml](reference/monitor-toml.md#check)
- **Features (crate)**: [The rata crate](develop/rust/crate.md#features)
- **File root**: [glossary](glossary.md#file-root)

## G

- **Generated ids**: [Sending requests](develop/rmp/sending-requests.md), [protocol](reference/rmp-protocol.md#generated-ids)
- **`glob`**: [REX functions](reference/rex-functions.md#files), [Templates](rex/templates.md#include)

## H

- **Handler**: [Serving topics](develop/rmp/serving-topics.md), [glossary](glossary.md#handler)
- **`handler_failed`**: [Serving topics](develop/rmp/serving-topics.md), [Errors a client sees](reference/rmp-errors.md)
- **Heartbeat**: [glossary](glossary.md#heartbeat)
- **`[heartbeat]`**: [Notifications](monitoring/notifications.md#the-heartbeat)
- **Held (service)**: [Services and jobs in a cluster](clusters/services-and-jobs.md#which-services-run), [glossary](glossary.md#held-service)
- **Homebrew**: [Installing](intro/installing.md)

## I

- **Id**: [Sending requests](develop/rmp/sending-requests.md), [protocol](reference/rmp-protocol.md#matching-replies-to-requests), [glossary](glossary.md#id)
- **`if`, `for` (templates)**: [Templates](rex/templates.md)
- **`ignore`**: [What RMP is](rmp/what-is-rmp.md#requests-and-replies), [Warnings and errors](develop/rmp/warnings-and-errors.md), [rmp test](rmp/rmp-test.md#warnings-and-errors), [protocol](reference/rmp-protocol.md#warnings-and-ignore), [glossary](glossary.md#ignore)
- **Import library**: [C](develop/c/getting-started.md#windows), [glossary](glossary.md#import-library)
- **Include**: [glossary](glossary.md#include)
- **`info`**: [What RMP is](rmp/what-is-rmp.md#topics), [rmp test](rmp/rmp-test.md#asking-a-service), [protocol](reference/rmp-protocol.md#built-in-topics)
- **Install**: [Rust](develop/rust/getting-started.md), [C](develop/c/getting-started.md), [C++](develop/cpp/getting-started.md), [Python](develop/python/getting-started.md), [JavaScript](develop/js/getting-started.md), [Java](develop/java/getting-started.md)
- **Installing**: [Installing](intro/installing.md)
- **`interval`**: [Configuring the monitor](monitoring/configuring.md#sampling)
- **`invalid_argument`**: [Errors a client sees](reference/rmp-errors.md)
- **`invalid_content`**: [Warnings and errors](develop/rmp/warnings-and-errors.md), [protocol](reference/rmp-protocol.md#error-codes)
- **`invalid_status`**: [Reporting status](develop/rmp/status.md#asking), [Errors a client sees](reference/rmp-errors.md)
- **Issue**: [What RMP is](rmp/what-is-rmp.md#requests-and-replies), [protocol](reference/rmp-protocol.md#issues), [glossary](glossary.md#issue)
- **Item**: [glossary](glossary.md#item)

## J

- **JNI library**: [Getting started with Java](develop/java/getting-started.md#the-native-libraries), [From source](develop/java/getting-started.md#from-source), [glossary](glossary.md#jni-library)
- **Job**: [glossary](glossary.md#job)
- **`job.failed`, `job.runtime`, `job.skipped`**: [Health checks](monitoring/health-checks.md#jobs), [How jobs run](jobs/how-jobs-run.md#how-a-run-ends)

## L

- **Level**: [The status topic](rmp/status.md#the-status-document), [Conventions](intro/conventions.md#levels), [glossary](glossary.md#level)
- **librata**: [Getting started with C](develop/c/getting-started.md), [C++](develop/cpp/getting-started.md), [glossary](glossary.md#librata)
- **librata_rmp**: [Upgrading](upgrading.md#upgrading-c-and-c-programs-to-rata-dev)
- **Limits**: [protocol](reference/rmp-protocol.md#limits)
- **Limits (REX)**: [REX errors](rex/errors.md#limits)
- **Line marker**: [glossary](glossary.md#line-marker)
- **Line markers (`#@`)**: [Templates](rex/templates.md#line-markers)
- **Local service**: [RMP services in a rata install](rmp/services.md#local-and-remote-services), [glossary](glossary.md#local-service)
- **Log files**: [Commands and processes](services/processes.md#how-commands-run), [Conventions](intro/conventions.md#the-rata-datetime-format)
- **Logs**: [Running your service under rata](develop/rmp/running-under-rata.md#what-the-program-must-do)
- **Lost run**: [glossary](glossary.md#lost-run)

## M

- **`match`, `exclude`**: [Health checks](monitoring/health-checks.md#choosing-items)
- **`max_inflight`**: [Slow work](develop/rmp/slow-work.md), [protocol](reference/rmp-protocol.md#limits), [glossary](glossary.md#max_inflight)
- **`max_message`**: [protocol](reference/rmp-protocol.md#limits)
- **`max_runtime`, `timeout`**: [How jobs run](jobs/how-jobs-run.md#run-time)
- **Messages**: [protocol](reference/rmp-protocol.md#messages)
- **Metrics**: [Health checks](monitoring/health-checks.md#metrics)
- **`monitor.toml`**: [Configuring the monitor](monitoring/configuring.md), [Health checks](monitoring/health-checks.md), [Notifications](monitoring/notifications.md)
- **`move_to`**: [Archive rules](archive/rules.md#moving-to-an-archive)

## N

- **Native addon**: [Getting started with JavaScript](develop/js/getting-started.md#installing), [From source](develop/js/getting-started.md#from-source), [glossary](glossary.md#native-addon)
- **Near miss**: [glossary](glossary.md#near-miss)
- **`no_primary`, `not_primary`**: [Following the primary](develop/rmp/following-the-primary.md), [Errors a client sees](reference/rmp-errors.md), [protocol](reference/rmp-protocol.md#error-codes)
- **Node**: [Clusters](clusters/README.md), [glossary](glossary.md#node)
- **Node state**: [Roles and states](clusters/roles-and-states.md), [The monitor's topics](reference/monitor-topics.md#the-state-document), [glossary](glossary.md#node-state)
- **`node_YYYYMMDD.csv`**: [Watching a cluster](clusters/watching.md#history), [Files and directories](reference/files.md#node_yyyymmddcsv)
- **Notifier**: [glossary](glossary.md#notifier)
- **`[[notify]]`**: [Notifications](monitoring/notifications.md)
- **`notify_grace`**: [glossary](glossary.md#notify_grace)

## O

- **`ok_exit`**: [Schedules](jobs/schedules.md#a-job), [How jobs run](jobs/how-jobs-run.md#how-a-run-ends)
- **`on_state`**: [Services and jobs in a cluster](clusters/services-and-jobs.md#services-that-follow-the-state), [service.toml](reference/service-toml.md)
- **Optional chaining (`?.`, `??`)**: [Operators and scope](rex/operators-and-scope.md)
- **Out-of-date data**: [glossary](glossary.md#out-of-date-data)
- **Outcome**: [glossary](glossary.md#outcome)

## P

- **Package**: [glossary](glossary.md#package)
- **`ping`**: [What RMP is](rmp/what-is-rmp.md#topics), [rmp test](rmp/rmp-test.md#asking-a-service), [protocol](reference/rmp-protocol.md#built-in-topics)
- **pkg-config**: [C](develop/c/getting-started.md#pkg-config), [C++](develop/cpp/getting-started.md#pkg-config), [glossary](glossary.md#pkg-config)
- **Ports**: [RMP services in a rata install](rmp/services.md#ports-and-addresses), [Running your service under rata](develop/rmp/running-under-rata.md#what-the-program-must-do)
- **Predefined names**: [glossary](glossary.md#predefined-names)
- **`prestart_timeout`**: [Starting and stopping a node](clusters/starting-and-stopping.md#when-the-other-nodes-dont-answer), [cluster.toml](reference/cluster-toml.md#top-level-keys)
- **PRICES**: [The PRICES example](develop/rmp/prices.md#prices), [glossary](glossary.md#prices)
- **Primary**: [Roles and states](clusters/roles-and-states.md), [glossary](glossary.md#primary)
- **Primary-only topic**: [Following the primary](develop/rmp/following-the-primary.md#topics-only-the-primary-serves), [glossary](glossary.md#primary-only-topic)
- **Program copy**: [glossary](glossary.md#program-copy)
- **Promotion**: [Promoting a tertiary](clusters/promotion.md), [glossary](glossary.md#promotion)
- **`psline`**: [Running your service under rata](develop/rmp/running-under-rata.md#what-the-program-must-do), [Python](develop/python/rmp.md#running-under-rata), [glossary](glossary.md#psline)

## Q

- **Quick start**: [Rust](develop/rust/rmp.md#a-first-service), [C](develop/c/rmp.md#a-first-service), [C++](develop/cpp/rmp.md#a-first-service), [Python](develop/python/rmp.md#a-first-service), [JavaScript](develop/js/rmp.md#a-first-service), [Java](develop/java/rmp.md#a-first-service)

## R

- **Rank**: [Roles and states](clusters/roles-and-states.md#default-roles-and-ranks), [glossary](glossary.md#rank)
- **RATA (environment variable)**: [glossary](glossary.md#rata-environment-variable)
- **`rata archive`**: [Running rata archive](archive/running.md)
- **`rata check`**: [Commands and processes](services/processes.md#checking-with-rata-check), [Tour](intro/tour.md#check-the-config)
- **rata datetime format**: [glossary](glossary.md#rata-datetime-format)
- **`rata failover`**: [Failing over](clusters/failover.md), [commands](reference/commands.md#rata-failover)
- **`rata init`**: [A rata install](intro/install-layout.md#rata-init), [Tour](intro/tour.md#set-it-up)
- **`rata install`**: [A rata install](intro/install-layout.md#rata-install), [Packages](services/packages.md)
- **`rata job`**: [rata job](jobs/rata-job.md)
- **`rata mon`**: [rata mon](monitoring/rata-mon.md)
- **`rata node`**: [Watching a cluster](clusters/watching.md#rata-node), [commands](reference/commands.md#rata-node)
- **`rata promote`**: [Promoting a tertiary](clusters/promotion.md), [commands](reference/commands.md#rata-promote)
- **`rata start`, `stop`, `restart`, `status`**: [Starting and stopping](services/starting-and-stopping.md)
- **`rata status -v`**: [RMP services in a rata install](rmp/services.md#seeing-them-with-rata-status--v), [The status topic](rmp/status.md#how-rata-status-uses-it), [Starting and stopping](services/starting-and-stopping.md#rmp-status)
- **rata-dev**: [Developing with rata](develop/overview.md), [C](develop/c/getting-started.md), [Python](develop/python/getting-started.md), [JavaScript](develop/js/getting-started.md), [Java](develop/java/getting-started.md), [glossary](glossary.md#rata-dev)
- **rata-rmp (Java)**: [Upgrading](upgrading.md#upgrading-java-programs-to-rata-dev)
- **rata-rmp (JavaScript)**: [Upgrading](upgrading.md#upgrading-javascript-programs-to-rata-dev)
- **rata-rmp (Python)**: [Upgrading](upgrading.md#upgrading-python-programs-to-rata-dev)
- **`rata.dev.native`**: [Getting started with Java](develop/java/getting-started.md#from-source)
- **`rata.h`, `rata.hpp`**: [C](develop/c/getting-started.md#the-library), [C++](develop/cpp/getting-started.md#the-library)
- **`rata.package`, `rata.root`**: [Templates](rex/templates.md#predefined-names), [Packages](services/packages.md)
- **`RATA_ALERT_*`**: [Notifications](monitoring/notifications.md#what-the-command-gets)
- **RATA_CRON**: [Scheduled jobs](jobs/README.md), [How jobs run](jobs/how-jobs-run.md)
- **`RATA_DEV_NATIVE`**: [Getting started with JavaScript](develop/js/getting-started.md#from-source), [with Java](develop/java/getting-started.md#from-source), [Environment variables](reference/environment.md#variables-rata-reads)
- **`rata_error`**: [The install and its services (C)](develop/c/install-and-services.md#opening-an-install), [Evaluating REX (C)](develop/c/rex.md#errors)
- **`rata_install`**: [The install and its services (C)](develop/c/install-and-services.md)
- **`RATA_JOB`, `RATA_JOB_RUN`, `RATA_JOB_TRIGGER`**: [How jobs run](jobs/how-jobs-run.md#the-environment)
- **`RATA_LOCK_TIMEOUT`**: [Starting and stopping](services/starting-and-stopping.md#one-command-at-a-time)
- **RATA_MONITOR**: [Monitoring](monitoring/README.md), [Configuring the monitor](monitoring/configuring.md)
- **`RATA_STATUS`**: [Notifications](monitoring/notifications.md#the-heartbeat)
- **`RataError`**: [The install and its services (JavaScript)](develop/js/install-and-services.md#opening-an-install), [Evaluating REX (JavaScript)](develop/js/rex.md#errors), [Upgrading](upgrading.md#upgrading-javascript-programs-to-rata-dev)
- **`RataException`**: [The install and its services (Java)](develop/java/install-and-services.md#opening-an-install), [Evaluating REX (Java)](develop/java/rex.md#errors), [Upgrading](upgrading.md#upgrading-java-programs-to-rata-dev)
- **`RataTime`**: [The monitor and jobs (Java)](develop/java/monitor-and-jobs.md#timestamps)
- **Raw strings**: [Values and syntax](rex/values-and-syntax.md#strings)
- **`@reboot`, `@shutdown`**: [Schedules](jobs/schedules.md#reboot-and-shutdown)
- **Remote service**: [RMP services in a rata install](rmp/services.md#local-and-remote-services), [Connecting two hosts](rmp/tls-and-secrets.md#connecting-two-hosts), [glossary](glossary.md#remote-service)
- **Reply**: [What RMP is](rmp/what-is-rmp.md#requests-and-replies), [protocol](reference/rmp-protocol.md#reply), [glossary](glossary.md#reply)
- **Report**: [The install and its services (C)](develop/c/install-and-services.md#starting-and-stopping), [(C++)](develop/cpp/install-and-services.md#starting-and-stopping), [(Python)](develop/python/install-and-services.md#starting-and-stopping), [(JavaScript)](develop/js/install-and-services.md#starting-and-stopping), [(Java)](develop/java/install-and-services.md#starting-and-stopping), [glossary](glossary.md#report)
- **Request**: [Sending requests](develop/rmp/sending-requests.md), [protocol](reference/rmp-protocol.md#request), [glossary](glossary.md#request)
- **`request_timeout`**: [Sending requests](develop/rmp/sending-requests.md), [Errors a client sees](reference/rmp-errors.md)
- **REX**: [glossary](glossary.md#rex)
- **REX error code**: [glossary](glossary.md#rex-error-code)
- **REX error codes (`rex.syntax`, `rex.name`, …)**: [REX error codes](reference/rex-errors.md)
- **RMP**: [What RMP is](rmp/what-is-rmp.md), [protocol](reference/rmp-protocol.md)
- **RMP libraries**: [What RMP is](rmp/what-is-rmp.md#libraries), [Installing rata](intro/installing.md#rmp-libraries)
- **`rmp test`**: [Trying services with rmp test](rmp/rmp-test.md), [Testing a service](develop/rmp/testing.md), [Commands](reference/commands.md#rmp-test), [glossary](glossary.md#rmp-test)
- **`Rmp-Node`, `Rmp-Node-Want`**: [Following the primary](develop/rmp/following-the-primary.md#what-a-server-says), [protocol](reference/rmp-protocol.md#nodes)
- **`rmp.json`**: [RMP services in a rata install](rmp/services.md#settings-in-one-place), [Files and directories](reference/files.md#rmpjson), [glossary](glossary.md#rmpjson)
- **`rmp_status`**: [The status topic](rmp/status.md#how-rata-status-uses-it), [Starting and stopping](services/starting-and-stopping.md#rmp-status)
- **Role**: [Roles and states](clusters/roles-and-states.md), [glossary](glossary.md#role)
- **rpath**: [C](develop/c/getting-started.md#finding-the-shared-library), [glossary](glossary.md#rpath)
- **Run CSV**: [How jobs run](jobs/how-jobs-run.md#the-run-csv)
- **`run_in`**: [Services and jobs in a cluster](clusters/services-and-jobs.md), [service.toml](reference/service-toml.md), [cron.toml](reference/cron-toml.md), [glossary](glossary.md#run_in)
- **Runner**: [glossary](glossary.md#runner)
- **Running under rata**: [Running your service under rata](develop/rmp/running-under-rata.md), [Rust](develop/rust/rmp.md#running-under-rata), [C](develop/c/rmp.md#running-under-rata), [C++](develop/cpp/rmp.md#running-under-rata), [Python](develop/python/rmp.md#running-under-rata), [JavaScript](develop/js/rmp.md#running-under-rata), [Java](develop/java/rmp.md#running-under-rata)

## S

- **Sample**: [glossary](glossary.md#sample)
- **Secondary**: [Roles and states](clusters/roles-and-states.md), [glossary](glossary.md#secondary)
- **Secret**: [TLS and secrets](rmp/tls-and-secrets.md), [protocol](reference/rmp-protocol.md#secrets), [glossary](glossary.md#secret)
- **Sending requests**: [Sending requests](develop/rmp/sending-requests.md), [Rust](develop/rust/rmp.md#sending-requests), [C](develop/c/rmp.md#sending-requests), [C++](develop/cpp/rmp.md#sending-requests), [Python](develop/python/rmp.md#sending-requests), [JavaScript](develop/js/rmp.md#sending-requests), [Java](develop/java/rmp.md#sending-requests)
- **Service**: [Serving topics](develop/rmp/serving-topics.md), [glossary](glossary.md#service)
- **`service.restarts`**: [Health checks](monitoring/health-checks.md#services)
- **`service.running`**: [Health checks](monitoring/health-checks.md#services)
- **`service.status`**: [The status topic](rmp/status.md#how-the-monitor-uses-it), [Health checks](monitoring/health-checks.md#the-servicestatus-check)
- **`service.toml`**: [RMP services in a rata install](rmp/services.md), [Running your service under rata](develop/rmp/running-under-rata.md)
- **ServiceStatus**: [Reporting status](develop/rmp/status.md#answering), [glossary](glossary.md#servicestatus)
- **Serving topics**: [Serving topics](develop/rmp/serving-topics.md), [Rust](develop/rust/rmp.md#serving-topics), [C](develop/c/rmp.md#serving-topics), [C++](develop/cpp/rmp.md#serving-topics), [Python](develop/python/rmp.md#serving-topics), [JavaScript](develop/js/rmp.md#serving-topics), [Java](develop/java/rmp.md#serving-topics)
- **`shutdown`**: [Serving topics](develop/rmp/serving-topics.md), [Errors a client sees](reference/rmp-errors.md)
- **Skipped run**: [glossary](glossary.md#skipped-run)
- **Slow handler**: [Slow work](develop/rmp/slow-work.md), [Rust](develop/rust/rmp.md#slow-work), [C](develop/c/rmp.md#slow-work), [C++](develop/cpp/rmp.md#slow-work), [Python](develop/python/rmp.md#slow-work), [JavaScript](develop/js/rmp.md#slow-work), [Java](develop/java/rmp.md#slow-work), [glossary](glossary.md#slow-handler)
- **SONAME**: [C](develop/c/getting-started.md#finding-the-shared-library), [glossary](glossary.md#soname)
- **Spread**: [glossary](glossary.md#spread)
- **Spreadsheets**: [CSV files](monitoring/csv-files.md#opening-them-in-a-spreadsheet)
- **`startup_grace`**: [glossary](glossary.md#startup_grace)
- **Status**: [The status topic](rmp/status.md), [Reporting status](develop/rmp/status.md), [Rust](develop/rust/rmp.md#status), [C](develop/c/rmp.md#status), [C++](develop/cpp/rmp.md#status), [Python](develop/python/rmp.md#status), [JavaScript](develop/js/rmp.md#status), [Java](develop/java/rmp.md#status), [protocol](reference/rmp-protocol.md#the-status-topic), [glossary](glossary.md#status)
- **Stop signal**: [Running your service under rata](develop/rmp/running-under-rata.md#what-the-program-must-do), [Rust](develop/rust/rmp.md#running-under-rata), [Java](develop/java/rmp.md#running-under-rata), [glossary](glossary.md#stop-signal)
- **`stop_timeout`**: [glossary](glossary.md#stop_timeout)
- **Stopping a service**: [Serving topics](develop/rmp/serving-topics.md), [Running your service under rata](develop/rmp/running-under-rata.md#what-the-program-must-do)
- **Substitution**: [glossary](glossary.md#substitution)
- **Summary**: [The status topic](rmp/status.md#the-status-document), [Reporting status](develop/rmp/status.md), [glossary](glossary.md#summary)
- **System status**: [glossary](glossary.md#system-status)

## T

- **Template**: [glossary](glossary.md#template)
- **Template syntax (`{{ }}`, `{% %}`)**: [Templates](rex/templates.md), [REX tutorial](rex/tutorial.md)
- **Tertiary**: [Promoting a tertiary](clusters/promotion.md), [glossary](glossary.md#tertiary)
- **`--test-notify`**: [rata mon](monitoring/rata-mon.md#--test-notify), [Notifications](monitoring/notifications.md#testing)
- **Testing**: [Testing a service](develop/rmp/testing.md), [Rust](develop/rust/rmp.md#testing), [C](develop/c/rmp.md#testing), [C++](develop/cpp/rmp.md#testing), [Python](develop/python/rmp.md#testing), [JavaScript](develop/js/rmp.md#testing), [Java](develop/java/rmp.md#testing)
- **Threads**: [Connecting](develop/rmp/connecting.md), [Serving topics](develop/rmp/serving-topics.md), [Slow work](develop/rmp/slow-work.md)
- **Thresholds**: [Health checks](monitoring/health-checks.md#thresholds)
- **`timeout`**: [Errors a client sees](reference/rmp-errors.md)
- **TLS**: [TLS and secrets](rmp/tls-and-secrets.md), [Rust](develop/rust/rmp.md#tls-and-secrets), [C](develop/c/rmp.md#tls-and-secrets), [C++](develop/cpp/rmp.md#tls-and-secrets), [Python](develop/python/rmp.md#tls-and-secrets), [JavaScript](develop/js/rmp.md#tls-and-secrets), [Java](develop/java/rmp.md#tls-and-secrets), [glossary](glossary.md#tls)
- **`tls_mismatch`**: [Errors a client sees](reference/rmp-errors.md)
- **Topic**: [Serving topics](develop/rmp/serving-topics.md), [protocol](reference/rmp-protocol.md#topic-names), [glossary](glossary.md#topic)
- **Trigger**: [glossary](glossary.md#trigger)

## U

- **`unknown_topic`**: [The status topic](rmp/status.md#how-the-monitor-uses-it), [Reporting status](develop/rmp/status.md#asking), [Errors a client sees](reference/rmp-errors.md)
- **`untrusted_cert`**: [Errors a client sees](reference/rmp-errors.md)
- **Upgrading**: [Upgrading](upgrading.md)

## V

- **Versions**: [C](develop/c/getting-started.md#versions)

## W

- **`want`**: [Following the primary](develop/rmp/following-the-primary.md#what-a-client-wants), [service.toml](reference/service-toml.md#rmp-settings), [glossary](glossary.md#want)
- **Warning**: [Warnings and errors](develop/rmp/warnings-and-errors.md), [Rust](develop/rust/rmp.md#warnings-and-errors), [C](develop/c/rmp.md#warnings-and-errors), [C++](develop/cpp/rmp.md#warnings-and-errors), [Python](develop/python/rmp.md#warnings-and-errors), [JavaScript](develop/js/rmp.md#warnings-and-errors), [Java](develop/java/rmp.md#warnings-and-errors), [glossary](glossary.md#warning)
- **WebSocket**: [protocol](reference/rmp-protocol.md#connections)
- **Worker pool**: [Slow work](develop/rmp/slow-work.md), [glossary](glossary.md#worker-pool)

<!-- nav -->
[← Appendix H. Glossary](glossary.md) · [Contents](README.md)
<!-- /nav -->
