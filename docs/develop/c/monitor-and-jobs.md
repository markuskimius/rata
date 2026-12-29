# 46. The monitor and jobs

<!-- nav -->
[← 45. The install and its services](install-and-services.md) · [Contents](../../README.md) · [47. The node in a cluster →](cluster.md)
<!-- /nav -->

A C program can read an install's health as [`rata
mon`](../../monitoring/rata-mon.md) shows it, and its [scheduled
jobs](../../jobs/README.md) as `rata job` does, and run or stop a job.
This chapter builds `jobs`, which does each.

The program is [dev/examples/c/jobs.c](../../../dev/examples/c/jobs.c).
It reads JSON with `json_lite.h`, from the same folder, which is enough
for the example; a real program would use a JSON library. Build it as
[Getting started](getting-started.md#building) shows:

```sh
cc jobs.c $(pkg-config --cflags --libs rata_static) -o jobs
```

It opens the install in `$RATA` as [the previous
chapter](install-and-services.md#opening-an-install) does.

## The system's health

The monitor, RATA_MONITOR, records a sample of the install every few
seconds and judges it with its [health
checks](../../monitoring/health-checks.md). `rata_mon_level` gives the
result, the system's level, and `rata_mon_document` the whole of what
`rata mon --json` prints:

<!-- example: dev/examples/c/jobs.c#monitor -->
```c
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
```

- **The level** is `RATA_LEVEL_OK`, `RATA_LEVEL_WARN`, or
  `RATA_LEVEL_ERROR`: the worst of the checks, or an error when the data
  is missing or out of date (the monitor isn't running, or hasn't
  sampled lately). `rata_level_name` gives its name.
- **The document** is JSON text, described in [`rata mon
  --json`](../../monitoring/rata-mon.md#--json): the level and a one-line
  `summary`, each check, the newest sample's services, host, disks, and
  network, and the jobs. With names, as `rata mon NAME...`, it covers
  only those services. RATA_MONITOR serves the same document on RMP's
  `status` topic, so a program on another machine can ask for it ([RMP
  in C](rmp.md#status)).

Both read the monitor's files in the install, so the monitor needn't be
reachable over the network, and they work when it is stopped (the level
then says so).

## Timestamps

Every time rata writes is in the [rata datetime
format](../../intro/conventions.md#the-rata-datetime-format), such as
`2026-11-26 14:30:00.000000000 -0500 `: local time, the UTC offset, and
an `s` when daylight saving time is in effect. The example reads the
sample's `time` with `rata_datetime_parse`, which gives the instant as
seconds (and nanoseconds) since the Unix epoch, the offset in seconds,
and whether it was daylight saving time; any of them may be NULL.
`rata_datetime_now` and `rata_datetime_format` write one, into a buffer
of at least `RATA_DATETIME_LEN + 1` bytes, for a program that writes
timestamps the way rata does.

## Jobs

`rata_job_document` returns what [`rata job
--json`](../../jobs/rata-job.md) prints: the jobs' level and summary, and
each job with its schedule, next run, last run, and checks. RATA_CRON
serves the same on its `status` topic.

<!-- example: dev/examples/c/jobs.c#jobs -->
```c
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
```

It reads `cron.toml` and each job's state file each time, so it is
always current. With names, it covers only those jobs; a name matches as
rata's commands match it (exactly, or the only job matching ignoring
case), else the call fails with `unknown_job` or `ambiguous_job`.

## Running a job

`rata_job_start` starts a run of a job, as [`rata job
start`](../../jobs/rata-job.md#rata-job-start) does, and can wait for it
to end:

<!-- example: dev/examples/c/jobs.c#run -->
```c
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
```

A run goes through a runner, as every run does ([How jobs
run](../../jobs/how-jobs-run.md)): the runner logs the job's output,
records its end in the job's state file and the run file, and the
monitor's job checks see it. The runner is the `rata-cron` program,
which the library looks for next to the program, then on `PATH`;
installing rata puts it next to `rata`, so `PATH` usually has it.

- **Without waiting** (`wait` 0), the call returns once the run has
  started.
- **Waiting**, it returns when the run ends, with its exit code (128 + n
  for a signal), whatever it is: a job that fails is still a run that
  happened. It fails with `job_lost` only if the run ended without
  recording one.
- **It fails** with `job_running` when a run of the job is already
  going, and `job_failed` when the runner couldn't start it.

## Stopping a job

`rata_job_stop` stops a job's run, as [`rata job
stop`](../../jobs/rata-job.md#rata-job-stop) does, and waits until its
end is recorded. It returns 1 if it stopped a run, 0 if none was going:

<!-- example: dev/examples/c/jobs.c#stop -->
```c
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
```

## The program

With RATA_MONITOR running and two jobs, BACKUP and REPORT (which exits
with 2):

```text
$ ./jobs
system: ok  2 checks ok
sampled: 2026-11-26 14:30:00.031275000 -0500  (4s ago)
jobs: ok  2 jobs, none running
$ ./jobs run backup
backup exited 0
$ ./jobs run REPORT
REPORT exited 2
$ echo $?
2
$ ./jobs
system: error  job REPORT failed (exit 2)
sampled: 2026-11-26 14:30:10.030112000 -0500  (2s ago)
jobs: error  job REPORT failed (exit 2)
$ ./jobs stop BACKUP
BACKUP: not running
```

## API summary

| | |
|---|---|
| `rata_mon_level(i, &level, err)` | The system's level, as `rata mon` shows it |
| `rata_mon_document(i, names, n, err)` | What `rata mon --json` prints |
| `rata_level_name(level)` | `"ok"`, `"warn"`, `"error"` |
| `rata_job_document(i, names, n, err)` | What `rata job --json` prints |
| `rata_job_start(i, name, wait, &exit_code, err)` | Run a job; with `wait`, until it ends |
| `rata_job_stop(i, name, err)` | Stop its run: 1, or 0 if none was going |
| `rata_datetime_now(buf, len)`, `rata_datetime_format(secs, nanos, buf, len)` | Write a rata datetime (`RATA_DATETIME_LEN` + 1 bytes) |
| `rata_datetime_parse(text, &secs, &nanos, &offset, &dst, err)` | Read one |
| `rata_string_free(s)` | Release a document |

<!-- nav -->
[← 45. The install and its services](install-and-services.md) · [Contents](../../README.md) · [47. The node in a cluster →](cluster.md)
<!-- /nav -->
