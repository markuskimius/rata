# 26. Watching a cluster

<!-- nav -->
[← 25. Services and jobs in a cluster](services-and-jobs.md) · [Contents](../README.md) · [Part II. The Rata Expression Language (REX) →](../rex/README.md)
<!-- /nav -->

## rata node

`rata node` lists every node: its host and cluster port, its state, its
default role, and when this node last heard from it.

```console
$ rata node
Cluster PRICES   epoch 8

NODE  HOST                  STATE      DEFAULT            NOTE
NY1   ny1.example.com:7769  FAILED     DEFAULT_PRIMARY    last answer 14:29:51
NY2   ny2.example.com:7769  PRIMARY    DEFAULT_SECONDARY  this node, since 14:29:50
NJ1   nj1.example.com:7769  TERTIARY   DEFAULT_TERTIARY   unreachable; last answer 14:20:03

NY2: rata failover on NY2 by mark
```

`--watch` redraws it every second, and `--json` prints this node's
state document and a row per node ([rata
node](../reference/commands.md#rata-node)).

## rata mon

In a cluster, [`rata mon`](../monitoring/rata-mon.md#other-nodes) starts
with an overview of every node: its state, since when, its system level,
its default role, and its host. Then it shows this node, the primary, and
the secondary, each under a rule with its name and state; the other two
are shortened to their status and services. `--full` shows them whole,
`--node NAME` shows one node, and `--local` only this one. A node this
node can't reach shows the last data it sent, marked "as of".

## Health checks

The monitor checks the cluster at every sample, with these built-in
checks ([monitor.toml](../reference/monitor-toml.md#metrics)):

| Check | Level |
|---|---|
| `cluster.peer` | `warn` for each other node this node's monitor can't reach |
| `cluster.primary` | `error` when no node is PRIMARY, or two are; `warn` when no node it can reach is, and some can't be reached |
| `node.state` | `error` when this node is FAILED; `warn` when it has been starting for over twice `transition_timeout` |

Like every check, they show in `rata mon`, set its exit code, and send
notifications ([Notifications](../monitoring/notifications.md)). A
`[[check]]` of your own with `failover = true` fails the node over when
it reaches `error` ([Failing over](failover.md#failing-over-automatically)).

## History

Every change of state is a row in `work/monitor/node_YYYYMMDD.csv`:

```text
time,node,state,previous,role,epoch,reason
2026-12-28 14:29:50.104000000 -0500 ,NY2,STARTING_PRIMARY,SECONDARY,primary,8,rata failover on NY2 by mark
2026-12-28 14:29:50.731000000 -0500 ,NY2,PRIMARY,STARTING_PRIMARY,primary,8,rata failover on NY2 by mark
```

The monitor's log (`work/log/RATA_MONITOR_*.log`) has the same, with
what it did to services and what it asked of the other nodes.

## When something is wrong

| You see | What it means | What to do |
|---|---|---|
| A node stays in PRESTARTING_* | It can't reach every other node, and can't prove the slot free | Check the cluster port and the secret between the nodes; if the other node is down, `rata start --force` |
| `rata failover` fails with `peer_unreachable` | The other node's monitor doesn't answer | If it is down, `rata failover --force` on the secondary |
| A node is FAILED after a restart | Its last run ended without a clean stop | Find out why (the log), then `rata start` |
| `cluster.primary` is at `error` | No primary (or two) | `rata node` on each node; `rata failover` on the secondary, or `rata start` on the primary |
| A node is UNKNOWN to the others | Its monitor isn't running | `rata start RATA_MONITOR` there (or `rata start`) |
| `role_taken` on `rata start --primary` | Another node is the primary | Start it as `--secondary`, or fail over first |

<!-- nav -->
[← 25. Services and jobs in a cluster](services-and-jobs.md) · [Contents](../README.md) · [Part II. The Rata Expression Language (REX) →](../rex/README.md)
<!-- /nav -->
