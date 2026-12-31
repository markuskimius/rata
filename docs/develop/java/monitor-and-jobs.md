# 70. The monitor and jobs

<!-- nav -->
[← 69. The install and its services](install-and-services.md) · [Contents](../../README.md) · [71. The node in a cluster →](cluster.md)
<!-- /nav -->

A Java program can read an install's health as [`rata
mon`](../../monitoring/rata-mon.md) shows it, and its [scheduled
jobs](../../jobs/README.md) as `rata job` does, and run or stop a job.
This chapter builds `Jobs`, which does each.

The program is
[dev/examples/java/Jobs.java](../../../dev/examples/java/Jobs.java). It
opens the install in `$RATA` as [the previous
chapter](install-and-services.md#opening-an-install) does:

```sh
java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.1.jar Jobs.java
java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.1.jar Jobs.java run BACKUP
```

<!-- example: dev/examples/java/Jobs.java#imports -->
```java
import io.github.markuskimius.rata.Install;
import io.github.markuskimius.rata.RataException;
import io.github.markuskimius.rata.RataTime;
import java.time.Duration;
import java.time.Instant;
import java.util.Map;
```

## The system's health

The monitor, RATA_MONITOR, records a sample of the install every few
seconds and judges it with its [health
checks](../../monitoring/health-checks.md). `inst.monLevel()` gives the
result, the system's level, and `inst.monDocument()` the whole of what
`rata mon --json` prints:

<!-- example: dev/examples/java/Jobs.java#monitor -->
```java
/** The system's level, and the summary from the monitor's document. */
static void monitor(Install inst) {
    String level = inst.monLevel();
    Map<String, Object> doc = inst.monDocument(); // what `rata mon --json` prints
    System.out.println("system: " + level + "  " + doc.get("summary"));

    // The newest sample's time, a rata datetime (absent if there is none).
    if (doc.get("time") instanceof String time) {
        RataTime sampled = RataTime.parse(time);
        long ago = Duration.between(sampled.instant(), Instant.now()).toSeconds();
        System.out.println("sampled: " + time + " (" + ago + "s ago)");
    }
}
```

- **The level** is `"ok"`, `"warn"`, or `"error"` (`Install.LEVELS` lists
  them, best first): the worst of the checks, or `"error"` when the data
  is missing or out of date (the monitor isn't running, or hasn't sampled
  lately).
- **The document** is a `Map`, described in [`rata mon
  --json`](../../monitoring/rata-mon.md#--json): the level and a one-line
  `summary`, each check, the newest sample's services, host, disks, and
  network, and the jobs. Its values are what the library's JSON reader
  makes (`Map`, `List`, `String`, `Long`, `BigDecimal`, `Boolean`, and
  `Json.NULL`); `inst.monDocumentJson()` is the text. With names, as
  `rata mon NAME...`, it covers only those services. RATA_MONITOR serves
  the same document on RMP's `status` topic, so a program on another
  machine can ask for it ([RMP in Java](rmp.md#status)).

Both read the monitor's files in the install, so the monitor needn't be
reachable over the network, and they work when it is stopped (the level
then says so).

## Timestamps

Every time rata writes is in the [rata datetime
format](../../intro/conventions.md#the-rata-datetime-format), such as
`2026-11-26 14:30:00.000000000 -0500 `: local time with nanoseconds, the
UTC offset, and an `s` when daylight saving time is in effect. The
example reads the sample's `time` with `RataTime.parse`, which returns a
`RataTime`:

- `instant()`, the instant as a `java.time.Instant`, which keeps every
  nanosecond, and `nanosecond()`, the nanoseconds within the second;
- `offset()`, the UTC offset it was written with (a `ZoneOffset`), and
  `dst()`, whether daylight saving time was in effect;
- `toOffsetDateTime()`, the local time it shows, with its offset.

`RataTime.now()` and `RataTime.of(instant)` make one for a program that
writes timestamps the way rata does (`toString()` is the text), and
`RataTime.format(instant)` gives the text directly; each writes the
instant in this system's time zone. `RataTime.parse` throws
`invalid_datetime` for text that isn't one.

## Jobs

`inst.jobDocument()` returns what [`rata job
--json`](../../jobs/rata-job.md) prints: the jobs' level and summary, and
each job with its schedule, next run, last run, and checks. RATA_CRON
serves the same on its `status` topic.

<!-- example: dev/examples/java/Jobs.java#jobs -->
```java
/** The jobs' level and summary, from `rata job --json`'s document. */
static void jobs(Install inst) {
    Map<String, Object> doc = inst.jobDocument();
    System.out.println("jobs: " + doc.get("level") + "  " + doc.get("summary"));
}
```

It reads `cron.toml` and each job's state file each time, so it is
always current. With names, it covers only those jobs; a name matches as
rata's commands match it (exactly, or the only job matching ignoring
case), else the call throws `unknown_job` or `ambiguous_job`.

## Running a job

`inst.jobStart` starts a run of a job, as [`rata job
start`](../../jobs/rata-job.md#rata-job-start) does, and can wait for it
to end:

<!-- example: dev/examples/java/Jobs.java#run -->
```java
/** Run a job, as `rata job start --wait` does, and exit with its exit code. */
static int run(Install inst, String name) {
    long exitCode;
    try {
        exitCode = inst.jobStart(name, true).getAsLong(); // wait: its exit code
    } catch (RataException e) {
        System.err.println(e.getMessage());
        return 1;
    }
    System.out.println(name + " exited " + exitCode);
    return (int) (exitCode & 0xff);
}
```

A run goes through a runner, as every run does ([How jobs
run](../../jobs/how-jobs-run.md)): the runner logs the job's output,
records its end in the job's state file and the run file, and the
monitor's job checks see it. The runner is the `rata-cron` program,
which the library looks for next to the `java` program, then on `PATH`;
installing rata puts it next to `rata`, so `PATH` usually has it.

- **Without waiting** (`jobStart(name)`, or `jobStart(name, false)`, which
  returns an empty `OptionalLong`), it returns once the run has started.
- **Waiting** (`jobStart(name, true)`), it returns when the run ends,
  with its exit code (128 + n for a signal), whatever it is: a job that
  fails is still a run that happened. It throws `job_lost` only if the run
  ended without recording one. The wait is on the calling thread; any
  number of threads may wait for runs at once.
- **It throws** `job_running` when a run of the job is already going, and
  `job_failed` when the runner couldn't start it.

## Stopping a job

`inst.jobStop` stops a job's run, as [`rata job
stop`](../../jobs/rata-job.md#rata-job-stop) does, and waits until its
end is recorded. It returns true if it stopped a run, false if none was
going:

<!-- example: dev/examples/java/Jobs.java#stop -->
```java
/** Stop a job's run, if one is going. */
static int stop(Install inst, String name) {
    boolean stopped;
    try {
        stopped = inst.jobStop(name);
    } catch (RataException e) {
        System.err.println(e.getMessage());
        return 1;
    }
    System.out.println(name + ": " + (stopped ? "stopped" : "not running"));
    return 0;
}
```

## The program

With RATA_MONITOR running and two jobs, BACKUP and REPORT (which exits
with 2):

```text
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.1.jar Jobs.java
system: ok  2 checks ok
sampled: 2026-11-26 14:30:00.031275000 -0500  (4s ago)
jobs: ok  2 jobs, none running
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.1.jar Jobs.java run backup
backup exited 0
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.1.jar Jobs.java run REPORT
REPORT exited 2
$ echo $?
2
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.1.jar Jobs.java
system: error  job REPORT failed (exit 2)
sampled: 2026-11-26 14:30:10.030112000 -0500  (2s ago)
jobs: error  job REPORT failed (exit 2)
$ java --enable-native-access=ALL-UNNAMED -cp rata-dev-0.13.1.jar Jobs.java stop BACKUP
BACKUP: not running
```

## API summary

| | |
|---|---|
| `inst.monLevel()` | The system's level, as `rata mon` shows it: `"ok"`, `"warn"`, or `"error"` |
| `inst.monDocument(names…)`, `inst.monDocumentJson(names…)` | What `rata mon --json` prints |
| `inst.jobDocument(names…)`, `inst.jobDocumentJson(names…)` | What `rata job --json` prints |
| `inst.jobStart(name)`, `inst.jobStart(name, wait)` | Run a job; with `wait`, its exit code when it ends (an `OptionalLong`) |
| `inst.jobStop(name)` | Stop its run: true, or false if none was going |
| `RataTime.now()`, `RataTime.of(instant)`, `RataTime.format(instant)` | Write a rata datetime |
| `RataTime.parse(text)` | Read one: a `RataTime` (`instant`, `nanosecond`, `offset`, `dst`, `toOffsetDateTime`) |
| `Install.LEVELS` | The level names, best first |

<!-- nav -->
[← 69. The install and its services](install-and-services.md) · [Contents](../../README.md) · [71. The node in a cluster →](cluster.md)
<!-- /nav -->
