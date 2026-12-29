# Monitoring and alerts

<!-- nav -->
[← 9. Services from other packages](../services/packages.md) · [Contents](../README.md) · [10. Watching with rata mon →](rata-mon.md)
<!-- /nav -->

rata has a built-in monitor, **rata-monitor**. It runs as an ordinary
service, `RATA_MONITOR`, which `rata init` adds to `service.toml`:

```toml
[[service]]
name          = "RATA_MONITOR"
description   = "rata Monitor"
start         = "rata-monitor"
explicit_stop = true
```

Every interval (30 seconds by default) it takes a **sample**: the host's
CPU, memory, disks, and network, and each configured service's state, CPU,
memory, and uptime. It appends the sample to CSV files in
`$RATA/work/monitor`, which you can open in a spreadsheet. It then checks
the sample against the thresholds you set, gives each item a level (`ok`,
`warn`, or `error`), and runs a command, such as one that sends an email,
when a level changes.

With `explicit_stop`, a bare `rata stop` leaves the monitor running, so it
records your other services stopping and starting. To stop it, name it:
`rata stop RATA_MONITOR` (see
[Starting and stopping](../services/starting-and-stopping.md)).

These chapters cover:

- `rata mon`, which shows the system status and the newest sample;
- `monitor.toml`, which sets how often the monitor samples and what it
  records;
- health checks, which turn samples into levels;
- notifiers and the heartbeat, which tell you about the levels;
- the CSV files themselves.

The monitor also reports on scheduled jobs
([Scheduled jobs](../jobs/README.md)), and it keeps every file it writes:
deleting old ones is the job of `rata archive`
([Archiving](../archive/README.md)).
Why it works the way it does is in the design notes,
[Appendix: health checks and alerts](../design/alerts.md).

<!-- part-contents -->
- [10. Watching with rata mon](rata-mon.md)
  <br>[The system status](rata-mon.md#the-system-status) · [The sections](rata-mon.md#the-sections) · [Showing some services](rata-mon.md#showing-some-services) · [Exit status and `-q`](rata-mon.md#exit-status-and--q) · [`--watch`](rata-mon.md#--watch) · [`--json`](rata-mon.md#--json) · [`--test-notify`](rata-mon.md#--test-notify) · [Other nodes](rata-mon.md#other-nodes)
- [11. Configuring the monitor](configuring.md)
  <br>[Sampling](configuring.md#sampling) · [What is recorded](configuring.md#what-is-recorded) · [Several installs on one machine](configuring.md#several-installs-on-one-machine) · [Checking the file](configuring.md#checking-the-file) · [Serving the status over RMP](configuring.md#serving-the-status-over-rmp) · [Where the files go, and for how long](configuring.md#where-the-files-go-and-for-how-long) · [Older installs and upgrades](configuring.md#older-installs-and-upgrades)
- [12. Health checks](health-checks.md)
  <br>[Levels](health-checks.md#levels) · [A first check](health-checks.md#a-first-check) · [Metrics](health-checks.md#metrics) · [Choosing items](health-checks.md#choosing-items) · [Thresholds](health-checks.md#thresholds) · [Services](health-checks.md#services) · [The `service.status` check](health-checks.md#the-servicestatus-check) · [Jobs](health-checks.md#jobs) · [Clusters](health-checks.md#clusters) · [The system status](health-checks.md#the-system-status) · [Stale data](health-checks.md#stale-data) · [When the monitor starts](health-checks.md#when-the-monitor-starts)
- [13. Notifications and the heartbeat](notifications.md)
  <br>[A first notifier](notifications.md#a-first-notifier) · [Which changes: `on`](notifications.md#which-changes-on) · [Waiting: `notify_grace`](notifications.md#waiting-notify_grace) · [How the command runs](notifications.md#how-the-command-runs) · [What the command gets](notifications.md#what-the-command-gets) · [The subject](notifications.md#the-subject) · [The heartbeat](notifications.md#the-heartbeat) · [Testing](notifications.md#testing)
- [14. The CSV files](csv-files.md)
  <br>[One file per kind of row per day](csv-files.md#one-file-per-kind-of-row-per-day) · [Reading the values](csv-files.md#reading-the-values) · [Daily files](csv-files.md#daily-files) · [Opening them in a spreadsheet](csv-files.md#opening-them-in-a-spreadsheet)
<!-- /part-contents -->

<!-- nav -->
[← 9. Services from other packages](../services/packages.md) · [Contents](../README.md) · [10. Watching with rata mon →](rata-mon.md)
<!-- /nav -->
