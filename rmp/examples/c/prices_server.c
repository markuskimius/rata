/*
 * PRICES: an example RMP service that keeps a table of prices.
 *
 * docs/develop/languages/c.md walks through it. Run it under rata (see "Running under
 * rata" there), or by hand with RATA set to a rata install whose
 * service.toml has a PRICES service with a port:
 *
 *     ./prices_server
 */
#include "prices.h"

#include <signal.h>
#include <stdio.h>
#include <time.h>

// [doc: main]
static volatile sig_atomic_t stopping = 0;

static void on_stop(int sig) {
    (void)sig;
    stopping = 1;
}

int main(void) {
    static struct prices prices;
    rmp_error err;
    prices_init(&prices);
    rmp_server_options *options = rmp_server_options_for_service("PRICES", &err); /* settings from $RATA */
    rmp_server *server = options ? make_server(options, &prices, &err) : NULL;
    if (!server || rmp_server_start(server, &err) != 0) {
        fprintf(stderr, "PRICES: %s (%s)\n", err.message, err.code);
        rmp_server_free(server);
        return 1;
    }

    signal(SIGTERM, on_stop); /* `rata stop` on Unix */
    signal(SIGINT, on_stop);  /* Ctrl-C */
#ifdef SIGBREAK
    signal(SIGBREAK, on_stop); /* `rata stop` on Windows */
#endif

    printf("PRICES serving on port %u\n", (unsigned)rmp_server_port(server, 0));
    fflush(stdout); /* the log is a file, so stdout is buffered */
    struct timespec nap = {0, 200 * 1000 * 1000};
    while (!stopping) nanosleep(&nap, NULL);

    rmp_server_free(server); /* stops it: clients get an abort with `shutdown` */
    printf("PRICES stopped\n");
    return 0;
}
// [/doc]
