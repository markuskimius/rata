# 52. The monitor and jobs

<!-- nav -->
[← 51. The install and its services](install-and-services.md) · [Contents](../../README.md) · [53. The node in a cluster →](cluster.md)
<!-- /nav -->

A C++ program can read an install's health as [`rata
mon`](../../monitoring/rata-mon.md) shows it, and its [scheduled
jobs](../../jobs/README.md) as `rata job` does, and run or stop a job.
This chapter builds `jobs`, which does each, with `rata::Install`.
[The C chapter](../c/monitor-and-jobs.md) has more on what each call
does.

The program is [dev/examples/cpp/jobs.cpp](../../../dev/examples/cpp/jobs.cpp).
It reads JSON with `json_lite.hpp`, from the same folder, which is enough
for the example; a real program would use a JSON library. Build it as
[Getting started](getting-started.md#building) shows:

```sh
c++ -std=c++17 jobs.cpp $(pkg-config --cflags --libs rata_static) -o jobs
```

## The system's health

`mon_level()` is the system's level, as `rata mon` shows it, and
`mon_document()` the whole of what `rata mon --json` prints:

<!-- example: dev/examples/cpp/jobs.cpp#monitor -->
```cpp
// The system's level, and the summary from the monitor's document.
void monitor(const rata::Install& install) {
    rata::Level level = install.mon_level();
    std::string doc = install.mon_document();  // `rata mon --json`
    std::cout << "system: " << rata::name(level) << "  " << json::string(json::field(doc, "summary")).value_or("")
              << "\n";

    // The newest sample's time, a rata datetime (null if there is none).
    if (auto when = json::string(json::field(doc, "time"))) {
        rata::datetime::Parsed t = rata::datetime::parse(*when);
        std::cout << "sampled: " << *when << " (" << std::time(nullptr) - t.unix_secs << "s ago)\n";
    }
}
```

- **The level** is `rata::Level::Ok`, `Warn`, or `Error`: the worst of
  the monitor's [health checks](../../monitoring/health-checks.md), or
  an error when its data is missing or out of date. `rata::name(level)`
  is its name.
- **The document** is JSON text, described in [`rata mon
  --json`](../../monitoring/rata-mon.md#--json). With names, as `rata mon
  NAME...`, it covers only those services. RATA_MONITOR serves the same
  document on RMP's `status` topic ([RMP in C++](rmp.md#status)).

## Timestamps

Times rata writes are in the [rata datetime
format](../../intro/conventions.md#the-rata-datetime-format).
`rata::datetime::parse` reads one into a `Parsed`: `unix_secs`, `nanos`,
`offset_secs`, and `dst`; it throws `invalid_datetime`.
`rata::datetime::now()` and `format(unix_secs, nanos)` write one.

## Jobs

`job_document()` returns what [`rata job --json`](../../jobs/rata-job.md)
prints: the jobs' level and summary, and each job with its schedule,
next run, last run, and checks.

<!-- example: dev/examples/cpp/jobs.cpp#jobs -->
```cpp
// The jobs' level and summary, from `rata job --json`'s document.
void jobs(const rata::Install& install) {
    std::string doc = install.job_document();
    std::cout << "jobs: " << json::string(json::field(doc, "level")).value_or("") << "  "
              << json::string(json::field(doc, "summary")).value_or("") << "\n";
}
```

It reads `cron.toml` and the jobs' state files each time. Names match as
rata's commands match them, else it throws `unknown_job` or
`ambiguous_job`.

## Running a job

`job_start(name, wait)` starts a run, as [`rata job
start`](../../jobs/rata-job.md#rata-job-start) does; with `wait`, it
returns the run's exit code when it ends:

<!-- example: dev/examples/cpp/jobs.cpp#run -->
```cpp
// Run a job, as `rata job start --wait` does, and exit with its exit code.
int run(rata::Install& install, const std::string& name) {
    int64_t exit_code = install.job_start(name, true).value_or(0);
    std::cout << name << " exited " << exit_code << "\n";
    return static_cast<int>(exit_code & 0xff);
}
```

The run goes through a runner, the `rata-cron` program, which the
library looks for next to the program, then on `PATH` ([How jobs
run](../../jobs/how-jobs-run.md)). It throws `job_running` when a run is
already going, `job_failed` when the runner couldn't start it, and
`job_lost` when a waited-for run ended without recording its exit code.

## Stopping a job

`job_stop(name)` stops a job's run, as [`rata job
stop`](../../jobs/rata-job.md#rata-job-stop) does, and waits until its
end is recorded; it returns whether a run was going:

<!-- example: dev/examples/cpp/jobs.cpp#stop -->
```cpp
// Stop a job's run, if one is going.
void stop(rata::Install& install, const std::string& name) {
    std::cout << name << ": " << (install.job_stop(name) ? "stopped" : "not running") << "\n";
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
$ ./jobs stop BACKUP
BACKUP: not running
```

## API summary

| | |
|---|---|
| `install.mon_level()` | The system's level: `rata::Level` |
| `install.mon_document(names = {})` | What `rata mon --json` prints |
| `rata::name(level)` | `"ok"`, `"warn"`, `"error"` |
| `install.job_document(names = {})` | What `rata job --json` prints |
| `install.job_start(name, wait = false)` | Run a job; with `wait`, its exit code |
| `install.job_stop(name)` | Stop its run: whether one was going |
| `rata::datetime::now()`, `format(secs, nanos)`, `parse(text)` | The rata datetime format |

<!-- nav -->
[← 51. The install and its services](install-and-services.md) · [Contents](../../README.md) · [53. The node in a cluster →](cluster.md)
<!-- /nav -->
