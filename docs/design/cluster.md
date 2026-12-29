# Appendix F. Design: clusters, roles, and failover

<!-- nav -->
[← Appendix E. Design: RMP, the rata messaging protocol](rmp.md) · [Contents](../README.md) · [Appendix G. Contributing →](../contributing.md)
<!-- /nav -->

Status: being built on the `cluster` branch (planned for rata 0.13.0).
This file records the design and the reasons for it. The rata book's
user documentation for clusters is written alongside the code.

A **node** is one rata install (one `$RATA`). A **cluster** is a group of
nodes that serve the same thing. Each node has a **role**: at most one
PRIMARY, at most one SECONDARY, and any number of TERTIARY nodes. The
primary does the work; the secondary is ready to take over; tertiaries
are spares that can become the secondary.

The monitor (RATA_MONITOR) manages the node: it holds the node's default
role and current **state**, negotiates with the other nodes' monitors,
tells the node's services about changes, and starts and stops the
services whose role requires it.

## Principles

1. **A node becomes PRIMARY only by agreement, by proof that no other
   node holds PRIMARY, by an operator's `--force`, or after
   `prestart_timeout` with no sign of another primary.** Silence from a
   peer never gives a node a role. A network partition looks the same as
   a dead node, and two primaries are worse than none.
2. **Heartbeats can only take a role away**, and only on positive
   evidence: a PRIMARY that sees another PRIMARY with a higher epoch
   fails itself.
3. **Epochs.** The cluster's epoch goes up by one each time a node enters
   STARTING_PRIMARY. Every node saves the highest epoch it knows, every
   message between monitors carries it, and the higher epoch wins.
4. **A role starts only after the node is announced in it.** Every way
   into a role goes through `STARTING_<role>`, the signal to services to
   get ready in that mode.
5. **Leaving PRIMARY always stops the node's services.** A primary leaves
   only for STOPPED or FAILED, so no running server loses PRIMARY
   underneath its clients.
6. **A FAILED node runs only its `explicit_stop` services**, the same set
   a STOPPED node keeps (RATA_MONITOR and RATA_CRON by default).
7. **Commands do what they say.** No interactive prompts; `--force` is
   the confirmation. A command never second-guesses the operator: a bare
   `rata stop` on the primary stops it and leaves the cluster without a
   primary, with a warning that says so and what to run next.
8. **All messages are RMP `request` and `reply`.** No new message types.

Not a goal, ever: automatic failover decided by a majority of nodes.

## Configuration

`core/cfg/cluster.toml`, rendered by `rata install` like every config
file. A package carries the shared node list; each install's own file
names its node:

<!-- toml: fragment -->
```toml
# core/cfg/cluster.toml
version = 1
this_node = "NY1"
{% include glob("*/include/cluster.toml") %}
```

<!-- toml: fragment -->
```toml
# <package>/include/cluster.toml
name      = "PRICES"
port      = "+69"            # the cluster port: base_port + 69 (TLS, secret required)
secret    = "cluster.secret"
base_port = 7700             # default for every node
prestart_timeout   = "2m"    # longest a node stays in PRESTARTING_* ("none": no limit)
peer_interval      = "30s"   # how often the monitor polls peers (default: its interval)
transition_timeout = "30s"   # longest wait for services to get ready or acknowledge
failover_cooldown  = "10m"   # no automatic failover within this time of the last one

[[node]]
name = "NY1"
host = "ny1.example.com"
default_role = "primary"

[[node]]
name = "NY2"
host = "ny2.example.com"
default_role = "secondary"

[[node]]
name = "NJ1"
host = "nj1.example.com"
base_port = 7800             # a node can override the base port
default_role = "tertiary"
```

- Without `this_node`, an install is the `[[node]]` whose `host` is one of
  the machine's names or addresses; more than one match is an error.
- `default_role` defaults to `primary`.
- **Rank** breaks ties: default role first, then order in the file.
- Without a `[[node]]` (no `cluster.toml`, or one with only
  `base_port`), the node is a standalone PRIMARY: STOPPED →
  STARTING_PRIMARY → PRIMARY, with no negotiation.

### Ports

A port can be a number (absolute), `"+N"` (this node's `base_port` plus
N), or a rex expression such as `{{ rata.node.base_port + 70 }}`. The
default base port, 7700, keeps today's ports: 7767 for the monitor, 7768
for the scheduler, 7769 for the cluster port.

- `"+N"` is resolved when a config is read, against this node's base
  port; the service keeps the offset too (`port_offset`). A remote
  `[[service]]` can use `"+N"` only if it also names its `node`.
- Templates can read `rata.cluster`, `rata.node`, and `rata.services`.
  `rata install` renders `cluster.toml` first, then `service.toml`, then
  everything else, so each file can read what came before it.
- `rata install` renders `service.toml` once per `[[node]]` and records
  every node's service ports in `work/cfg/cluster.json`, so a client can
  find a service on another node. The connection header names the node
  and `info` names the service, so a wrong port is caught.
- Two nodes on the same host must not share a port.

## States

| State | Meaning | Holds slot | Writable | Services |
|---|---|---|---|---|
| `STOPPED` | Not started; the monitor runs and answers peers | — | no | only `explicit_stop` |
| `PRESTARTING_PRIMARY` | Negotiating to start for primary; services told nothing | — | no | as STOPPED |
| `PRESTARTING_SECONDARY` | The same, for secondary | — | no | as STOPPED |
| `STARTING_PRIMARY` | Becoming primary; services get ready | primary | no | starting |
| `STARTING_SECONDARY` | Becoming secondary | secondary | no | starting |
| `STARTING_TERTIARY` | Becoming tertiary | — | no | starting |
| `PRIMARY` | | primary | yes | running |
| `SECONDARY` | Can take over | secondary | no | running |
| `TERTIARY` | Can be promoted to secondary | — | no | running |
| `STOPPING_PRIMARY` | `rata stop` of the primary | primary | no | stopping |
| `STOPPING_SECONDARY` | | secondary | no | stopping |
| `STOPPING_TERTIARY` | | — | no | stopping |
| `FAILED` | Like STOPPED; the last run failed | its last slot until its services have stopped | no | only `explicit_stop` |

A node whose monitor isn't running is `UNKNOWN` to its peers; a node
never reports that about itself. A pending agreement is a field, not a
state: `takeover` (a failover the secondary agreed to) and `grant` (a
promotion the primary granted).

## Transitions

Rows are the current state, columns the target; each cell gives the
state passed through, then what causes the move. "Default" means no
role option was given to `rata start`.

```text
┌───────────┬────────────────────────┬────────────────────────┬────────────────────────┬────────────────────────┬────────────────────────┐
│ FROM \ TO │ STOPPED                │ PRIMARY                │ SECONDARY              │ TERTIARY               │ FAILED                 │
├───────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┤
│ STOPPED   │ —                      │ PRESTARTING_PRIMARY,   │ PRESTARTING_SECONDARY, │ STARTING_TERTIARY      │ PRESTARTING_PRIMARY,   │
│           │                        │ then STARTING_PRIMARY  │ then                   │ • --tertiary           │ then FAILED            │
│           │                        │ • --primary or default │ STARTING_SECONDARY     │ • default tertiary     │ • --primary, another   │
│           │                        │   primary, PRIMARY     │ • --secondary, no      │                        │   PRIMARY answers      │
│           │                        │   slot proven free     │   SECONDARY seen       │                        │ • default primary,     │
│           │                        │ • prestart_timeout     │ • default secondary,   │                        │   both slots taken     │
│           │                        │   passes, no reachable │   PRIMARY taken or not │                        │ • failover check at    │
│           │                        │   node has seen a      │   provably free, no    │                        │   error                │
│           │                        │   PRIMARY, and its     │   SECONDARY seen       │                        │                        │
│           │                        │   last known primary   │ • prestart_timeout     │                        │ PRESTARTING_SECONDARY, │
│           │                        │   isn't another node   │   passes               │                        │ then FAILED            │
│           │                        │ • --primary --force:   │                        │                        │ • --secondary, another │
│           │                        │   same, without        │ PRESTARTING_PRIMARY,   │                        │   SECONDARY            │
│           │                        │   waiting              │ then                   │                        │ • default secondary,   │
│           │                        │                        │ STARTING_SECONDARY     │                        │   both slots taken     │
│           │                        │ PRESTARTING_SECONDARY, │ • default primary,     │                        │ • failover check at    │
│           │                        │ then STARTING_PRIMARY  │   PRIMARY taken, no    │                        │   error                │
│           │                        │ • default secondary,   │   SECONDARY seen       │                        │                        │
│           │                        │   the default primary  │                        │                        │ STARTING_*, then       │
│           │                        │   answers and the      │                        │                        │ FAILED                 │
│           │                        │   PRIMARY slot is      │                        │                        │ • a service fails to   │
│           │                        │   proven free          │                        │                        │   get ready, or a      │
│           │                        │                        │                        │                        │   failover check       │
│           │                        │ STARTING_PRIMARY only  │                        │                        │   reaches error,       │
│           │                        │ • no cluster.toml      │                        │                        │   before it settles    │
├───────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┤
│ PRIMARY   │ STOPPING_PRIMARY       │ —                      │ —                      │ —                      │ Direct                 │
│           │ • rata stop            │                        │                        │                        │ • rata failover on     │
│           │                        │                        │                        │                        │   either node, the two │
│           │                        │                        │                        │                        │   in contact           │
│           │                        │                        │                        │                        │ • rata failover        │
│           │                        │                        │                        │                        │   --force on this      │
│           │                        │                        │                        │                        │   node, secondary      │
│           │                        │                        │                        │                        │   unreachable          │
│           │                        │                        │                        │                        │ • failover check at    │
│           │                        │                        │                        │                        │   error (secondary     │
│           │                        │                        │                        │                        │   accepts)             │
│           │                        │                        │                        │                        │ • a service's          │
│           │                        │                        │                        │                        │   node_fail (secondary │
│           │                        │                        │                        │                        │   accepts)             │
│           │                        │                        │                        │                        │ • rata stop with       │
│           │                        │                        │                        │                        │   failover_on_stop     │
│           │                        │                        │                        │                        │   (secondary accepts)  │
│           │                        │                        │                        │                        │ • sees a PRIMARY with  │
│           │                        │                        │                        │                        │   a higher epoch       │
├───────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┤
│ SECONDARY │ STOPPING_SECONDARY     │ STARTING_PRIMARY       │ —                      │ —                      │ Direct                 │
│           │ • rata stop            │ • rata failover on     │                        │                        │ • failover check at    │
│           │                        │   either node, the two │                        │                        │   error                │
│           │                        │   in contact (on the   │                        │                        │ • a service's          │
│           │                        │   primary's commit)    │                        │                        │   node_fail            │
│           │                        │ • the primary's        │                        │                        │ • sees another         │
│           │                        │   automatic failover   │                        │                        │   SECONDARY with a     │
│           │                        │   (on its commit)      │                        │                        │   better rank          │
│           │                        │ • rata failover        │                        │                        │                        │
│           │                        │   --force on this      │                        │                        │ STARTING_PRIMARY, then │
│           │                        │   node, primary        │                        │                        │ FAILED                 │
│           │                        │   unreachable or its   │                        │                        │ • a service fails to   │
│           │                        │   state unknown        │                        │                        │   get ready, or a      │
│           │                        │                        │                        │                        │   failover check       │
│           │                        │                        │                        │                        │   reaches error,       │
│           │                        │                        │                        │                        │   during the failover  │
├───────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┤
│ TERTIARY  │ STOPPING_TERTIARY      │ —                      │ STARTING_SECONDARY     │ —                      │ Direct                 │
│           │ • rata stop            │                        │ • rata promote (the    │                        │ • failover check at    │
│           │                        │                        │   primary grants the   │                        │   error                │
│           │                        │                        │   slot)                │                        │ • a service's          │
│           │                        │                        │ • rata promote --force │                        │   node_fail            │
│           │                        │                        │   (no primary          │                        │                        │
│           │                        │                        │   reachable)           │                        │ STARTING_SECONDARY,    │
│           │                        │                        │                        │                        │ then FAILED            │
│           │                        │                        │                        │                        │ • a service fails to   │
│           │                        │                        │                        │                        │   get ready, or a      │
│           │                        │                        │                        │                        │   failover check       │
│           │                        │                        │                        │                        │   reaches error,       │
│           │                        │                        │                        │                        │   during the promotion │
├───────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┼────────────────────────┤
│ FAILED    │ —                      │ Same as STOPPED        │ Same as STOPPED        │ Same as STOPPED        │ Same as STOPPED        │
└───────────┴────────────────────────┴────────────────────────┴────────────────────────┴────────────────────────┴────────────────────────┘
```

- `--primary` and `--secondary` are strict: the node takes that role or
  goes to FAILED. Only a node started on its default role falls back.
- A secondary never becomes a tertiary (there is no `rata demote`).
- If only the monitor restarted, with the services still running, it
  resumes its saved state, after checking that no peer knows a higher
  epoch.

### Services across transitions

| Change | Services |
|---|---|
| STOPPED or FAILED → STARTING_X → X | Start those whose `run_in` includes X (default: all) |
| SECONDARY → STARTING_PRIMARY → PRIMARY, TERTIARY → STARTING_SECONDARY → SECONDARY | Keep running ones running; first stop those whose `run_in` has the old role and not the new, then start those whose `run_in` has the new role and not the old |
| Anything → STOPPED or FAILED | Stop all but `explicit_stop` services with the default `run_in` |

`run_in` wins over `explicit_stop`: a primary-only writer marked
`explicit_stop` still stops when the node leaves PRIMARY. The monitor is
never stopped by a change of state.

## Startup

1. `rata start` starts the monitor if needed, then sends it
   `node_start {role, force}`; the role is the option given or the
   default role.
2. A tertiary goes straight to STARTING_TERTIARY.
3. A primary or secondary enters PRESTARTING_<role>, asks every peer for
   `node_state`, and sends `cluster_claim`. A peer grants a claim unless
   it holds the slot or is claiming it with a better rank. The node
   decides as soon as the answers are enough:

   | Asked for | Outcome |
   |---|---|
   | primary (default role) | slot free → STARTING_PRIMARY; PRIMARY taken, SECONDARY free → STARTING_SECONDARY; both taken → FAILED |
   | `--primary` | slot free → STARTING_PRIMARY; another PRIMARY → FAILED |
   | secondary (default role) | the default primary answers and PRIMARY is free → STARTING_PRIMARY; else no SECONDARY seen → STARTING_SECONDARY; both taken → FAILED |
   | `--secondary` | no SECONDARY seen → STARTING_SECONDARY; another SECONDARY → FAILED |

4. A stopped peer still answers (its monitor runs in STOPPED and
   FAILED), so only a dead or cut-off node is silent.
5. After `prestart_timeout` the node goes on to STARTING_<role> anyway,
   but only if no reachable node, tertiaries included, has seen a
   PRIMARY, and its own saved state doesn't name another node as the last
   primary (a handoff). `rata start --primary --force` does the same at
   once. `"none"` waits forever.
6. Entering STARTING_PRIMARY takes the highest known epoch plus one.

## Failover

`rata failover` works on either node when they can reach each other;
automatic failover takes the same path.

1. On the secondary, it sends `failover_request` to the primary, which
   coordinates.
2. The primary picks a `txn` and sends `failover_propose`. The secondary
   asks its `ack` services whether they are ready (a `takeover` field in
   `node_wait`) and answers `ok` (it records the pending takeover and
   stays SECONDARY), `warn` (the services' warnings, such as
   `replication_lag`; `rata failover` exits 1, and `--force` retries with
   `ignore`), or an error (`not_ready`, `not_secondary`, `stale_epoch`,
   `in_progress`).
3. The primary goes to FAILED and stops its services, still holding the
   slot until they have stopped.
4. It saves the handoff and sends `failover_commit {txn, epoch N+1}`.
5. The secondary goes to STARTING_PRIMARY at epoch N+1, then PRIMARY.

A lost commit: the secondary asks the old primary for `node_state`; its
`handoff` names the `txn`. If the old primary can't be reached, the
secondary stays SECONDARY with the takeover pending and alerts, until
`--force`. Cancelling (`failover_abort`) is possible only before step 3.

`--force` means "go ahead despite what would stop you": a missing
connection to the other node, or the secondary's warning. When the nodes
are in contact the normal exchange still runs. On the secondary, with the
primary unreachable or its state unknown, it goes to STARTING_PRIMARY at
the next epoch; on the primary, with the secondary unreachable, it goes
to FAILED without a handoff.

If the last primary answers that it is STOPPED or FAILED with its
services stopped, the PRIMARY slot is provably free, and `rata failover`
on the secondary goes ahead without `--force`.

**Automatic failover**: a `[[check]]` with `failover = true` at error, a
service's `node_fail`, or `rata stop --failover` on the primary. The same
exchange runs; if the secondary refuses or can't be reached, the primary
stays PRIMARY and alerts. `failover_cooldown` stops flapping.

**Reasons**: `--reason TEXT` is recorded with the change; without it the
monitor writes "rata failover on NY2 by mark". The reason goes to the
state document, the history, the log, and the notifiers.

## Promotion

`rata promote` on a tertiary sends `promote_request` to the primary,
which grants the secondary slot to one node at a time (a grant id). The
node goes to STARTING_SECONDARY, then SECONDARY. Refused: it stays
TERTIARY and the command exits 3. With no primary reachable, `--force`
takes the slot without a grant. The primary frees a grant when the node
reports SECONDARY, TERTIARY, or FAILED, or after `transition_timeout`.

## Stopping and conflicts

- A bare `rata stop` puts the node in STOPPING_<role>, stops its
  services except `explicit_stop` ones, and ends STOPPED. On the primary
  it warns that the cluster has no primary and says what to run.
- `rata stop --failover` on the primary hands off first; the old primary
  ends STOPPED.
- `rata stop --all` also stops the monitor; peers then see UNKNOWN.
- Two primaries: the lower epoch fails; with equal epochs, the worse rank.
- Two secondaries: the worse rank fails.

## Messages

Each monitor serves the node's **cluster port** (TLS, the cluster
secret) next to its normal port, and keeps one connection open to every
peer's cluster port. Topics that change anything are on the cluster port
only; read-only ones are on both. Topic names follow RMP's rule (letters,
digits, `_`).

| Topic | Asked by | Purpose |
|---|---|---|
| `node_state` | anyone | This node's state document |
| `node_wait` | local services | Wait for the next state change |
| `cluster_status` | `rata mon` | The PRIMARY's and SECONDARY's cached `status` documents |
| `node_ack` | local services | Acknowledge a state, or report readiness with warnings |
| `node_fail` | local services | The node is failing |
| `node_start`, `node_failover`, `node_promote` | the CLI and libraries | `rata start`, `rata failover`, `rata promote` |
| `cluster_claim` | a starting node | Claim a slot |
| `failover_request` | the secondary | Ask the primary to fail over |
| `failover_propose`, `failover_commit`, `failover_abort` | the primary | The steps of a failover |
| `promote_request` | a tertiary | Ask for the secondary slot |
| `role_notice` | any node | Announce its own change; the reply is the receiver's state |

`txn` names one failover attempt (`"NY1-7-1"`: coordinator, epoch,
attempt), carried by the proposal, commit, and abort and saved in both
nodes' state. Unlike RMP's `id`, which matches one reply on one
connection, it ties requests together across reconnects and restarts: a
stale commit has another `txn` and is refused (`unknown_txn`), a repeated
one gets the same answer, and a lost one can be checked in the old
primary's `handoff`. Grants get ids the same way (`"NY1-7-g1"`).

Peers are polled every `peer_interval` (`node_state`, and the PRIMARY's
and SECONDARY's whole `status`); changes travel at once by
`role_notice`, so polling is only a fallback.

The monitor's codes: `role_taken`, `not_primary`, `not_secondary`,
`not_ready`, `stale_epoch`, `in_progress`, `unknown_txn`, `stale_seq`,
`peer_unreachable`, `already_running`. Clients add `no_primary`.

The state document:

```json
{"cluster":"PRICES","node":"NY2","host":"ny2.example.com",
 "default_role":"secondary","start_role":null,
 "state":"STARTING_PRIMARY","previous":"SECONDARY",
 "phase":"starting","role":"primary","writable":false,
 "epoch":8,"seq":42,"since":"2026-12-28 09:30:02.000000000 -0500 ",
 "reason":"rata failover on NY2 by mark",
 "services":"starting","takeover":null,"grant":null,"handoff":null}
```

`phase` (`prestarting`, `starting`, `settled`, `stopping`, `stopped`,
`failed`) lets services handle states added later.

## Services and jobs

- **State-aware services** hold a `node_wait` request open; the monitor
  answers it when the state changes (or after 30 s with the current
  state). Each answer is the whole current state, so a missed one costs
  nothing. Services declared `state = "ack"` acknowledge with
  `node_ack`; the monitor waits for them, up to `transition_timeout`.
- **Every service** can have `run_in` (the roles it runs in), `on_state`
  (a command run without a shell on every change, with
  `RATA_NODE_STATE`, `RATA_NODE_PREVIOUS`, `RATA_NODE_ROLE`,
  `RATA_NODE_WRITABLE`, `RATA_NODE_EPOCH`, `RATA_NODE_REASON`,
  `RATA_CLUSTER`, and `RATA_NODE`), and `state` (`none`, `notify`, or
  `ack`). `rata start` sets `RATA_SERVICE` for every service.
- **Service states** gain *held* (not running because the role excludes
  it; not an error) and *crashed* (rata started it and it died without a
  clean stop).
- **Run records**: `rata start` writes `work/run/service/<NAME>.json`
  with the matching PIDs, their start times, and the boot time; a clean
  stop deletes it. A record whose processes are gone means a crash. At
  startup the monitor uses its own record and the services' to tell a
  clean stop, a monitor-only restart (resume), and a node that went down
  (the last run is recorded as FAILED).
- **Jobs** get `run_in` too. A scheduled run outside its roles is
  skipped (recorded, not an error); a running job whose role is left is
  stopped and counts as failed; `rata job start --force` runs a held job.
- `close_on_role_change` (on by default) closes `want = primary` clients
  of an `explicit_stop` server that keeps running when its node leaves
  PRIMARY.

## RMP clients

- A server started by name in a cluster install follows its node's state
  and reports it in the WebSocket upgrade response:
  `Rmp-Node: cluster=PRICES; node=NY1; state=PRIMARY; epoch=7`.
- A client says what it wants with `Rmp-Node-Want`: `primary` (the
  default in a cluster), `local` (this node's copy), or `any`. A server
  that doesn't match refuses with HTTP 421 and an `Rmp-Primary` hint; the
  client also checks the response header itself.
- Clients reconnect: they try each node until one says PRIMARY with an
  epoch at least as high as the last one seen. Requests in flight fail
  and are never resent; new ones wait up to `reconnect_timeout`. A
  `not_primary` reply (from a `primary_only` topic) is also a reason to
  reconnect.

## Display

`rata mon` shows this node, then the PRIMARY and the SECONDARY (unless
this node is one of them), each under a header with its name, host,
state, since when, and default role (`DEFAULT_PRIMARY`). Other nodes are
shortened to their system status and SERVICE table unless `--full`; a
node that can't be reached shows its last data, marked "as of". The exit
code is this node's own level. `rata node` lists every node.

## Commands

| Command | |
|---|---|
| `rata start [--primary \| --secondary \| --tertiary] [--force]` | The options apply to a STOPPED or FAILED node, or one still in PRESTARTING_* (`--force`) |
| `rata stop [--failover] [--all]` | |
| `rata failover [--force] [--reason TEXT]` | Exit 0 done, 1 stopped by a warning, 3 refused or failed |
| `rata promote [--force]` | Tertiary to secondary only |
| `rata node [--json] [--watch]` | Every node of the cluster |

## Files

| File | Holds |
|---|---|
| `work/cfg/cluster.toml` | The rendered cluster config |
| `work/cfg/cluster.json` | Every node's resolved service ports |
| `work/cluster/state.json` | The state, its reason, the highest epoch, how the last run ended, the handoff, a pending takeover or grant, this run's start role |
| `work/run/service/<NAME>.json` | Run records |
| `work/monitor/node_YYYYMMDD.csv` | The history of state changes |

<!-- nav -->
[← Appendix E. Design: RMP, the rata messaging protocol](rmp.md) · [Contents](../README.md) · [Appendix G. Contributing →](../contributing.md)
<!-- /nav -->
