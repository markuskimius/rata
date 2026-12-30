# 71. The node in a cluster

<!-- nav -->
[← 70. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [72. Evaluating REX →](rex.md)
<!-- /nav -->

In a [cluster](../../design/cluster.md), each install is a node, and the
node's monitor gives it a state: PRIMARY, SECONDARY, TERTIARY, one of the
states between them, STOPPED, or FAILED. A Java program can read the
node's state, wait for it to change, say it is ready in a new state,
report a failure that only a failover fixes, run the node's commands, and
find where a service runs on each node. This chapter builds `Node`, which
does each, with the methods of `Install` ([The install and its
services](install-and-services.md)).

The program is
[dev/examples/java/Node.java](../../../dev/examples/java/Node.java). Run
it with `RATA` set to a node's install:

```sh
java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.0.jar Node.java
java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.0.jar Node.java watch PRICES
```

<!-- example: dev/examples/java/Node.java#imports -->
```java
import io.github.markuskimius.rata.Install;
import io.github.markuskimius.rata.Json;
import io.github.markuskimius.rata.NodeChange;
import io.github.markuskimius.rata.RataException;
import io.github.markuskimius.rata.ServiceAddress;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
```

Every method talks to the node's monitor on the cluster port, on
loopback, with the cluster's TLS and secret, so the monitor must be
running; when it isn't, they throw `RataException` `monitor_down`. In an
install without a cluster, the node is always the primary: `nodeState`
and `nodeWait` give that, `nodeDocument` lists no other node, and the
node's commands throw `not_in_cluster`.

## The node's state

`inst.nodeState()` gives the node's state document, and
`inst.nodeDocument()` what [`rata
node --json`](../../reference/commands.md#rata-node) prints: that
document as `node`, and a row per node as `nodes`. Both are `Map`s of
what the library's JSON reader makes, as `monDocument` is ([The monitor
and jobs](monitor-and-jobs.md)); `nodeStateJson()` and
`nodeDocumentJson()` are the text:

<!-- example: dev/examples/java/Node.java#state -->
```java
/** This node's state, and every node of the cluster. */
static void show(Install inst) {
    Map<String, Object> st = inst.nodeState();
    System.out.println(st.get("node") + " is " + st.get("state") + " (epoch " + st.get("epoch") + ", " + st.get("phase") + ")");
    // What `rata node --json` prints: this node, and a row per node.
    Map<String, Object> doc = inst.nodeDocument();
    for (Object row : (List<?>) doc.get("nodes")) {
        Map<String, Object> n = Json.object(row);
        String role = ((String) n.get("default_role")).toUpperCase(Locale.ROOT);
        System.out.println("  " + n.get("node") + " " + n.get("state") + " DEFAULT_" + role);
    }
}
```

- **`state`** is the node's state, such as `"PRIMARY"`. **`role`** is
  the role it has or is taking (`"primary"`, `"secondary"`, or
  `"tertiary"`; `Json.NULL` when STOPPED or FAILED), and **`phase`** the
  coarse kind of state (`prestarting`, `starting`, `settled`,
  `stopping`, `stopped`, `failed`), which stays meaningful for states
  added later.
- **`epoch`** counts the cluster's failovers and starts; a primary with a
  lower epoch than one seen is stale. **`seq`** counts changes to the
  document, and **`reason`** says why the last one happened.
- **A row** has `node`, `host`, `port` (its cluster port), `state`,
  `default_role`, `this_node`, `reachable`, and `last_answer`. Another
  node's state is what this node's monitor last heard from it.

## Where a service runs

`inst.serviceOn(node, service)` gives a service's host and port on a
node, a `ServiceAddress` (`host()`, `port()`), from
`work/cfg/cluster.json`, which `rata install` writes from `cluster.toml`
(so it knows other nodes' ports even when their base ports differ). It
is empty when the node or the service (with a port) isn't there, or the
install isn't in a cluster:

<!-- example: dev/examples/java/Node.java#where -->
```java
/** Where a service runs on each node: its host and port. */
static void whereIs(Install inst, String service) {
    List<String> names = new ArrayList<>();
    for (Object row : (List<?>) inst.nodeDocument().get("nodes")) {
        names.add((String) Json.object(row).get("node"));
    }
    if (names.isEmpty()) {
        System.out.println("not in a cluster");
    }
    for (String name : names) {
        Optional<ServiceAddress> at = inst.serviceOn(name, service);
        if (at.isPresent()) {
            System.out.println(name + ": " + at.get().host() + ":" + at.get().port());
        } else {
            System.out.println(name + ": not there");
        }
    }
}
```

A client that connects by name finds the primary's copy by itself ([RMP
in Java](rmp.md#in-a-cluster)); this is for a program that wants a
particular node's.

## Waiting for a change

`inst.nodeWait(after, service, timeout)` answers when the document's
`seq` passes `after`, or when `timeout` has passed (with the same
document): with 0, at once. It waits on the calling thread, and returns a `NodeChange`:
`state()`, the document; `seq()`, its `seq`; `ack()`; and `deadline()`.
`service` names the service asking (it may be null). A service declared
with [`state = "ack"`](../../reference/service-toml.md) must then
acknowledge each state with `inst.nodeAck`, saying it is ready in it;
the monitor waits for that (up to the cluster's `transition_timeout`,
`deadline()`) before it settles in the state:

<!-- example: dev/examples/java/Node.java#watch -->
```java
/** Print each new state of the node ({@code states} of them), as
 * {@code service}; a service with {@code state = "ack"} says it is
 * ready each time. */
static void watch(Install inst, String service, long states) {
    long seq = 0;
    long seen = 0;
    Object last = null;
    while (seen < states) {
        // At once the first time (seq 0), then when the document changes;
        // after a minute without a change, the same document again.
        NodeChange change = inst.nodeWait(seq, service, Duration.ofSeconds(60));
        Map<String, Object> st = change.state();
        if (change.seq() == seq) {
            continue;
        }
        seq = change.seq();
        if (change.ack()) {
            inst.nodeAck(service, seq);
        }
        // The document also changes within a state (during a failover,
        // say): print only new states.
        if (!st.get("state").equals(last)) {
            last = st.get("state");
            seen++;
            Object role = st.get("role") instanceof String r ? r : "none";
            System.out.println(st.get("node") + " is " + st.get("state") + " (role " + role + "): " + st.get("reason"));
        }
    }
}
```

- **Each answer** is the whole document, so a missed change costs
  nothing: the next answer has the state now.
- **`inst.nodeAck(service, seq, warnings)`** acknowledges the state
  `seq`. On a secondary, warnings (a `Map` of code to message, such as
  replication lag) say why it shouldn't take over now: a `rata failover`
  without `--force` then stops with them. `inst.nodeAck(service, seq)`
  gives none.
- **A service that knows nothing of states** doesn't need any of this:
  with `run_in`, the monitor starts and stops it as the role changes, and
  `on_state` runs a command on every change. `inst.status()` shows such
  a service as `held` while the node's role keeps it stopped
  ([The install and its services](install-and-services.md)).

## Reporting a failure

A service that finds a failure only a failover fixes (its data is
corrupt, say) reports it with `inst.reportFailure(service, reason)`. On
the primary, the monitor fails over to the secondary, if there is one and
it agrees; on any other node, the node goes to FAILED:

<!-- example: dev/examples/java/Node.java#fail -->
```java
/** Report a failure that only a failover fixes, and say what the monitor
 * did: {@code failover} (the primary hands over to the secondary),
 * {@code alert} (a primary with no secondary to hand over to stays
 * PRIMARY), {@code failed} (any other node goes to FAILED), or
 * {@code none} (already stopped or failed). */
static void fail(Install inst, String service, String reason) {
    Map<String, Object> done = inst.reportFailure(service, reason);
    System.out.println("reported: " + done.get("action"));
}
```

## The node's commands

`inst.startNode(role, force)` (or `inst.startNode()`),
`inst.stopNode(failover)`, `inst.failover(force, reason)`, and
`inst.promote(force)` do what [`rata
start`](../../reference/commands.md#rata-start), `rata stop`, `rata
failover`, and `rata promote` do on a cluster node, and answer with the
monitor's document (`startNode` first starts RATA_MONITOR if it isn't
running; `role` is `"primary"`, `"secondary"`, `"tertiary"`, or null).
The monitor's refusals are a `RataException` whose `code()` is the
monitor's, such as `peer_unreachable`, `role_taken`, or `not_tertiary`;
`warning()` is true when the monitor only warned and nothing changed,
which `force` would override:

<!-- example: dev/examples/java/Node.java#failover -->
```java
/** Fail over, as `rata failover [--force]`. A warning (such as a
 * secondary that isn't ready) stops it unless {@code force}. */
static void failover(Install inst, boolean force) {
    try {
        Map<String, Object> doc = inst.failover(force, "node example");
        Object primary = doc.get("primary") instanceof String p ? p : "this node";
        System.out.println("the primary is " + primary);
    } catch (RataException e) {
        if (!e.warning()) {
            throw e;
        }
        System.out.println("stopped by a warning: " + e.detail() + "; --force goes ahead");
    }
}
```

## The program

On NY2, the secondary of a two-node cluster, with PRICES on port 7770 of
each node, while `rata failover` runs on NY2 from another terminal:

```text
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.0.jar Node.java
NY2 is SECONDARY (epoch 3, settled)
  NY1 PRIMARY DEFAULT_PRIMARY
  NY2 SECONDARY DEFAULT_SECONDARY
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.0.jar Node.java where PRICES
NY1: ny1.example.com:7770
NY2: ny2.example.com:7770
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.0.jar Node.java watch PRICES
NY2 is SECONDARY (role secondary): started (rata start by mark)
NY2 is STARTING_PRIMARY (role primary): took over from NY1 (NY1-3-1)
NY2 is PRIMARY (role primary): took over from NY1 (NY1-3-1)
^C
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.0.jar Node.java fail PRICES "the feed is gone"
reported: alert
```

NY2, the primary now, has no secondary to hand over to, so it stays
PRIMARY and alerts.

## API summary

| | |
|---|---|
| `inst.nodeState()`, `inst.nodeStateJson()` | The node's state document (`node`, `state`, `role`, `phase`, `epoch`, `seq`, `since`, `reason`, `peers`, …) |
| `inst.nodeDocument()`, `inst.nodeDocumentJson()` | What `rata node --json` prints |
| `inst.nodeWait(after, service, timeout)` | The next change: a `NodeChange` (`state()`, `seq()`, `ack()`, `deadline()`) |
| `inst.nodeAck(service, seq[, warnings])` | Ready in the state `seq`; warnings as a `Map` of code to message |
| `inst.reportFailure(service, reason)` | A failure only a failover fixes; the answer's `action` |
| `inst.startNode([role, force])`, `inst.stopNode(failover)` | Start or stop the node |
| `inst.failover(force, reason)`, `inst.promote(force)` | Fail over; make a tertiary the secondary |
| `inst.serviceOn(node, service)` | A service's host and port on a node: an `Optional<ServiceAddress>` |
| `RataException` (`code()`, `detail()`, `warning()`) | The monitor refused, or couldn't be reached (`monitor_down`); not a cluster (`not_in_cluster`) |

<!-- nav -->
[← 70. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [72. Evaluating REX →](rex.md)
<!-- /nav -->
