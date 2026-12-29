# 53. The node in a cluster

<!-- nav -->
[← 52. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [54. Evaluating REX →](rex.md)
<!-- /nav -->

In a [cluster](../../design/cluster.md), each install is a node, and the
node's monitor gives it a state: PRIMARY, SECONDARY, TERTIARY, one of the
states between them, STOPPED, or FAILED. A C++ program can read the
node's state, wait for it to change, say it is ready in a new state,
report a failure that only a failover fixes, run the node's commands,
and find where a service runs on each node. This chapter builds `node`,
which does each, with `rata::Install`'s `node_` functions. [The C
chapter](../c/cluster.md) has more on what each call does.

The program is [dev/examples/cpp/node.cpp](../../../dev/examples/cpp/node.cpp).
It reads JSON with `json_lite.hpp`, from the same folder, which is
enough for the example (`json::item` gives an array's elements); a real
program would use a JSON library. Build it as [Getting
started](getting-started.md#building) shows, and run it with `RATA` set
to a node's install:

```sh
c++ -std=c++17 node.cpp $(pkg-config --cflags --libs rata_static) -o node
./node
./node watch PRICES
```

Every function talks to the node's monitor on the cluster port, on
loopback, with the cluster's TLS and secret, so the monitor must be
running; when it isn't, they throw `monitor_down`. In an install without
a cluster, the node is always the primary: `node_state()` and
`node_wait()` give that, `node_document()` lists no other node, and the
node's commands throw `not_in_cluster`.

## The node's state

`node_state()` returns the node's state document, and `node_document()`
what [`rata node --json`](../../reference/commands.md#rata-node) prints:
that document as `node`, and a row per node as `nodes`. Both are JSON
text; the example's `text` reads a string field of one:

<!-- example: dev/examples/cpp/node.cpp#state -->
```cpp
// The string at `key` in a JSON object ("" if none).
std::string text(std::optional<std::string_view> json, std::string_view key) {
    return json::string(json::field(json, key)).value_or("");
}

// This node's state, and every node of the cluster.
void show(const rata::Install& install) {
    std::string st = install.node_state();
    std::cout << text(st, "node") << " is " << text(st, "state") << " (epoch "
              << static_cast<uint64_t>(json::number(json::field(st, "epoch")).value_or(0)) << ", "
              << text(st, "phase") << ")\n";
    // What `rata node --json` prints: this node, and a row per node.
    std::string doc = install.node_document();
    auto nodes = json::field(doc, "nodes");
    for (size_t k = 0; auto row = json::item(nodes, k); k++) {
        std::string role = text(row, "default_role");
        for (char& c : role) c = static_cast<char>(std::toupper(static_cast<unsigned char>(c)));
        std::cout << "  " << text(row, "node") << " " << text(row, "state") << " DEFAULT_" << role << "\n";
    }
}
```

- **`state`** is the node's state, such as `"PRIMARY"`. **`role`** is
  the role it has or is taking (`null` when STOPPED or FAILED), and
  **`phase`** the coarse kind of state (`prestarting`, `starting`,
  `settled`, `stopping`, `stopped`, `failed`).
- **`epoch`** counts the cluster's failovers and starts; **`seq`**
  counts changes to the document, and **`reason`** says why the last one
  happened.
- **A row** has `node`, `host`, `port` (its cluster port), `state`,
  `default_role`, `this_node`, `reachable`, and `last_answer`. Another
  node's state is what this node's monitor last heard from it.

## Where a service runs

`node_service_on(node, service)` gives a service's host and port on a
node, a `rata::Place`, from `work/cfg/cluster.json`, which `rata
install` writes from `cluster.toml`; nothing when the node or the
service isn't there (or the install isn't in a cluster):

<!-- example: dev/examples/cpp/node.cpp#where -->
```cpp
// Where a service runs on each node: its host and port.
void where(const rata::Install& install, const std::string& service) {
    std::string doc = install.node_document();
    auto nodes = json::field(doc, "nodes");
    if (!json::item(nodes, 0)) std::cout << "not in a cluster\n";
    for (size_t k = 0; auto row = json::item(nodes, k); k++) {
        std::string name = text(row, "node");
        if (auto place = install.node_service_on(name, service)) {
            std::cout << name << ": " << place->host << ":" << place->port << "\n";
        } else {
            std::cout << name << ": not there\n";
        }
    }
}
```

A client that connects by name finds the primary's copy by itself
([RMP in C++](rmp.md#in-a-cluster)); this is for a program that wants a
particular node's.

## Waiting for a change

`node_wait(after, service, timeout_ms)` answers when the document's
`seq` passes `after`, or when `timeout_ms` milliseconds have passed (with
the same document): with 0, at once. The answer is the state document
with two more fields: `ack`, true when `service` is declared with
[`state = "ack"`](../../reference/service-toml.md) and must acknowledge
the state with `node_ack`, and `deadline_ms`, how long the monitor waits
for that before it settles in the state:

<!-- example: dev/examples/cpp/node.cpp#watch -->
```cpp
// Print each new state of the node (`states` of them), as `service`; a
// service with `state = "ack"` says it is ready each time.
void watch(rata::Install& install, const std::string& service, uint64_t states) {
    uint64_t seq = 0, seen = 0;
    std::string last;
    while (seen < states) {
        // At once the first time (seq 0), then when the document changes;
        // after a minute without a change, the same document again.
        std::string doc = install.node_wait(seq, service, 60000);
        auto now = static_cast<uint64_t>(json::number(json::field(doc, "seq")).value_or(0));
        if (now == seq) continue;
        seq = now;
        if (json::field(doc, "ack") == "true") install.node_ack(service, seq);
        // The document also changes within a state (during a failover,
        // say): print only new states.
        std::string state = text(doc, "state");
        if (state != last) {
            last = state;
            seen++;
            std::string role = json::string(json::field(doc, "role")).value_or("none");  // null: none
            std::cout << text(doc, "node") << " is " << state << " (role " << role << "): " << text(doc, "reason")
                      << std::endl;
        }
    }
}
```

- **Each answer** is the whole document, so a missed change costs
  nothing: the next answer has the state now.
- **`node_ack(service, seq, warnings)`** acknowledges the state `seq`.
  On a secondary, warnings (`rata::Warning`s, a `code` and a `message`
  each, such as replication lag) say why it shouldn't take over now: a
  `rata failover` without `--force` then stops with them.
- **A service that knows nothing of states** doesn't need any of this:
  with `run_in`, the monitor starts and stops it as the role changes.

`node_wait` blocks the thread for up to `timeout_ms`, so a service that
does other work waits on a thread of its own.

## Reporting a failure

A service that finds a failure only a failover fixes reports it with
`node_report_failure(service, reason)`. On the primary, the monitor
fails over to the secondary, if there is one and it agrees; on any other
node, the node goes to FAILED. The answer's `action` says which:

<!-- example: dev/examples/cpp/node.cpp#fail -->
```cpp
// Report a failure that only a failover fixes, and say what the monitor
// did: `failover` (the primary hands over to the secondary), `alert` (a
// primary with no secondary to hand over to stays PRIMARY), `failed` (any
// other node goes to FAILED), or `none` (already stopped or failed).
void fail(rata::Install& install, const std::string& service, const std::string& reason) {
    std::string done = install.node_report_failure(service, reason);
    std::cout << "reported: " << text(done, "action") << "\n";
}
```

## The node's commands

`node_start(role, force)`, `node_stop(failover)`, `node_failover(force,
reason)`, and `node_promote(force)` do what [`rata
start`](../../reference/commands.md#rata-start), `rata stop`, `rata
failover`, and `rata promote` do on a cluster node, and return the
monitor's document as JSON text (`node_start` first starts RATA_MONITOR
if it isn't running). `role` is `"primary"`, `"secondary"`,
`"tertiary"`, or nothing. The monitor's refusals throw `rata::Error`,
whose `code()` is the monitor's, such as `peer_unreachable`,
`role_taken`, or `not_tertiary`; `warning()` is true when the monitor
only warned and nothing changed, which `force` would override:

<!-- example: dev/examples/cpp/node.cpp#failover -->
```cpp
// Fail over, as `rata failover [--force]`. A warning (such as a secondary
// that isn't ready) stops it unless `force`.
void failover(rata::Install& install, bool force) {
    try {
        std::string doc = install.node_failover(force, "node example");
        std::cout << "the primary is " << json::string(json::field(doc, "primary")).value_or("this node") << "\n";
    } catch (const rata::Error& e) {
        if (!e.warning()) throw;
        std::cout << "stopped by a warning: " << e.message() << "; --force goes ahead\n";
    }
}
```

## The program

On NY2, the secondary of a two-node cluster, with PRICES on port 7770 of
each node, while `rata failover` runs on NY2 from another terminal:

```text
$ ./node
NY2 is SECONDARY (epoch 3, settled)
  NY1 PRIMARY DEFAULT_PRIMARY
  NY2 SECONDARY DEFAULT_SECONDARY
$ ./node where PRICES
NY1: ny1.example.com:7770
NY2: ny2.example.com:7770
$ ./node watch PRICES
NY2 is SECONDARY (role secondary): started (rata start by mark)
NY2 is STARTING_PRIMARY (role primary): took over from NY1 (NY1-3-1)
NY2 is PRIMARY (role primary): took over from NY1 (NY1-3-1)
^C
$ ./node fail PRICES "the feed is gone"
reported: alert
```

NY2, the primary now, has no secondary to hand over to, so it stays
PRIMARY and alerts.

## API summary

| | |
|---|---|
| `install.node_state()` | The node's state document, as JSON text |
| `install.node_document()` | What `rata node --json` prints |
| `install.node_wait(after, service = {}, timeout_ms = 60000)` | The next change: the state document, with `ack` and `deadline_ms` |
| `install.node_ack(service, seq, warnings = {})` | Ready in the state `seq`; `rata::Warning` is a `code` and a `message` |
| `install.node_report_failure(service, reason)` | A failure only a failover fixes; the answer's `action` |
| `install.node_start(role = {}, force = false)`, `install.node_stop(failover = false)` | Start or stop the node |
| `install.node_failover(force = false, reason = {})`, `install.node_promote(force = false)` | Fail over; make a tertiary the secondary |
| `install.node_service_on(node, service)` | A service's `rata::Place` (`host`, `port`) on a node, or nothing |
| `rata::Error` (`code()`, `message()`, `warning()`) | The monitor refused, or couldn't be reached (`monitor_down`); not a cluster (`not_in_cluster`) |

<!-- nav -->
[← 52. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [54. Evaluating REX →](rex.md)
<!-- /nav -->
