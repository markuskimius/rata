/*
 * rata_rmp.h: the C interface to RMP, the rata messaging protocol.
 * Generated from rmp/c/src/lib.rs by cbindgen; don't edit by hand.
 * The protocol is described in docs/reference/rmp-protocol.md.
 */

#ifndef RATA_RMP_H
#define RATA_RMP_H

#include <stddef.h>
#include <stdint.h>

/* The version of librata_rmp this header comes from; rmp_version() is
 * the library's. */
#define RATA_RMP_VERSION_MAJOR 0
#define RATA_RMP_VERSION_MINOR 0
#define RATA_RMP_VERSION_PATCH 6
#define RATA_RMP_VERSION_STRING "0.0.6"

// The version of this interface. A program can compare it with
// `rmp_abi_version()` to check that the library it loaded matches the
// header it was built with. It goes up when a change breaks programs
// built against an older header, and names the shared library.
#define RMP_ABI_VERSION 1

// A reply's status.
typedef enum {
  // Carried out.
  RMP_STATUS_OK = 0,
  // Not carried out because of warnings; may be sent again ignoring them.
  RMP_STATUS_WARN = 1,
  // Not carried out.
  RMP_STATUS_ERROR = 2,
} rmp_status;

// An issue's level.
typedef enum {
  // Can be ignored when the request is sent again.
  RMP_LEVEL_WARN = 1,
  // Can't be ignored.
  RMP_LEVEL_ERROR = 2,
} rmp_level;

// A connection to an RMP service.
typedef struct rmp_client rmp_client;

// How a client connects.
typedef struct rmp_client_options rmp_client_options;

// A reply received by a client.
typedef struct rmp_reply rmp_reply;

// A request, as a handler sees it. Valid only during the handler.
typedef struct rmp_request rmp_request;

// What a handler answers: content, or issues.
typedef struct rmp_response rmp_response;

// An RMP server.
typedef struct rmp_server rmp_server;

// How a server runs.
typedef struct rmp_server_options rmp_server_options;

// A service's status, by the `status` topic convention (docs/reference/rmp-protocol.md): a
// level, a one-line summary, and fields of the service's own. A handler
// fills one in; rmp_client_status returns one.
typedef struct rmp_service_status rmp_service_status;

// One issue of a reply. The strings belong to the reply.
typedef struct {
  // `RMP_LEVEL_WARN` or `RMP_LEVEL_ERROR`.
  rmp_level level;
  // The code.
  const char *code;
  // The message.
  const char *message;
  // More detail as JSON, or NULL.
  const char *detail_json;
} rmp_issue;

// An error: a code from docs/reference/rmp-protocol.md (such as `connect_failed` or
// `auth_invalid`) and a message for people, both NUL-terminated and cut to
// fit.
typedef struct {
  // The code.
  char code[32];
  // The message.
  char message[256];
} rmp_error;

// A topic handler. It may run on several threads at once.
typedef void (*rmp_handler)(const rmp_request *req, rmp_response *res, void *user_data);

// A status handler: it fills in `st`, which starts at RMP_STATUS_OK with
// an empty summary. It may run on several threads at once.
typedef void (*rmp_status_handler)(rmp_service_status *st, void *user_data);

#ifdef __cplusplus
extern "C" {
#endif // __cplusplus

// The version of the interface this library provides.
uint32_t rmp_abi_version(void);

// The library's version, such as "X.Y.Z": the release it comes from. The
// header's RATA_RMP_VERSION_STRING is the version it comes from.
const char *rmp_version(void);

// The name of a reply's status, or of a service status's level: "ok",
// "warn", or "error". `status` is an rmp_status; NULL if it isn't one.
const char *rmp_status_name(int status);

// The name of an issue's level: "warn" or "error". `level` is an
// rmp_level; NULL if it isn't one.
const char *rmp_level_name(int level);

// The reply's topic, or NULL if the request had none.
const char *rmp_reply_topic(const rmp_reply *r);

// The reply's id, or NULL if the request had none.
const char *rmp_reply_id(const rmp_reply *r);

// The reply's status.
rmp_status rmp_reply_status(const rmp_reply *r);

// The reply's content as JSON, or NULL if it has none.
const char *rmp_reply_content(const rmp_reply *r);

// How many issues the reply has (none when its status is OK).
size_t rmp_reply_issue_count(const rmp_reply *r);

// Issue number `index`, into `out`. Returns 0, or -1 if there is no such
// issue.
int rmp_reply_issue(const rmp_reply *r, size_t index, rmp_issue *out);

// Release a reply.
void rmp_reply_free(rmp_reply *r);

// Options for connecting to `host` and `port`, without TLS or a secret
// until set. NULL if `host` is NULL.
rmp_client_options *rmp_client_options_new(const char *host, uint16_t port);

// Use TLS, trusting only the authority certificates in `ca_file` (PEM).
int rmp_client_options_trust_file(rmp_client_options *o, const char *ca_file, rmp_error *err);

// Use TLS, trusting the operating system's authorities, plus `ca.crt` in
// `own_dir` if it isn't NULL (such as a rata install's work/public).
int rmp_client_options_trust_default(rmp_client_options *o, const char *own_dir, rmp_error *err);

// Connect without TLS.
void rmp_client_options_plain(rmp_client_options *o);

// The secret to prove if the service asks for one (an `rmp1_...` line).
int rmp_client_options_secret(rmp_client_options *o, const char *secret, rmp_error *err);

// Time allowed to connect, and the default wait for a reply, in
// milliseconds (0 leaves a value as it is).
void rmp_client_options_timeouts(rmp_client_options *o, uint32_t connect_ms, uint32_t request_ms);

// The partition letter (A to Z) for generated ids.
void rmp_client_options_partition(rmp_client_options *o, char partition);

// Release client options.
void rmp_client_options_free(rmp_client_options *o);

// Connect. NULL on failure.
rmp_client *rmp_client_connect(const rmp_client_options *o, rmp_error *err);

// Connect to a service by its name in the rata install `$RATA`, with its
// host, port, TLS, and secret from there. NULL on failure.
rmp_client *rmp_client_connect_service(const char *service, rmp_error *err);

// Send a request with a generated id and wait for its reply. `content` is
// JSON or NULL; `ignore` lists `n_ignore` warning codes. NULL on failure;
// release the reply with rmp_reply_free.
rmp_reply *rmp_client_request(rmp_client *c,
                              const char *topic,
                              const char *content,
                              const char *const *ignore,
                              size_t n_ignore,
                              rmp_error *err);

// Send a request without waiting for its reply (get it with
// rmp_client_recv). `id` may be NULL for none.
int rmp_client_send(rmp_client *c,
                    const char *topic,
                    const char *id,
                    const char *content,
                    const char *const *ignore,
                    size_t n_ignore,
                    rmp_error *err);

// The next reply, in the order replies arrive. NULL on failure.
rmp_reply *rmp_client_recv(rmp_client *c, rmp_error *err);

// Whether the service asked for a secret (1) or not (0).
int rmp_client_challenged(const rmp_client *c);

// Close the connection and release the client.
void rmp_client_close(rmp_client *c);

// Options for a server named `service`: listening on 127.0.0.1:7767, no
// TLS, no secrets, until set. NULL if `service` is NULL.
rmp_server_options *rmp_server_options_new(const char *service);

// Options for `service` from the rata install `$RATA` (its port, listen
// addresses, TLS, secrets, and other settings). NULL on failure.
rmp_server_options *rmp_server_options_for_service(const char *service, rmp_error *err);

// Listen on `addr`, such as "0.0.0.0:7767" or "[::1]:7767". The first call
// replaces the default; later calls add addresses.
int rmp_server_options_listen(rmp_server_options *o, const char *addr, rmp_error *err);

// Use TLS with this certificate chain and private key (PEM files).
int rmp_server_options_tls_files(rmp_server_options *o,
                                 const char *cert_file,
                                 const char *key_file,
                                 rmp_error *err);

// What `info` reports as the program: its name and version, such as
// "prices 1.0" (by default, "rata-rmp X.Y.Z (c)", with this library's
// version). Works on options from rmp_server_options_for_service too.
int rmp_server_options_program(rmp_server_options *o, const char *program, rmp_error *err);

// Accept this secret, reported to handlers under `name`.
int rmp_server_options_secret(rmp_server_options *o,
                              const char *name,
                              const char *secret,
                              rmp_error *err);

// The largest message, and requests that may wait per connection (0
// leaves a value as it is).
void rmp_server_options_limits(rmp_server_options *o, size_t max_message, size_t max_inflight);

// Time allowed for a client to answer the challenge, in milliseconds.
void rmp_server_options_handshake_timeout(rmp_server_options *o, uint32_t ms);

// Spin instead of sleeping while waiting for the network (1) or not (0).
void rmp_server_options_busy_poll(rmp_server_options *o, int on);

// Threads for slow handlers.
void rmp_server_options_workers(rmp_server_options *o, size_t n);

// Release server options.
void rmp_server_options_free(rmp_server_options *o);

// The request's topic.
const char *rmp_request_topic(const rmp_request *r);

// The request's id, or NULL.
const char *rmp_request_id(const rmp_request *r);

// The request's content as JSON, or NULL.
const char *rmp_request_content(const rmp_request *r);

// The name of the secret the client proved, or NULL.
const char *rmp_request_secret(const rmp_request *r);

// Whether the client asked to ignore warnings with `code` (1) or not (0).
int rmp_request_ignored(const rmp_request *r, const char *code);

// Add a warning: the request stops unless the client ignores `code`.
// `detail_json` may be NULL.
void rmp_response_warn(rmp_response *res,
                       const char *code,
                       const char *message,
                       const char *detail_json);

// Add an error: the request stops. `detail_json` may be NULL.
void rmp_response_error(rmp_response *res,
                        const char *code,
                        const char *message,
                        const char *detail_json);

// Whether the request may go ahead (1): no errors, and every warning
// ignored. Check everything first, then call this, and act only if it
// returns 1.
int rmp_response_proceed(const rmp_response *res);

// Answer with `content_json` (or no content, if NULL). Returns 0, or -1
// if it isn't valid JSON (the client then gets handler_failed).
int rmp_response_ok(rmp_response *res, const char *content_json);

// A server with these options (which it takes over: don't free them).
// NULL if `o` is NULL.
rmp_server *rmp_server_new(rmp_server_options *o);

// Answer `topic` with `handler`, passing it `user_data`. With `slow` set,
// the handler runs on a worker thread, so it can't hold up other clients.
// Add topics before rmp_server_start (after it, this fails with
// invalid_argument).
int rmp_server_topic(rmp_server *s,
                     const char *topic,
                     rmp_handler handler,
                     void *user_data,
                     int slow,
                     rmp_error *err);

// Start serving on a network thread of its own.
int rmp_server_start(rmp_server *s, rmp_error *err);

// The port of listen address number `index`, once started; 0 if there is
// none, or the server isn't running.
uint16_t rmp_server_port(const rmp_server *s, size_t index);

// Stop the server without releasing it: every client gets an abort
// (`shutdown`), and this waits for the server's threads, so no handler
// runs after it returns. A stopped server can't be started again. Returns
// 0 (also if it was already stopped, or never started), or -1 if `s` is
// NULL.
int rmp_server_stop(rmp_server *s, rmp_error *err);

// Stop the server (clients get an abort, shutdown) and release it.
void rmp_server_free(rmp_server *s);

// Set the level (RMP_STATUS_OK, RMP_STATUS_WARN, or RMP_STATUS_ERROR: the
// same three words as a reply's status) and the summary (line breaks
// become spaces). Returns 0, or -1 if `summary` is NULL or not UTF-8.
int rmp_service_status_set(rmp_service_status *st, rmp_status level, const char *summary);

// Add a field of the service's own: `value_json` is any JSON value. A
// `level` or `summary` field is ignored. Returns 0, or -1 if the name is
// NULL or the value isn't JSON (the client then gets handler_failed).
int rmp_service_status_field(rmp_service_status *st, const char *name, const char *value_json);

// Give up: the client gets a handler_failed reply with `message`
// instead of a status.
void rmp_service_status_fail(rmp_service_status *st, const char *message);

// The level.
rmp_status rmp_service_status_level(const rmp_service_status *st);

// The summary ("" if none).
const char *rmp_service_status_summary(const rmp_service_status *st);

// The service's own fields, as a JSON object ("{}" if none). Valid until
// the status changes or is freed.
const char *rmp_service_status_fields(rmp_service_status *st);

// Release a status from rmp_client_status. (A handler's status belongs to
// the server: don't free it.)
void rmp_service_status_free(rmp_service_status *st);

// Answer the `status` topic with `handler`, passing it `user_data`. With
// `slow` set, it runs on a worker thread. Add it before rmp_server_start.
int rmp_server_status(rmp_server *s,
                      rmp_status_handler handler,
                      void *user_data,
                      int slow,
                      rmp_error *err);

// Ask the service for its `status`. NULL on failure: `unknown_topic` when
// the service doesn't offer it, `invalid_status` when its answer has no
// valid level. Release the result with rmp_service_status_free.
rmp_service_status *rmp_client_status(rmp_client *c, rmp_error *err);

// A new secret (`rmp1_...`), into `out` of `len` bytes (at least 49).
// Returns 0, or -1 if `out` is too small.
int rmp_new_secret(char *out, size_t len);

#ifdef __cplusplus
}  // extern "C"
#endif  // __cplusplus

#endif  /* RATA_RMP_H */
