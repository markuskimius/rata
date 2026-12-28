/*
 * The program of docs/develop/c/install-and-services.md: list the services
 * of the rata install in $RATA and whether each is running, or start,
 * stop, or restart one, as rata's own commands do.
 *
 *     ./services                    every service, and its state
 *     ./services start NAME         or stop, or restart
 *
 * Exit code: 0 if all went well; 1 if not.
 */
#include <stdio.h>
#include <string.h>

#include "rata.h"

// [doc: list]
/* The services in service.toml: the ones rata runs, then remote ones. */
static void list(const rata_install *inst) {
    printf("install %s\n", rata_install_root(inst));
    for (size_t i = 0; i < rata_service_count(inst); i++) {
        const rata_service *svc = rata_service_at(inst, i);
        const char *description = rata_service_description(svc);
        printf("  %-14s %s", rata_service_name(svc), description ? description : "");
        if (rata_service_port(svc) > 0) printf(" [port %u]", (unsigned)rata_service_port(svc));
        if (rata_service_explicit_start(svc)) printf(" [started only by name]");
        printf("\n");
    }
    for (size_t i = 0; i < rata_remote_count(inst); i++) {
        const rata_remote *r = rata_remote_at(inst, i);
        printf("  %-14s [remote, %s:%u]\n", rata_remote_name(r), rata_remote_host(r), (unsigned)rata_remote_port(r));
    }
}
// [/doc]

// [doc: status]
/* Whether each service is running: from the processes, as `rata status`. */
static int status(const rata_install *inst) {
    rata_error err;
    rata_status *st = rata_status_get(inst, NULL, 0, &err); /* every service */
    if (!st) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    for (size_t i = 0; i < rata_status_count(st); i++) {
        if (rata_status_state(st, i) == RATA_STATE_RUNNING) {
            printf("%-14s running  pid %u, up %llds\n", rata_status_name(st, i),
                   (unsigned)rata_status_pid(st, i, 0), (long long)rata_status_uptime(st, i));
        } else {
            printf("%-14s stopped\n", rata_status_name(st, i));
        }
    }
    rata_status_free(st);
    return 0;
}
// [/doc]

// [doc: act]
/* Start, stop, or restart one service, as `rata start NAME` does. */
static int act(const rata_install *inst, const char *action, const char *name) {
    rata_error err;
    rata_report *r;
    if (strcmp(action, "start") == 0) {
        r = rata_start(inst, &name, 1, 0, &err);
    } else if (strcmp(action, "stop") == 0) {
        r = rata_stop(inst, &name, 1, 0, -1, &err); /* -1: its stop_timeout */
    } else {
        r = rata_restart(inst, &name, 1, 0, -1, &err);
    }
    if (!r) { /* nothing was done: an unknown name, or the lock is busy */
        fprintf(stderr, "%s: %s (%s)\n", name, err.message, err.code);
        return 1;
    }
    for (size_t i = 0; i < rata_report_count(r); i++) {
        printf("%s %s: %s\n", rata_report_action(r, i), rata_report_name(r, i), rata_report_message(r, i));
    }
    int ok = rata_report_ok(r);
    rata_report_free(r);
    return ok ? 0 : 1;
}
// [/doc]

// [doc: main]
int main(int argc, char **argv) {
    rata_error err;
    rata_install *inst = rata_install_open(NULL, &err); /* the install in $RATA */
    if (!inst) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    int rc;
    if (argc == 3) {
        rc = act(inst, argv[1], argv[2]);
    } else {
        list(inst);
        rc = status(inst);
    }
    rata_install_free(inst);
    return rc;
}
// [/doc]
