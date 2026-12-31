# 25. Services and jobs in a cluster

<!-- nav -->
[← 24. Promoting a tertiary](promotion.md) · [Contents](../README.md) · [26. Watching a cluster →](watching.md)
<!-- /nav -->

The same `service.toml` and `cron.toml` serve every node. What runs on a
node depends on its role, and services that want to know about the
node's state can.

## Which services run

A service's `run_in` lists the roles it runs in:

<!-- toml: fragment -->
```toml
[[service]]
name   = "PRICES"
start  = "${RATA}/bin/prices"
port   = "+70"
run_in = ["primary"]               # only on the primary

[[service]]
name   = "REPLICA"
start  = "${RATA}/bin/replica"
run_in = ["secondary", "tertiary"] # everywhere but the primary
```

| Change | Services |
|---|---|
| Starting (STOPPED or FAILED → STARTING_X → X) | Those whose `run_in` includes X, and those without `run_in` |
| A failover or promotion (SECONDARY → PRIMARY, TERTIARY → SECONDARY) | Running ones keep running; those whose `run_in` has the old role and not the new stop first, then those whose `run_in` has the new role and not the old start |
| Stopping or failing (→ STOPPED or FAILED) | All stop but `explicit_stop` ones without `run_in` |

A service without `run_in` runs in every role. `run_in` wins over
`explicit_stop`: a primary-only service marked `explicit_stop` still
stops when its node leaves PRIMARY. The monitor never stops because of a
change of state.

`rata status` shows a service that isn't running because the node's role
leaves it out as `held`, which is not an error:

```console
$ rata status
NAME          STATE    PID   DESCRIPTION
RATA_MONITOR  running  4120  rata Monitor
RATA_CRON     running  4121  rata Scheduler
PRICES        held     -     Prices
REPLICA       running  4133  Replica
```

The monitor agrees: `rata mon` lists it as `held`, and its
`service.running` check is `ok` (`PRICES held`) rather than an error.

`rata start PRICES` on that node leaves it held too, and says so: a
primary-only service running on another node could write where it
mustn't.

## Services that follow the state

A service can follow the node's state in one of three ways:

- **`on_state`**: a command rata runs, without a shell, on every change,
  with the new state in its environment (`RATA_NODE_STATE`,
  `RATA_NODE_PREVIOUS`, `RATA_NODE_ROLE`, `RATA_NODE_WRITABLE`,
  `RATA_NODE_EPOCH`, `RATA_NODE_REASON`, `RATA_CLUSTER`, `RATA_NODE`; see
  [Environment variables](../reference/environment.md)). For a program
  that knows nothing of rata: a script that switches a database to
  read-write, say.
- **`state = "notify"`**: the service waits on its node's monitor for
  each change, through its library ([The node in a
  cluster](../develop/rust/cluster.md) and the same chapter for each
  language).
- **`state = "ack"`**: the same, and the monitor waits (up to
  `transition_timeout`) for the service to say it is ready in each new
  state before the node settles in it. On a secondary, its answer can
  warn that it shouldn't take over now, which stops a `rata failover`
  without `--force`.

Every service also gets `RATA_SERVICE`, its own name, in its
environment.

## Clients

A client that connects to a service by name in a cluster install finds
the copy on the primary when the service has a `run_in`, and follows it
across failovers, reconnecting by itself; for a service without
`run_in`, it uses this node's copy. [Following the
primary](../develop/rmp/following-the-primary.md) explains how; the
service's `want` setting changes the choice
([service.toml](../reference/service-toml.md#rmp-settings)).

A service that keeps running when its node leaves PRIMARY (an
`explicit_stop` one without `run_in`) closes the connections of the
clients that wanted the primary, so they move to the new one, unless it
sets `close_on_role_change = false`.

## Jobs

A job's `run_in` in `cron.toml` works the same way: on a node whose role
leaves it out, a scheduled run is skipped (recorded, not an error), and a
run that is going when the node leaves the role is stopped, and counts as
failed. `rata job start --force` runs a held job anyway.

<!-- toml: fragment -->
```toml
[[job]]
name     = "SETTLE"
schedule = "0 18 * * 1-5"
command  = "${RATA}/bin/settle"
run_in   = ["primary"]
```

<!-- nav -->
[← 24. Promoting a tertiary](promotion.md) · [Contents](../README.md) · [26. Watching a cluster →](watching.md)
<!-- /nav -->
