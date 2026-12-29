/*
 * PRICES: an example RMP service that keeps a table of prices. Its
 * topics; prices_server.c runs them. docs/develop/c/rmp.md walks through it.
 */
#include "prices.h"

#include "json_lite.h"

#include <stdio.h>
#include <string.h>
#include <time.h>

void prices_init(struct prices *p) {
    static const struct {
        const char *symbol;
        double price;
    } start[] = {{"AAPL", 187.5}, {"MSFT", 410.25}, {"NVDA", 129.0}};
    memset(p, 0, sizeof *p);
    pthread_mutex_init(&p->lock, NULL);
    for (size_t i = 0; i < sizeof start / sizeof start[0]; i++) {
        snprintf(p->table[i].symbol, SYMBOL_MAX, "%s", start[i].symbol);
        p->table[i].price = start[i].price;
    }
    p->count = sizeof start / sizeof start[0];
    p->changed = now_secs();
}

double now_secs(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec / 1e9;
}

/* The row for `symbol`, or -1. Hold the lock. */
static int find(const struct prices *p, const char *symbol) {
    for (size_t i = 0; i < p->count; i++)
        if (strcmp(p->table[i].symbol, symbol) == 0) return (int)i;
    return -1;
}

/* {"symbol": ..., "price": ...}, the content of a reply. */
static void price_json(const char *symbol, double price, char *out, size_t len) {
    char quoted[6 * SYMBOL_MAX + 3]; /* room for the worst: every byte \u00XX */
    json_quote(symbol, quoted, sizeof quoted);
    snprintf(out, len, "{\"symbol\":%s,\"price\":%.15g}", quoted, price);
}

// [doc: price]
static void price(const rmp_request *req, rmp_response *res, void *user_data) {
    struct prices *p = user_data;
    char symbol[SYMBOL_MAX], out[256];
    /* The content is JSON text: here, a string such as "AAPL", quotes and all. */
    if (json_string(rmp_request_content(req), symbol, sizeof symbol) != 0) {
        rmp_response_error(res, "invalid_content", "send a symbol, such as \"AAPL\"", NULL);
        return;
    }
    pthread_mutex_lock(&p->lock);
    int row = find(p, symbol);
    double value = row < 0 ? 0 : p->table[row].price;
    pthread_mutex_unlock(&p->lock);
    if (row < 0) {
        char message[SYMBOL_MAX + 32], quoted[6 * SYMBOL_MAX + 3], detail[sizeof quoted + 16];
        snprintf(message, sizeof message, "no price for %s", symbol);
        json_quote(symbol, quoted, sizeof quoted);
        snprintf(detail, sizeof detail, "{\"symbol\":%s}", quoted);
        rmp_response_error(res, "unknown_symbol", message, detail);
        return;
    }
    price_json(symbol, value, out, sizeof out);
    rmp_response_ok(res, out);
}
// [/doc]

// [doc: set]
static void set_price(const rmp_request *req, rmp_response *res, void *user_data) {
    struct prices *p = user_data;
    const char *content = rmp_request_content(req); /* NULL if there is none */
    char symbol[SYMBOL_MAX], message[256], out[256];
    double value;
    if (json_string(json_field(content, "symbol"), symbol, sizeof symbol) != 0 ||
        json_number(json_field(content, "price"), &value) != 0 || !(value > 0)) {
        rmp_response_error(res, "invalid_content", "send {\"symbol\": ..., \"price\": ...} with a positive price", NULL);
        return;
    }
    pthread_mutex_lock(&p->lock);
    int row = find(p, symbol);
    if (row < 0 && p->count == PRICES_MAX) {
        rmp_response_error(res, "table_full", "no room for another symbol", NULL);
    } else if (row < 0) {
        snprintf(message, sizeof message, "%s has no price yet", symbol);
        rmp_response_warn(res, "new_symbol", message, NULL);
    } else {
        double old = p->table[row].price, move = (value - old) / old;
        if (move < 0) move = -move;
        if (move > 0.10) {
            snprintf(message, sizeof message, "%s moves %.0f%%, from %.15g to %.15g", symbol, move * 100, old, value);
            rmp_response_warn(res, "big_move", message, NULL);
        }
    }
    /* 1 if there are no errors, and the client ignored every warning. */
    if (rmp_response_proceed(res)) {
        if (row < 0) {
            row = (int)p->count++;
            snprintf(p->table[row].symbol, SYMBOL_MAX, "%s", symbol);
        }
        p->table[row].price = value;
        p->changed = now_secs();
        price_json(symbol, value, out, sizeof out);
        rmp_response_ok(res, out);
    }
    pthread_mutex_unlock(&p->lock);
}
// [/doc]

// [doc: report]
static void report(const rmp_request *req, rmp_response *res, void *user_data) {
    (void)req;
    struct prices *p = user_data;
    struct timespec nap = {0, 200 * 1000 * 1000};
    nanosleep(&nap, NULL); /* stands for slow work: a database, a file, another service */
    pthread_mutex_lock(&p->lock);
    size_t count = p->count;
    double sum = 0;
    for (size_t i = 0; i < count; i++) sum += p->table[i].price;
    pthread_mutex_unlock(&p->lock);
    double average = count ? (double)(long long)(sum / (double)count * 100 + 0.5) / 100 : 0;
    char out[128];
    snprintf(out, sizeof out, "{\"count\":%zu,\"average\":%.15g}", count, average);
    rmp_response_ok(res, out);
}
// [/doc]

// [doc: status]
static void status(rmp_service_status *st, void *user_data) {
    struct prices *p = user_data;
    pthread_mutex_lock(&p->lock);
    size_t count = p->count;
    double age = now_secs() - p->changed;
    pthread_mutex_unlock(&p->lock);
    char summary[128], number[32];
    if (age > STALE_AFTER) {
        snprintf(summary, sizeof summary, "prices stale: no change for %.0fs", age);
        rmp_service_status_set(st, RMP_STATUS_WARN, summary);
    } else {
        snprintf(summary, sizeof summary, "%zu prices, changed %.0fs ago", count, age);
        rmp_service_status_set(st, RMP_STATUS_OK, summary);
    }
    snprintf(number, sizeof number, "%zu", count);
    rmp_service_status_field(st, "symbols", number); /* any JSON value */
    snprintf(number, sizeof number, "%.0f", age);
    rmp_service_status_field(st, "age_secs", number);
}
// [/doc]

// [doc: server]
rmp_server *make_server(rmp_server_options *options, struct prices *p, rmp_error *err) {
    /* What `info` reports as the program. */
    if (rmp_server_options_program(options, "prices-example 1.0", err) != 0) {
        rmp_server_options_free(options);
        return NULL;
    }
    rmp_server *server = rmp_server_new(options); /* takes over the options */
    if (rmp_server_topic(server, "price", price, p, 0, err) != 0 ||
        rmp_server_topic(server, "set", set_price, p, 0, err) != 0 ||
        rmp_server_topic(server, "report", report, p, 1, err) != 0 || /* slow */
        rmp_server_status(server, status, p, 0, err) != 0) {
        rmp_server_free(server);
        return NULL;
    }
    // [doc: primary-only]
    /* In a cluster, only the primary's copy changes prices: on any other
     * node, `set` answers `not_primary`, and a client that follows the
     * primary connects to it. Outside a cluster, this changes nothing. */
    if (rmp_server_primary_only(server, "set", err) != 0) {
        rmp_server_free(server);
        return NULL;
    }
    // [/doc]
    return server;
}
// [/doc]
