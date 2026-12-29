# 98. The scheduler's topics

<!-- nav -->
[← 97. The monitor's topics](monitor-topics.md) · [Contents](../README.md) · [99. Messages between monitors →](cluster-messages.md)
<!-- /nav -->

RATA_CRON serves RMP on its own port (`"+68"`, 7768 by default), with
the built-in `ping` and `info` ([The RMP protocol](rmp-protocol.md#built-in-topics))
and one topic of its own.

| Topic | Does |
|---|---|
| [`status`](#status) | The scheduler's document, as `rata job --json` |

## `status`

No content. The reply is the document [`rata job
--json`](commands.md#rata-job) prints, with the jobs' `level` and a
`summary` (the [status convention](rmp-protocol.md#the-status-topic)),
rebuilt once a second from the job state files and the loaded
`cron.toml`:

```text
$ rmp test RATA_CRON status
{
  "version": 1,
  "level": "ok",
  "summary": "2 jobs, none running",
  "jobs": [
    {"name": "ARCHIVE", "running": false, "state": {"…": "…"}},
    {"name": "REPORT", "running": false, "state": {"…": "…"}}
  ]
}
```

In a cluster, the scheduler follows its node's state like any server
started by name ([Following the primary](../develop/rmp/following-the-primary.md));
a client by name wants this node's copy, since RATA_CRON runs on every
node.

<!-- nav -->
[← 97. The monitor's topics](monitor-topics.md) · [Contents](../README.md) · [99. Messages between monitors →](cluster-messages.md)
<!-- /nav -->
