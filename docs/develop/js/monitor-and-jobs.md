# 64. The monitor and jobs

<!-- nav -->
[← 63. The install and its services](install-and-services.md) · [Contents](../../README.md) · [65. The node in a cluster →](cluster.md)
<!-- /nav -->

A Node program can read an install's health as [`rata
mon`](../../monitoring/rata-mon.md) shows it, and its [scheduled
jobs](../../jobs/README.md) as `rata job` does, and run or stop a job.
This chapter builds `jobs.mjs`, which does each.

The program is
[dev/examples/js/jobs.mjs](../../../dev/examples/js/jobs.mjs). It opens
the install in `$RATA` as [the previous
chapter](install-and-services.md#opening-an-install) does:

```sh
node jobs.mjs
node jobs.mjs run BACKUP
```

## The system's health

The monitor, RATA_MONITOR, records a sample of the install every few
seconds and judges it with its [health
checks](../../monitoring/health-checks.md). `inst.monLevel()` gives the
result, the system's level, and `inst.monDocument()` the whole of what
`rata mon --json` prints:

<!-- example: dev/examples/js/jobs.mjs#monitor -->
```js
/** The system's level, and the summary from the monitor's document. */
async function monitor(inst) {
  const level = await inst.monLevel();
  const doc = await inst.monDocument(); // what `rata mon --json` prints
  console.log(`system: ${level}  ${doc.summary}`);

  // The newest sample's time, a rata datetime (absent if there is none).
  if (doc.time) {
    const sampled = datetime.parse(doc.time);
    const ago = (Date.now() - sampled.date.getTime()) / 1000;
    console.log(`sampled: ${doc.time} (${ago.toFixed(0)}s ago)`);
  }
}
```

- **The level** is `'ok'`, `'warn'`, or `'error'` (`LEVELS` lists them,
  best first): the worst of the checks, or `'error'` when the data is
  missing or out of date (the monitor isn't running, or hasn't sampled
  lately).
- **The document** is an object, described in [`rata mon
  --json`](../../monitoring/rata-mon.md#--json): the level and a one-line
  `summary`, each check, the newest sample's services, host, disks, and
  network, and the jobs. With names, as `rata mon NAME...`, it covers
  only those services. RATA_MONITOR serves the same document on RMP's
  `status` topic, so a program on another machine can ask for it ([RMP
  in JavaScript](rmp.md#status)).

Both read the monitor's files in the install, on Node's thread pool, so
the monitor needn't be reachable over the network, and they work when it
is stopped (the level then says so).

## Timestamps

Every time rata writes is in the [rata datetime
format](../../intro/conventions.md#the-rata-datetime-format), such as
`2026-11-26 14:30:00.000000000 -0500 `: local time with nanoseconds, the
UTC offset, and an `s` when daylight saving time is in effect. The
example reads the sample's `time` with `datetime.parse`, which returns a
`RataTime`:

- `unixNs`, the instant in nanoseconds since the Unix epoch, a `BigInt`,
  so no nanosecond is lost;
- `date`, the instant as a `Date`, to the millisecond (a `Date` holds no
  finer time), and `nanosecond`, the nanoseconds within the second;
- `offset`, the UTC offset in seconds east of UTC, and `dst`, whether
  daylight saving time was in effect.

`datetime.now()` and `datetime.format(when)` write one, for a program
that writes timestamps the way rata does. `format` takes a `Date`,
milliseconds since the epoch (a number, as `Date.now()` gives), or
nanoseconds (a `BigInt`); `formatNs` takes nanoseconds. Each writes the
instant in this system's time zone. `datetime.parse` throws
`invalid_datetime` for text that isn't one.

## Jobs

`inst.jobDocument()` resolves with what [`rata job
--json`](../../jobs/rata-job.md) prints: the jobs' level and summary, and
each job with its schedule, next run, last run, and checks. RATA_CRON
serves the same on its `status` topic.

<!-- example: dev/examples/js/jobs.mjs#jobs -->
```js
/** The jobs' level and summary, from `rata job --json`'s document. */
async function jobs(inst) {
  const doc = await inst.jobDocument();
  console.log(`jobs: ${doc.level}  ${doc.summary}`);
}
```

It reads `cron.toml` and each job's state file each time, so it is
always current. With names, it covers only those jobs; a name matches as
rata's commands match it (exactly, or the only job matching ignoring
case), else the call rejects with `unknown_job` or `ambiguous_job`.

## Running a job

`inst.jobStart` starts a run of a job, as [`rata job
start`](../../jobs/rata-job.md#rata-job-start) does, and can wait for it
to end:

<!-- example: dev/examples/js/jobs.mjs#run -->
```js
/** Run a job, as `rata job start --wait` does, and exit with its exit code. */
async function run(inst, name) {
  let exitCode;
  try {
    exitCode = await inst.jobStart(name, { wait: true });
  } catch (e) {
    if (!(e instanceof RataError)) throw e;
    console.error(e.message);
    return 1;
  }
  console.log(`${name} exited ${exitCode}`);
  return exitCode & 0xff;
}
```

A run goes through a runner, as every run does ([How jobs
run](../../jobs/how-jobs-run.md)): the runner logs the job's output,
records its end in the job's state file and the run file, and the
monitor's job checks see it. The runner is the `rata-cron` program,
which the library looks for next to the `node` program, then on `PATH`;
installing rata puts it next to `rata`, so `PATH` usually has it.

- **Without waiting** (`{ wait: false }`, the default), the Promise
  resolves with null once the run has started.
- **Waiting**, it resolves when the run ends, with its exit code (128 + n
  for a signal), whatever it is: a job that fails is still a run that
  happened. It rejects with `job_lost` only if the run ended without
  recording one. The wait is on Node's thread pool, so the event loop
  goes on meanwhile; any number of runs may be awaited at once.
- **It rejects** with `job_running` when a run of the job is already
  going, and `job_failed` when the runner couldn't start it.

## Stopping a job

`inst.jobStop` stops a job's run, as [`rata job
stop`](../../jobs/rata-job.md#rata-job-stop) does, and waits until its
end is recorded. It resolves with true if it stopped a run, false if none
was going:

<!-- example: dev/examples/js/jobs.mjs#stop -->
```js
/** Stop a job's run, if one is going. */
async function stop(inst, name) {
  let stopped;
  try {
    stopped = await inst.jobStop(name);
  } catch (e) {
    if (!(e instanceof RataError)) throw e;
    console.error(e.message);
    return 1;
  }
  console.log(`${name}: ${stopped ? 'stopped' : 'not running'}`);
  return 0;
}
```

## The program

With RATA_MONITOR running and two jobs, BACKUP and REPORT (which exits
with 2):

```text
$ node jobs.mjs
system: ok  2 checks ok
sampled: 2026-11-26 14:30:00.031275000 -0500  (4s ago)
jobs: ok  2 jobs, none running
$ node jobs.mjs run backup
backup exited 0
$ node jobs.mjs run REPORT
REPORT exited 2
$ echo $?
2
$ node jobs.mjs
system: error  job REPORT failed (exit 2)
sampled: 2026-11-26 14:30:10.030112000 -0500  (2s ago)
jobs: error  job REPORT failed (exit 2)
$ node jobs.mjs stop BACKUP
BACKUP: not running
```

## API summary

| | |
|---|---|
| `await inst.monLevel()` | The system's level, as `rata mon` shows it: `'ok'`, `'warn'`, or `'error'` |
| `await inst.monDocument(names)` | What `rata mon --json` prints |
| `await inst.jobDocument(names)` | What `rata job --json` prints |
| `await inst.jobStart(name, { wait })` | Run a job; with `wait`, its exit code when it ends (else null) |
| `await inst.jobStop(name)` | Stop its run: true, or false if none was going |
| `datetime.now()`, `datetime.format(when)`, `datetime.formatNs(ns)` | Write a rata datetime, from a `Date`, milliseconds, or nanoseconds (`BigInt`) |
| `datetime.parse(text)` | Read one: a `RataTime` (`unixNs`, `date`, `nanosecond`, `offset`, `dst`) |
| `LEVELS` | The level names, best first |

<!-- nav -->
[← 63. The install and its services](install-and-services.md) · [Contents](../../README.md) · [65. The node in a cluster →](cluster.md)
<!-- /nav -->
