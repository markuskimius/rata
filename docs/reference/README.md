# Part V. References

<!-- nav -->
[← 83. Following the primary](../develop/rmp/following-the-primary.md) · [Contents](../README.md) · [84. Commands →](commands.md)
<!-- /nav -->

The Reference lists everything, with no story: every command and option,
every key of every config file, every file and column rata writes, every
environment variable, exit code, REX function and error, and the RMP
protocol. The other parts explain how things work and when to use them,
and link here for the complete lists.

Each chapter is made for looking things up. The sections below each
chapter's title are listed here, so you can jump straight to, say,
[`rata job start`](commands.md#rata-job-start) or
[`[[check]]`](monitor-toml.md#check). The tables give a key's type,
default, an example, and its rules; the examples are checked against
rata's own parsers by its tests, so they are valid as written.

<!-- part-contents -->
- [84. Commands](commands.md)
  <br>[Common options](commands.md#common-options) · [`rata start`](commands.md#rata-start) · [`rata stop`](commands.md#rata-stop) · [`rata restart`](commands.md#rata-restart) · [`rata failover`](commands.md#rata-failover) · [`rata promote`](commands.md#rata-promote) · [`rata node`](commands.md#rata-node) · [`rata status`](commands.md#rata-status) · [`rata mon`](commands.md#rata-mon) · [`rata job`](commands.md#rata-job) · [`rata job status`](commands.md#rata-job-status) · [`rata job start`](commands.md#rata-job-start) · [`rata job stop`](commands.md#rata-job-stop) · [`rata job restart`](commands.md#rata-job-restart) · [`rata job log`](commands.md#rata-job-log) · [`rata archive`](commands.md#rata-archive) · [`rata init`](commands.md#rata-init) · [`rata install`](commands.md#rata-install) · [`rata check`](commands.md#rata-check) · [`rata cert`](commands.md#rata-cert) · [`rata cert new`](commands.md#rata-cert-new) · [`rata secret`](commands.md#rata-secret) · [`rata help`](commands.md#rata-help) · [`rata-monitor`](commands.md#rata-monitor) · [`rata-cron`](commands.md#rata-cron) · [`rmp`](commands.md#rmp) · [`rmp test`](commands.md#rmp-test) · [`rmp conformance`](commands.md#rmp-conformance) · [`rmp conformance-server`](commands.md#rmp-conformance-server) · [`rmp help`](commands.md#rmp-help) · [Internal commands](commands.md#internal-commands)
- [85. service.toml](service-toml.md)
  <br>[Example](service-toml.md#example) · [Top-level keys](service-toml.md#top-level-keys) · [`[[service]]`](service-toml.md#service) · [Local and remote services](service-toml.md#local-and-remote-services) · [RMP settings](service-toml.md#rmp-settings) · [Commands](service-toml.md#commands) · [Durations and sizes](service-toml.md#durations-and-sizes) · [Errors](service-toml.md#errors)
- [86. monitor.toml](monitor-toml.md)
  <br>[Example](monitor-toml.md#example) · [Top-level keys](monitor-toml.md#top-level-keys) · [`[[check]]`](monitor-toml.md#check) · [Metrics](monitor-toml.md#metrics) · [Thresholds](monitor-toml.md#thresholds) · [Built-in checks](monitor-toml.md#built-in-checks) · [`[[notify]]`](monitor-toml.md#notify) · [Notifier input and environment](monitor-toml.md#notifier-input-and-environment) · [Subjects](monitor-toml.md#subjects) · [`[heartbeat]`](monitor-toml.md#heartbeat) · [Durations](monitor-toml.md#durations) · [Errors](monitor-toml.md#errors)
- [87. cron.toml](cron-toml.md)
  <br>[Example](cron-toml.md#example) · [Top-level keys](cron-toml.md#top-level-keys) · [`[[job]]`](cron-toml.md#job) · [Schedules](cron-toml.md#schedules) · [How a run sees the job](cron-toml.md#how-a-run-sees-the-job) · [Errors](cron-toml.md#errors)
- [88. archive.toml](archive-toml.md)
  <br>[Example](archive-toml.md#example) · [Top-level keys](archive-toml.md#top-level-keys) · [`[[rule]]`](archive-toml.md#rule) · [Ages](archive-toml.md#ages) · [Patterns](archive-toml.md#patterns) · [Errors](archive-toml.md#errors)
- [89. cluster.toml](cluster-toml.md)
  <br>[Example](cluster-toml.md#example) · [Top-level keys](cluster-toml.md#top-level-keys) · [`[[node]]`](cluster-toml.md#node) · [Ports](cluster-toml.md#ports) · [Errors](cluster-toml.md#errors)
- [90. Files and directories](files.md)
  <br>[The layout](files.md#the-layout) · [Config sources](files.md#config-sources) · [`work/cfg`](files.md#workcfg) · [`rmp.json`](files.md#rmpjson) · [`cluster.json`](files.md#clusterjson) · [`work/private` and `work/public`](files.md#workprivate-and-workpublic) · [Log files](files.md#log-files) · [Monitor CSV files](files.md#monitor-csv-files) · [Job runs](files.md#job-runs) · [Job state files](files.md#job-state-files) · [Locks and runtime files](files.md#locks-and-runtime-files) · [The rata datetime format](files.md#the-rata-datetime-format)
- [91. Environment variables](environment.md)
  <br>[Variables rata reads](environment.md#variables-rata-reads) · [Variables rata sets](environment.md#variables-rata-sets) · [Internal variables](environment.md#internal-variables)
- [92. Exit codes](exit-codes.md)
  <br>[Codes of every command](exit-codes.md#codes-of-every-command) · [Notes](exit-codes.md#notes)
- [93. REX built-in functions](rex-functions.md)
  <br>[Types and conversion](rex-functions.md#types-and-conversion) · [Math](rex-functions.md#math) · [Strings](rex-functions.md#strings) · [Strings and collections](rex-functions.md#strings-and-collections) · [Arrays](rex-functions.md#arrays) · [Objects](rex-functions.md#objects) · [Paths](rex-functions.md#paths) · [Files](rex-functions.md#files) · [Regex](rex-functions.md#regex) · [System](rex-functions.md#system) · [Errors](rex-functions.md#errors)
- [94. REX error codes](rex-errors.md)
  <br>[`rex.syntax`: the text is not valid REX](rex-errors.md#rexsyntax-the-text-is-not-valid-rex) · [`rex.name`: a problem with a name](rex-errors.md#rexname-a-problem-with-a-name) · [`rex.type`: the wrong type of value](rex-errors.md#rextype-the-wrong-type-of-value) · [`rex.value`: the right type, but a bad value](rex-errors.md#rexvalue-the-right-type-but-a-bad-value) · [`rex.limit`: a limit was reached](rex-errors.md#rexlimit-a-limit-was-reached) · [`rex.io`: reading files](rex-errors.md#rexio-reading-files) · [`rex.user`: raised on purpose](rex-errors.md#rexuser-raised-on-purpose) · [`rex.template`: a template problem](rex-errors.md#rextemplate-a-template-problem) · [Error fields](rex-errors.md#error-fields)
- [95. The RMP protocol](rmp-protocol.md)
  <br>[Connections](rmp-protocol.md#connections) · [Messages](rmp-protocol.md#messages) · [Authentication](rmp-protocol.md#authentication) · [Requests and replies](rmp-protocol.md#requests-and-replies) · [Issues](rmp-protocol.md#issues) · [Error codes](rmp-protocol.md#error-codes) · [Built-in topics](rmp-protocol.md#built-in-topics) · [The `status` topic](rmp-protocol.md#the-status-topic) · [Generated ids](rmp-protocol.md#generated-ids) · [Limits](rmp-protocol.md#limits) · [Reserved for later](rmp-protocol.md#reserved-for-later) · [Conformance](rmp-protocol.md#conformance)
- [96. RMP errors a client sees](rmp-errors.md)
- [97. The monitor's topics](monitor-topics.md)
  <br>[`status`](monitor-topics.md#status) · [`node_state`](monitor-topics.md#node_state) · [`node_wait`](monitor-topics.md#node_wait) · [`cluster_status`](monitor-topics.md#cluster_status) · [`node_start`](monitor-topics.md#node_start) · [`node_stop`](monitor-topics.md#node_stop) · [`node_failover`](monitor-topics.md#node_failover) · [`node_promote`](monitor-topics.md#node_promote) · [`node_ack`](monitor-topics.md#node_ack) · [`node_fail`](monitor-topics.md#node_fail) · [The state document](monitor-topics.md#the-state-document)
- [98. The scheduler's topics](cron-topics.md)
  <br>[`status`](cron-topics.md#status)
- [99. Messages between monitors](cluster-messages.md)
  <br>[`node_state`](cluster-messages.md#node_state) · [`role_notice`](cluster-messages.md#role_notice) · [`cluster_claim`](cluster-messages.md#cluster_claim) · [`failover_request`](cluster-messages.md#failover_request) · [`failover_propose`](cluster-messages.md#failover_propose) · [`failover_commit`](cluster-messages.md#failover_commit) · [`failover_abort`](cluster-messages.md#failover_abort) · [`promote_request`](cluster-messages.md#promote_request)
<!-- /part-contents -->

<!-- nav -->
[← 83. Following the primary](../develop/rmp/following-the-primary.md) · [Contents](../README.md) · [84. Commands →](commands.md)
<!-- /nav -->
