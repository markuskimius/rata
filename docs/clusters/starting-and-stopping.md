# 22. Starting and stopping a node

<!-- nav -->
[← 21. Setting up a cluster](setting-up.md) · [Contents](../README.md) · [23. Failing over →](failover.md)
<!-- /nav -->

In a cluster, `rata start` and `rata stop` without service names start
and stop the node: the monitor negotiates its role with the other nodes
and starts or stops the services that role needs. With names, they start
and stop those services, as everywhere.

## Starting

```console
$ rata start
RATA_MONITOR started
NY1 is PRIMARY (epoch 7): started (rata start by mark)
```

`rata start` starts the monitor if it isn't running, then asks it to
start the node in its default role:

1. **A primary or a secondary** first asks every other node for its state
   (PRESTARTING_PRIMARY or PRESTARTING_SECONDARY) and claims the slot.
   A stopped node's monitor still answers, so only a node that is down or
   cut off is silent.
2. **The slot is free**: the node goes to STARTING_<role>, its services
   start and get ready, and it settles in the role.
3. **The slot is taken**: a default primary whose slot is taken becomes
   the secondary, if that slot is free; a default secondary becomes the
   primary only when the default primary answers and the slot is provably
   free. Both slots taken: FAILED.
4. **A tertiary** starts at once, through STARTING_TERTIARY.

The role options set the role for this start, whatever the default:

| Option | The node |
|---|---|
| `--primary` | Becomes the primary, or goes to FAILED if another node is |
| `--secondary` | Becomes the secondary, or goes to FAILED if another node is |
| `--tertiary` | Becomes a tertiary |
| `--force` | Doesn't wait for nodes that don't answer |

`--primary` and `--secondary` are strict: there is no fallback to the
other slot.

## When the other nodes don't answer

A node that can't reach every other node waits, retrying, in
PRESTARTING_*, because it can't tell a node that is down from a network
that has split. After `prestart_timeout` (two minutes by default) it
goes on to STARTING_<role> anyway, but only if no node it can reach has
seen a primary, and its own saved state doesn't say another node became
the primary after it (a handoff).

When you know the other node is down, `rata start --force` goes ahead at
once, with the same checks. `prestart_timeout = "none"` waits as long as
it takes.

## Stopping

```console
$ rata stop
NY1 is STOPPED (epoch 7): stopped (rata stop by mark)
warn: the cluster PRICES now has no primary
hint: to make NY2 the primary, run `rata failover` on NY2; to bring NY1 back, run `rata start`
```

`rata stop` stops the node's services (all but the `explicit_stop`
ones, which include RATA_MONITOR and RATA_CRON) through STOPPING_<role>,
and ends STOPPED. It does exactly that: stopping the primary leaves the
cluster without one, and rata says so and what to run next.

- **`rata stop --failover`** on the primary hands the role to the
  secondary first (as `rata failover` does), then stops; the node ends
  STOPPED rather than FAILED.
- **`rata stop --all`** also stops the monitor. The other nodes then see
  this node as UNKNOWN, and can't tell it from a node that is down.
- **`rata restart`** without names stops the node and starts it again.

A stopped node keeps its monitor running, so the other nodes still hear
from it, and a `rata failover` on the secondary goes ahead without
`--force` once it answers that it is STOPPED.

## Starting after a crash

The monitor keeps the node's state in `work/cluster/state.json`, and
`rata start` keeps a record of each service it starts
([Run records](../services/starting-and-stopping.md)). When the monitor
starts:

- **After a clean stop**, the node is STOPPED.
- **When only the monitor restarted** (its services still running), it
  takes up its saved state again, after checking that no other node knows
  a higher epoch. Nothing changes: the state keeps its "since", its
  previous state, and its reason, and the history and the `on_state`
  hooks hear of nothing new.
- **After the node went down** (its services died with it), the node is
  FAILED ("the last run ended without a clean stop"), and needs a `rata
  start`. That is a change of state like any other: the history records
  it and every `on_state` hook runs, so a hook can release what the
  node held. Until the node starts again, `rata start NAME` holds a
  service whose `run_in` leaves out FAILED, as it does on any node
  outside the service's roles.

<!-- nav -->
[← 21. Setting up a cluster](setting-up.md) · [Contents](../README.md) · [23. Failing over →](failover.md)
<!-- /nav -->
