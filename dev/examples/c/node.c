/*
 * The program of docs/develop/c/cluster.md: this node of a cluster, as a
 * program sees it, in the rata install in $RATA.
 *
 *     ./node                        this node's state, and every node's
 *     ./node where SERVICE          where SERVICE runs on each node
 *     ./node watch SERVICE [N]      print each change of state (N of them)
 *     ./node fail SERVICE REASON    report a failure only a failover fixes
 *     ./node failover [--force]     fail over, as `rata failover` does
 *
 * Exit code: 0, or 1 if the monitor refused or couldn't be reached.
 */
#include <ctype.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "json_lite.h"
#include "rata.h"

// [doc: state]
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
// [/doc]

// [doc: where]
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
// [/doc]

// [doc: watch]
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
// [/doc]

// [doc: fail]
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
// [/doc]

// [doc: failover]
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
// [/doc]

/* N, as `watch` takes it: 1 if it isn't a number. */
static long count(const char *text) {
    char *end;
    long n = strtol(text, &end, 10);
    return *text && !*end && n >= 0 ? n : 1;
}

int main(int argc, char **argv) {
    rata_error err;
    rata_install *inst = rata_install_open(NULL, &err);
    if (!inst) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    const char *what = argc > 1 ? argv[1] : "";
    int rc = 0;
    if (argc == 1) {
        rc = show(inst);
    } else if (argc == 3 && strcmp(what, "where") == 0) {
        rc = where(inst, argv[2]);
    } else if ((argc == 3 || argc == 4) && strcmp(what, "watch") == 0) {
        rc = watch(inst, argv[2], argc == 4 ? count(argv[3]) : LONG_MAX);
    } else if (argc == 4 && strcmp(what, "fail") == 0) {
        rc = fail(inst, argv[2], argv[3]);
    } else if (argc == 2 && strcmp(what, "failover") == 0) {
        rc = failover(inst, 0);
    } else if (argc == 3 && strcmp(what, "failover") == 0 && strcmp(argv[2], "--force") == 0) {
        rc = failover(inst, 1);
    } else {
        fprintf(stderr, "usage: node [where SERVICE | watch SERVICE [N] | fail SERVICE REASON | failover [--force]]\n");
    }
    rata_install_free(inst);
    return rc;
}
