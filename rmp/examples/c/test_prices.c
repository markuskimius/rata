/*
 * Tests for the example PRICES service, run in-process with no rata
 * install. docs/develop/languages/c.md shows them under "Testing".
 *
 *     ./test_prices
 */
#include "prices.h"

#include "json_lite.h"

#include <stdio.h>
#include <string.h>

static int failures = 0;

#define CHECK(cond)                                                       \
    do {                                                                  \
        if (!(cond)) {                                                    \
            fprintf(stderr, "%s:%d: failed: %s\n", __FILE__, __LINE__, #cond); \
            failures++;                                                   \
        }                                                                 \
    } while (0)

// [doc: test]
struct fixture {
    struct prices prices;
    rmp_server *server;
    rmp_client *client;
};

/* Port 0: the system picks a free port. No TLS and no secret. */
static int set_up(struct fixture *f) {
    rmp_error err;
    prices_init(&f->prices);
    rmp_server_options *o = rmp_server_options_new("PRICES");
    rmp_server_options_listen(o, "127.0.0.1:0", &err);
    f->server = make_server(o, &f->prices, &err);
    if (!f->server || rmp_server_start(f->server, &err) != 0) return -1;
    rmp_client_options *co = rmp_client_options_new("127.0.0.1", rmp_server_port(f->server, 0));
    f->client = rmp_client_connect(co, &err);
    rmp_client_options_free(co);
    return f->client ? 0 : -1;
}

static void tear_down(struct fixture *f) {
    rmp_client_close(f->client);
    rmp_server_free(f->server);
    pthread_mutex_destroy(&f->prices.lock);
}

/* The reply's status and first issue's code ("" if none), for checks. */
static rmp_status ask(struct fixture *f, const char *topic, const char *content, const char *ignore, char *code,
                      char *body, size_t body_len) {
    rmp_reply *r = rmp_client_request(f->client, topic, content, &ignore, ignore ? 1 : 0, NULL);
    rmp_issue issue;
    rmp_status st = r ? rmp_reply_status(r) : RMP_STATUS_ERROR;
    snprintf(code, 32, "%s", r && rmp_reply_issue(r, 0, &issue) == 0 ? issue.code : "");
    if (body) snprintf(body, body_len, "%s", r && rmp_reply_content(r) ? rmp_reply_content(r) : "");
    rmp_reply_free(r);
    return st;
}

static double price_of(struct fixture *f, const char *symbol_json) {
    char code[32], body[256];
    double price = -1;
    ask(f, "price", symbol_json, NULL, code, body, sizeof body);
    json_number(json_field(body, "price"), &price);
    return price;
}

static void test_price(struct fixture *f) {
    char code[32], body[256];
    CHECK(ask(f, "price", "\"AAPL\"", NULL, code, body, sizeof body) == RMP_STATUS_OK);
    CHECK(strcmp(body, "{\"symbol\":\"AAPL\",\"price\":187.5}") == 0);
}

static void test_unknown_symbol(struct fixture *f) {
    char code[32];
    CHECK(ask(f, "price", "\"XYZ\"", NULL, code, NULL, 0) == RMP_STATUS_ERROR);
    CHECK(strcmp(code, "unknown_symbol") == 0);
}

static void test_big_move_needs_confirming(struct fixture *f) {
    const char *change = "{\"symbol\": \"AAPL\", \"price\": 250}";
    char code[32];
    CHECK(ask(f, "set", change, NULL, code, NULL, 0) == RMP_STATUS_WARN);
    CHECK(strcmp(code, "big_move") == 0);
    CHECK(price_of(f, "\"AAPL\"") == 187.5); /* unchanged */

    CHECK(ask(f, "set", change, "big_move", code, NULL, 0) == RMP_STATUS_OK);
    CHECK(price_of(f, "\"AAPL\"") == 250);
}

static void test_status(struct fixture *f) {
    rmp_service_status *st = rmp_client_status(f->client, NULL);
    CHECK(st && rmp_service_status_level(st) == RMP_STATUS_OK);
    rmp_service_status_free(st);

    pthread_mutex_lock(&f->prices.lock);
    f->prices.changed = now_secs() - STALE_AFTER - 1;
    pthread_mutex_unlock(&f->prices.lock);
    st = rmp_client_status(f->client, NULL);
    CHECK(st && rmp_service_status_level(st) == RMP_STATUS_WARN);
    CHECK(st && strstr(rmp_service_status_summary(st), "stale") != NULL);
    rmp_service_status_free(st);
}
// [/doc]

static void test_invalid_content(struct fixture *f) {
    const char *bad[] = {NULL, "{\"symbol\": \"AAPL\"}", "{\"symbol\": \"AAPL\", \"price\": true}",
                         "{\"symbol\": \"AAPL\", \"price\": -1}", "[1, 2]"};
    char code[32];
    for (size_t i = 0; i < sizeof bad / sizeof bad[0]; i++) {
        CHECK(ask(f, "set", bad[i], NULL, code, NULL, 0) == RMP_STATUS_ERROR);
        CHECK(strcmp(code, "invalid_content") == 0);
    }
    CHECK(ask(f, "price", "42", NULL, code, NULL, 0) == RMP_STATUS_ERROR);
    CHECK(strcmp(code, "invalid_content") == 0);
}

static void test_new_symbol_warns(struct fixture *f) {
    const char *change = "{\"price\": 300, \"symbol\": \"TSLA\"}";
    char code[32];
    CHECK(ask(f, "set", change, NULL, code, NULL, 0) == RMP_STATUS_WARN);
    CHECK(strcmp(code, "new_symbol") == 0);
    CHECK(ask(f, "set", change, "new_symbol", code, NULL, 0) == RMP_STATUS_OK);
    CHECK(price_of(f, "\"TSLA\"") == 300);
}

static void test_escaped_symbol(struct fixture *f) {
    /* "A\"B" is a symbol with a quote in it: unknown, and named back in the message. */
    rmp_reply *r = rmp_client_request(f->client, "price", "\"A\\\"B\"", NULL, 0, NULL);
    rmp_issue issue;
    CHECK(r && rmp_reply_issue(r, 0, &issue) == 0 && strcmp(issue.message, "no price for A\"B") == 0);
    CHECK(r && rmp_reply_issue(r, 0, &issue) == 0 && strcmp(issue.detail_json, "{\"symbol\":\"A\\\"B\"}") == 0);
    rmp_reply_free(r);
}

static void test_small_move_needs_no_confirming(struct fixture *f) {
    char code[32];
    CHECK(ask(f, "set", "{\"symbol\": \"MSFT\", \"price\": 420}", NULL, code, NULL, 0) == RMP_STATUS_OK);
}

static void test_report_and_info(struct fixture *f) {
    char code[32], body[512];
    CHECK(ask(f, "report", NULL, NULL, code, body, sizeof body) == RMP_STATUS_OK);
    CHECK(strcmp(body, "{\"count\":3,\"average\":242.25}") == 0);
    CHECK(ask(f, "info", NULL, NULL, code, body, sizeof body) == RMP_STATUS_OK);
    CHECK(strstr(body, "[\"info\",\"ping\",\"price\",\"report\",\"set\",\"status\"]") != NULL);
    CHECK(strstr(body, "\"server\":\"prices-example 1.0\"") != NULL);
}

static void test_unknown_topic(struct fixture *f) {
    char code[32];
    CHECK(ask(f, "nope", NULL, NULL, code, NULL, 0) == RMP_STATUS_ERROR);
    CHECK(strcmp(code, "unknown_topic") == 0);
}

static void test_stop_aborts_clients(struct fixture *f) {
    rmp_error err;
    rmp_server_free(f->server);
    f->server = NULL;
    rmp_reply *r = rmp_client_request(f->client, "price", "\"AAPL\"", NULL, 0, &err);
    CHECK(r == NULL);
    CHECK(r == NULL && (strcmp(err.code, "shutdown") == 0 || strcmp(err.code, "closed") == 0));
    rmp_reply_free(r);
}

int main(void) {
    static void (*const tests[])(struct fixture *) = {
        test_price,          test_unknown_symbol,        test_big_move_needs_confirming,
        test_status,         test_invalid_content,       test_new_symbol_warns,
        test_escaped_symbol, test_small_move_needs_no_confirming, test_report_and_info,
        test_unknown_topic,  test_stop_aborts_clients,
    };
    size_t n = sizeof tests / sizeof tests[0];
    for (size_t i = 0; i < n; i++) {
        static struct fixture f;
        if (set_up(&f) != 0) {
            fprintf(stderr, "cannot start PRICES\n");
            return 1;
        }
        tests[i](&f);
        tear_down(&f);
    }
    printf("%zu tests, %d failed checks\n", n, failures);
    return failures ? 1 : 0;
}
