# 58. The monitor and jobs

<!-- nav -->
[← 57. The install and its services](install-and-services.md) · [Contents](../../README.md) · [59. The node in a cluster →](cluster.md)
<!-- /nav -->

A Python program can read an install's health as [`rata
mon`](../../monitoring/rata-mon.md) shows it, and its [scheduled
jobs](../../jobs/README.md) as `rata job` does, and run or stop a job.
This chapter builds `jobs.py`, which does each.

The program is
[dev/examples/python/jobs.py](../../../dev/examples/python/jobs.py). It
opens the install in `$RATA` as [the previous
chapter](install-and-services.md#opening-an-install) does:

```sh
python jobs.py
python jobs.py run BACKUP
```

## The system's health

The monitor, RATA_MONITOR, records a sample of the install every few
seconds and judges it with its [health
checks](../../monitoring/health-checks.md). `inst.mon_level()` gives the
result, the system's level, and `inst.mon_document()` the whole of what
`rata mon --json` prints:

<!-- example: dev/examples/python/jobs.py#monitor -->
```python
def monitor(inst: rata.Install) -> int:
    """The system's level, and the summary from the monitor's document."""
    level = inst.mon_level()
    doc = inst.mon_document()  # what `rata mon --json` prints
    print(f"system: {level}  {doc['summary']}")

    # The newest sample's time, a rata datetime (None if there is none).
    if doc.get("time"):
        sampled = rata.datetime.parse(doc["time"])
        print(f"sampled: {doc['time']} ({time.time() - sampled.timestamp:.0f}s ago)")
    return 0
```

- **The level** is `"ok"`, `"warn"`, or `"error"` (the type
  `rata.Level`): the worst of the checks, or `"error"` when the data is
  missing or out of date (the monitor isn't running, or hasn't sampled
  lately).
- **The document** is a dict, described in [`rata mon
  --json`](../../monitoring/rata-mon.md#--json): the level and a one-line
  `summary`, each check, the newest sample's services, host, disks, and
  network, and the jobs. With names, as `rata mon NAME...`, it covers
  only those services. RATA_MONITOR serves the same document on RMP's
  `status` topic, so a program on another machine can ask for it ([RMP
  in Python](rmp.md#status)).

Both read the monitor's files in the install, so the monitor needn't be
reachable over the network, and they work when it is stopped (the level
then says so).

## Timestamps

Every time rata writes is in the [rata datetime
format](../../intro/conventions.md#the-rata-datetime-format), such as
`2026-11-26 14:30:00.000000000 -0500 `: local time, the UTC offset, and
an `s` when daylight saving time is in effect. The example reads the
sample's `time` with `rata.datetime.parse`, which returns a
`rata.datetime.RataTime`: the instant (`unix_ns`, in nanoseconds since
the Unix epoch, and `timestamp`, in seconds), its `offset` in seconds,
`dst`, and `datetime`, an aware `datetime.datetime` with that offset (to
the microsecond; `nanosecond` has the rest). `rata.datetime.now()` and
`rata.datetime.format(when)`, with a `datetime.datetime` or seconds
since the epoch, write one, for a program that writes timestamps the way
rata does; `format_ns` takes nanoseconds.

## Jobs

`inst.job_document()` returns what [`rata job
--json`](../../jobs/rata-job.md) prints: the jobs' level and summary, and
each job with its schedule, next run, last run, and checks. RATA_CRON
serves the same on its `status` topic.

<!-- example: dev/examples/python/jobs.py#jobs -->
```python
def jobs(inst: rata.Install) -> int:
    """The jobs' level and summary, from `rata job --json`'s document."""
    doc = inst.job_document()
    print(f"jobs: {doc['level']}  {doc['summary']}")
    return 0
```

It reads `cron.toml` and each job's state file each time, so it is
always current. With names, it covers only those jobs; a name matches as
rata's commands match it (exactly, or the only job matching ignoring
case), else the call raises `unknown_job` or `ambiguous_job`.

## Running a job

`inst.job_start` starts a run of a job, as [`rata job
start`](../../jobs/rata-job.md#rata-job-start) does, and can wait for it
to end:

<!-- example: dev/examples/python/jobs.py#run -->
```python
def run(inst: rata.Install, name: str) -> int:
    """Run a job, as `rata job start --wait` does, and exit with its exit code."""
    try:
        exit_code = inst.job_start(name, wait=True)
    except rata.Error as e:
        print(f"{e.message} ({e.code})", file=sys.stderr)
        return 1
    print(f"{name} exited {exit_code}")
    return (exit_code or 0) & 0xFF
```

A run goes through a runner, as every run does ([How jobs
run](../../jobs/how-jobs-run.md)): the runner logs the job's output,
records its end in the job's state file and the run file, and the
monitor's job checks see it. The runner is the `rata-cron` program,
which the library looks for next to the Python program's interpreter,
then on `PATH`; installing rata puts it next to `rata`, so `PATH` usually
has it.

- **Without waiting** (`wait=False`, the default), the call returns None
  once the run has started.
- **Waiting**, it returns when the run ends, with its exit code (128 + n
  for a signal), whatever it is: a job that fails is still a run that
  happened. It raises `job_lost` only if the run ended without recording
  one. It releases the GIL while it waits.
- **It raises** `job_running` when a run of the job is already going,
  and `job_failed` when the runner couldn't start it.

## Stopping a job

`inst.job_stop` stops a job's run, as [`rata job
stop`](../../jobs/rata-job.md#rata-job-stop) does, and waits until its
end is recorded. It returns True if it stopped a run, False if none was
going:

<!-- example: dev/examples/python/jobs.py#stop -->
```python
def stop(inst: rata.Install, name: str) -> int:
    """Stop a job's run, if one is going."""
    try:
        stopped = inst.job_stop(name)
    except rata.Error as e:
        print(f"{e.message} ({e.code})", file=sys.stderr)
        return 1
    print(f"{name}: {'stopped' if stopped else 'not running'}")
    return 0
```

## The program

With RATA_MONITOR running and two jobs, BACKUP and REPORT (which exits
with 2):

```text
$ python jobs.py
system: ok  2 checks ok
sampled: 2026-11-26 14:30:00.031275000 -0500  (4s ago)
jobs: ok  2 jobs, none running
$ python jobs.py run backup
backup exited 0
$ python jobs.py run REPORT
REPORT exited 2
$ echo $?
2
$ python jobs.py
system: error  job REPORT failed (exit 2)
sampled: 2026-11-26 14:30:10.030112000 -0500  (2s ago)
jobs: error  job REPORT failed (exit 2)
$ python jobs.py stop BACKUP
BACKUP: not running
```

## API summary

| | |
|---|---|
| `inst.mon_level()` | The system's level, as `rata mon` shows it: `"ok"`, `"warn"`, or `"error"` |
| `inst.mon_document(names=None)` | What `rata mon --json` prints, as a dict |
| `inst.job_document(names=None)` | What `rata job --json` prints, as a dict |
| `inst.job_start(name, wait=False)` | Run a job; with `wait`, its exit code when it ends |
| `inst.job_stop(name)` | Stop its run: True, or False if none was going |
| `rata.datetime.now()`, `rata.datetime.format(when)`, `rata.datetime.format_ns(ns)` | Write a rata datetime |
| `rata.datetime.parse(text)` | Read one: a `RataTime` (`unix_ns`, `timestamp`, `offset`, `dst`, `datetime`, `nanosecond`) |
| `rata.Level`, `rata.LEVELS` | The level names, as a type and in order |

<!-- nav -->
[← 57. The install and its services](install-and-services.md) · [Contents](../../README.md) · [59. The node in a cluster →](cluster.md)
<!-- /nav -->
