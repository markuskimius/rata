/*
 * The first program of docs/develop/c/getting-started.md: ask a service of
 * the rata install in $RATA for its status, and print it.
 *
 *     ./monitor_status [SERVICE]    RATA_MONITOR if no service is named
 *     ./monitor_status --version
 *
 * Exit code: 0 if the service answered, whatever its level; 1 if it
 * couldn't ask (no RATA, an unknown name, no connection).
 */
// [doc: main]
#include <stdio.h>
#include <string.h>

#include "rata_rmp.h"

int main(int argc, char **argv) {
    const char *service = argc > 1 ? argv[1] : "RATA_MONITOR";
    if (strcmp(service, "--version") == 0) {
        /* The header's version, which the program was built with, and the
         * library's, which it runs with. */
        printf("built with %s, running %s\n", RATA_RMP_VERSION_STRING, rmp_version());
        return 0;
    }

    /* Connect by name: the host, port, TLS, and secret come from the
     * settings `rata install` wrote in $RATA. */
    rmp_error err;
    rmp_client *client = rmp_client_connect_service(service, &err);
    /* Ask for its status: a level (ok, warn, or error) and a summary. */
    rmp_service_status *st = client ? rmp_client_status(client, &err) : NULL;
    if (!st) {
        fprintf(stderr, "%s: %s (%s)\n", service, err.message, err.code);
        rmp_client_close(client);
        return 1;
    }
    printf("%s: %s  %s\n", service, rmp_status_name(rmp_service_status_level(st)), rmp_service_status_summary(st));

    rmp_service_status_free(st);
    rmp_client_close(client);
    return 0;
}
// [/doc]
