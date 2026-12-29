# 21. Setting up a cluster

<!-- nav -->
[← 20. Roles and states](roles-and-states.md) · [Contents](../README.md) · [22. Starting and stopping a node →](starting-and-stopping.md)
<!-- /nav -->

A cluster needs the same services installed on every node, a
`cluster.toml` that lists the nodes, a secret the nodes share, and the
cluster port open between them.

## cluster.toml

The node list is the same on every node, so it is best kept in a package
that every node installs, with each install's own `cluster.toml` saying
which node it is:

<!-- toml: fragment -->
```toml
# core/cfg/cluster.toml, on NY1
version   = 1
this_node = "NY1"
{% include glob("*/include/cluster.toml") %}
```

<!-- toml: fragment -->
```toml
# prices/include/cluster.toml, the same on every node
name   = "PRICES"
secret = "cluster.secret"

[[node]]
name         = "NY1"
host         = "ny1.example.com"
default_role = "primary"

[[node]]
name         = "NY2"
host         = "ny2.example.com"
default_role = "secondary"

[[node]]
name         = "NJ1"
host         = "nj1.example.com"
default_role = "tertiary"
```

Without `this_node`, an install is the `[[node]]` whose `host` is this
machine. Every key is in [cluster.toml](../reference/cluster-toml.md):
how long a starting node waits for the others (`prestart_timeout`), how
often the monitors ask each other (`peer_interval`), how long services
have to get ready (`transition_timeout`), and how soon after a failover
another automatic one may happen (`failover_cooldown`).

Then, on every node:

```console
$ rata secret $RATA/core/private/cluster.secret     # once; copy it to every node
$ rata install
$ rata check
```

`rata install` validates `cluster.toml` and writes
`work/cfg/cluster.json`, with every node's ports.

## The cluster port

The monitors talk to each other on the **cluster port**, by default the
node's base port plus 69 (7769). It uses TLS with this install's
certificate, like every RMP service, and requires the cluster's secret:
the node's commands and the messages between monitors are served only
there. Open it between the nodes, and keep it closed to everyone else.

Each node must trust the others' certificates. If the nodes have
certificates from an authority the operating system trusts, nothing more
is needed; otherwise copy each node's `ca.crt` into the others'
`core/public` as `<node>.crt` and name it in the node's `cert` ([TLS and
secrets](../rmp/tls-and-secrets.md)).

## RATA_MONITOR

The monitor runs the node, so it must keep running when the node stops:
in a cluster, RATA_MONITOR must be `explicit_stop = true` (as `rata init`
writes it), and `rata check` warns when it isn't. RATA_CRON is
`explicit_stop` too, so scheduled jobs that run on every node keep
running on a stopped node.

## Ports and base ports

A port in `service.toml` can be relative to the node's **base port**
(7700 by default):

<!-- toml: fragment -->
```toml
[[service]]
name   = "PRICES"
start  = "${RATA}/bin/prices"
port   = "+70"                    # the base port plus 70: 7770
run_in = ["primary"]
```

With the default base port, `"+67"`, `"+68"`, and `"+69"` are the
monitor's, the scheduler's, and the cluster port, as before. Templates
can compute ports too, from `rata.node.base_port`
([Predefined names](../rex/templates.md#predefined-names)). `rata
install` renders `service.toml` once for every node, so it knows every
node's ports, even when their base ports differ.

## Two nodes on one machine

Two nodes can share a machine (to try a cluster out, or for a test
cluster) if they have different base ports:

<!-- toml: fragment -->
```toml
[[node]]
name      = "A"
host      = "localhost"
base_port = 7700

[[node]]
name      = "B"
host      = "localhost"
base_port = 7800
default_role = "secondary"
```

Each install's `this_node` must then say which it is, since both match
this machine, and every port must be relative (or computed), so the two
don't collide; `rata install` refuses two nodes on one host that would
use the same port.

<!-- nav -->
[← 20. Roles and states](roles-and-states.md) · [Contents](../README.md) · [22. Starting and stopping a node →](starting-and-stopping.md)
<!-- /nav -->
