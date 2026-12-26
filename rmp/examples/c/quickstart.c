/*
 * The quick start in docs/develop/languages/c.md: a service with one topic, and a client
 * asking it, in one program.
 *
 *     ./quickstart [PORT]
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// [doc: server]
#include "rata_rmp.h"

/* Content is JSON text. A name arrives as a string, "world" with its
 * quotes, so the reply goes inside them: "hello, world". */
static void hello(const rmp_request *req, rmp_response *res, void *user_data) {
    (void)user_data;
    const char *name = rmp_request_content(req);
    if (!name || name[0] != '"') {
        rmp_response_error(res, "invalid_content", "send a name", NULL);
        return;
    }
    size_t len = strlen(name) + 8;
    char *reply = malloc(len);
    snprintf(reply, len, "\"hello, %s", name + 1);
    rmp_response_ok(res, reply); /* copies it */
    free(reply);
}

static rmp_server *serve(const char *addr, rmp_error *err) {
    rmp_server_options *o = rmp_server_options_new("HELLO");
    if (rmp_server_options_listen(o, addr, err) != 0) {
        rmp_server_options_free(o);
        return NULL;
    }
    rmp_server *s = rmp_server_new(o); /* takes over the options */
    if (rmp_server_topic(s, "hello", hello, NULL, 0, err) != 0 || rmp_server_start(s, err) != 0) {
        rmp_server_free(s);
        return NULL;
    }
    return s; /* serves on its own threads until rmp_server_free */
}
// [/doc]

int main(int argc, char **argv) {
    int port = argc > 1 ? atoi(argv[1]) : 7771;
    char addr[32];
    snprintf(addr, sizeof addr, "127.0.0.1:%d", port);
    rmp_error err;
    rmp_server *server = serve(addr, &err);
    if (!server) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }

    // [doc: client]
    rmp_client_options *o = rmp_client_options_new("127.0.0.1", (uint16_t)port);
    rmp_client *client = rmp_client_connect(o, &err);
    rmp_client_options_free(o);
    rmp_reply *reply = client ? rmp_client_request(client, "hello", "\"world\"", NULL, 0, &err) : NULL;
    if (!reply) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    if (rmp_reply_status(reply) == RMP_STATUS_OK)
        printf("ok %s\n", rmp_reply_content(reply)); /* ok "hello, world" */
    rmp_reply_free(reply);
    rmp_client_close(client);
    // [/doc]

    rmp_server_free(server);
    return 0;
}
