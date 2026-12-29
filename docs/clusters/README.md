# Clusters

<!-- nav -->
[← 19. Running rata archive](../archive/running.md) · [Contents](../README.md) · [20. Roles and states →](roles-and-states.md)
<!-- /nav -->

A **cluster** is a group of rata installs, the **nodes**, that serve the
same thing, so that one can take over when another fails. Each node has a
**role**: at most one is the **PRIMARY**, which does the work; at most one
is the **SECONDARY**, ready to take over; any number are **TERTIARY**,
spares that can become the secondary.

```console
$ rata node
Cluster PRICES   epoch 7

NODE  HOST                  STATE      DEFAULT            NOTE
NY1   ny1.example.com:7769  PRIMARY    DEFAULT_PRIMARY    this node, since 09:30:02
NY2   ny2.example.com:7769  SECONDARY  DEFAULT_SECONDARY  last answer 14:29:51
NJ1   nj1.example.com:7769  TERTIARY   DEFAULT_TERTIARY   last answer 14:29:52

NY1: started (rata start by mark)
```

Each node's monitor, RATA_MONITOR, runs the node: it knows the node's
default role and its current **state**, talks to the other nodes'
monitors on the **cluster port**, starts and stops the node's services as
its role requires, and tells the services that want to know.

A cluster fails over only when it is told to: by `rata failover`, by a
health check or a service that reports a failure only a failover fixes,
or by `rata stop --failover` on the primary. A node that stops answering
never makes another node the primary, because a network that has split
in two looks the same as a node that is down, and two primaries are
worse than none.

An install without `cluster.toml` is standalone: always the primary,
with nothing to negotiate. `rata start`, `rata stop`, and `rata restart`
without names still move it between PRIMARY and STOPPED, as `rata node`
shows, and so do the rata libraries' start, stop, and restart without
names.

<!-- part-contents -->
- [20. Roles and states](roles-and-states.md)
  <br>[The states](roles-and-states.md#the-states) · [Default roles and ranks](roles-and-states.md#default-roles-and-ranks) · [Epochs](roles-and-states.md#epochs) · [How a node moves between states](roles-and-states.md#how-a-node-moves-between-states) · [The state document](roles-and-states.md#the-state-document)
- [21. Setting up a cluster](setting-up.md)
  <br>[cluster.toml](setting-up.md#clustertoml) · [The cluster port](setting-up.md#the-cluster-port) · [RATA_MONITOR](setting-up.md#rata_monitor) · [Ports and base ports](setting-up.md#ports-and-base-ports) · [Two nodes on one machine](setting-up.md#two-nodes-on-one-machine)
- [22. Starting and stopping a node](starting-and-stopping.md)
  <br>[Starting](starting-and-stopping.md#starting) · [When the other nodes don't answer](starting-and-stopping.md#when-the-other-nodes-dont-answer) · [Stopping](starting-and-stopping.md#stopping) · [Starting after a crash](starting-and-stopping.md#starting-after-a-crash)
- [23. Failing over](failover.md)
  <br>[rata failover](failover.md#rata-failover) · [Warnings and --force](failover.md#warnings-and---force) · [Failing over automatically](failover.md#failing-over-automatically) · [After a failover](failover.md#after-a-failover)
- [24. Promoting a tertiary](promotion.md)
- [25. Services and jobs in a cluster](services-and-jobs.md)
  <br>[Which services run](services-and-jobs.md#which-services-run) · [Services that follow the state](services-and-jobs.md#services-that-follow-the-state) · [Clients](services-and-jobs.md#clients) · [Jobs](services-and-jobs.md#jobs)
- [26. Watching a cluster](watching.md)
  <br>[rata node](watching.md#rata-node) · [rata mon](watching.md#rata-mon) · [Health checks](watching.md#health-checks) · [History](watching.md#history) · [When something is wrong](watching.md#when-something-is-wrong)
<!-- /part-contents -->

<!-- nav -->
[← 19. Running rata archive](../archive/running.md) · [Contents](../README.md) · [20. Roles and states →](roles-and-states.md)
<!-- /nav -->
