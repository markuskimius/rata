/*
 * rata.h: librata, the C interface to rata (part of rata-dev): a rata
 * install and its services, the monitor and jobs, the node in a cluster,
 * REX, the rata datetime format, and RMP, the rata messaging protocol.
 * Generated from dev/c/src by cbindgen; don't edit by hand.
 * The book's C chapters (docs/develop/c/) describe it.
 */

#ifndef RATA_H
#define RATA_H

#include <stddef.h>
#include <stdint.h>

/* The version of librata this header comes from; rata_version() is
 * the library's. */
#define RATA_VERSION_MAJOR 0
#define RATA_VERSION_MINOR 12
#define RATA_VERSION_PATCH 0
#define RATA_VERSION_STRING "0.12.0"

// The version of this interface. A program can compare it with
// `rata_abi_version()` to check that the library it loaded matches the
// header it was built with. It goes up when a change breaks programs
// built against an older header, and names the shared library.
#define RATA_ABI_VERSION 1

// The length of a rata datetime, without the NUL: a buffer for one needs
// RATA_DATETIME_LEN + 1 bytes.
#define RATA_DATETIME_LEN 36

// Whether a service is running.
typedef enum {
  // No process matches it.
  RATA_STATE_STOPPED = 0,
  // At least one process matches it.
  RATA_STATE_RUNNING = 1,
  // Not running because the node's role keeps it stopped (its `run_in`
  // leaves the role out). Not an error.
  RATA_STATE_HELD = 2,
  // Not running, and rata started it and didn't stop it: it ended
  // without a clean stop.
  RATA_STATE_CRASHED = 3,
} rata_state;

// What happened to one service in a start, stop, or restart.
typedef enum {
  // It was started, and its process matches the configuration.
  RATA_OUTCOME_STARTED = 0,
  // It was already running; nothing was started.
  RATA_OUTCOME_ALREADY_RUNNING = 1,
  // It was started and is still running, but no process matches its
  // psline (or start command), so rata can't see or stop it.
  RATA_OUTCOME_UNMATCHED = 2,
  // It could not be started.
  RATA_OUTCOME_START_FAILED = 3,
  // Every matching process stopped.
  RATA_OUTCOME_STOPPED = 4,
  // No matching process was running.
  RATA_OUTCOME_NOT_RUNNING = 5,
  // A matching process is still running.
  RATA_OUTCOME_STOP_FAILED = 6,
  // Without names, its explicit_start or explicit_stop left it out.
  RATA_OUTCOME_SKIPPED = 7,
  // Not started: in a cluster, its run_in leaves out the node's role.
  // Not an error.
  RATA_OUTCOME_HELD = 8,
} rata_outcome;

// A level: how rata (or a service) judges health.
typedef enum {
  // All is well.
  RATA_LEVEL_OK = 0,
  // Something needs attention.
  RATA_LEVEL_WARN = 1,
  // Something is wrong.
  RATA_LEVEL_ERROR = 2,
} rata_level;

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

// A folder or file of an install, for rata_install_path.
typedef enum {
  // The root: `$RATA`.
  RATA_PATH_ROOT = 0,
  // `core`, rata's own package.
  RATA_PATH_CORE = 1,
  // `core/cfg`: the configuration sources users edit.
  RATA_PATH_CORE_CFG = 2,
  // `work`.
  RATA_PATH_WORK = 3,
  // `work/cfg`: the rendered configuration `rata install` writes.
  RATA_PATH_CFG = 4,
  // `work/log`: the services' logs.
  RATA_PATH_LOG = 5,
  // `work/run`: locks and other run-time files.
  RATA_PATH_RUN = 6,
  // `work/monitor`: the monitor's samples.
  RATA_PATH_MONITOR = 7,
  // `work/cron`: the scheduler's run files.
  RATA_PATH_CRON = 8,
  // `work/cron/state`: each job's state file.
  RATA_PATH_CRON_STATE = 9,
  // `work/log/cron`: the jobs' logs.
  RATA_PATH_CRON_LOG = 10,
  // `work/run/cron`: the jobs' locks.
  RATA_PATH_CRON_RUN = 11,
  // `work/cfg/service.toml`.
  RATA_PATH_SERVICE_TOML = 12,
  // `work/cfg/monitor.toml`.
  RATA_PATH_MONITOR_TOML = 13,
  // `work/cfg/archive.toml`.
  RATA_PATH_ARCHIVE_TOML = 14,
  // `work/cfg/cron.toml`.
  RATA_PATH_CRON_TOML = 15,
  // `work/private`: secrets and keys.
  RATA_PATH_PRIVATE = 16,
  // `work/public`: certificates.
  RATA_PATH_PUBLIC = 17,
} rata_path;

// A REX limit, for rata_rex_set_limit. Reaching one is an ordinary
// `rex.limit.*` error.
typedef enum {
  // How deep function calls may nest (default 256).
  RATA_REX_LIMIT_DEPTH = 0,
  // How deep expressions may nest in the source, and JSON in
  // rata_rex_set (default 256).
  RATA_REX_LIMIT_NESTING = 1,
  // How many evaluation steps one run may take (default 10,000,000).
  RATA_REX_LIMIT_STEPS = 2,
  // The longest string, in bytes (default 16 MiB).
  RATA_REX_LIMIT_STRING_BYTES = 3,
  // The most entries in an array or object (default 1,000,000).
  RATA_REX_LIMIT_ENTRIES = 4,
  // The largest compiled regex, in bytes (default 1 MiB).
  RATA_REX_LIMIT_REGEX_BYTES = 5,
  // How deep template `include`s may nest (default 16).
  RATA_REX_LIMIT_INCLUDE_DEPTH = 6,
} rata_rex_limit;

// A rata install: its root folder and its service configuration
// (`work/cfg/service.toml`), read when it is opened and by
// rata_install_reload. Its functions may be called from several threads
// at once, except rata_install_reload and rata_install_free.
typedef struct rata_install rata_install;

// A remote service: a `[[service]]` without `start`, reached over RMP.
// It belongs to its install.
typedef struct rata_remote rata_remote;

// What a start, stop, or restart did: one entry per service and action,
// in the order they were done (a restart's stops, in reverse order, then
// its starts), then the services it skipped.
typedef struct rata_report rata_report;

// A REX environment: the built-in functions, and names the program sets
// or defines. File access (`glob()`, a template's `include`) is off until
// rata_rex_set_file_root turns it on. An environment may be used by one
// thread at a time.
typedef struct rata_rex rata_rex;

// A configured service that rata runs (a `[[service]]` with `start`).
// It belongs to its install.
typedef struct rata_service rata_service;

// The status of some services, at one moment: which are running, their
// processes, and their logs.
typedef struct rata_status rata_status;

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

// An error: a code a program can test, a message for people, and, when
// the error is in a file or a text (a REX error, an invalid config),
// where: the source's name, a line, and a column. The strings are
// NUL-terminated and cut to fit.
//
// Codes: RMP's (docs/reference/rmp-errors.md, such as `connect_failed`),
// REX's (`rex.<category>.<kind>`, docs/reference/rex-errors.md), rata's
// own (such as `unknown_service`, `config_invalid`, `lock_busy`), and
// `invalid_argument` and `internal`.
typedef struct {
  // The code.
  char code[64];
  // The message.
  char message[512];
  // The name of the source the error is in (a file path, or the name
  // given with the text), or "" if none.
  char source[256];
  // The line (1-based), or 0 if none.
  uint32_t line;
  // The column (1-based, in characters), or 0 if none.
  uint32_t column;
} rata_error;

// A warning a service gives when it acknowledges a state
// (rata_node_ack): a code and a message. The strings are the caller's.
typedef struct {
  // The code, such as "replication_lag".
  const char *code;
  // The message, for people.
  const char *message;
} rata_warning;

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

// RMP's name for `rata_error`.
typedef rata_error rmp_error;

// The node of the server a client is connected to, in a cluster. The
// strings belong to the client, and stay valid until its next call.
typedef struct {
  // The cluster's name.
  const char *cluster;
  // The node's name, such as "NY1".
  const char *node;
  // The node's state, such as "PRIMARY".
  const char *state;
  // The node's epoch.
  uint64_t epoch;
} rmp_node_info;

// A topic handler. It may run on several threads at once.
typedef void (*rmp_handler)(const rmp_request *req, rmp_response *res, void *user_data);

// A status handler: it fills in `st`, which starts at RMP_STATUS_OK with
// an empty summary. It may run on several threads at once.
typedef void (*rmp_status_handler)(rmp_service_status *st, void *user_data);

#ifdef __cplusplus
extern "C" {
#endif // __cplusplus

// The version of the interface this library provides.
uint32_t rata_abi_version(void);

// The library's version, such as "X.Y.Z": the release it comes from. The
// header's RATA_VERSION_STRING is the version it comes from.
const char *rata_version(void);

// The name of a level: "ok", "warn", or "error"; NULL if `level` isn't
// one.
const char *rata_level_name(int level);

// Release a string the library returned as the caller's.
void rata_string_free(char *s);

// The time now, in the system's time zone, into `out` of `len` bytes (at
// least RATA_DATETIME_LEN + 1). Returns 0, or -1 if `out` is too small.
int rata_datetime_now(char *out, size_t len);

// The instant `unix_secs` seconds and `nanos` nanoseconds after the Unix
// epoch, in the system's time zone, into `out` of `len` bytes (at least
// RATA_DATETIME_LEN + 1). Returns 0, or -1 if `out` is too small or the
// instant is out of range (or `nanos` is a second or more).
int rata_datetime_format(int64_t unix_secs, uint32_t nanos, char *out, size_t len);

// Read a rata datetime: the instant, as seconds and nanoseconds since the
// Unix epoch, the UTC offset in seconds, and whether it was daylight
// saving time (1) or not (0). Any of the outputs may be NULL. A missing
// final flag reads as standard time. Returns 0, or -1 with the error
// `invalid_datetime`.
int rata_datetime_parse(const char *s,
                        int64_t *unix_secs,
                        uint32_t *nanos,
                        int32_t *offset_secs,
                        int *dst,
                        rata_error *err);

// Open the rata install at `root`, an absolute path, or, if `root` is
// NULL, the one `$RATA` names, and read its service configuration. NULL
// on failure: `rata_not_set`, `rata_invalid` (not absolute, missing, not
// a folder), `config_not_found`, `config_invalid` (with the line and
// column), or `config_read`.
rata_install *rata_install_open(const char *root, rata_error *err);

// Read the service configuration again, as after `rata install`. Every
// rata_service and rata_remote of the install, and the strings they
// returned, are then invalid. On failure the install is left as it was.
int rata_install_reload(rata_install *i, rata_error *err);

// Release an install.
void rata_install_free(rata_install *i);

// The install's root folder.
const char *rata_install_root(const rata_install *i);

// A folder or file of the install (it may not exist yet); NULL if
// `which` isn't a rata_path.
const char *rata_install_path(const rata_install *i, int which);

// How many services rata runs: the `[[service]]` entries with `start`.
size_t rata_service_count(const rata_install *i);

// Service number `index`, in the configuration's order; NULL if there is
// none.
const rata_service *rata_service_at(const rata_install *i, size_t index);

// The service named `name`: an exact match, or else the only service
// whose name matches ignoring ASCII case, as rata's commands match names.
// NULL on failure: `unknown_service`, `ambiguous_service`, or
// `remote_service` (a remote service has no start; see rata_remote_find).
const rata_service *rata_service_find(const rata_install *i, const char *name, rata_error *err);

// The service's name.
const char *rata_service_name(const rata_service *s);

// The service's description, or NULL if it has none.
const char *rata_service_description(const rata_service *s);

// How many arguments the service's start command has (the program
// first), split and with `${RATA}` expanded.
size_t rata_service_start_argc(const rata_service *s);

// Argument number `index` of the service's start command; NULL if there
// is none.
const char *rata_service_start_arg(const rata_service *s, size_t index);

// The port the service serves RMP on, or 0 if it has none.
uint16_t rata_service_port(const rata_service *s);

// Whether a start or restart without names skips the service (1) or not
// (0): its `explicit_start`.
int rata_service_explicit_start(const rata_service *s);

// Whether a stop or restart without names skips the service (1) or not
// (0): its `explicit_stop`.
int rata_service_explicit_stop(const rata_service *s);

// How many remote services the configuration has.
size_t rata_remote_count(const rata_install *i);

// Remote service number `index`; NULL if there is none.
const rata_remote *rata_remote_at(const rata_install *i, size_t index);

// The remote service named `name` (exactly, or the only one matching
// ignoring ASCII case); NULL if there is none.
const rata_remote *rata_remote_find(const rata_install *i, const char *name);

// The remote service's name.
const char *rata_remote_name(const rata_remote *r);

// The remote service's description, or NULL if it has none.
const char *rata_remote_description(const rata_remote *r);

// The host the remote service is reached at.
const char *rata_remote_host(const rata_remote *r);

// The port the remote service is reached at.
uint16_t rata_remote_port(const rata_remote *r);

// The status of the services named in `names` (`n_names` of them,
// matched as rata_service_find matches them), or of every service if
// `n_names` is 0, in the configuration's order. This looks at the running
// processes only (it asks no service anything); rata_status_document
// gives all of `rata status --json`. NULL on failure (such as
// `unknown_service`); release the result with rata_status_free.
rata_status *rata_status_get(const rata_install *i,
                             const char *const *names,
                             size_t n_names,
                             rata_error *err);

// How many services the status has.
size_t rata_status_count(const rata_status *st);

// The name of service number `index`; NULL if there is none.
const char *rata_status_name(const rata_status *st, size_t index);

// Whether service number `index` is running.
rata_state rata_status_state(const rata_status *st, size_t index);

// How many processes match service number `index`.
size_t rata_status_process_count(const rata_status *st, size_t index);

// The PID of process number `process` of service number `index`; 0 if
// there is none.
uint32_t rata_status_pid(const rata_status *st, size_t index, size_t process);

// How long service number `index`'s first process has been running, in
// seconds; -1 if it isn't running (or its start time is unknown).
int64_t rata_status_uptime(const rata_status *st, size_t index);

// The newest log file of service number `index`, or NULL if it has none.
const char *rata_status_log(const rata_status *st, size_t index);

// Release a status.
void rata_status_free(rata_status *st);

// The document `rata status --json` prints, as JSON text, for the
// services named in `names` (all if `n_names` is 0): each service's
// state, processes, and log, and, for a running service with a port,
// what it answered on RMP's `status` topic (waiting at most 3 seconds).
// NULL on failure; release the result with rata_string_free.
char *rata_status_document(const rata_install *i,
                           const char *const *names,
                           size_t n_names,
                           rata_error *err);

// Start the services named in `names` (`n_names` of them), or, if
// `n_names` is 0, every service except those that set explicit_start
// (unless `all` is nonzero), in the configuration's order, as `rata
// start` does. It holds the install's lock (`work/run/rata.lock`) while
// it works, waiting for it as rata's commands do (`lock_busy` if another
// command holds it too long). NULL on failure (nothing was done);
// otherwise a report, even if a service failed to start: check
// rata_report_ok. Release it with rata_report_free.
rata_report *rata_start(const rata_install *i,
                        const char *const *names,
                        size_t n_names,
                        int all,
                        rata_error *err);

// Stop the services named in `names`, or, if `n_names` is 0, every
// service except those that set explicit_stop (unless `all` is nonzero),
// in reverse order, as `rata stop` does: gracefully, then by force after
// `timeout_secs` seconds (each service's stop_timeout if it is negative).
// The lock and the result are as for rata_start.
rata_report *rata_stop(const rata_install *i,
                       const char *const *names,
                       size_t n_names,
                       int all,
                       int64_t timeout_secs,
                       rata_error *err);

// Stop the services, then start the ones that stopped, as `rata restart`
// does; without names, services that set explicit_start or explicit_stop
// are left out unless `all` is nonzero. `timeout_secs`, the lock, and the
// result are as for rata_stop.
rata_report *rata_restart(const rata_install *i,
                          const char *const *names,
                          size_t n_names,
                          int all,
                          int64_t timeout_secs,
                          rata_error *err);

// How many entries the report has.
size_t rata_report_count(const rata_report *r);

// Whether every entry went as asked (1) or not (0): no service failed to
// start or stop. Skipped services and ones already running (or not
// running, for a stop) count as fine.
int rata_report_ok(const rata_report *r);

// The service of entry number `index`; NULL if there is none.
const char *rata_report_name(const rata_report *r, size_t index);

// The action of entry number `index`: "start", "stop", or (for a skipped
// service) "restart"; NULL if there is none.
const char *rata_report_action(const rata_report *r, size_t index);

// What happened in entry number `index` (RATA_OUTCOME_STOP_FAILED if
// there is no such entry).
rata_outcome rata_report_outcome(const rata_report *r, size_t index);

// What happened in entry number `index`, in one line for people, as
// rata's commands say it; NULL if there is no such entry.
const char *rata_report_message(const rata_report *r, size_t index);

// The first PID of entry number `index` (the started process first, for
// a start), or 0 if it has none.
uint32_t rata_report_pid(const rata_report *r, size_t index);

// The new log file of entry number `index` (a start), or NULL.
const char *rata_report_log(const rata_report *r, size_t index);

// Release a report.
void rata_report_free(rata_report *r);

// The document `rata mon --json` prints (and RATA_MONITOR serves on its
// RMP `status` topic), as JSON text: the system's level and summary, the
// checks, the newest sample, the services, and the jobs. With names
// (`n_names` of them), only those services, as `rata mon NAME...`. It
// reads `monitor.toml` and the monitor's files each time. NULL on
// failure; release the result with rata_string_free.
char *rata_mon_document(const rata_install *i,
                        const char *const *names,
                        size_t n_names,
                        rata_error *err);

// The system level `rata mon` shows, into `level`: the worst of the
// monitor's checks, or RATA_LEVEL_ERROR when its data is missing or out
// of date. Returns 0, or -1 on failure.
int rata_mon_level(const rata_install *i, rata_level *level, rata_error *err);

// The document `rata job --json` prints (and RATA_CRON serves on its RMP
// `status` topic), as JSON text: the jobs' level and summary, and each
// job with its schedule, next run, state, and checks. With names
// (`n_names` of them, matched as rata_job_start matches a name), only
// those jobs. It reads `cron.toml` each time. NULL on failure (such as
// `unknown_job`); release the result with rata_string_free.
char *rata_job_document(const rata_install *i,
                        const char *const *names,
                        size_t n_names,
                        rata_error *err);

// Start a run of the job `name` (an exact match, or the only job whose
// name matches ignoring ASCII case), as `rata job start` does: through a
// runner, the `rata-cron` program, which must be next to this program or
// on `PATH`. With `wait` nonzero, wait until the run ends and put its
// exit code (128 + n for a signal) in `exit_code`, if not NULL. Returns
// 0, or -1 on failure: `unknown_job`, `ambiguous_job`, `job_running` (a
// run is already going), `job_failed` (it could not be started), or
// `job_lost` (with `wait`: it ended without recording its exit code).
int rata_job_start(const rata_install *i,
                   const char *name,
                   int wait,
                   int64_t *exit_code,
                   rata_error *err);

// Stop the job `name`'s run, if one is going, as `rata job stop` does,
// and wait until its end is recorded. Returns 1 if it stopped a run, 0
// if none was going, or -1 on failure (`unknown_job`, `ambiguous_job`,
// or `job_stop_failed`).
int rata_job_stop(const rata_install *i, const char *name, rata_error *err);

// The node's state document, as JSON text: `node`, `state` (such as
// "PRIMARY"), `role` (null when STOPPED or FAILED), `phase`, `epoch`,
// `seq`, `since`, `reason`, `peers`, and more. From the node's monitor
// in a cluster (`monitor_down` if it can't be reached); the standalone
// node's otherwise. NULL on failure; release the result with
// rata_string_free.
char *rata_node_state(const rata_install *i, rata_error *err);

// The document `rata node --json` prints, as JSON text: `node`, this
// node's state document, and `nodes`, a row per node (none without a
// cluster) with `node`, `host`, `port`, `state`, `default_role`,
// `this_node`, `reachable`, and `last_answer`. NULL on failure; release
// the result with rata_string_free.
char *rata_node_document(const rata_install *i, rata_error *err);

// Wait for the node's state document to change past `after` (a
// document's `seq`; 0 answers at once), up to `timeout_ms` milliseconds;
// then the document, changed or not, as JSON text, with two more fields:
// `ack`, true when `service` (which may be NULL) has `state = "ack"` and
// must acknowledge this state with rata_node_ack, and `deadline_ms`, how
// long the monitor waits for that. NULL on failure; release the result
// with rata_string_free.
char *rata_node_wait(const rata_install *i,
                     uint64_t after,
                     const char *service,
                     uint64_t timeout_ms,
                     rata_error *err);

// Acknowledge the state `seq` for `service` (one with `state = "ack"`):
// the service is ready in it. `warnings` (`n_warnings` of them, a code
// and a message each), on a secondary, say why it shouldn't take over
// now (such as replication lag): a `rata failover` without `--force`
// then stops with them. Returns 0, or -1 on failure (`not_in_cluster`,
// `stale_seq`, `monitor_down`, ...).
int rata_node_ack(const rata_install *i,
                  const char *service,
                  uint64_t seq,
                  const rata_warning *warnings,
                  size_t n_warnings,
                  rata_error *err);

// Report that `service` failed in a way only a failover fixes. The
// monitor's answer, as JSON text: its `action` says what it did:
// "failover" (the primary hands over to the secondary), "alert" (a
// primary with no secondary to hand over to stays PRIMARY and alerts),
// "failed" (any other node goes to FAILED), or "none" (the node is
// already stopped or failed). NULL on failure (such as
// `not_in_cluster`); release the result with rata_string_free.
char *rata_node_report_failure(const rata_install *i,
                               const char *service,
                               const char *reason,
                               rata_error *err);

// Start the node, as `rata start` without names does in a cluster: in
// `role` ("primary", "secondary", or "tertiary", as `--primary` and the
// like; NULL for the node's own choice), with `force` nonzero as
// `--force`. It starts RATA_MONITOR first if it isn't running. The
// node's state document once it has started, as JSON text. NULL on
// failure: the monitor's code (such as `role_taken` or
// `peer_unreachable`), `monitor_down`, or `not_in_cluster`; `warning`,
// if not NULL, is set to 1 when the monitor only warned (nothing
// changed; `force` would go ahead), else 0. Release the result with
// rata_string_free.
char *rata_node_start(const rata_install *i,
                      const char *role,
                      int force,
                      int *warning,
                      rata_error *err);

// Stop the node, as `rata stop` without names does in a cluster; with
// `failover` nonzero, as `rata stop --failover`. The monitor's answer,
// as JSON text. NULL on failure, as for rata_node_start (`warning` too).
// Release the result with rata_string_free.
char *rata_node_stop(const rata_install *i, int failover, int *warning, rata_error *err);

// Fail over, as `rata failover [--force] [--reason TEXT]` does: with
// `force` nonzero, past the monitor's warnings; `reason` may be NULL.
// The monitor's answer, as JSON text (`primary` names the new primary).
// NULL on failure, as for rata_node_start: a warning (such as a
// secondary that isn't ready) sets `warning` to 1. Release the result
// with rata_string_free.
char *rata_node_failover(const rata_install *i,
                         int force,
                         const char *reason,
                         int *warning,
                         rata_error *err);

// Make this TERTIARY the SECONDARY, as `rata promote [--force]` does.
// The monitor's answer, as JSON text. NULL on failure, as for
// rata_node_start (such as `not_tertiary`). Release the result with
// rata_string_free.
char *rata_node_promote(const rata_install *i, int force, int *warning, rata_error *err);

// Where `service` runs on the node `node` (by name, as in
// `cluster.toml`), from `work/cfg/cluster.json`: its host into `host`
// (if not NULL; release it with rata_string_free) and its port into
// `port` (if not NULL). Returns 1 if found, 0 if the node or the service
// (with a port) isn't there or the install isn't in a cluster, or -1 on
// failure.
int rata_node_service_on(const rata_install *i,
                         const char *node,
                         const char *service,
                         char **host,
                         uint16_t *port,
                         rata_error *err);

// A new environment, with the built-in functions (and the system
// functions `env`, `os`, `arch`, `hostname`, and `cpus`) and the default
// limits. Release it with rata_rex_free.
rata_rex *rata_rex_new(void);

// Release an environment.
void rata_rex_free(rata_rex *r);

// Turn file access on, with relative paths starting from `root` (an
// absolute folder, such as a rata install's root, as `rata install`
// uses), or off if `root` is NULL. Returns 0, or -1 if `root` isn't
// absolute UTF-8.
int rata_rex_set_file_root(rata_rex *r, const char *root, rata_error *err);

// Keep the system functions (`on` nonzero, the default) or remove them,
// for expressions that must give the same value on every machine.
void rata_rex_set_system_functions(rata_rex *r, int on);

// Set limit `which` (a rata_rex_limit) to `value`. Returns 0, or -1 if
// `which` isn't a limit or `value` is too large for it.
int rata_rex_set_limit(rata_rex *r, int which, uint64_t value);

// Give `name` the value `value_json` (JSON text), as a program using REX
// sets a name: expressions can read it. A dotted name isn't allowed.
// Returns 0, or -1 on failure (`rex.value.json` if it isn't JSON).
int rata_rex_set(rata_rex *r, const char *name, const char *value_json, rata_error *err);

// Evaluate the program `text` and keep the names it defines at its top
// level (its `const`s), for later programs. `source_name` is what errors
// show as the file ("defs" if NULL). Returns 0, or -1 on failure (a REX
// error, with where it is).
int rata_rex_define(rata_rex *r, const char *text, const char *source_name, rata_error *err);

// Evaluate the program `text` (keeping nothing) and return its value as
// compact JSON text. `source_name` is what errors show as the file
// ("expr" if NULL). NULL on failure: a REX error, with its code (such as
// `rex.type.operand`), message, and where it is; a function value, which
// JSON can't hold, is `rex.value.json`. Release the result with
// rata_string_free.
char *rata_rex_eval(const rata_rex *r, const char *text, const char *source_name, rata_error *err);

// Render the TOML template `text`, with its `{{ }}` substitutions and
// `{% %}` blocks, and return the TOML. `source_name` is what errors show
// as the file ("template" if NULL); a template's `include` paths start
// from the file root. NULL on failure (a REX error); release the result
// with rata_string_free.
char *rata_rex_render(const rata_rex *r,
                      const char *text,
                      const char *source_name,
                      rata_error *err);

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

// In a cluster: which node's copy of the service to connect to, sent to
// the server: "primary" (the copy on the PRIMARY node: a server that
// says its node isn't PRIMARY is refused), "local" (the copy here,
// whatever its node's state), "any", or NULL to say nothing. Options
// for a service by name set it from the install. Returns 0, or -1 if
// `want` isn't one of those.
int rmp_client_options_want(rmp_client_options *o, const char *want, rmp_error *err);

// Follow the primary: when the connection ends, or a request gets
// `not_primary`, the client connects again at its next request, to
// whichever place serves as the primary, waiting up to `ms`
// milliseconds (then `no_primary`). Requests in flight when it ended
// fail, and are never sent again. 0: no reconnecting (the default for
// options made by hand).
void rmp_client_options_reconnect_timeout(rmp_client_options *o, uint32_t ms);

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

// The node of the server the client is connected to, into `out`: 1 if
// the server said (it is in a cluster), 0 if not, or -1 if `c` or `out`
// is NULL. After a reconnect (see rmp_client_options_reconnect_timeout)
// it is the new server's.
int rmp_client_node(rmp_client *c, rmp_node_info *out);

// Close the connection and release the client.
void rmp_client_close(rmp_client *c);

// Options for a server named `service`: listening on 127.0.0.1:7767, no
// TLS, no secrets, until set. NULL if `service` is NULL.
rmp_server_options *rmp_server_options_new(const char *service);

// Options for `service` from the rata install `$RATA` (its port, listen
// addresses, TLS, secrets, and other settings). In a cluster, the server
// follows its node's state: it reports it to clients, refuses those
// that want the primary while its node isn't PRIMARY, and answers
// `not_primary` on topics marked with rmp_server_primary_only. NULL on
// failure.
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
// "prices 1.0" (by default, "rata-dev X.Y.Z (c)", with this library's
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

// In a cluster, answer `topic` (added already) only while the server's
// node is PRIMARY: on any other node it gets `not_primary`, and its
// handler isn't called; a client that follows the primary then
// reconnects. Outside a cluster (a server whose options didn't come from
// rmp_server_options_for_service in a cluster install), this changes
// nothing. Call it before rmp_server_start. Returns 0, or -1 on failure
// (invalid_argument: no such topic, or the server was started).
int rmp_server_primary_only(rmp_server *s, const char *topic, rmp_error *err);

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

#endif  /* RATA_H */
