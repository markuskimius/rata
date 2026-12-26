# 13. Notifications and the heartbeat

<!-- nav -->
[← 12. Health checks](health-checks.md) · [Contents](../README.md) · [14. The CSV files →](csv-files.md)
<!-- /nav -->

Levels are only useful if someone hears about them. The monitor has two
ways to tell you:

- a **notifier** (`[[notify]]`) runs a command when levels change, such
  as one that sends an email or posts to a chat;
- the **heartbeat** (`[heartbeat]`) runs a command on a timer, so a
  service outside the machine notices when the pings stop, including when
  the monitor itself has stopped.

Both go in `monitor.toml`. Every setting is listed in
[`monitor.toml`](../reference/monitor-toml.md). Try them with
`rata mon --test-notify` (see [below](#testing)).

## A first notifier

```toml
[[notify]]
on      = ["error"]
input   = "mail"
command = ["/usr/sbin/sendmail", "ops@example.com"]
```

When an item enters `error`, this runs `sendmail` with an email on its
standard input. The subject says what happened:

```text
ERROR web1: /data disk 96% full (over 95%)
```

A notifier runs only when levels change, never just because a level is
still bad. You can have several, each with its own `on` and command: one
that mails on every change and one that pages only on errors, for
example.

## Which changes: `on`

`on` lists the changes that run the notifier. The default is
`["warn", "error", "ok"]`: every change.

- A level, such as `"error"`, means entering that level from any other
  level, including at start (from unknown).
- A pair, such as `"ok->error"` or `"warn->error"`, names one change
  exactly. Pairs let you leave out problems that are already there when
  the monitor starts, which come as `unknown->error` or `unknown->warn`.
- `unknown->ok` never runs a notifier, so a healthy start is silent.

## Waiting: `notify_grace`

```toml
[[notify]]
on           = ["error", "ok"]
notify_grace = "2m"
command      = ["/usr/local/bin/page-ops"]
```

A change runs the notifier only once the item has been away from the
level the notifier last acted on for `notify_grace` (default `"0s"`).
So `rata restart WEB`, which leaves WEB stopped for a few seconds, is
never notified: by the time the grace is over, WEB is back at the level
last reported. A value that keeps moving between `warn` and `error` is
reported once the grace is over, with the level it has then.

A change that `on` leaves out still counts as acted on. With
`on = ["error"]`, an item that goes ok → warn → error is notified only
on entering `error`.

A `[[check]]` can set its own `notify_grace`, which overrides the
notifiers' setting for that check's items:

```toml
[[check]]
metric       = "service.running"
match        = "BATCH_*"
notify_grace = "10m"
```

## How the command runs

- Every change that comes due in the same sample goes to **one run**, so
  a burst of problems gives one message, not many.
- The command runs **directly, without a shell**. The first element of
  `command` is the program; the rest are its arguments. On Windows, run a
  script with `["cmd", "/c", "script.cmd"]`.
- It runs **off the sampling loop**: a slow command never delays a
  sample. Each notifier has its own queue, so a slow command delays only
  its own later runs, and no batch is dropped.
- It is killed after `timeout` (default `"30s"`). There is **no retry**.
- Its output, exit status, and any failure go to the monitor's log
  (`$RATA/work/log/RATA_MONITOR_*.log`).

## What the command gets

**Standard input** is the batch, in the format `input` names:

- `json` (the default), for scripts:

  ```json
  {
    "host": "web1",
    "rata": "/srv/rata",
    "time": "2026-11-27 09:14:30.000000000 -0500 ",
    "status": "error",
    "test": false,
    "changes": [
      {
        "check": "data disks",
        "metric": "disk.used_pct",
        "item": "/data",
        "from": "warn",
        "to": "error",
        "value": 96.2,
        "threshold": 95,
        "message": "data disks: /data disk 96.2% full (over 95%)",
        "since": "2026-11-27 09:14:00.000000000 -0500 "
      }
    ]
  }
  ```

  `status` is the system status at the time of the run. `from` is
  `unknown` for the first sample after a start. Times are in the
  [rata datetime format](../intro/conventions.md).
- `text`: the same, as lines for people: the subject, each change with
  its level, message, previous level, and since when, and then the system
  status, host, install, and time.
- `mail`: `text` after a `Subject:` header, so `sendmail <address>`
  sends it as it is.

**The environment** has these variables, so a command that ignores its
input, such as `curl`, can still use them:

| Variable | Value |
|---|---|
| `RATA_ALERT_STATUS` | The system status |
| `RATA_ALERT_LEVEL` | The worst new level in the batch |
| `RATA_ALERT_COUNT` | The number of changes |
| `RATA_ALERT_SUBJECT` | The subject |
| `RATA_ALERT_HOST` | The host name |
| `RATA_ALERT_TEST` | `1` for a test run, else `0` |

For example, a notifier that posts the subject to a chat webhook:

```toml
[[notify]]
command = ["sh", "-c", "curl -fsS -m 10 -d \"text=$RATA_ALERT_SUBJECT\" https://chat.example.com/hooks/ops"]
input   = "text"
```

## The subject

The subject shows how urgent a message is without opening it: the level
first, then the host, then what changed, within about 78 characters.

```text
ERROR web1: /data disk 96% full (over 95%)
ERROR web1: WEB not running, /data disk 96% full, +1 more
OK web1: /data disk 74% full, recovered (system still ERROR)
ERROR web1: WEB not running (at monitor start)
```

- The level is the worst new level in the batch.
- Changes are listed worst first; those that do not fit become `+N more`.
- A check's `name`, if set, comes before its message
  (`data disks: /data disk 96% full`).
- "(system still ERROR)" is added when the system status is worse than
  the level, so a recovery is not mistaken for an all-clear.
- "(at monitor start)" is added when every change is a problem found by
  the first sample after the monitor started.

The host is the machine's host name. To use another name everywhere (in
subjects, the JSON, and `RATA_ALERT_HOST`), set `host` at the top of
`monitor.toml`:

```toml
host = "prod-web1"
```

To add your own wording, such as an environment tag, set `subject` with
the placeholders `{level}`, `{status}`, `{host}`, `{summary}` (the
automatic list of changes), and `{count}`. The default is
`"{level} {host}: {summary}"`:

```toml
[[notify]]
subject = "[prod] {level} {host}: {summary}"
input   = "mail"
command = ["/usr/sbin/sendmail", "ops@example.com"]
```

## The heartbeat

A stopped monitor, or a machine that is down, cannot notify anyone. The
heartbeat covers that: it runs a command every `every` (1 second or
more), and you point the command at a "dead man's switch" service outside
the machine, which alerts you when the pings stop. Examples are
healthchecks.io, Uptime Kuma push monitors, Better Stack, and Cronitor.

```toml
[heartbeat]
every   = "30s"
command = ["curl", "-fsS", "-m", "10", "--retry", "2", "https://hc-ping.com/<uuid>"]
```

- The first run is right after the first sample.
- `RATA_STATUS` is set to the system status (`ok`, `warn`, or `error`),
  so a script can ping a different URL when the status is `error`.
- A run still going when the next is due makes that one skip.
- `timeout` defaults to the smaller of `every` and 30 seconds.
- Failures go to the monitor's log.

Leave the heartbeat out on a machine that is not always on, such as a
workstation: the service would alert you every time it sleeps. On any
machine, `rata mon -q` run from cron also catches an out-of-date monitor
(exit status 2).

## Testing

```console
$ rata mon --test-notify
notify 1 (/usr/sbin/sendmail): ok
heartbeat (curl): ok
```

This runs every notifier once with a test message (subject
`TEST <host>: rata notifier test`, `"test": true`, `RATA_ALERT_TEST=1`)
and the heartbeat once, and says whether each worked. The exit status is
3 if any failed. `rata check` also warns about a command whose program is
not found.

<!-- nav -->
[← 12. Health checks](health-checks.md) · [Contents](../README.md) · [14. The CSV files →](csv-files.md)
<!-- /nav -->
