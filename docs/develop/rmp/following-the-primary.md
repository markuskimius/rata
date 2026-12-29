# 83. Following the primary

<!-- nav -->
[← 82. Running your service under rata](running-under-rata.md) · [Contents](../../README.md) · [Part V. References →](../../reference/README.md)
<!-- /nav -->

In a [cluster](../../clusters/README.md), a service may have a copy on
each node, and only the copy on the PRIMARY node does the real work: a
service with `run_in = ["primary"]` runs only there, and a service that
runs everywhere may still change data only there. When the cluster fails
over, the primary moves to another node, and so must its clients. RMP
does this for them, in the upgrade, so that a service written for one
machine works in a cluster unchanged.

## What a client wants

A client says which node's copy it wants with `Rmp-Node-Want`:

| `want` | The client gets |
|---|---|
| `primary` | The copy on the PRIMARY node, followed across failovers |
| `local` | The copy on the node it connects to, whatever that node's state |
| `any` | Whichever copy answers first |

Connecting by name in a cluster install, a client wants `primary` for a
service with a `run_in` (it moves with the role) and `local` for one
without (it runs on every node, such as RATA_MONITOR); the service's
[`want`](../../reference/service-toml.md#rmp-settings) setting says
otherwise. Its options then list every node the service is on, this
node's first, from `work/cfg/cluster.json`.

A client outside the cluster finds the nodes from its own `service.toml`,
where the service is remote with every node's host:

```toml
[[service]]
name = "PRICES"
host = ["ny1.example.com", "ny2.example.com"]
port = 7770
```

It wants the primary, and follows it among them.

## What a server says

A server started by name in a cluster install follows its node's state
(it waits on the node's monitor for every change) and reports it in its
upgrade response, as `Rmp-Node: cluster=PRICES; node=NY1; state=PRIMARY;
epoch=7`. A server whose node isn't PRIMARY refuses a client that wants
the primary with HTTP 421 and, when it knows it, an `Rmp-Primary` header
naming the node that is. A client that wants the primary also checks
the header itself, and refuses a server whose epoch is lower than one it
has seen: a stale primary, cut off from the cluster, that hasn't heard
of the failover yet. The [protocol](../../reference/rmp-protocol.md#nodes)
has the details.

## Reconnecting

A client that wants the primary tries each node until one says it is
PRIMARY. When its connection ends (the old primary failed or stopped,
or its server closed the connection on leaving PRIMARY), it connects
again the same way:

- **Requests in flight fail** with the error that ended the connection,
  and are never sent again: the client can't know whether the old
  primary carried them out. The program decides whether to send them
  again (a price lookup, yes; a payment, only after checking).
- **New requests wait** while the client reconnects, up to
  `reconnect_timeout` (30 seconds by default), and then fail with
  `no_primary`.
- **A `not_primary` reply** (from a topic only the primary serves) is
  also a reason to reconnect.

The libraries' shared (thread-safe or asynchronous) clients reconnect on
their own; a blocking client reconnects at its next request.

## Topics only the primary serves

A topic that changes data can be marked primary-only: on any node but
the primary, it answers `not_primary`, and its handler isn't called. A
server that keeps running when its node leaves PRIMARY (an
`explicit_stop` service without `run_in`) also closes the connections of
the clients that wanted the primary, so they move to the new one
([`close_on_role_change`](../../reference/service-toml.md), on by
default).

<!-- in-code -->
**In code:** [Rust](../rust/rmp.md#in-a-cluster) · [C](../c/rmp.md#in-a-cluster) · [C++](../cpp/rmp.md#in-a-cluster) · [Python](../python/rmp.md#in-a-cluster) · [JavaScript](../js/rmp.md#in-a-cluster) · [Java](../java/rmp.md#in-a-cluster)
<!-- /in-code -->

<!-- nav -->
[← 82. Running your service under rata](running-under-rata.md) · [Contents](../../README.md) · [Part V. References →](../../reference/README.md)
<!-- /nav -->
