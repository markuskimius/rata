# 99. Messages between monitors

<!-- nav -->
[← 98. The scheduler's topics](cron-topics.md) · [Contents](../README.md) · [Appendix A. Upgrading →](../upgrading.md)
<!-- /nav -->

The monitors of a cluster talk to each other on the cluster port, with
RMP `request` and `reply` messages only, and the cluster's secret. This
page lists every topic they send each other; the topics a program or the
CLI sends its own monitor are in [The monitor's topics](monitor-topics.md).
[Design: clusters](../design/cluster.md) explains the reasons.

| Topic | Sent by | Does |
|---|---|---|
| [`node_state`](#node_state) | any node | Ask for another node's state document (polling) |
| [`role_notice`](#role_notice) | any node | Announce its own change |
| [`cluster_claim`](#cluster_claim) | a starting node | Claim the primary's or the secondary's slot |
| [`failover_request`](#failover_request) | the secondary | Ask the primary to fail over |
| [`failover_propose`](#failover_propose) | the primary | Propose a failover to the secondary |
| [`failover_commit`](#failover_commit) | the primary | Tell the secondary to take over |
| [`failover_abort`](#failover_abort) | the primary | Call off a proposed failover |
| [`promote_request`](#promote_request) | a tertiary | Ask the primary for the secondary's slot |

Every message carries epochs, and the higher one wins: a node that hears
of a higher epoch than its own takes it, and a primary that hears of one
fails itself. A `txn` names one failover attempt (`NY1-7-1`: the
coordinator, the epoch, the attempt), so a repeated or stale message is
recognized; a grant id (`NY1-7-g1`) does the same for promotions.

## `node_state`

No content. The reply is the [state document](monitor-topics.md#the-state-document).
Each monitor asks every other one every `peer_interval`, and also asks
for the primary's and the secondary's `status` (for `rata mon`); changes
also travel at once by `role_notice`, so polling is a fallback.

## `role_notice`

Content: the sender's state document, sent to every other node on every
change. The reply is the receiver's state document, so each learns of
the other.

## `cluster_claim`

Content: `{"node": NAME, "role": "primary" | "secondary", "rank": N, "epoch": N}`,
sent by a node in PRESTARTING_*. The reply is `ok` (with the receiver's
state document) when the receiver doesn't hold the slot, isn't claiming
it with a better rank, and hasn't reserved it for another claimant; the
receiver then reserves the slot for the claimant for a while. Otherwise
`role_taken`, whose detail names the `holder`, its `state`, and the
`epoch`:

```json
{"node": "NY2", "role": "primary", "rank": 100001, "epoch": 7}
```

```json
{"type": "reply", "topic": "cluster_claim", "id": "…", "status": "error",
 "error": [{"level": "error", "code": "role_taken", "message": "NY1 holds PRIMARY (PRIMARY)",
            "detail": {"holder": "NY1", "state": "PRIMARY", "epoch": 7}}]}
```

A node starts in the role only when every node it can reach has granted
the claim, so two nodes starting at once can't both win; the better rank
does.

## `failover_request`

Content: `{"node": NAME, "force": BOOL, "reason": TEXT, "by": USER}`,
sent by the secondary for `rata failover`. The primary then coordinates
the failover (below) and answers when it is done, as
[`node_failover`](monitor-topics.md#node_failover) does; `not_primary`
if it isn't the primary.

## `failover_propose`

Content: `{"txn": TXN, "from": NAME, "epoch": N, "reason": TEXT, "force": BOOL}`.
The secondary records the pending `takeover`, asks its `ack` services
whether they are ready, and answers:

| Reply | When |
|---|---|
| `ok`, `{"txn": TXN, "takeover": "pending"}` | Ready: it waits for the commit |
| `warn`, the services' warnings | Ready, but something would be lost (`replication_lag`, say); sent again with `ignore` to go ahead |
| `error` `not_ready` | Its services aren't ready |
| `error` `not_secondary` | It isn't SECONDARY |
| `error` `stale_epoch` | It knows a higher epoch; the detail has it |
| `error` `in_progress` | Another takeover is pending |

```json
{"txn": "NY1-7-1", "from": "NY1", "epoch": 7, "reason": "rata failover on NY2 by mark", "force": false}
```

## `failover_commit`

Content: `{"txn": TXN, "epoch": N}`, sent by the primary once it has
stopped its services and recorded the handoff. The secondary goes to
STARTING_PRIMARY at that epoch, and answers `{"txn", "state", "epoch"}`;
a repeated commit gets the same answer. `unknown_txn` when it has no
such pending takeover.

If the commit is lost, the secondary asks the old primary for
`node_state`: its `handoff` names the `txn` it committed.

## `failover_abort`

Content: `{"txn": TXN, "reason": TEXT}`, sent by the primary when it
calls a failover off before it has stopped its services. The secondary
drops the pending takeover and answers `{"txn", "state"}`;
`unknown_txn` when it has none.

## `promote_request`

Content: `{"node": NAME, "epoch": N, "by": USER}`, sent by a tertiary for
`rata promote`. The primary grants the secondary's slot to one node at
a time:

```json
{"grant": "NY1-7-g1", "epoch": 7}
```

Errors: `not_primary` (the receiver isn't the primary), `role_taken`
(there is a secondary, or the slot is granted to another node; the
detail names the `holder`), `not_tertiary`.

<!-- nav -->
[← 98. The scheduler's topics](cron-topics.md) · [Contents](../README.md) · [Appendix A. Upgrading →](../upgrading.md)
<!-- /nav -->
