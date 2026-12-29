# 20. Roles and states

<!-- nav -->
[← Clusters](README.md) · [Contents](../README.md) · [21. Setting up a cluster →](setting-up.md)
<!-- /nav -->

A node's **role** is the slot it holds: PRIMARY, SECONDARY, or TERTIARY.
Its **state** says where it is on the way into or out of a role. The
monitor keeps both, with the reason for the last change.

## The states

| State | Meaning | Services |
|---|---|---|
| `STOPPED` | Not started. The monitor runs and answers the other nodes | only `explicit_stop` ones |
| `PRESTARTING_PRIMARY`, `PRESTARTING_SECONDARY` | Starting: asking the other nodes whether the slot is free. Services are told nothing yet | as STOPPED |
| `STARTING_PRIMARY`, `STARTING_SECONDARY`, `STARTING_TERTIARY` | Taking the role: services start and get ready in it | starting |
| `PRIMARY` | Does the work; the only state in which the node is writable | running |
| `SECONDARY` | Ready to take over | running |
| `TERTIARY` | A spare; can become the secondary | running |
| `STOPPING_PRIMARY`, `STOPPING_SECONDARY`, `STOPPING_TERTIARY` | `rata stop`: services are stopping | stopping |
| `FAILED` | Like STOPPED, after a failure or a failover | only `explicit_stop` ones |

A node whose monitor isn't running is `UNKNOWN` to the others; a node
never says that of itself.

Every way into a role goes through `STARTING_<role>`, so services always
hear of a role before they are in it. A primary leaves its role only for
STOPPED or FAILED, and its services stop on the way: no server is ever
left running as primary after its node has stopped being one.

Services that want to tell states apart only coarsely can use the
state's **phase**: `prestarting`, `starting`, `settled` (PRIMARY,
SECONDARY, TERTIARY), `stopping`, `stopped`, or `failed`.

## Default roles and ranks

Each node has a **default role** in `cluster.toml`, the role it starts in
when `rata start` names none. A node not in its default role stands out
in `rata node` and `rata mon` (the default role is shown as
`DEFAULT_PRIMARY`, for example).

The **rank** breaks ties: default role first, then order in the file.
When two nodes start at once for the same slot, the better rank wins.

## Epochs

The cluster's **epoch** goes up by one each time a node becomes the
primary. Every node keeps the highest epoch it has seen, and every
message between monitors carries it. A primary that hears of a higher
epoch knows another node has become the primary since, and fails itself;
a client that has seen a higher epoch refuses a primary with a lower one.
So a primary that was cut off and missed a failover stops as soon as it
hears of it, and serves no one meanwhile.

## How a node moves between states

```text
┌───────────┬────────────────────────┬────────────────────────┬────────────────────────┬────────────────────────┐
│ FROM \ TO │ STOPPED                │ PRIMARY                │ SECONDARY              │ FAILED                 │
├───────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┤
│ STOPPED,  │ —                      │ rata start: through    │ rata start: through    │ rata start --primary   │
│ FAILED    │                        │ PRESTARTING_ and       │ PRESTARTING_ and       │ or --secondary when    │
│           │                        │ STARTING_PRIMARY, when │ STARTING_SECONDARY,    │ the slot is taken      │
│           │                        │ the slot is free       │ when the slot is free  │                        │
├───────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┤
│ PRIMARY   │ rata stop: through     │ —                      │ never                  │ a failover             │
│           │ STOPPING_PRIMARY       │                        │                        │                        │
├───────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┤
│ SECONDARY │ rata stop: through     │ a failover: through    │ —                      │ a failure it reports,  │
│           │ STOPPING_SECONDARY     │ STARTING_PRIMARY       │                        │ or another SECONDARY   │
│           │                        │                        │                        │ that ranks higher      │
├───────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┤
│ TERTIARY  │ rata stop: through     │ never                  │ rata promote: through  │ a failure it reports   │
│           │ STOPPING_TERTIARY      │                        │ STARTING_SECONDARY     │                        │
└───────────┴────────────────────────┴────────────────────────┴────────────────────────┴────────────────────────┘
```

A TERTIARY starts with `rata start --tertiary` (or as its default role),
through STARTING_TERTIARY. A secondary never becomes a tertiary: to free
the slot, stop the node and start it with `--tertiary`. The complete
table, with every condition, is in [Design: clusters](../design/cluster.md#transitions).

## The state document

The monitor gives the node's state as a JSON document, which `rata node
--json` prints and services wait for:

```json
{"cluster": "PRICES", "node": "NY2", "host": "ny2.example.com",
 "default_role": "secondary", "start_role": null,
 "state": "STARTING_PRIMARY", "previous": "SECONDARY",
 "phase": "starting", "role": "primary", "writable": false,
 "epoch": 8, "seq": 42, "since": "2026-12-28 09:30:02.000000000 -0500 ",
 "reason": "rata failover on NY2 by mark",
 "services": "starting", "takeover": null, "grant": null, "handoff": null,
 "peers": {"NY1": {"state": "FAILED", "epoch": 7,
                   "last_answer": "2026-12-28 09:30:01.912000000 -0500 ",
                   "reachable": true}}}
```

Every field is described in [The monitor's topics](../reference/monitor-topics.md#the-state-document).

<!-- nav -->
[← Clusters](README.md) · [Contents](../README.md) · [21. Setting up a cluster →](setting-up.md)
<!-- /nav -->
