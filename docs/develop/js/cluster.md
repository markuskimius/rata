# 65. The node in a cluster

<!-- nav -->
[← 64. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [66. Evaluating REX →](rex.md)
<!-- /nav -->

In a [cluster](../../design/cluster.md), each install is a node, and the
node's monitor gives it a state: PRIMARY, SECONDARY, TERTIARY, one of the
states between them, STOPPED, or FAILED. A Node program can read the
node's state, wait for it to change, say it is ready in a new state,
report a failure that only a failover fixes, run the node's commands, and
find where a service runs on each node. This chapter builds `node.mjs`,
which does each, with the node methods of `Install`.

The program is
[dev/examples/js/node.mjs](../../../dev/examples/js/node.mjs). It opens
the install in `$RATA` as [an earlier
chapter](install-and-services.md#opening-an-install) does:

```sh
node node.mjs
node node.mjs watch PRICES
```

Every method asks the node's monitor on the cluster port, on loopback,
with the cluster's TLS and secret, on Node's thread pool, so the event
loop goes on meanwhile. The monitor must be running; when it isn't, the
methods reject with `monitor_down`. In an install without a cluster, the
node is always the primary: `nodeState` and `nodeWait` give that,
`nodeDocument` lists no other node, and the node's commands reject with
`not_in_cluster`.

## The node's state

`inst.nodeState()` resolves with the node's state document, and
`inst.nodeDocument()` with what [`rata node
--json`](../../reference/commands.md#rata-node) prints: that document as
`node`, and a row per node as `nodes`:

<!-- example: dev/examples/js/node.mjs#state -->
```js
/** This node's state, and every node of the cluster. */
async function show(inst) {
  const st = await inst.nodeState();
  console.log(`${st.node} is ${st.state} (epoch ${st.epoch}, ${st.phase})`);
  // What `rata node --json` prints: this node, and a row per node.
  const doc = await inst.nodeDocument();
  for (const n of doc.nodes) {
    console.log(`  ${n.node} ${n.state} DEFAULT_${n.default_role.toUpperCase()}`);
  }
}
```

- **`state`** is the node's state, such as `'PRIMARY'`. **`role`** is
  the role it has or is taking (`'primary'`, `'secondary'`, or
  `'tertiary'`; null when STOPPED or FAILED), and **`phase`** the coarse
  kind of state (`prestarting`, `starting`, `settled`, `stopping`,
  `stopped`, `failed`), which stays meaningful for states added later.
- **`epoch`** counts the cluster's failovers and starts; a primary with a
  lower epoch than one seen is stale. **`seq`** counts changes to the
  document, and **`reason`** says why the last one happened.
- **A row** has `node`, `host`, `port` (its cluster port), `state`,
  `default_role`, `this_node`, `reachable`, and `last_answer`. Another
  node's state is what this node's monitor last heard from it.

The documents keep the monitor's field names, as the other documents
(`monDocument`, `jobDocument`) do.

## Where a service runs

`inst.serviceOn(node, service)` resolves with a service's `{ host, port
}` on a node, or null, from `work/cfg/cluster.json`, which `rata
install` writes from `cluster.toml` (so it knows other nodes' ports even
when their base ports differ):

<!-- example: dev/examples/js/node.mjs#where -->
```js
/** Where a service runs on each node: its host and port. */
async function whereIs(inst, service) {
  const doc = await inst.nodeDocument();
  const names = doc.nodes.map((n) => n.node);
  if (names.length === 0) console.log('not in a cluster');
  for (const name of names) {
    const at = await inst.serviceOn(name, service);
    console.log(at ? `${name}: ${at.host}:${at.port}` : `${name}: not there`);
  }
}
```

A client that connects by name finds the primary's copy by itself ([RMP
in JavaScript](rmp.md#in-a-cluster)); this is for a program that wants a
particular node's.

## Waiting for a change

`inst.nodeWait({ after, service, timeout })` resolves when the
document's `seq` passes `after`, or when `timeout` milliseconds have
passed (with the same document): with 0, at once.
`service` names the service asking. A service declared with [`state =
"ack"`](../../reference/service-toml.md) must then acknowledge each state
with `inst.nodeAck`, saying it is ready in it; the monitor waits for that
(up to the cluster's `transition_timeout`, the answer's `deadline_ms`)
before it settles in the state. The answer is the state document with
`ack` and `deadline_ms` added:

<!-- example: dev/examples/js/node.mjs#watch -->
```js
/** Print each new state of the node (`states` of them), as `service`; a
 * service with `state = "ack"` says it is ready each time. */
async function watch(inst, service, states) {
  let [seq, last, seen] = [0, null, 0];
  while (seen < states) {
    // At once the first time (seq 0), then when the document changes;
    // after a minute without a change, the same document again.
    const st = await inst.nodeWait({ after: seq, service, timeout: 60000 });
    if (st.seq === seq) continue;
    seq = st.seq;
    if (st.ack) await inst.nodeAck(service, st.seq);
    // The document also changes within a state (during a failover, say):
    // print only new states.
    if (last !== st.state) {
      last = st.state;
      seen += 1;
      console.log(`${st.node} is ${st.state} (role ${st.role ?? 'none'}): ${st.reason}`);
    }
  }
}
```

- **Each answer** is the whole document, so a missed change costs
  nothing: the next answer has the state now.
- **`inst.nodeAck(service, seq, warnings)`** acknowledges the state
  `seq`. On a secondary, warnings (`{ code, message }` objects, or `[code,
  message]` pairs, such as replication lag) say why it shouldn't take
  over now: a `rata failover` without `--force` then stops with them.
- **A service that knows nothing of states** doesn't need any of this:
  with `run_in`, the monitor starts and stops it as the role changes, and
  `on_state` runs a command on every change.
- **Without a cluster**, the document changes only with `rata start` and
  `rata stop`.

## Reporting a failure

A service that finds a failure only a failover fixes (its data is
corrupt, say) reports it with `inst.reportFailure(service, reason)`. On
the primary, the monitor fails over to the secondary, if there is one
and it agrees; on any other node, the node goes to FAILED:

<!-- example: dev/examples/js/node.mjs#fail -->
```js
/** Report a failure that only a failover fixes, and say what the monitor
 * did: `failover` (the primary hands over to the secondary), `alert` (a
 * primary with no secondary to hand over to stays PRIMARY), `failed` (any
 * other node goes to FAILED), or `none` (already stopped or failed). */
async function fail(inst, service, reason) {
  const done = await inst.reportFailure(service, reason);
  console.log(`reported: ${done.action}`);
}
```

## The node's commands

`inst.startNode({ role, force })`, `inst.stopNode({ failover })`,
`inst.failover({ force, reason })`, and `inst.promote({ force })` do what
[`rata start`](../../reference/commands.md#rata-start), `rata stop`,
`rata failover`, and `rata promote` do on a cluster node, and resolve
with the monitor's document (`startNode` first starts RATA_MONITOR if it
isn't running; `role` is `'primary'`, `'secondary'`, `'tertiary'`, or
null). The monitor's refusals reject with a `RataError` whose `code` is
the monitor's, such as `peer_unreachable`, `role_taken`, or
`not_tertiary`; its `warning` is true when the monitor only warned and
nothing changed, which `force` would override:

<!-- example: dev/examples/js/node.mjs#failover -->
```js
/** Fail over, as `rata failover [--force]`. A warning (such as a secondary
 * that isn't ready) stops it unless `force`. */
async function failover(inst, force) {
  try {
    const doc = await inst.failover({ force, reason: 'node example' });
    console.log(`the primary is ${doc.primary ?? 'this node'}`);
  } catch (e) {
    if (!(e instanceof RataError && e.warning)) throw e;
    console.log(`stopped by a warning: ${e.detail}; --force goes ahead`);
  }
}
```

`e.detail` is the monitor's message alone; `e.message` ends with the
code, as every `RataError`'s does.

## The program

On NY2, the secondary of a two-node cluster, with PRICES on port 7770 of
each node, while `rata failover` runs on NY2 from another terminal:

```text
$ node node.mjs
NY2 is SECONDARY (epoch 3, settled)
  NY1 PRIMARY DEFAULT_PRIMARY
  NY2 SECONDARY DEFAULT_SECONDARY
$ node node.mjs where PRICES
NY1: ny1.example.com:7770
NY2: ny2.example.com:7770
$ node node.mjs watch PRICES
NY2 is SECONDARY (role secondary): started (rata start by mark)
NY2 is STARTING_PRIMARY (role primary): took over from NY1 (NY1-3-1)
NY2 is PRIMARY (role primary): took over from NY1 (NY1-3-1)
^C
$ node node.mjs fail PRICES "the feed is gone"
reported: alert
```

NY2, the primary now, has no secondary to hand over to, so it stays
PRIMARY and alerts.

## API summary

| | |
|---|---|
| `await inst.nodeState()` | The node's state document (`node`, `state`, `role`, `phase`, `epoch`, `seq`, `since`, `reason`, `peers`, …) |
| `await inst.nodeDocument()` | What `rata node --json` prints: `{ node, nodes }` |
| `await inst.nodeWait({ after, service, timeout })` | The next change: the state document with `ack` and `deadline_ms` |
| `await inst.nodeAck(service, seq, warnings)` | Ready in the state `seq` |
| `await inst.reportFailure(service, reason)` | A failure only a failover fixes; the answer's `action` |
| `await inst.startNode({ role, force })`, `await inst.stopNode({ failover })` | Start or stop the node |
| `await inst.failover({ force, reason })`, `await inst.promote({ force })` | Fail over; make a tertiary the secondary |
| `await inst.serviceOn(node, service)` | A service's `{ host, port }` on a node, or null |
| `RataError` (`code`, `detail`, `warning`) | The monitor refused, or couldn't be reached (`monitor_down`); not a cluster (`not_in_cluster`) |

<!-- nav -->
[← 64. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [66. Evaluating REX →](rex.md)
<!-- /nav -->
