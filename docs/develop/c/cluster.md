# 47. The node in a cluster

<!-- nav -->
[← 46. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [48. Evaluating REX →](rex.md)
<!-- /nav -->

In a [cluster](../../design/cluster.md), each install is a node, and the
node's monitor gives it a state: PRIMARY, SECONDARY, TERTIARY, one of the
states between them, STOPPED, or FAILED. A C program can read the node's
state, wait for it to change, say it is ready in a new state, report a
failure that only a failover fixes, run the node's commands, and find
where a service runs on each node. This chapter builds `node`, which
does each, with the `rata_node_*` functions.

The program is [dev/examples/c/node.c](../../../dev/examples/c/node.c).
It reads JSON with `json_lite.h`, from the same folder, which is enough
for the example (`json_item` gives an array's elements); a real program
would use a JSON library. Build it as [Getting
started](getting-started.md#building) shows, and run it with `RATA` set
to a node's install:

```sh
cc node.c $(pkg-config --cflags --libs rata_static) -o node
./node
./node watch PRICES
```

It opens the install in `$RATA` as [the install
chapter](install-and-services.md#opening-an-install) does. Every
function talks to the node's monitor on the cluster port, on loopback,
with the cluster's TLS and secret, so the monitor must be running; when
it isn't, they fail with `monitor_down`. In an install without a
cluster, the node is always the primary: `rata_node_state` and
`rata_node_wait` give that, `rata_node_document` lists no other node,
and the node's commands fail with `not_in_cluster`.

## The node's state

`rata_node_state` returns the node's state document, and
`rata_node_document` what [`rata node
--json`](../../reference/commands.md#rata-node) prints: that document as
`node`, and a row per node as `nodes`. Both are JSON text, released with
`rata_string_free`:

<!-- example: dev/examples/c/node.c#state -->
```c
/* This node's state, and every node of the cluster. */
static int show(const rata_install *inst) {
    rata_error err;
    char *st = rata_node_state(inst, &err);
    if (!st) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    char node[256] = "", state[64] = "", phase[32] = "";
    double epoch = 0;
    json_string(json_field(st, "node"), node, sizeof node);
    json_string(json_field(st, "state"), state, sizeof state);
    json_string(json_field(st, "phase"), phase, sizeof phase);
    json_number(json_field(st, "epoch"), &epoch);
    printf("%s is %s (epoch %.0f, %s)\n", node, state, epoch, phase);
    rata_string_free(st);

    /* What `rata node --json` prints: this node, and a row per node. */
    char *doc = rata_node_document(inst, &err);
    if (!doc) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    const char *row;
    for (size_t k = 0; (row = json_item(json_field(doc, "nodes"), k)) != NULL; k++) {
        char role[32] = "";
        json_string(json_field(row, "node"), node, sizeof node);
        json_string(json_field(row, "state"), state, sizeof state);
        json_string(json_field(row, "default_role"), role, sizeof role);
        for (char *c = role; *c; c++) *c = (char)toupper((unsigned char)*c);
        printf("  %s %s DEFAULT_%s\n", node, state, role);
    }
    rata_string_free(doc);
    return 0;
}
```

- **`state`** is the node's state, such as `"PRIMARY"`. **`role`** is
  the role it has or is taking (`null` when STOPPED or FAILED), and
  **`phase`** the coarse kind of state (`prestarting`, `starting`,
  `settled`, `stopping`, `stopped`, `failed`), which stays meaningful
  for states added later.
- **`epoch`** counts the cluster's failovers and starts; a primary with a
  lower epoch than one seen is stale. **`seq`** counts changes to the
  document, and **`reason`** says why the last one happened.
- **A row** has `node`, `host`, `port` (its cluster port), `state`,
  `default_role`, `this_node`, `reachable`, and `last_answer`. Another
  node's state is what this node's monitor last heard from it.

## Where a service runs

`rata_node_service_on` gives a service's host and port on a node, from
`work/cfg/cluster.json`, which `rata install` writes from `cluster.toml`
(so it knows other nodes' ports even when their base ports differ). It
returns 1 when the service is there, with the host as a string to
release with `rata_string_free`, and 0 when the node or the service
isn't (or the install isn't in a cluster):

<!-- example: dev/examples/c/node.c#where -->
```c
/* Where a service runs on each node: its host and port. */
static int where(const rata_install *inst, const char *service) {
    rata_error err;
    char *doc = rata_node_document(inst, &err);
    if (!doc) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    const char *nodes = json_field(doc, "nodes");
    if (!json_item(nodes, 0)) printf("not in a cluster\n");
    const char *row;
    for (size_t k = 0; (row = json_item(nodes, k)) != NULL; k++) {
        char name[256] = "", *host = NULL;
        uint16_t port = 0;
        json_string(json_field(row, "node"), name, sizeof name);
        if (rata_node_service_on(inst, name, service, &host, &port, &err) == 1) {
            printf("%s: %s:%u\n", name, host, (unsigned)port);
            rata_string_free(host);
        } else {
            printf("%s: not there\n", name);
        }
    }
    rata_string_free(doc);
    return 0;
}
```

A client that connects by name finds the primary's copy by itself
([RMP in C](rmp.md#in-a-cluster)); this is for a program that wants a
particular node's.

## Waiting for a change

`rata_node_wait(i, after, service, timeout_ms, err)` answers when the
document's `seq` passes `after`, or when `timeout_ms` milliseconds have
passed (with the same document): with 0, at once. `service` names the
service asking, or is NULL. The answer is the state document with two
more fields: `ack`, true when the service is declared with [`state =
"ack"`](../../reference/service-toml.md) and must acknowledge the state
with `rata_node_ack`, saying it is ready in it, and `deadline_ms`, how
long the monitor waits for that (the cluster's `transition_timeout`)
before it settles in the state:

<!-- example: dev/examples/c/node.c#watch -->
```c
/* Print each new state of the node (`states` of them), as `service`; a
 * service with `state = "ack"` says it is ready each time. */
static int watch(const rata_install *inst, const char *service, long states) {
    rata_error err;
    uint64_t seq = 0;
    char last[64] = "";
    for (long seen = 0; seen < states;) {
        /* At once the first time (seq 0), then when the document changes;
         * after a minute without a change, the same document again. */
        char *doc = rata_node_wait(inst, seq, service, 60000, &err);
        if (!doc) {
            fprintf(stderr, "%s (%s)\n", err.message, err.code);
            return 1;
        }
        double now = 0;
        json_number(json_field(doc, "seq"), &now);
        if ((uint64_t)now == seq) {
            rata_string_free(doc);
            continue;
        }
        seq = (uint64_t)now;
        const char *ack = json_field(doc, "ack");
        if (ack && strncmp(ack, "true", 4) == 0 && rata_node_ack(inst, service, seq, NULL, 0, &err) != 0) {
            fprintf(stderr, "%s (%s)\n", err.message, err.code);
            rata_string_free(doc);
            return 1;
        }
        /* The document also changes within a state (during a failover,
         * say): print only new states. */
        char node[256] = "", state[64] = "", role[32] = "none", reason[512] = "";
        json_string(json_field(doc, "state"), state, sizeof state);
        if (strcmp(state, last) != 0) {
            strcpy(last, state);
            seen++;
            json_string(json_field(doc, "node"), node, sizeof node);
            json_string(json_field(doc, "role"), role, sizeof role); /* null: stays "none" */
            json_string(json_field(doc, "reason"), reason, sizeof reason);
            printf("%s is %s (role %s): %s\n", node, state, role, reason);
            fflush(stdout);
        }
        rata_string_free(doc);
    }
    return 0;
}
```

- **Each answer** is the whole document, so a missed change costs
  nothing: the next answer has the state now.
- **`rata_node_ack(i, service, seq, warnings, n, err)`** acknowledges
  the state `seq`. On a secondary, warnings (`rata_warning`s, a `code`
  and a `message` each, such as replication lag) say why it shouldn't
  take over now: a `rata failover` without `--force` then stops with
  them. With none, pass NULL and 0.
- **A service that knows nothing of states** doesn't need any of this:
  with `run_in`, the monitor starts and stops it as the role changes, and
  `on_state` runs a command on every change.

The call blocks the thread for up to `timeout_ms`, so a service that
does other work waits on a thread of its own.

## Reporting a failure

A service that finds a failure only a failover fixes (its data is
corrupt, say) reports it with `rata_node_report_failure`. On the
primary, the monitor fails over to the secondary, if there is one and it
agrees; on any other node, the node goes to FAILED. The answer's
`action` says which:

<!-- example: dev/examples/c/node.c#fail -->
```c
/* Report a failure that only a failover fixes, and say what the monitor
 * did: `failover` (the primary hands over to the secondary), `alert` (a
 * primary with no secondary to hand over to stays PRIMARY), `failed` (any
 * other node goes to FAILED), or `none` (already stopped or failed). */
static int fail(const rata_install *inst, const char *service, const char *reason) {
    rata_error err;
    char *done = rata_node_report_failure(inst, service, reason, &err);
    if (!done) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    char action[32] = "";
    json_string(json_field(done, "action"), action, sizeof action);
    printf("reported: %s\n", action);
    rata_string_free(done);
    return 0;
}
```

## The node's commands

`rata_node_start(i, role, force, &warning, err)`, `rata_node_stop(i,
failover, &warning, err)`, `rata_node_failover(i, force, reason,
&warning, err)`, and `rata_node_promote(i, force, &warning, err)` do
what [`rata start`](../../reference/commands.md#rata-start), `rata
stop`, `rata failover`, and `rata promote` do on a cluster node, and
return the monitor's document as JSON text (`rata_node_start` first
starts RATA_MONITOR if it isn't running). `role` is `"primary"`,
`"secondary"`, `"tertiary"`, or NULL; `reason` may be NULL. When the
monitor refuses, they return NULL with its code in the error, such as
`peer_unreachable`, `role_taken`, or `not_tertiary`, and set `warning`
(if it isn't NULL) to 1 when the monitor only warned and nothing
changed, which `force` would override:

<!-- example: dev/examples/c/node.c#failover -->
```c
/* Fail over, as `rata failover [--force]`. A warning (such as a secondary
 * that isn't ready) stops it unless `force`. */
static int failover(const rata_install *inst, int force) {
    rata_error err;
    int warning = 0;
    char *doc = rata_node_failover(inst, force, "node example", &warning, &err);
    if (!doc && warning) {
        printf("stopped by a warning: %s; --force goes ahead\n", err.message);
        return 0;
    }
    if (!doc) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    char primary[256] = "this node";
    json_string(json_field(doc, "primary"), primary, sizeof primary);
    printf("the primary is %s\n", primary);
    rata_string_free(doc);
    return 0;
}
```

## The program

On NY2, the secondary of a two-node cluster, with PRICES on port 7770 of
each node, while `rata failover` runs on NY2 from another terminal:

```text
$ ./node
NY2 is SECONDARY (epoch 3, settled)
  NY1 PRIMARY DEFAULT_PRIMARY
  NY2 SECONDARY DEFAULT_SECONDARY
$ ./node where PRICES
NY1: ny1.example.com:7770
NY2: ny2.example.com:7770
$ ./node watch PRICES
NY2 is SECONDARY (role secondary): started (rata start by mark)
NY2 is STARTING_PRIMARY (role primary): took over from NY1 (NY1-3-1)
NY2 is PRIMARY (role primary): took over from NY1 (NY1-3-1)
^C
$ ./node fail PRICES "the feed is gone"
reported: alert
```

NY2, the primary now, has no secondary to hand over to, so it stays
PRIMARY and alerts.

## API summary

| | |
|---|---|
| `rata_node_state(i, err)` | The node's state document: `node`, `state`, `role`, `phase`, `epoch`, `seq`, `since`, `reason`, `peers`, … |
| `rata_node_document(i, err)` | What `rata node --json` prints |
| `rata_node_wait(i, after, service, timeout_ms, err)` | The next change: the state document, with `ack` and `deadline_ms` |
| `rata_node_ack(i, service, seq, warnings, n, err)` | Ready in the state `seq`; `rata_warning` is a `code` and a `message` |
| `rata_node_report_failure(i, service, reason, err)` | A failure only a failover fixes; the answer's `action` |
| `rata_node_start(i, role, force, &warning, err)`, `rata_node_stop(i, failover, &warning, err)` | Start or stop the node |
| `rata_node_failover(i, force, reason, &warning, err)`, `rata_node_promote(i, force, &warning, err)` | Fail over; make a tertiary the secondary |
| `rata_node_service_on(i, node, service, &host, &port, err)` | A service's host and port on a node: 1, or 0 if it isn't there |
| `rata_string_free(s)` | Release a document or a host |
| `monitor_down`, `not_in_cluster`, the monitor's codes | The monitor couldn't be reached; not a cluster; the monitor refused |

<!-- nav -->
[← 46. The monitor and jobs](monitor-and-jobs.md) · [Contents](../../README.md) · [48. Evaluating REX →](rex.md)
<!-- /nav -->
