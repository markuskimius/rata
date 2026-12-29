# 34. The node in a cluster

<!-- nav -->
[← 33. The rata crate](crate.md) · [Contents](../../README.md) · [35. Embedding REX →](embedding-rex.md)
<!-- /nav -->

In a [cluster](../../design/cluster.md), each install is a node, and the
node's monitor gives it a state: PRIMARY, SECONDARY, TERTIARY, one of the
states between them, STOPPED, or FAILED. A program can read the node's
state, wait for it to change, say it is ready in a new state, report a
failure that only a failover fixes, run the node's commands, and find
where a service runs on each node. This chapter builds `node`, which
does each, with `rata::cluster::node` (feature `cluster`, which the
default `cli` feature brings).

The program is
[dev/examples/rust/node.rs](../../../dev/examples/rust/node.rs), the cargo
example `node`. Run it with `RATA` set to a node's install:

```sh
cargo run --example node
cargo run --example node -- watch PRICES
```

Every function talks to the node's monitor on the cluster port, on
loopback, with the cluster's TLS and secret, so the monitor must be
running; when it isn't, they fail with `monitor_down`. In an install
without a cluster, the node is always the primary: `state` and `wait`
give that, `document` lists no other node, and the node's commands fail
with `not_in_cluster`.

## The node's state

`node::state` gives the node's state document (a `NodeState`), and
`node::document` what [`rata node --json`](../../reference/commands.md#rata-node)
prints: that document as `node`, and a row per node as `nodes`:

<!-- example: dev/examples/rust/node.rs#state -->
```rust
/// This node's state, and every node of the cluster.
fn show(rata: &Rata) -> rata::Result<()> {
    let st = node::state(rata)?;
    println!(
        "{} is {} (epoch {}, {})",
        st.node, st.state, st.epoch, st.phase
    );
    // What `rata node --json` prints: this node, and a row per node.
    let doc = node::document(rata)?;
    for n in doc["nodes"].as_array().into_iter().flatten() {
        println!(
            "  {} {} DEFAULT_{}",
            n["node"].as_str().unwrap_or(""),
            n["state"].as_str().unwrap_or(""),
            n["default_role"].as_str().unwrap_or("").to_uppercase()
        );
    }
    Ok(())
}
```

- **`state`** is the node's `State`, such as `State::Primary`; it prints
  as `PRIMARY`. **`role`** is the role it has or is taking (`None` when
  STOPPED or FAILED), and **`phase`** the coarse kind of state
  (`prestarting`, `starting`, `settled`, `stopping`, `stopped`,
  `failed`), which stays meaningful for states added later.
- **`epoch`** counts the cluster's failovers and starts; a primary with a
  lower epoch than one seen is stale. **`seq`** counts changes to the
  document, and **`reason`** says why the last one happened.
- **A row** has `node`, `host`, `port` (its cluster port), `state`,
  `default_role`, `this_node`, `reachable`, and `last_answer`. Another
  node's state is what this node's monitor last heard from it.

## Where a service runs

`node::service_on` gives a service's host and port on a node, from
`work/cfg/cluster.json`, which `rata install` writes from `cluster.toml`
(so it knows other nodes' ports even when their base ports differ):

<!-- example: dev/examples/rust/node.rs#where -->
```rust
/// Where a service runs on each node: its host and port.
fn where_is(rata: &Rata, service: &str) -> rata::Result<()> {
    let doc = node::document(rata)?;
    let names: Vec<&str> = doc["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n["node"].as_str())
        .collect();
    if names.is_empty() {
        println!("not in a cluster");
    }
    for name in names {
        match node::service_on(rata, name, service) {
            Some((host, port)) => println!("{name}: {host}:{port}"),
            None => println!("{name}: not there"),
        }
    }
    Ok(())
}
```

A client that connects by name finds the primary's copy by itself
([RMP in Rust](rmp.md)); this is for a program that wants a particular
node's.

## Waiting for a change

`node::wait(rata, after, service, timeout)` answers when the document's
`seq` passes `after`, or when `timeout` has passed (with the same
document): with 0, at once. `service` names the service asking. A
service declared with [`state = "ack"`](../../reference/service-toml.md)
must then acknowledge each state with `node::ack`, saying it is ready in
it; the monitor waits for that (up to the cluster's
`transition_timeout`, `change.deadline`) before it settles in the state:

<!-- example: dev/examples/rust/node.rs#watch -->
```rust
/// Print each new state of the node (`states` of them), as `service`; a
/// service with `state = "ack"` says it is ready each time.
fn watch(rata: &Rata, service: &str, states: usize) -> rata::Result<()> {
    let (mut seq, mut last, mut seen) = (0, None, 0);
    while seen < states {
        // At once the first time (seq 0), then when the document changes;
        // after a minute without a change, the same document again.
        let change = node::wait(rata, seq, Some(service), Duration::from_secs(60))?;
        let st = &change.state;
        if st.seq == seq {
            continue;
        }
        seq = st.seq;
        if change.ack {
            node::ack(rata, service, st.seq, &[])?;
        }
        // The document also changes within a state (during a failover,
        // say): print only new states.
        if last != Some(st.state) {
            last = Some(st.state);
            seen += 1;
            let role = st.role.map_or("none", |r| r.as_str());
            println!("{} is {} (role {role}): {}", st.node, st.state, st.reason);
        }
    }
    Ok(())
}
```

- **Each answer** is the whole document, so a missed change costs
  nothing: the next answer has the state now.
- **`node::ack(rata, service, seq, warnings)`** acknowledges the state
  `seq`. On a secondary, warnings (a code and a message each, such as
  replication lag) say why it shouldn't take over now: a `rata failover`
  without `--force` then stops with them.
- **A service that knows nothing of states** doesn't need any of this:
  with `run_in`, the monitor starts and stops it as the role changes, and
  `on_state` runs a command on every change.

## Reporting a failure

A service that finds a failure only a failover fixes (its data is
corrupt, say) reports it with `node::report_failure`. On the primary,
the monitor fails over to the secondary, if there is one and it agrees;
on any other node, the node goes to FAILED:

<!-- example: dev/examples/rust/node.rs#fail -->
```rust
/// Report a failure that only a failover fixes, and say what the monitor
/// did: `failover` (the primary hands over to the secondary), `alert`
/// (a primary with no secondary to hand over to stays PRIMARY), `failed`
/// (any other node goes to FAILED), or `none` (already stopped or failed).
fn fail(rata: &Rata, service: &str, reason: &str) -> rata::Result<()> {
    let done = node::report_failure(rata, service, reason)?;
    println!("reported: {}", done["action"].as_str().unwrap_or(""));
    Ok(())
}
```

## The node's commands

`node::start(rata, role, force)`, `node::stop(rata, failover)`,
`node::failover(rata, force, reason)`, and `node::promote(rata, force)`
do what [`rata start`](../../reference/commands.md#rata-start), `rata
stop`, `rata failover`, and `rata promote` do on a cluster node, and
answer with the monitor's document (`start` first starts RATA_MONITOR if
it isn't running). The monitor's refusals are `rata::Error::Cluster`,
whose `code()` is the monitor's, such as `peer_unreachable`,
`role_taken`, or `not_tertiary`; `warning` is set when the monitor only
warned and nothing changed, which `force` would override:

<!-- example: dev/examples/rust/node.rs#failover -->
```rust
/// Fail over, as `rata failover [--force]`. A warning (such as a
/// secondary that isn't ready) stops it unless `force`.
fn failover(rata: &Rata, force: bool) -> rata::Result<()> {
    match node::failover(rata, force, Some("node example")) {
        Ok(doc) => {
            println!(
                "the primary is {}",
                doc["primary"].as_str().unwrap_or("this node")
            );
            Ok(())
        }
        Err(rata::Error::Cluster {
            warning: true,
            message,
            ..
        }) => {
            println!("stopped by a warning: {message}; --force goes ahead");
            Ok(())
        }
        Err(e) => Err(e),
    }
}
```

## The program

On NY2, the secondary of a two-node cluster, with PRICES on port 7770 of
each node, while `rata failover` runs on NY2 from another terminal:

```text
$ cargo run -q --example node
NY2 is SECONDARY (epoch 3, settled)
  NY1 PRIMARY DEFAULT_PRIMARY
  NY2 SECONDARY DEFAULT_SECONDARY
$ cargo run -q --example node -- where PRICES
NY1: ny1.example.com:7770
NY2: ny2.example.com:7770
$ cargo run -q --example node -- watch PRICES
NY2 is SECONDARY (role secondary): started (rata start by mark)
NY2 is STARTING_PRIMARY (role primary): took over from NY1 (NY1-3-1)
NY2 is PRIMARY (role primary): took over from NY1 (NY1-3-1)
^C
$ cargo run -q --example node -- fail PRICES "the feed is gone"
reported: alert
```

NY2, the primary now, has no secondary to hand over to, so it stays
PRIMARY and alerts.

## API summary

| | |
|---|---|
| `node::state(&rata)` | The node's state: a `NodeState` (`node`, `state`, `role`, `phase`, `epoch`, `seq`, `since`, `reason`, `peers`, …) |
| `node::document(&rata)` | What `rata node --json` prints |
| `node::wait(&rata, after, service, timeout)` | The next change: a `Change` (`state`, `ack`, `deadline`) |
| `node::ack(&rata, service, seq, warnings)` | Ready in the state `seq` |
| `node::report_failure(&rata, service, reason)` | A failure only a failover fixes; the answer's `action` |
| `node::start(&rata, role, force)`, `node::stop(&rata, failover)` | Start or stop the node |
| `node::failover(&rata, force, reason)`, `node::promote(&rata, force)` | Fail over; make a tertiary the secondary |
| `node::service_on(&rata, node, service)` | A service's host and port on a node |
| `rata::Error::Cluster` (`code`, `message`, `warning`) | The monitor refused, or couldn't be reached (`monitor_down`); not a cluster (`not_in_cluster`) |

<!-- nav -->
[← 33. The rata crate](crate.md) · [Contents](../../README.md) · [35. Embedding REX →](embedding-rex.md)
<!-- /nav -->
