# Part I. Rata Basics

<!-- nav -->
[← Preface](../preface.md) · [Contents](../README.md) · [Getting started →](../intro/README.md)
<!-- /nav -->

This part is about running rata: setting up an install, running your
services with it, and keeping an eye on them. It needs a terminal and a
text editor, and no programming. It has five groups of chapters:

- **[Getting started](../intro/README.md)** says what rata is, installs
  it, and takes a tour from an empty directory to running services. It
  then describes an install on disk and the conventions the rest of the
  book relies on.
- **[Services](../services/README.md)** covers `service.toml`, how rata
  runs a command and recognizes its process, `rata start`, `stop`,
  `status`, and `check`, and services that packages bring.
- **[Monitoring and alerts](../monitoring/README.md)** covers the
  built-in monitor: `rata mon`, health checks, notifications, and the CSV
  files it writes.
- **[Scheduled jobs](../jobs/README.md)** covers the scheduler,
  RATA_CRON: schedules, how a run works, and `rata job`.
- **[Archiving](../archive/README.md)** covers `rata archive`, which
  compresses, moves, and deletes old files.

Read Getting started first; it ends with a running install. The other
groups can be read in any order, as you need them. Config files can be
templates, which [Part II](../rex/README.md) explains, and services can
answer requests over RMP, which [Part III](../rmp/README.md) explains.

<!-- part-contents -->
*[Getting started](../intro/README.md)*

- [1. What rata is](../intro/what-is-rata.md)
  <br>[Services](../intro/what-is-rata.md#services) · [The monitor](../intro/what-is-rata.md#the-monitor) · [Scheduled jobs](../intro/what-is-rata.md#scheduled-jobs) · [Archiving](../intro/what-is-rata.md#archiving) · [REX: config files are templates](../intro/what-is-rata.md#rex-config-files-are-templates) · [RMP: services answer requests](../intro/what-is-rata.md#rmp-services-answer-requests) · [Who rata is for](../intro/what-is-rata.md#who-rata-is-for) · [Platforms](../intro/what-is-rata.md#platforms)
- [2. Installing rata](../intro/installing.md)
  <br>[With the installers](../intro/installing.md#with-the-installers) · [With Homebrew](../intro/installing.md#with-homebrew) · [From source](../intro/installing.md#from-source) · [Checking the install](../intro/installing.md#checking-the-install) · [RMP libraries](../intro/installing.md#rmp-libraries)
- [3. A tour of rata](../intro/tour.md)
  <br>[Choose a directory](../intro/tour.md#choose-a-directory) · [Set it up](../intro/tour.md#set-it-up) · [Add your services](../intro/tour.md#add-your-services) · [Check the config](../intro/tour.md#check-the-config) · [Start the services](../intro/tour.md#start-the-services) · [See what's running](../intro/tour.md#see-whats-running) · [Watch them with the monitor](../intro/tour.md#watch-them-with-the-monitor) · [Look at the jobs](../intro/tour.md#look-at-the-jobs) · [Ask over RMP](../intro/tour.md#ask-over-rmp) · [Stop the services](../intro/tour.md#stop-the-services) · [Where to go next](../intro/tour.md#where-to-go-next)
- [4. A rata install](../intro/install-layout.md)
  <br>[`$RATA`](../intro/install-layout.md#rata) · [Sources and rendered config](../intro/install-layout.md#sources-and-rendered-config) · [`rata install`](../intro/install-layout.md#rata-install) · [`rata init`](../intro/install-layout.md#rata-init) · [Packages](../intro/install-layout.md#packages) · [Directory layout](../intro/install-layout.md#directory-layout)
- [5. Conventions](../intro/conventions.md)
  <br>[Levels](../intro/conventions.md#levels) · [Exit codes](../intro/conventions.md#exit-codes) · [Names](../intro/conventions.md#names) · [Paths](../intro/conventions.md#paths) · [The rata datetime format](../intro/conventions.md#the-rata-datetime-format) · [Durations and sizes](../intro/conventions.md#durations-and-sizes)

*[Services](../services/README.md)*

- [6. Configuring services](../services/configuring.md)
  <br>[A service](../services/configuring.md#a-service) · [Two ways to write a command](../services/configuring.md#two-ways-to-write-a-command) · [A full example](../services/configuring.md#a-full-example) · [The services rata brings](../services/configuring.md#the-services-rata-brings) · [Services that serve RMP](../services/configuring.md#services-that-serve-rmp) · [When the file is wrong](../services/configuring.md#when-the-file-is-wrong)
- [7. Commands and processes](../services/processes.md)
  <br>[How commands run](../services/processes.md#how-commands-run) · [How rata finds a service's process](../services/processes.md#how-rata-finds-a-services-process) · [Checking with `rata check`](../services/processes.md#checking-with-rata-check)
- [8. Starting and stopping](../services/starting-and-stopping.md)
  <br>[Choosing services](../services/starting-and-stopping.md#choosing-services) · [Starting](../services/starting-and-stopping.md#starting) · [Stopping](../services/starting-and-stopping.md#stopping) · [Restarting](../services/starting-and-stopping.md#restarting) · [`explicit_start` and `explicit_stop`](../services/starting-and-stopping.md#explicit_start-and-explicit_stop) · [`rata status`](../services/starting-and-stopping.md#rata-status) · [RMP status](../services/starting-and-stopping.md#rmp-status) · [One command at a time](../services/starting-and-stopping.md#one-command-at-a-time) · [On Windows](../services/starting-and-stopping.md#on-windows)
- [9. Services from other packages](../services/packages.md)
  <br>[Services and jobs](../services/packages.md#services-and-jobs) · [How it works](../services/packages.md#how-it-works) · [Config files of its own](../services/packages.md#config-files-of-its-own) · [Secrets and certificates](../services/packages.md#secrets-and-certificates) · [Files rata install didn't write](../services/packages.md#files-rata-install-didnt-write)

*[Monitoring and alerts](../monitoring/README.md)*

- [10. Watching with rata mon](../monitoring/rata-mon.md)
  <br>[The system status](../monitoring/rata-mon.md#the-system-status) · [The sections](../monitoring/rata-mon.md#the-sections) · [Showing some services](../monitoring/rata-mon.md#showing-some-services) · [Exit status and `-q`](../monitoring/rata-mon.md#exit-status-and--q) · [`--watch`](../monitoring/rata-mon.md#--watch) · [`--json`](../monitoring/rata-mon.md#--json) · [`--test-notify`](../monitoring/rata-mon.md#--test-notify) · [Other nodes](../monitoring/rata-mon.md#other-nodes)
- [11. Configuring the monitor](../monitoring/configuring.md)
  <br>[Sampling](../monitoring/configuring.md#sampling) · [What is recorded](../monitoring/configuring.md#what-is-recorded) · [Several installs on one machine](../monitoring/configuring.md#several-installs-on-one-machine) · [Checking the file](../monitoring/configuring.md#checking-the-file) · [Serving the status over RMP](../monitoring/configuring.md#serving-the-status-over-rmp) · [Where the files go, and for how long](../monitoring/configuring.md#where-the-files-go-and-for-how-long) · [Older installs and upgrades](../monitoring/configuring.md#older-installs-and-upgrades)
- [12. Health checks](../monitoring/health-checks.md)
  <br>[Levels](../monitoring/health-checks.md#levels) · [A first check](../monitoring/health-checks.md#a-first-check) · [Metrics](../monitoring/health-checks.md#metrics) · [Choosing items](../monitoring/health-checks.md#choosing-items) · [Thresholds](../monitoring/health-checks.md#thresholds) · [Services](../monitoring/health-checks.md#services) · [The `service.status` check](../monitoring/health-checks.md#the-servicestatus-check) · [Jobs](../monitoring/health-checks.md#jobs) · [Clusters](../monitoring/health-checks.md#clusters) · [The system status](../monitoring/health-checks.md#the-system-status) · [Stale data](../monitoring/health-checks.md#stale-data) · [When the monitor starts](../monitoring/health-checks.md#when-the-monitor-starts)
- [13. Notifications and the heartbeat](../monitoring/notifications.md)
  <br>[A first notifier](../monitoring/notifications.md#a-first-notifier) · [Which changes: `on`](../monitoring/notifications.md#which-changes-on) · [Waiting: `notify_grace`](../monitoring/notifications.md#waiting-notify_grace) · [How the command runs](../monitoring/notifications.md#how-the-command-runs) · [What the command gets](../monitoring/notifications.md#what-the-command-gets) · [The subject](../monitoring/notifications.md#the-subject) · [The heartbeat](../monitoring/notifications.md#the-heartbeat) · [Testing](../monitoring/notifications.md#testing)
- [14. The CSV files](../monitoring/csv-files.md)
  <br>[One file per kind of row per day](../monitoring/csv-files.md#one-file-per-kind-of-row-per-day) · [Reading the values](../monitoring/csv-files.md#reading-the-values) · [Daily files](../monitoring/csv-files.md#daily-files) · [Opening them in a spreadsheet](../monitoring/csv-files.md#opening-them-in-a-spreadsheet)

*[Scheduled jobs](../jobs/README.md)*

- [15. Jobs and schedules](../jobs/schedules.md)
  <br>[A job](../jobs/schedules.md#a-job) · [Five-field cron](../jobs/schedules.md#five-field-cron) · [`@` names](../jobs/schedules.md#-names) · [`@reboot` and `@shutdown`](../jobs/schedules.md#reboot-and-shutdown) · [Time, and runs that are not made up](../jobs/schedules.md#time-and-runs-that-are-not-made-up)
- [16. How jobs run](../jobs/how-jobs-run.md)
  <br>[RATA_CRON and runners](../jobs/how-jobs-run.md#rata_cron-and-runners) · [The environment](../jobs/how-jobs-run.md#the-environment) · [The log](../jobs/how-jobs-run.md#the-log) · [One run at a time](../jobs/how-jobs-run.md#one-run-at-a-time) · [How a run ends](../jobs/how-jobs-run.md#how-a-run-ends) · [Run time](../jobs/how-jobs-run.md#run-time) · [Stopping a run](../jobs/how-jobs-run.md#stopping-a-run) · [The run CSV](../jobs/how-jobs-run.md#the-run-csv) · [Monitoring](../jobs/how-jobs-run.md#monitoring) · [Older installs and upgrades](../jobs/how-jobs-run.md#older-installs-and-upgrades)
- [17. Managing jobs with rata job](../jobs/rata-job.md)
  <br>[`rata job status`](../jobs/rata-job.md#rata-job-status) · [`rata job start`](../jobs/rata-job.md#rata-job-start) · [`rata job stop`](../jobs/rata-job.md#rata-job-stop) · [`rata job restart`](../jobs/rata-job.md#rata-job-restart) · [`rata job log`](../jobs/rata-job.md#rata-job-log) · [Exit status](../jobs/rata-job.md#exit-status)

*[Archiving](../archive/README.md)*

- [18. Archive rules](../archive/rules.md)
  <br>[A rule](../archive/rules.md#a-rule) · [Ages](../archive/rules.md#ages) · [Patterns](../archive/rules.md#patterns) · [Which rule handles a file](../archive/rules.md#which-rule-handles-a-file) · [Moving to an archive](../archive/rules.md#moving-to-an-archive) · [The default rules](../archive/rules.md#the-default-rules) · [Checking the rules](../archive/rules.md#checking-the-rules)
- [19. Running rata archive](../archive/running.md)
  <br>[Trying the rules first](../archive/running.md#trying-the-rules-first) · [When to run it](../archive/running.md#when-to-run-it) · [Safe to interrupt](../archive/running.md#safe-to-interrupt) · [The lock](../archive/running.md#the-lock) · [Exit status](../archive/running.md#exit-status)

*[Clusters](../clusters/README.md)*

- [20. Roles and states](../clusters/roles-and-states.md)
  <br>[The states](../clusters/roles-and-states.md#the-states) · [Default roles and ranks](../clusters/roles-and-states.md#default-roles-and-ranks) · [Epochs](../clusters/roles-and-states.md#epochs) · [How a node moves between states](../clusters/roles-and-states.md#how-a-node-moves-between-states) · [The state document](../clusters/roles-and-states.md#the-state-document)
- [21. Setting up a cluster](../clusters/setting-up.md)
  <br>[cluster.toml](../clusters/setting-up.md#clustertoml) · [The cluster port](../clusters/setting-up.md#the-cluster-port) · [RATA_MONITOR](../clusters/setting-up.md#rata_monitor) · [Ports and base ports](../clusters/setting-up.md#ports-and-base-ports) · [Two nodes on one machine](../clusters/setting-up.md#two-nodes-on-one-machine)
- [22. Starting and stopping a node](../clusters/starting-and-stopping.md)
  <br>[Starting](../clusters/starting-and-stopping.md#starting) · [When the other nodes don't answer](../clusters/starting-and-stopping.md#when-the-other-nodes-dont-answer) · [Stopping](../clusters/starting-and-stopping.md#stopping) · [Starting after a crash](../clusters/starting-and-stopping.md#starting-after-a-crash)
- [23. Failing over](../clusters/failover.md)
  <br>[rata failover](../clusters/failover.md#rata-failover) · [Warnings and --force](../clusters/failover.md#warnings-and---force) · [Failing over automatically](../clusters/failover.md#failing-over-automatically) · [After a failover](../clusters/failover.md#after-a-failover)
- [24. Promoting a tertiary](../clusters/promotion.md)
- [25. Services and jobs in a cluster](../clusters/services-and-jobs.md)
  <br>[Which services run](../clusters/services-and-jobs.md#which-services-run) · [Services that follow the state](../clusters/services-and-jobs.md#services-that-follow-the-state) · [Clients](../clusters/services-and-jobs.md#clients) · [Jobs](../clusters/services-and-jobs.md#jobs)
- [26. Watching a cluster](../clusters/watching.md)
  <br>[rata node](../clusters/watching.md#rata-node) · [rata mon](../clusters/watching.md#rata-mon) · [Health checks](../clusters/watching.md#health-checks) · [History](../clusters/watching.md#history) · [When something is wrong](../clusters/watching.md#when-something-is-wrong)
<!-- /part-contents -->

<!-- nav -->
[← Preface](../preface.md) · [Contents](../README.md) · [Getting started →](../intro/README.md)
<!-- /nav -->
