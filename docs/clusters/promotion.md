# 24. Promoting a tertiary

<!-- nav -->
[← 23. Failing over](failover.md) · [Contents](../README.md) · [25. Services and jobs in a cluster →](services-and-jobs.md)
<!-- /nav -->

When the cluster has no secondary (it became the primary in a failover,
or it was stopped), `rata promote` on a tertiary makes it the secondary:

```console
$ rata promote
NJ1 is SECONDARY (epoch 8): promoted (NY2-8-g1)
```

The tertiary asks the primary for the secondary slot. The primary grants
it to one node at a time, and the node goes through STARTING_SECONDARY
to SECONDARY, its services starting or changing mode as their `run_in`
says. When the slot is taken, or no primary grants it, the node stays
TERTIARY and `rata promote` exits 3.

`rata promote --force` takes the slot without a grant when no primary
can be reached.

`rata promote` only ever makes a tertiary the secondary: it never makes
a node the primary (that is `rata failover`), and nothing makes a
secondary a tertiary. To free the secondary slot, stop the secondary and
start it with `rata start --tertiary`.

<!-- nav -->
[← 23. Failing over](failover.md) · [Contents](../README.md) · [25. Services and jobs in a cluster →](services-and-jobs.md)
<!-- /nav -->
