/*
 * Ask the example PRICES service for prices, change one, and read its
 * status. docs/develop/c/rmp.md walks through it. RATA must name the rata install
 * that runs PRICES.
 *
 *     ./prices_client                  connect by name, from $RATA
 *     ./prices_client --yes            also confirm warnings
 *     ./prices_client --direct PORT    build the options by hand
 */
#include "rata.h"

#include "json_lite.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// [doc: connect]
/* Connect to PRICES with its settings from the rata install in $RATA:
 * host, port, TLS, and the secret to prove. */
static rmp_client *connect_by_name(rmp_error *err) {
    return rmp_client_connect_service("PRICES", err);
}
// [/doc]

// [doc: connect-direct]
/* A client proves the first secret in a .secret file: its first line that
 * isn't blank or a # comment. */
static int first_secret(const char *path, char *out, size_t len) {
    FILE *f = fopen(path, "r");
    char line[256];
    int found = -1;
    while (f && found != 0 && fgets(line, sizeof line, f)) {
        char *s = line;
        size_t n;
        while (*s == ' ' || *s == '\t') s++;
        for (n = strlen(s); n > 0 && strchr(" \t\r\n", s[n - 1]); n--) s[n - 1] = '\0';
        if (n > 0 && *s != '#' && n < len) {
            memcpy(out, s, n + 1);
            found = 0;
        }
    }
    if (f) fclose(f);
    return found;
}

/* The same connection, with the options written out. */
static rmp_client *connect_direct(unsigned short port, rmp_error *err) {
    const char *rata = getenv("RATA");
    char public_dir[1024], secret_file[1024], secret[128];
    if (!rata) {
        snprintf(err->code, sizeof err->code, "invalid_argument");
        snprintf(err->message, sizeof err->message, "RATA is not set");
        return NULL;
    }
    snprintf(public_dir, sizeof public_dir, "%s/work/public", rata);
    snprintf(secret_file, sizeof secret_file, "%s/work/private/prices.secret", rata);
    if (first_secret(secret_file, secret, sizeof secret) != 0) {
        snprintf(err->code, sizeof err->code, "invalid_argument");
        snprintf(err->message, sizeof err->message, "no secret in %.200s", secret_file);
        return NULL;
    }

    rmp_client_options *o = rmp_client_options_new("localhost", port);
    rmp_client *client = NULL;
    /* TLS: the OS's authorities, plus ca.crt in this install's own folder. */
    if (rmp_client_options_trust_default(o, public_dir, err) == 0 &&
        rmp_client_options_secret(o, secret, err) == 0) {
        rmp_client_options_timeouts(o, 0, 5000); /* the reply timeout, in ms; 0 keeps the default */
        client = rmp_client_connect(o, err);
    }
    rmp_client_options_free(o); /* the client keeps what it needs */
    return client;
}
// [/doc]

// [doc: price]
static void print_issues(const char *what, const rmp_reply *reply) {
    for (size_t i = 0; i < rmp_reply_issue_count(reply); i++) {
        rmp_issue issue;
        rmp_reply_issue(reply, i, &issue);
        printf("%s: %s: %s (%s)\n", what, rmp_level_name(issue.level), issue.message,
               issue.code);
    }
}

/* 0, or -1 if there was no reply (err says why). */
static int show_price(rmp_client *client, const char *symbol, rmp_error *err) {
    char content[64];
    double price;
    json_quote(symbol, content, sizeof content); /* AAPL as JSON: "AAPL" */
    rmp_reply *reply = rmp_client_request(client, "price", content, NULL, 0, err);
    if (!reply) return -1;
    if (rmp_reply_status(reply) == RMP_STATUS_OK &&
        json_number(json_field(rmp_reply_content(reply), "price"), &price) == 0) {
        printf("%s: %.15g\n", symbol, price);
    } else {
        print_issues(symbol, reply);
    }
    rmp_reply_free(reply);
    return 0;
}
// [/doc]

// [doc: set]
static int set_price(rmp_client *client, const char *symbol, double price, int confirmed, rmp_error *err) {
    char quoted[64], content[128];
    json_quote(symbol, quoted, sizeof quoted);
    snprintf(content, sizeof content, "{\"symbol\":%s,\"price\":%.15g}", quoted, price);
    rmp_reply *reply = rmp_client_request(client, "set", content, NULL, 0, err);
    if (reply && rmp_reply_status(reply) == RMP_STATUS_WARN) {
        /* Not carried out. If the user agrees, send it again, ignoring the warnings. */
        print_issues(symbol, reply);
        if (!confirmed) {
            rmp_reply_free(reply);
            return 0;
        }
        const char *ignore[8];
        size_t n = 0;
        rmp_issue issue;
        for (; n < 8 && rmp_reply_issue(reply, n, &issue) == 0; n++) ignore[n] = issue.code;
        rmp_reply *again = rmp_client_request(client, "set", content, ignore, n, err);
        rmp_reply_free(reply); /* the codes in `ignore` belong to it: free it after */
        reply = again;
    }
    if (!reply) return -1;
    double now;
    if (rmp_reply_status(reply) == RMP_STATUS_OK && json_number(json_field(rmp_reply_content(reply), "price"), &now) == 0)
        printf("%s: set to %.15g\n", symbol, now);
    else
        print_issues(symbol, reply);
    rmp_reply_free(reply);
    return 0;
}
// [/doc]

// [doc: pipeline]
/* Send every request first, then read the replies. They may come back in
 * any order, so each request gets its own id: the symbol. */
static int show_prices(rmp_client *client, const char *const *symbols, size_t n, rmp_error *err) {
    char content[64];
    for (size_t i = 0; i < n; i++) {
        json_quote(symbols[i], content, sizeof content);
        if (rmp_client_send(client, "price", symbols[i], content, NULL, 0, err) != 0) return -1;
    }
    double *prices = calloc(n, sizeof *prices);
    for (size_t got = 0; got < n; got++) {
        rmp_reply *reply = rmp_client_recv(client, err);
        if (!reply) {
            free(prices);
            return -1;
        }
        for (size_t i = 0; i < n; i++)
            if (rmp_reply_id(reply) && strcmp(rmp_reply_id(reply), symbols[i]) == 0)
                json_number(json_field(rmp_reply_content(reply), "price"), &prices[i]);
        rmp_reply_free(reply);
    }
    for (size_t i = 0; i < n; i++) printf("%s%s %.15g", i ? ", " : "", symbols[i], prices[i]);
    printf("\n");
    free(prices);
    return 0;
}
// [/doc]

// [doc: status]
static int show_status(rmp_client *client, rmp_error *err) {
    rmp_service_status *st = rmp_client_status(client, err);
    if (!st) {
        if (strcmp(err->code, "unknown_topic") != 0) return -1;
        printf("PRICES has no status topic\n");
        return 0;
    }
    printf("status: %s %s %s\n", rmp_status_name(rmp_service_status_level(st)), rmp_service_status_summary(st),
           rmp_service_status_fields(st));
    rmp_service_status_free(st);
    return 0;
}
// [/doc]

// [doc: node]
/* Which node's copy of PRICES answers, in a cluster. */
static void show_node(rmp_client *client) {
    rmp_node_info node;
    if (rmp_client_node(client, &node) == 1)
        printf("PRICES on %s (%s, epoch %llu)\n", node.node, node.state, (unsigned long long)node.epoch);
    else
        printf("PRICES isn't in a cluster\n");
}
// [/doc]

// [doc: main]
int main(int argc, char **argv) {
    int confirmed = 0, direct = 0;
    for (int i = 1; i < argc; i++) {
        if (strcmp(argv[i], "--yes") == 0) confirmed = 1;
        if (strcmp(argv[i], "--direct") == 0 && i + 1 < argc) direct = atoi(argv[++i]);
    }
    static const char *const symbols[] = {"AAPL", "MSFT", "NVDA"};
    rmp_error err;
    rmp_client *client = direct ? connect_direct((unsigned short)direct, &err) : connect_by_name(&err);
    if (client) show_node(client);
    rmp_reply *report = NULL;
    int ok = client && show_price(client, "AAPL", &err) == 0 && show_price(client, "XYZ", &err) == 0 &&
             set_price(client, "AAPL", 250.0, confirmed, &err) == 0 && show_prices(client, symbols, 3, &err) == 0 &&
             (report = rmp_client_request(client, "report", NULL, NULL, 0, &err)) != NULL;
    if (ok) {
        printf("report: %s\n", rmp_reply_content(report));
        ok = show_status(client, &err) == 0;
    }
    rmp_reply_free(report);
    rmp_client_close(client);
    if (!ok) {
        fprintf(stderr, "PRICES: %s (%s)\n", err.message, err.code);
        return 1;
    }
    return 0;
}
// [/doc]
