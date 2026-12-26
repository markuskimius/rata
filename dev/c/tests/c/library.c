/* The rata_* interface from C, against the scratch install in $RATA that
 * tests/examples.rs sets up: services WEB, IDLE (explicit_start), and
 * RATA_MONITOR, a remote service FAR, and jobs OK, FAIL, and SLOW.
 * Exits 0 if every check passes. */
#include "rata.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures = 0;

#define CHECK(cond)                                                              \
    do {                                                                         \
        if (!(cond)) {                                                           \
            fprintf(stderr, "%s:%d: failed: %s\n", __FILE__, __LINE__, #cond);   \
            failures++;                                                          \
        }                                                                        \
    } while (0)

#define CHECK_CODE(err, want) CHECK(strcmp((err).code, want) == 0)

static void install(void) {
    rata_error err;
    CHECK(rata_install_open("relative/path", &err) == NULL);
    CHECK_CODE(err, "rata_invalid");

    rata_install *inst = rata_install_open(NULL, &err);
    CHECK(inst != NULL);
    if (!inst) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        exit(1);
    }
    const char *root = getenv("RATA");
    CHECK(strcmp(rata_install_root(inst), root) == 0);
    char want[4096];
    snprintf(want, sizeof want, "%s/work/cfg/cron.toml", root);
    CHECK(strcmp(rata_install_path(inst, RATA_PATH_CRON_TOML), want) == 0);
    CHECK(rata_install_path(inst, 99) == NULL);

    CHECK(rata_service_count(inst) == 3);
    const rata_service *web = rata_service_find(inst, "web", &err);
    CHECK(web != NULL && strcmp(rata_service_name(web), "WEB") == 0);
    CHECK(web && strcmp(rata_service_description(web), "Web server") == 0);
    CHECK(web && rata_service_start_argc(web) >= 3);
    CHECK(rata_service_find(inst, "NOPE", &err) == NULL);
    CHECK_CODE(err, "unknown_service");
    const rata_service *idle = rata_service_find(inst, "IDLE", &err);
    CHECK(idle && rata_service_explicit_start(idle) == 1 && rata_service_explicit_stop(idle) == 0);
    CHECK(rata_remote_count(inst) == 1);
    const rata_remote *far = rata_remote_find(inst, "far");
    CHECK(far && strcmp(rata_remote_host(far), "far.example.com") == 0 && rata_remote_port(far) == 7767);

    /* IDLE: start it by name, see it running, stop it. */
    const char *names[] = {"idle"};
    rata_report *r = rata_start(inst, names, 1, 0, &err);
    CHECK(r && rata_report_count(r) == 1 && rata_report_outcome(r, 0) == RATA_OUTCOME_STARTED);
    CHECK(r && rata_report_ok(r) == 1 && rata_report_pid(r, 0) > 0);
    CHECK(r && strcmp(rata_report_action(r, 0), "start") == 0);
    rata_report_free(r);
    rata_status *st = rata_status_get(inst, names, 1, &err);
    CHECK(st && rata_status_count(st) == 1 && rata_status_state(st, 0) == RATA_STATE_RUNNING);
    CHECK(st && rata_status_uptime(st, 0) >= 0 && rata_status_log(st, 0) != NULL);
    rata_status_free(st);
    char *doc = rata_status_document(inst, names, 1, &err);
    CHECK(doc && strstr(doc, "\"version\":1") && strstr(doc, "\"state\":\"running\""));
    rata_string_free(doc);
    r = rata_stop(inst, names, 1, 0, 5, &err);
    CHECK(r && rata_report_outcome(r, 0) == RATA_OUTCOME_STOPPED);
    rata_report_free(r);
    r = rata_stop(inst, names, 1, 0, -1, &err);
    CHECK(r && rata_report_outcome(r, 0) == RATA_OUTCOME_NOT_RUNNING && rata_report_ok(r));
    rata_report_free(r);
    const char *bad[] = {"x"};
    CHECK(rata_start(inst, bad, 1, 0, &err) == NULL);
    CHECK_CODE(err, "unknown_service");

    /* The monitor's and the scheduler's documents. */
    rata_level level = RATA_LEVEL_WARN;
    CHECK(rata_mon_level(inst, &level, &err) == 0);
    doc = rata_mon_document(inst, NULL, 0, &err);
    CHECK(doc && strstr(doc, "\"version\":1"));
    if (doc && level == RATA_LEVEL_OK) CHECK(strstr(doc, "\"level\":\"ok\""));
    rata_string_free(doc);
    doc = rata_job_document(inst, NULL, 0, &err);
    CHECK(doc && strstr(doc, "\"name\":\"SLOW\""));
    rata_string_free(doc);

    /* SLOW: started without waiting, refused again, stopped. */
    CHECK(rata_job_start(inst, "slow", 0, NULL, &err) == 0);
    CHECK(rata_job_start(inst, "SLOW", 0, NULL, &err) == -1);
    CHECK_CODE(err, "job_running");
    CHECK(rata_job_stop(inst, "SLOW", &err) == 1);
    CHECK(rata_job_stop(inst, "SLOW", &err) == 0);
    int64_t code = -1;
    CHECK(rata_job_start(inst, "OK", 1, &code, &err) == 0 && code == 0);
    CHECK(rata_job_start(inst, "NOPE", 1, &code, &err) == -1);
    CHECK_CODE(err, "unknown_job");

    rata_install_free(inst);
}

static void rex(void) {
    rata_error err;
    rata_rex *r = rata_rex_new();
    CHECK(rata_rex_set(r, "xs", "[1, 2, 3]", &err) == 0);
    char *v = rata_rex_eval(r, "map(xs, fn(x) { x * 10 })", NULL, &err);
    CHECK(v && strcmp(v, "[10,20,30]") == 0);
    rata_string_free(v);
    CHECK(rata_rex_eval(r, "xs +\n  nope", "calc", &err) == NULL);
    CHECK_CODE(err, "rex.name.unknown");
    CHECK(strcmp(err.source, "calc") == 0 && err.line == 2 && err.column == 3);
    CHECK(rata_rex_set_limit(r, RATA_REX_LIMIT_STRING_BYTES, 4) == 0);
    CHECK(rata_rex_eval(r, "\"abc\" + \"de\"", NULL, &err) == NULL);
    CHECK(strncmp(err.code, "rex.limit.", 10) == 0);
    v = rata_rex_render(r, "a = {{ len(xs) }}\n", NULL, &err);
    CHECK(v && strcmp(v, "a = 3\n") == 0);
    rata_string_free(v);
    rata_rex_free(r);
}

static void datetimes(void) {
    char buf[RATA_DATETIME_LEN + 1];
    CHECK(rata_datetime_now(buf, sizeof buf) == 0 && strlen(buf) == RATA_DATETIME_LEN);
    CHECK(rata_datetime_format(1798000000, 500, buf, sizeof buf) == 0);
    int64_t secs = 0;
    uint32_t nanos = 0;
    int32_t offset = 1;
    int dst = -1;
    rata_error err;
    CHECK(rata_datetime_parse(buf, &secs, &nanos, &offset, &dst, &err) == 0);
    CHECK(secs == 1798000000 && nanos == 500 && offset % 60 == 0 && (dst == 0 || dst == 1));
    CHECK(rata_datetime_parse("2026-13-01", &secs, NULL, NULL, NULL, &err) == -1);
    CHECK_CODE(err, "invalid_datetime");
    CHECK(rata_datetime_now(buf, 10) == -1);
}

int main(void) {
    CHECK(rata_abi_version() == RATA_ABI_VERSION);
    CHECK(strcmp(rata_level_name(RATA_LEVEL_WARN), "warn") == 0 && rata_level_name(5) == NULL);
    install();
    rex();
    datetimes();
    if (failures) fprintf(stderr, "%d failed checks\n", failures);
    return failures ? 1 : 0;
}
