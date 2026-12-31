# 97. The monitor's topics

<!-- nav -->
[← 96. RMP errors a client sees](rmp-errors.md) · [Contents](../README.md) · [98. The scheduler's topics →](cron-topics.md)
<!-- /nav -->

RATA_MONITOR serves RMP on its own port (`"+67"`, 7767 by default) and,
in a cluster, on the cluster port (`"+69"`, 7769), which requires the
cluster's secret. Read-only topics are on both; the topics that change
the node are on the cluster port only. Every topic below has the
built-in `ping` and `info` beside it ([The RMP protocol](rmp-protocol.md#built-in-topics)).
[`rmp test`](commands.md#rmp-test) sends any of them by hand.

| Topic | Port | Does |
|---|---|---|
| [`status`](#status) | both | The monitor's document, as `rata mon --json` |
| [`node_state`](#node_state) | both | The node's state document |
| [`node_wait`](#node_wait) | both | The state document, once it changes |
| [`cluster_status`](#cluster_status) | both | The primary's and the secondary's state and status |
| [`node_start`](#node_start) | cluster | Start the node (`rata start`) |
| [`node_stop`](#node_stop) | cluster | Stop the node (`rata stop`) |
| [`node_failover`](#node_failover) | cluster | Fail over (`rata failover`) |
| [`node_promote`](#node_promote) | cluster | Make this tertiary the secondary (`rata promote`) |
| [`node_ack`](#node_ack) | cluster | A service is ready in a state |
| [`node_fail`](#node_fail) | cluster | A service reports a failure only a failover fixes |

The messages the monitors send each other on the cluster port are in
[Messages between monitors](cluster-messages.md).

## `status`

No content. The reply is the document [`rata mon
--json`](../monitoring/rata-mon.md#--json) prints, with the system's
`level` and `summary` (the [status
convention](rmp-protocol.md#the-status-topic)), rebuilt after each sample:

```json
{"version": 1, "level": "warn", "summary": "1 warning: /data disk 83.1% full",
 "status": {"level": "warn", "checks": ["…"]}, "time": "2026-12-28 14:30:00.000000000 -0500 ",
 "fresh": true, "monitor": "running", "services": ["…"], "jobs": ["…"]}
```

On the cluster port it is the same document; the other nodes' monitors
ask for it to show this node in their `rata mon`.

## `node_state`

No content. The reply is [the state document](#the-state-document):

```text
$ rmp test RATA_MONITOR node_state
{
  "cluster": "PRICES",
  "node": "NY1",
  "state": "PRIMARY",
  …
}
```

In an install without a cluster it is the standalone node's (always
PRIMARY once started).

## `node_wait`

Content: `{"after": SEQ, "service": NAME}`, both optional. The reply is
the state document once its `seq` is greater than `after`, or after 30
seconds with the same document; with `after` 0 (or no content), at once.
It also carries:

| Field | Meaning |
|---|---|
| `ack` | `true` when `service` has `state = "ack"`: it must answer this state with [`node_ack`](#node_ack) |
| `deadline_ms` | How long the monitor waits for acknowledgements (`transition_timeout`) |

```json
{"after": 41, "service": "PRICES"}
```

```json
{"cluster": "PRICES", "node": "NY2", "state": "STARTING_PRIMARY", "seq": 42,
 "takeover": null, "ack": true, "deadline_ms": 30000, "…": "…"}
```

Each answer is the whole document, so a service that misses one loses
nothing. During a failover, the secondary's document has `takeover` set
while it asks its `ack` services whether they are ready to take over.

## `cluster_status`

No content. The reply has `primary` and `secondary`, each `null` (no
node known in that role) or what this node's monitor last heard from
the node in it (when that is this node, its own state and `status` now):

```json
{"primary": {"node": "NY1", "reachable": true,
             "as_of": "2026-12-28 14:29:55.000000000 -0500 ",
             "state": {"node": "NY1", "state": "PRIMARY", "…": "…"},
             "status": {"level": "ok", "summary": "14 checks ok", "…": "…"}},
 "secondary": null}
```

`state` is that node's state document, `status` its monitor's `status`
document (above), and `as_of` when it was received. `rata mon` uses it.
In an install without a cluster, both are `null`.

## `node_start`

Content: `{"role": ROLE, "force": BOOL, "by": USER}`, all optional:
`role` (`"primary"`, `"secondary"`, `"tertiary"`, or `null` for the
default role) and `force` as `rata start`'s options, `by` for the reason
recorded. The reply, once the node has settled (or failed), is the state
document; errors:

| Code | When |
|---|---|
| `already_running` | The node isn't STOPPED or FAILED |
| `role_taken` | `--primary` or `--secondary`, and another node holds the slot (the node is FAILED) |

```json
{"role": "secondary", "force": false, "by": "mark"}
```

## `node_stop`

Content: `{"failover": BOOL, "by": USER}`. The reply is the state
document once the node is STOPPED, with, after stopping the primary
without `failover`, a `warning` and a `hint` (what `rata stop` prints):

```json
{"node": "NY1", "state": "STOPPED", "…": "…",
 "warning": "the cluster PRICES now has no primary",
 "hint": "to make NY2 the primary, run `rata failover` on NY2; to bring NY1 back, run `rata start`"}
```

With `failover`, the primary hands over first; the reply then has the new
`primary` and `epoch`.

## `node_failover`

Content: `{"force": BOOL, "reason": TEXT, "by": USER}`. With `force`,
send `ignore: ["*"]` too. The reply, once the secondary has taken over:

```json
{"primary": "NY2", "epoch": 8, "txn": "NY1-7-1"}
```

`warn` replies carry the secondary's warnings, such as its services'
`replication_lag`: nothing changed. Errors:

| Code | When |
|---|---|
| `not_primary`, `not_secondary` | This node isn't the primary or the secondary |
| `peer_unreachable` | The other node doesn't answer (`force` goes ahead) |
| `in_progress` | A failover is already under way |
| `not_ready` | There is no secondary to take over, or its services aren't ready |
| `stale_epoch` | The secondary knows a higher epoch |

With `force`, on the primary with no secondary in reach, the node goes
to FAILED without a handoff, and the reply's `primary` and `txn` are
`null`.

## `node_promote`

Content: `{"force": BOOL, "by": USER}`. The reply is the state document
once the node is SECONDARY. Errors: `not_tertiary` (this node isn't a
tertiary), `role_taken` (there is a secondary), `peer_unreachable` (no
primary answers; `force` takes the slot).

## `node_ack`

Content: `{"service": NAME, "seq": SEQ, "ok": BOOL, "message": TEXT,
"warnings": [{"code": CODE, "message": TEXT}]}`. A service with `state
= "ack"` says it is ready in the state `seq` (`ok` defaults to `true`;
`false` with a `message` says it can't be). During a failover, on the
secondary, `warnings` say why it shouldn't take over now; `rata failover`
then stops with them unless forced. The reply is `ok`; `stale_seq` when
`seq` isn't the state the monitor is waiting on.

```json
{"service": "PRICES", "seq": 42,
 "warnings": [{"code": "replication_lag", "message": "PRICES is 4s behind the primary"}]}
```

## `node_fail`

Content: `{"service": NAME, "reason": TEXT, "by": USER}`. A service
reports a failure that only a failover fixes. The reply's `action` says
what the monitor did:

| `action` | When |
|---|---|
| `failover` | The primary is failing over (with the attempt's `txn`) |
| `alert` | The primary has no secondary, or failed over within `failover_cooldown`: it stays PRIMARY and alerts |
| `failed` | Any other node: it goes to FAILED |
| `none` | The node is already STOPPED or FAILED |

```json
{"action": "failover", "txn": "NY1-7-2"}
```

## The state document

What `node_state` returns, `node_wait` delivers, and `rata node --json`
prints as `node`:

| Field | Meaning |
|---|---|
| `cluster` | The cluster's name; empty for a standalone install |
| `node`, `host` | This node's name and host |
| `default_role` | `primary`, `secondary`, or `tertiary` |
| `start_role` | The role option the node was started with, if any |
| `state`, `previous` | The state, and the one before |
| `phase` | `prestarting`, `starting`, `settled`, `stopping`, `stopped`, or `failed` |
| `role` | The role the node has or is taking; `null` when STOPPED or FAILED |
| `writable` | `true` only in PRIMARY |
| `epoch` | The highest epoch the node knows |
| `seq` | Counts changes to this document |
| `since` | When the node entered its state |
| `reason` | Why it did |
| `services` | `starting`, `running`, `stopping`, or `stopped` |
| `takeover` | During a failover, on the secondary: `{"txn", "from"}` |
| `grant` | During a promotion: `{"id", "to"}` |
| `handoff` | On an old primary: `{"txn", "to", "epoch"}`, the failover it committed |
| `peers` | What the node knows of each other node: `state`, `epoch`, `last_answer`, `reachable` |

<!-- nav -->
[← 96. RMP errors a client sees](rmp-errors.md) · [Contents](../README.md) · [98. The scheduler's topics →](cron-topics.md)
<!-- /nav -->
