# 23. Failing over

<!-- nav -->
[← 22. Starting and stopping a node](starting-and-stopping.md) · [Contents](../README.md) · [24. Promoting a tertiary →](promotion.md)
<!-- /nav -->

A **failover** makes the secondary the primary. The old primary stops its
services and goes to FAILED; the secondary goes through STARTING_PRIMARY
to PRIMARY, at the next epoch.

```console
$ rata failover
failed over to NY2 (epoch 8, NY1-7-1)
```

## rata failover

`rata failover` works on either node, the primary or the secondary,
whenever the two can reach each other. The primary coordinates:

1. It proposes the failover to the secondary, whose services that
   acknowledge states say whether they are ready to take over.
2. The secondary agrees (or warns, or refuses; see below).
3. The primary goes to FAILED and stops its services.
4. It records the handoff and tells the secondary to go ahead.
5. The secondary goes to STARTING_PRIMARY at the next epoch, its
   services start or change mode, and it settles as PRIMARY.

Each attempt has an id, such as `NY1-7-1` (the coordinator, the epoch,
the attempt), recorded on both nodes. If the last message is lost, the
secondary asks the old primary, whose handoff record says whether it
went ahead.

`--reason TEXT` records why; without it, the monitor records "rata
failover on NY2 by mark". The reason is in the state document, the
node's history, the monitor's log, and the notifications.

## Warnings and --force

The secondary's services may warn that taking over now would lose
something, such as a replica that is behind:

```console
$ rata failover
warn: PRICES is 4s behind the primary (replication_lag)
hint: nothing changed; to fail over anyway, run: rata failover --force
$ echo $?
1
```

Nothing changes, and `rata failover` exits 1. `rata failover --force`
goes ahead despite the warnings.

`--force` also goes ahead when the other node can't be reached:

- **On the secondary**, with the primary unreachable or its state
  unknown (a power failure, a monitor that was killed), the node becomes
  the primary at the next epoch. Use it only when you know the primary
  is down or cut off from its clients: if it is still running somewhere,
  the cluster has two primaries until it hears of the higher epoch.
- **On the primary**, with the secondary unreachable, the node goes to
  FAILED without a handoff, leaving the cluster without a primary.

When the last primary answers that it is STOPPED or FAILED with its
services stopped, the primary's slot is provably free, and `rata
failover` on the secondary needs no `--force`.

| Exit | Meaning |
|---|---|
| 0 | Done |
| 1 | Stopped by a warning; nothing changed |
| 3 | Refused (no secondary, the other node unreachable without `--force`, a failover already under way) or failed |

## Failing over automatically

A cluster fails over by itself only when something says the primary
can't go on:

- **A health check with `failover = true`** reaches `error`
  ([monitor.toml](../reference/monitor-toml.md#check)): for example, the
  data disk is full.
- **A service reports a failure** that only a failover fixes, through
  its library ([The node in a cluster](../develop/rust/cluster.md)).
- **`rata stop --failover`** on the primary.

The same exchange runs. If the secondary refuses or can't be reached,
the primary stays PRIMARY and alerts. `failover_cooldown` (ten minutes
by default) stops a cluster from failing over back and forth: within it
of the last failover, the primary stays and alerts instead.

On any other node, the same causes put the node in FAILED.

## After a failover

The old primary is FAILED, with only its `explicit_stop` services
running. Find out what went wrong, then bring it back, as the secondary
or as a tertiary:

```console
$ rata start --secondary
NY1 is SECONDARY (epoch 8): started (rata start by mark)
```

A plain `rata start` on a default primary whose slot is taken makes it
the secondary too. To make it the primary again, fail over back:
`rata failover` on either node.

<!-- nav -->
[← 22. Starting and stopping a node](starting-and-stopping.md) · [Contents](../README.md) · [24. Promoting a tertiary →](promotion.md)
<!-- /nav -->
