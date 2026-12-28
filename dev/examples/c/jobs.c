/*
 * The program of docs/develop/c/monitor-and-jobs.md: show the health of
 * the rata install in $RATA, as the monitor judges it, and its jobs; or
 * run a job and wait for it, or stop one.
 *
 *     ./jobs                 the system's level, and the jobs'
 *     ./jobs run NAME        run a job, wait, and exit with its exit code
 *     ./jobs stop NAME       stop a job's run
 *
 * Exit code: as said, or 1 if something failed.
 */
#include <stdio.h>
#include <string.h>
#include <time.h>

#include "json_lite.h"
#include "rata.h"

// [doc: monitor]
/* The system's level, and the summary from the monitor's document. */
static int monitor(const rata_install *inst) {
    rata_error err;
    rata_level level;
    if (rata_mon_level(inst, &level, &err) != 0) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    char *doc = rata_mon_document(inst, NULL, 0, &err); /* `rata mon --json` */
    if (!doc) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    char summary[512] = "";
    json_string(json_field(doc, "summary"), summary, sizeof summary);
    printf("system: %s  %s\n", rata_level_name(level), summary);

    /* The newest sample's time, a rata datetime (null if there is none). */
    char when[64];
    int64_t secs;
    if (json_string(json_field(doc, "time"), when, sizeof when) == 0 &&
        rata_datetime_parse(when, &secs, NULL, NULL, NULL, &err) == 0) {
        printf("sampled: %s (%llds ago)\n", when, (long long)(time(NULL) - secs));
    }
    rata_string_free(doc);
    return 0;
}
// [/doc]

// [doc: jobs]
/* The jobs' level and summary, from `rata job --json`'s document. */
static int jobs(const rata_install *inst) {
    rata_error err;
    char *doc = rata_job_document(inst, NULL, 0, &err);
    if (!doc) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    char level[16] = "", summary[512] = "";
    json_string(json_field(doc, "level"), level, sizeof level);
    json_string(json_field(doc, "summary"), summary, sizeof summary);
    printf("jobs: %s  %s\n", level, summary);
    rata_string_free(doc);
    return 0;
}
// [/doc]

// [doc: run]
/* Run a job, as `rata job start --wait` does, and exit with its exit code. */
static int run(const rata_install *inst, const char *name) {
    rata_error err;
    int64_t exit_code = 0;
    if (rata_job_start(inst, name, 1, &exit_code, &err) != 0) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    printf("%s exited %lld\n", name, (long long)exit_code);
    return (int)(exit_code & 0xff);
}
// [/doc]

// [doc: stop]
/* Stop a job's run, if one is going. */
static int stop(const rata_install *inst, const char *name) {
    rata_error err;
    int stopped = rata_job_stop(inst, name, &err);
    if (stopped < 0) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    printf("%s: %s\n", name, stopped ? "stopped" : "not running");
    return 0;
}
// [/doc]

int main(int argc, char **argv) {
    rata_error err;
    rata_install *inst = rata_install_open(NULL, &err);
    if (!inst) {
        fprintf(stderr, "%s (%s)\n", err.message, err.code);
        return 1;
    }
    int rc;
    if (argc == 3 && strcmp(argv[1], "run") == 0) {
        rc = run(inst, argv[2]);
    } else if (argc == 3 && strcmp(argv[1], "stop") == 0) {
        rc = stop(inst, argv[2]);
    } else {
        rc = monitor(inst) || jobs(inst);
    }
    rata_install_free(inst);
    return rc;
}
