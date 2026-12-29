"""The program of docs/develop/python/cluster.md: this node of a cluster, as
a program sees it, in the rata install in $RATA.

    python node.py                        this node's state, and every node's
    python node.py where SERVICE          where SERVICE runs on each node
    python node.py watch SERVICE [N]      print each change of state (N of them)
    python node.py fail SERVICE REASON    report a failure only a failover fixes
    python node.py failover [--force]     fail over, as `rata failover` does

Exit code: 0, or 1 if the monitor refused or couldn't be reached.
"""

from __future__ import annotations

import sys

import rata


# [doc: state]
def show(inst: rata.Install) -> None:
    """This node's state, and every node of the cluster."""
    st = inst.node_state()
    print(f"{st['node']} is {st['state']} (epoch {st['epoch']}, {st['phase']})")
    # What `rata node --json` prints: this node, and a row per node.
    doc = inst.node_document()
    for n in doc["nodes"]:
        print(f"  {n['node']} {n['state']} DEFAULT_{n['default_role'].upper()}")
# [/doc]


# [doc: where]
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
# [/doc]


# [doc: watch]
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
# [/doc]


# [doc: fail]
def fail(inst: rata.Install, service: str, reason: str) -> None:
    """Report a failure that only a failover fixes, and say what the monitor
    did: `failover` (the primary hands over to the secondary), `alert` (a
    primary with no secondary to hand over to stays PRIMARY), `failed` (any
    other node goes to FAILED), or `none` (already stopped or failed)."""
    done = inst.report_failure(service, reason)
    print(f"reported: {done['action']}")
# [/doc]


# [doc: failover]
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
# [/doc]


def run(inst: rata.Install, args: list[str]) -> None:
    match args:
        case []:
            show(inst)
        case ["where", service]:
            where(inst, service)
        case ["watch", service]:
            watch(inst, service, None)
        case ["watch", service, n]:
            watch(inst, service, int(n) if n.isdigit() else 1)
        case ["fail", service, reason]:
            fail(inst, service, reason)
        case ["failover"]:
            failover(inst, False)
        case ["failover", "--force"]:
            failover(inst, True)
        case _:
            print("usage: node [where SERVICE | watch SERVICE [N] | fail SERVICE REASON | failover [--force]]", file=sys.stderr)


def main(args: list[str]) -> int:
    try:
        run(rata.Install.open(), args)
    except rata.Error as e:
        print(f"{e.message} ({e.code})", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        pass
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
