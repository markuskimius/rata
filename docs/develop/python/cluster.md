# 59. The node in a cluster

<!-- nav -->
[← 58. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [60. Evaluating REX →](rex.md)
<!-- /nav -->

In a [cluster](../../design/cluster.md), each install is a node, and the
node's monitor gives it a state: PRIMARY, SECONDARY, TERTIARY, one of the
states between them, STOPPED, or FAILED. A Python program can read the
node's state, wait for it to change, say it is ready in a new state,
report a failure that only a failover fixes, run the node's commands, and
find where a service runs on each node. This chapter builds `node.py`,
which does each, with the methods of `rata.Install` ([The install and its
services](install-and-services.md)).

The program is
[dev/examples/python/node.py](../../../dev/examples/python/node.py). It
opens the install in `$RATA` as [that
chapter](install-and-services.md#opening-an-install) does; run it with
`RATA` set to a node's install:

```sh
python node.py
python node.py watch PRICES
```

Every call but `service_on` talks to the node's monitor on the cluster
port, on loopback, with the cluster's TLS and secret, so the monitor
must be running; when it isn't, they raise `rata.Error` with the code
`monitor_down`. In an install without a cluster, the node is always the
primary: `node_state` and `node_wait` give that, `node_document` lists
no other node, and the node's commands raise `not_in_cluster`. Every
call that waits releases the GIL while it does.

## The node's state

`inst.node_state()` gives the node's state document, a dict, and
`inst.node_document()` what [`rata node
--json`](../../reference/commands.md#rata-node) prints: that document as
`node`, and a row per node as `nodes`:

<!-- example: dev/examples/python/node.py#state -->
```python
def show(inst: rata.Install) -> None:
    """This node's state, and every node of the cluster."""
    st = inst.node_state()
    print(f"{st['node']} is {st['state']} (epoch {st['epoch']}, {st['phase']})")
    # What `rata node --json` prints: this node, and a row per node.
    doc = inst.node_document()
    for n in doc["nodes"]:
        print(f"  {n['node']} {n['state']} DEFAULT_{n['default_role'].upper()}")
```

- **`state`** is the node's state, such as `"PRIMARY"`. **`role`** is
  the role it has or is taking (`"primary"`, `"secondary"`,
  `"tertiary"`, or None when STOPPED or FAILED; the type `rata.Role`),
  and **`phase`** the coarse kind of state (`prestarting`, `starting`,
  `settled`, `stopping`, `stopped`, `failed`), which stays meaningful
  for states added later.
- **`epoch`** counts the cluster's failovers and starts; a primary with a
  lower epoch than one seen is stale. **`seq`** counts changes to the
  document, and **`reason`** says why the last one happened.
- **A row** has `node`, `host`, `port` (its cluster port), `state`,
  `default_role`, `this_node`, `reachable`, and `last_answer`. Another
  node's state is what this node's monitor last heard from it.

## Where a service runs

`inst.service_on(node, service)` gives a service's host and port on a
node, as a tuple, or None, from `work/cfg/cluster.json`, which `rata
install` writes from `cluster.toml` (so it knows other nodes' ports even
when their base ports differ):

<!-- example: dev/examples/python/node.py#where -->
```python
def where(inst: rata.Install, service: str) -> None:
    """Where a service runs on each node: its host and port."""
    names = [n["node"] for n in inst.node_document()["nodes"]]
    if not names:
        print("not in a cluster")
    for name in names:
        place = inst.service_on(name, service)
        if place is None:
            print(f"{name}: not there")
        else:
            host, port = place
            print(f"{name}: {host}:{port}")
```

A client that connects by name finds the primary's copy by itself
([RMP in Python](rmp.md#in-a-cluster)); this is for a program that wants
a particular node's.

## Waiting for a change

`inst.node_wait(after=0, service=None, timeout=60.0)` answers when the
document's `seq` passes `after`, or when `timeout` seconds have passed
(with the same document): with 0, at once. `service` names the service
asking. The answer is the
state document with two more keys: `ack`, True when the service, declared
with [`state = "ack"`](../../reference/service-toml.md), must
acknowledge the state with `inst.node_ack`, saying it is ready in it, and
`deadline_ms`, how long the monitor waits for that (the cluster's
`transition_timeout`) before it settles in the state:

<!-- example: dev/examples/python/node.py#watch -->
```python
def watch(inst: rata.Install, service: str, states: int | None) -> None:
    """Print each new state of the node (`states` of them, or forever), as
    `service`; a service with `state = "ack"` says it is ready each time."""
    seq, last, seen = 0, None, 0
    while states is None or seen < states:
        # At once the first time (seq 0), then when the document changes;
        # after a minute without a change, the same document again.
        st = inst.node_wait(seq, service, timeout=60.0)
        if st["seq"] == seq:
            continue
        seq = st["seq"]
        if st["ack"]:
            inst.node_ack(service, seq)
        # The document also changes within a state (during a failover,
        # say): print only new states.
        if st["state"] != last:
            last = st["state"]
            seen += 1
            print(f"{st['node']} is {st['state']} (role {st['role'] or 'none'}): {st['reason']}", flush=True)
```

- **Each answer** is the whole document, so a missed change costs
  nothing: the next answer has the state now.
- **`inst.node_ack(service, seq, warnings=())`** acknowledges the state
  `seq`. On a secondary, warnings (code and message pairs, such as
  `("replication_lag", "4 s behind")`) say why it shouldn't take over
  now: a `rata failover` without `--force` then stops with them.
- **A service that knows nothing of states** doesn't need any of this:
  with `run_in`, the monitor starts and stops it as the role changes, and
  `on_state` runs a command on every change. Such a service shows as
  `held` in [`inst.status()`](install-and-services.md#which-services-are-running)
  while the node's role keeps it stopped.

## Reporting a failure

A service that finds a failure only a failover fixes (its data is
corrupt, say) reports it with `inst.report_failure(service, reason)`. On
the primary, the monitor fails over to the secondary, if there is one
and it agrees; on any other node, the node goes to FAILED:

<!-- example: dev/examples/python/node.py#fail -->
```python
def fail(inst: rata.Install, service: str, reason: str) -> None:
    """Report a failure that only a failover fixes, and say what the monitor
    did: `failover` (the primary hands over to the secondary), `alert` (a
    primary with no secondary to hand over to stays PRIMARY), `failed` (any
    other node goes to FAILED), or `none` (already stopped or failed)."""
    done = inst.report_failure(service, reason)
    print(f"reported: {done['action']}")
```

## The node's commands

`inst.start_node(role=None, force=False)`, `inst.stop_node(failover=False)`,
`inst.failover(force=False, reason=None)`, and `inst.promote(force=False)`
do what [`rata start`](../../reference/commands.md#rata-start), `rata
stop`, `rata failover`, and `rata promote` do on a cluster node, and
return the monitor's document as a dict (`start_node` first starts
RATA_MONITOR if it isn't running). The monitor's refusals raise
`rata.Error`, whose `code` is the monitor's, such as `peer_unreachable`,
`role_taken`, or `not_tertiary`; `warning` is True when the monitor only
warned and nothing changed, which `force` would override:

<!-- example: dev/examples/python/node.py#failover -->
```python
def failover(inst: rata.Install, force: bool) -> None:
    """Fail over, as `rata failover [--force]`. A warning (such as a
    secondary that isn't ready) stops it unless `force`."""
    try:
        doc = inst.failover(force, reason="node example")
    except rata.Error as e:
        if not e.warning:
            raise
        print(f"stopped by a warning: {e.message}; --force goes ahead")
        return
    print(f"the primary is {doc.get('primary') or 'this node'}")
```

## The program

On NY2, the secondary of a two-node cluster, with PRICES on port 7770 of
each node, while `rata failover` runs on NY2 from another terminal:

```text
$ python node.py
NY2 is SECONDARY (epoch 3, settled)
  NY1 PRIMARY DEFAULT_PRIMARY
  NY2 SECONDARY DEFAULT_SECONDARY
$ python node.py where PRICES
NY1: ny1.example.com:7770
NY2: ny2.example.com:7770
$ python node.py watch PRICES
NY2 is SECONDARY (role secondary): started (rata start by mark)
NY2 is STARTING_PRIMARY (role primary): took over from NY1 (NY1-3-1)
NY2 is PRIMARY (role primary): took over from NY1 (NY1-3-1)
^C
$ python node.py fail PRICES "the feed is gone"
reported: alert
```

NY2, the primary now, has no secondary to hand over to, so it stays
PRIMARY and alerts.

## API summary

| | |
|---|---|
| `inst.node_state()` | The node's state document, a dict (`node`, `state`, `role`, `phase`, `epoch`, `seq`, `since`, `reason`, `peers`, …) |
| `inst.node_document()` | What `rata node --json` prints, a dict |
| `inst.node_wait(after=0, service=None, timeout=60.0)` | The next change: the state document, with `ack` and `deadline_ms` |
| `inst.node_ack(service, seq, warnings=())` | Ready in the state `seq` |
| `inst.report_failure(service, reason)` | A failure only a failover fixes; the answer's `action` |
| `inst.start_node(role=None, force=False)`, `inst.stop_node(failover=False)` | Start or stop the node |
| `inst.failover(force=False, reason=None)`, `inst.promote(force=False)` | Fail over; make a tertiary the secondary |
| `inst.service_on(node, service)` | A service's host and port on a node, or None |
| `rata.Role` | The role names, as a type |
| `rata.Error` (`code`, `message`, `warning`) | The monitor refused, or couldn't be reached (`monitor_down`); not a cluster (`not_in_cluster`) |

<!-- nav -->
[← 58. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [60. Evaluating REX →](rex.md)
<!-- /nav -->
