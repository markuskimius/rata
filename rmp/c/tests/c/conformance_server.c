/* The conformance topics (rmp/conformance/README.md), served through the
 * C interface: conformance_server OPEN_PORT SECRET_PORT. Prints "ready" and
 * serves until its standard input closes. */
#include "rata_rmp.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
static void sleep_ms(unsigned ms) { Sleep(ms); }
#else
#include <time.h>
static void sleep_ms(unsigned ms) {
    struct timespec t = {ms / 1000, (long)(ms % 1000) * 1000000L};
    nanosleep(&t, NULL);
}
#endif

static const char *SECRET = "rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

static void echo(const rmp_request *req, rmp_response *res, void *user) {
    (void)user;
    rmp_response_ok(res, rmp_request_content(req));
}

static void warn(const rmp_request *req, rmp_response *res, void *user) {
    (void)user;
    const char *c = rmp_request_content(req);
    if (c && strcmp(c, "\"error\"") == 0) rmp_response_error(res, "e1", "error one", NULL);
    rmp_response_warn(res, "w1", "warning one", NULL);
    if (rmp_response_proceed(res)) rmp_response_ok(res, "\"done\"");
}

static void slow(const rmp_request *req, rmp_response *res, void *user) {
    (void)user;
    const char *c = rmp_request_content(req);
    long ms = c ? strtol(c, NULL, 10) : 0;
    if (ms < 0 || ms > 10000) ms = 0;
    sleep_ms((unsigned)ms);
    char out[32];
    snprintf(out, sizeof out, "%ld", ms);
    rmp_response_ok(res, out);
}

static void fail(const rmp_request *req, rmp_response *res, void *user) {
    (void)req;
    (void)user;
    rmp_response_ok(res, "this is not JSON"); /* an unexpected failure */
}

/* Not a conformance topic: the status helper, on the open server. */
static void status(rmp_service_status *st, void *user) {
    (void)user;
    rmp_service_status_set(st, RMP_STATUS_WARN, "feed\nbehind");
    rmp_service_status_field(st, "lag_ms", "4120");
    rmp_service_status_field(st, "level", "\"ok\""); /* ignored */
}

static rmp_server *serve(const char *name, int port, int secret) {
    rmp_error err;
    char addr[64];
    snprintf(addr, sizeof addr, "127.0.0.1:%d", port);
    rmp_server_options *o = rmp_server_options_new(name);
    if (rmp_server_options_listen(o, addr, &err) != 0) goto fail;
    rmp_server_options_limits(o, 65536, 4);
    rmp_server_options_handshake_timeout(o, 2000);
    if (secret && rmp_server_options_secret(o, "conformance.secret", SECRET, &err) != 0) goto fail;
    rmp_server *s = rmp_server_new(o);
    if (rmp_server_topic(s, "echo", echo, NULL, 0, &err) != 0 || rmp_server_topic(s, "warn", warn, NULL, 0, &err) != 0 ||
        rmp_server_topic(s, "slow", slow, NULL, 1, &err) != 0 || rmp_server_topic(s, "fail", fail, NULL, 0, &err) != 0 ||
        (!secret && rmp_server_status(s, status, NULL, 0, &err) != 0) || rmp_server_start(s, &err) != 0) {
        rmp_server_free(s);
        fprintf(stderr, "%s: %s\n", err.code, err.message);
        exit(1);
    }
    return s;
fail:
    fprintf(stderr, "%s: %s\n", err.code, err.message);
    exit(1);
}

int main(int argc, char **argv) {
    if (argc != 3) {
        fprintf(stderr, "usage: conformance_server OPEN_PORT SECRET_PORT\n");
        return 2;
    }
    if (rmp_abi_version() != RMP_ABI_VERSION) {
        fprintf(stderr, "librata_rmp doesn't match rata_rmp.h\n");
        return 1;
    }
    rmp_server *open = serve("C_OPEN", atoi(argv[1]), 0);
    rmp_server *secret = serve("C_SECRET", atoi(argv[2]), 1);
    printf("ready %u %u\n", rmp_server_port(open, 0), rmp_server_port(secret, 0));
    fflush(stdout);
    while (getchar() != EOF) {
    }
    rmp_server_free(open);
    rmp_server_free(secret);
    return 0;
}
