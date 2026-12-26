/* A C client against the conformance server: client OPEN_PORT SECRET_PORT.
 * Exits 0 if every check passes. */
#include "rata_rmp.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static const char *SECRET = "rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
static int failures = 0;

#define CHECK(cond)                                                     \
    do {                                                                \
        if (!(cond)) {                                                  \
            fprintf(stderr, "%s:%d: failed: %s\n", __FILE__, __LINE__, #cond); \
            failures++;                                                 \
        }                                                               \
    } while (0)

static rmp_client *connect_to(int port, const char *secret, rmp_error *err) {
    rmp_client_options *o = rmp_client_options_new("127.0.0.1", (uint16_t)port);
    if (secret) rmp_client_options_secret(o, secret, err);
    rmp_client_options_timeouts(o, 5000, 10000);
    rmp_client_options_partition(o, 'C');
    rmp_client *c = rmp_client_connect(o, err);
    rmp_client_options_free(o);
    return c;
}

int main(int argc, char **argv) {
    if (argc != 3) return 2;
    int open = atoi(argv[1]), secret = atoi(argv[2]);
    rmp_error err;

    /* The library matches the header. */
    CHECK(rmp_abi_version() == RMP_ABI_VERSION);
    CHECK(strcmp(rmp_version(), RATA_RMP_VERSION_STRING) == 0);
    char version[32];
    snprintf(version, sizeof version, "%d.%d.%d", RATA_RMP_VERSION_MAJOR, RATA_RMP_VERSION_MINOR,
             RATA_RMP_VERSION_PATCH);
    CHECK(strncmp(rmp_version(), version, strlen(version)) == 0);
    CHECK(strcmp(rmp_status_name(RMP_STATUS_WARN), "warn") == 0 && rmp_status_name(7) == NULL);
    CHECK(strcmp(rmp_level_name(RMP_LEVEL_ERROR), "error") == 0 && rmp_level_name(0) == NULL);

    rmp_client *c = connect_to(open, NULL, &err);
    CHECK(c != NULL);
    if (!c) {
        fprintf(stderr, "%s: %s\n", err.code, err.message);
        return 1;
    }

    rmp_reply *r = rmp_client_request(c, "echo", "{\"a\":[1,2]}", NULL, 0, &err);
    CHECK(r && rmp_reply_status(r) == RMP_STATUS_OK);
    CHECK(r && strcmp(rmp_reply_content(r), "{\"a\":[1,2]}") == 0);
    CHECK(r && strcmp(rmp_reply_topic(r), "echo") == 0);
    CHECK(r && rmp_reply_id(r) != NULL && rmp_reply_id(r)[strlen(rmp_reply_id(r)) - 1] == 'C');
    rmp_reply_free(r);

    r = rmp_client_request(c, "warn", NULL, NULL, 0, &err);
    CHECK(r && rmp_reply_status(r) == RMP_STATUS_WARN && rmp_reply_content(r) == NULL);
    rmp_issue is;
    CHECK(r && rmp_reply_issue_count(r) == 1 && rmp_reply_issue(r, 0, &is) == 0);
    CHECK(r && is.level == RMP_LEVEL_WARN && strcmp(is.code, "w1") == 0);
    CHECK(r && rmp_reply_issue(r, 1, &is) == -1);
    rmp_reply_free(r);

    const char *ignore[] = {"w1"};
    r = rmp_client_request(c, "warn", NULL, ignore, 1, &err);
    CHECK(r && rmp_reply_status(r) == RMP_STATUS_OK && strcmp(rmp_reply_content(r), "\"done\"") == 0);
    rmp_reply_free(r);

    r = rmp_client_request(c, "nope", NULL, NULL, 0, &err);
    CHECK(r && rmp_reply_status(r) == RMP_STATUS_ERROR && rmp_reply_issue(r, 0, &is) == 0 &&
          strcmp(is.code, "unknown_topic") == 0);
    rmp_reply_free(r);

    /* The status helper. The summary is on one line; a "level" field is
     * ignored. */
    rmp_service_status *st = rmp_client_status(c, &err);
    CHECK(st != NULL);
    CHECK(st && rmp_service_status_level(st) == RMP_STATUS_WARN);
    CHECK(st && strcmp(rmp_service_status_summary(st), "feed behind") == 0);
    CHECK(st && strcmp(rmp_service_status_fields(st), "{\"lag_ms\":4120}") == 0);
    rmp_service_status_free(st);
    r = rmp_client_request(c, "status", NULL, NULL, 0, &err);
    CHECK(r && rmp_reply_status(r) == RMP_STATUS_OK && strstr(rmp_reply_content(r), "\"level\":\"warn\"") != NULL);
    rmp_reply_free(r);
    rmp_service_status_free(NULL);
    CHECK(rmp_client_status(NULL, &err) == NULL && strcmp(err.code, "invalid_argument") == 0);

    /* Not JSON: refused before sending. */
    r = rmp_client_request(c, "echo", "{oops", NULL, 0, &err);
    CHECK(r == NULL && strcmp(err.code, "invalid_content") == 0);

    /* Two requests in flight, the quick one answered first. */
    CHECK(rmp_client_send(c, "slow", "a", "300", NULL, 0, &err) == 0);
    CHECK(rmp_client_send(c, "echo", "b", "1", NULL, 0, &err) == 0);
    r = rmp_client_recv(c, &err);
    CHECK(r && strcmp(rmp_reply_id(r), "b") == 0);
    rmp_reply_free(r);
    r = rmp_client_recv(c, &err);
    CHECK(r && strcmp(rmp_reply_id(r), "a") == 0);
    rmp_reply_free(r);
    rmp_client_close(c);

    /* The secret server: the right secret, then a wrong one. */
    c = connect_to(secret, SECRET, &err);
    CHECK(c && rmp_client_challenged(c));
    r = c ? rmp_client_request(c, "ping", NULL, NULL, 0, &err) : NULL;
    CHECK(r && rmp_reply_status(r) == RMP_STATUS_OK);
    rmp_reply_free(r);
    /* It offers no status. */
    st = c ? rmp_client_status(c, &err) : NULL;
    CHECK(st == NULL && strcmp(err.code, "unknown_topic") == 0);
    rmp_client_close(c);

    char other[64];
    CHECK(rmp_new_secret(other, sizeof other) == 0 && strncmp(other, "rmp1_", 5) == 0);
    c = connect_to(secret, other, &err);
    r = c ? rmp_client_request(c, "ping", NULL, NULL, 0, &err) : NULL;
    CHECK(r == NULL && strcmp(err.code, "auth_invalid") == 0);
    rmp_client_close(c);

    /* Nothing listening. */
    c = connect_to(1, NULL, &err);
    CHECK(c == NULL && strcmp(err.code, "connect_failed") == 0);

    /* NULL arguments are errors, not crashes. */
    CHECK(rmp_client_request(NULL, "x", NULL, NULL, 0, &err) == NULL && strcmp(err.code, "invalid_argument") == 0);
    rmp_reply_free(NULL);
    rmp_client_close(NULL);

    if (failures) fprintf(stderr, "%d checks failed\n", failures);
    else printf("all checks passed\n");
    return failures ? 1 : 0;
}
