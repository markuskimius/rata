# 91. Environment variables

<!-- nav -->
[← 90. Files and directories](files.md) · [Contents](../README.md) · [92. Exit codes →](exit-codes.md)
<!-- /nav -->

Every environment variable rata reads, and every one it sets for the
programs it runs.

## Variables rata reads

| Variable | Read by | Meaning |
|---|---|---|
| `RATA` | every program, and the RMP libraries when they look a service up by name | The install's root directory. Required by every `rata` command except `help`, and by `init` when no directory is given. It must be an absolute path to an existing directory, and valid Unicode. `rmp test HOST:PORT` works without it |
| `RATA_LOCK_TIMEOUT` | `rata start`, `stop`, `restart`, `install`, `cert new` | Seconds to wait for the install's lock, `work/run/rata.lock`, before failing with exit code 3. Default 30; `0` tries once. A value that isn't a whole number is ignored |
| `RMP_PARTITION` | `rmp test`, and programs using any RMP library | The partition letter, `A` to `Z`, in the ids the program generates. Default `A`; any other value is ignored. `rmp test --partition` overrides it. See [Generated ids](rmp-protocol.md#generated-ids) |
| `USER`, `LOGNAME`, `USERNAME` | RMP programs in Rust, and rata-dev's libraries (C, C++, Python, Node, Java) | The first one set gives the first two letters of generated ids. Nothing may read meaning from them |
| `RATA_DEV_NATIVE` | rata-dev for Node and for Java | The native library to load instead of the one in the package, such as one built from source: for Node, the addon, a path to any file name (a build's `librata_dev_js.so`, `librata_dev_js.dylib`, or `rata_dev_js.dll` works); for Java, the JNI library (`librata_dev_java.so`, `librata_dev_java.dylib`, or `rata_dev_java.dll`), unless the system property `rata.dev.native` names one. See [Getting started with JavaScript](../develop/js/getting-started.md#from-source) and [with Java](../develop/java/getting-started.md#from-source) |
| `PATH` | `rata check` | Where it looks for notifier and heartbeat programs given as bare names, to warn about ones not found. Services and jobs are started the operating system's usual way, which also searches `PATH` |

REX's `env()` function, in config sources, reads any variable while `rata
install` renders them; see [REX built-in functions](rex-functions.md).

rata reads no other variables: not `NO_COLOR` (it never prints color),
not `TZ` beyond what the operating system does with it for local time.

## Variables rata sets

| Variable | Set for | Value |
|---|---|---|
| `RATA` | services, jobs | The install's root, as given to rata |
| `RATA_SERVICE` | services | The service's name, as `service.toml` gives it |
| `RATA_NODE_STATE` | `on_state` commands | The node's new state, such as `PRIMARY` or `STARTING_SECONDARY` |
| `RATA_NODE_PREVIOUS` | `on_state` commands | The state before it |
| `RATA_NODE_ROLE` | `on_state` commands | The slot the node holds: `primary`, `secondary`, `tertiary`, or empty |
| `RATA_NODE_WRITABLE` | `on_state` commands | `true` only in PRIMARY |
| `RATA_NODE_EPOCH` | `on_state` commands | The highest epoch the node knows |
| `RATA_NODE_REASON` | `on_state` commands | Why the state changed |
| `RATA_CLUSTER` | `on_state` commands | The cluster's name |
| `RATA_NODE` | `on_state` commands | The node's name |
| `RATA_JOB` | jobs | The job's name |
| `RATA_JOB_RUN` | jobs | The run's id: its log file's name without `.log`, such as `ARCHIVE_20261128_031500.0` |
| `RATA_JOB_TRIGGER` | jobs | The schedule entry that fired, such as `15 3 * * *` or `@reboot`, or `manual` for `rata job start` |
| `RATA_ALERT_STATUS` | `[[notify]]` commands | The system status: `ok`, `warn`, or `error` |
| `RATA_ALERT_LEVEL` | `[[notify]]` commands | The worst new level among the changes: `ok`, `warn`, or `error` (`test` for a test) |
| `RATA_ALERT_COUNT` | `[[notify]]` commands | The number of changes |
| `RATA_ALERT_SUBJECT` | `[[notify]]` commands | The subject line |
| `RATA_ALERT_HOST` | `[[notify]]` commands | The host's name: `host` in `monitor.toml`, or the machine's |
| `RATA_ALERT_TEST` | `[[notify]]` commands | `1` for `rata mon --test-notify`, else `0` |
| `RATA_STATUS` | the `[heartbeat]` command | The system status: `ok`, `warn`, or `error` |

Everything else is inherited: a service gets the environment of the
`rata start` that started it, a scheduled job that of RATA_CRON (a job
started with `rata job start`, that of the caller), and a notifier or
heartbeat that of the monitor. See [monitor.toml](monitor-toml.md#notifier-input-and-environment)
and [cron.toml](cron-toml.md#how-a-run-sees-the-job).

## Internal variables

| Variable | Meaning |
|---|---|
| `RATA_CRON_TEST_TICK` | Seconds. Makes `rata-cron` treat every tick of this many seconds as a new minute. For rata's own tests only; it may change or go away in any release |

<!-- nav -->
[← 90. Files and directories](files.md) · [Contents](../README.md) · [92. Exit codes →](exit-codes.md)
<!-- /nav -->
