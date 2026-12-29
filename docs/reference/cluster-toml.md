# 75. cluster.toml

<!-- nav -->
[← 74. archive.toml](archive-toml.md) · [Contents](../README.md) · [76. Files and directories →](files.md)
<!-- /nav -->

`$RATA/work/cfg/cluster.toml` makes the install a **node** of a
**cluster**: it names the cluster, lists its nodes, and sets how they
negotiate. The file is optional; without it (or without a `[[node]]`),
the install is standalone and always the primary.

Edit the source, `$RATA/core/cfg/cluster.toml`, and run `rata install`
(see [TOML templates](../rex/templates.md)). The node list is usually the
same on every node, so it can come from a package that every node
installs, with each install's own file naming its node:

<!-- toml: fragment -->
```toml
# core/cfg/cluster.toml
version   = 1
this_node = "NY1"
{% include glob("*/include/cluster.toml") %}
```

`rata install` renders `cluster.toml` before every other file, so their
templates can read the cluster (see [Predefined
names](../rex/templates.md#predefined-names)), and writes
`work/cfg/cluster.json` with every node's ports (see [Files and
directories](files.md#clusterjson)). The design is in [Design:
clusters](../design/cluster.md).

## Example

<!-- toml: cluster -->
```toml
version   = 1
name      = "PRICES"
this_node = "NY1"
secret    = "cluster.secret"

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
base_port    = 7800
```

## Top-level keys

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `version` | integer | `1` | `1` | The format version. Only `1` is accepted |
| `name` | string | required with a `[[node]]` | `"PRICES"` | The cluster's name: letters, digits, and `_` |
| `this_node` | string | the `[[node]]` whose `host` is this machine | `"NY1"` | Which node this install is. Needed when more than one `[[node]]` is on this machine |
| `port` | integer or `"+N"` | `"+69"` | `"+69"` | The cluster port, where the monitors talk to each other: a number, or each node's base port plus N |
| `secret` | string, array of strings, or `false` | `false` | `"cluster.secret"` | `.secret` files in `work/private` (globs allowed) that the cluster port requires, and that each node proves to the others |
| `base_port` | integer | `7700` | `7800` | The base port of every node that doesn't set its own, and of a standalone install. Relative ports (`"+N"`) add to it |
| `prestart_timeout` | duration or `"none"` | `"2m"` | `"5m"` | The longest a node starting as primary or secondary waits to hear from its peers; then it starts anyway, unless it has seen signs of another primary. `"none"` waits as long as it takes |
| `peer_interval` | duration | the monitor's sample interval | `"30s"` | How often the monitor asks its peers for their state, 1s to 1h. Changes are also announced as they happen |
| `transition_timeout` | duration | `"30s"` | `"1m"` | The longest the monitor waits for services to get ready or acknowledge a change. More than 0 |
| `failover_cooldown` | duration | `"10m"` | `"1h"` | No automatic failover within this time of the last one |

Durations are as in `service.toml`: a whole number and `s`, `m`, `h`, or
`d`.

## `[[node]]`

One table per node, in rank order: among nodes with the same default
role, an earlier one ranks higher.

| Key | Type | Default | Example | Meaning |
|---|---|---|---|---|
| `name` | string | required | `"NY1"` | The node's name: letters, digits, and `_`. Unique |
| `host` | string | required | `"ny1.example.com"` | Where the other nodes reach it |
| `default_role` | string | `"primary"` | `"secondary"` | The role the node starts in when `rata start` gives none: `"primary"`, `"secondary"`, or `"tertiary"` |
| `base_port` | integer | the top-level `base_port` | `7800` | This node's base port, so two nodes can share a machine |
| `port` | integer or `"+N"` | the top-level `port` | `7869` | This node's cluster port |
| `cert` | string or `false` | the OS's authorities and this install's | `"nj1.crt"` | The authority (a `.crt` file in `work/public`) the other nodes trust for this node's cluster port; `false`: no TLS |

## Ports

A port in `cluster.toml` or `service.toml` can be:

| Form | Example | Means |
|---|---|---|
| A number | `9000` | That port |
| `"+N"` | `"+70"` | The node's base port plus N |
| A REX expression | `{{ rata.node.base_port + 70 }}` | Whatever it computes, when `rata install` runs |

With the default base port, 7700, `"+67"`, `"+68"`, and `"+69"` are
7767 (the monitor), 7768 (the scheduler), and 7769 (the cluster port).
`rata install` refuses two nodes on the same host that would use the
same port.

## Errors

`rata install` and `rata check` report, with the line and column:

- a key that isn't listed above, or a value of the wrong type;
- a `[[node]]` without `name` or `host`, a duplicate node name, or a
  `default_role` that isn't a role;
- a `[[node]]` without a top-level `name`;
- `this_node` naming no `[[node]]`;
- a port past 65535 once the base port is added.

`rata install` also reports when no `[[node]]` (or more than one) is this
machine and `this_node` isn't set.

<!-- nav -->
[← 74. archive.toml](archive-toml.md) · [Contents](../README.md) · [76. Files and directories →](files.md)
<!-- /nav -->
