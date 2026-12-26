/*
 * The PRICES example service: its state and its topics. prices_server.c
 * runs it under rata; test_prices.c tests it in-process.
 */
#ifndef PRICES_H
#define PRICES_H

#include "rata_rmp.h"

#include <pthread.h>

#define STALE_AFTER 60.0 /* seconds without a change before `status` warns */
#define SYMBOL_MAX 32    /* the longest symbol, with its NUL */
#define PRICES_MAX 64    /* the most symbols the table holds */

// [doc: state]
/* The service's state. Handlers run on several threads at once, so every
 * use of it holds the lock. */
struct prices {
    pthread_mutex_t lock;
    size_t count;
    struct {
        char symbol[SYMBOL_MAX];
        double price;
    } table[PRICES_MAX];
    double changed; /* when the table last changed: now_secs() */
};
// [/doc]

/* Fill in the starting table. */
void prices_init(struct prices *p);

/* Seconds on a clock that never goes back. */
double now_secs(void);

/* The PRICES server with its topics, not yet started. It takes over
 * `options`; `p` must outlive it. NULL on failure. */
rmp_server *make_server(rmp_server_options *options, struct prices *p, rmp_error *err);

#endif
