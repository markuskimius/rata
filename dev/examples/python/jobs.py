"""The program of docs/develop/python/monitor-and-jobs.md: show the health
of the rata install in $RATA, as the monitor judges it, and its jobs; or
run a job and wait for it, or stop one.

    python jobs.py                 the system's level, and the jobs'
    python jobs.py run NAME        run a job, wait, and exit with its exit code
    python jobs.py stop NAME       stop a job's run

Exit code: as said, or 1 if something failed.
"""

from __future__ import annotations

import sys
import time

import rata


# [doc: monitor]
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
# [/doc]


# [doc: jobs]
def jobs(inst: rata.Install) -> int:
    """The jobs' level and summary, from `rata job --json`'s document."""
    doc = inst.job_document()
    print(f"jobs: {doc['level']}  {doc['summary']}")
    return 0
# [/doc]


# [doc: run]
def run(inst: rata.Install, name: str) -> int:
    """Run a job, as `rata job start --wait` does, and exit with its exit code."""
    try:
        exit_code = inst.job_start(name, wait=True)
    except rata.Error as e:
        print(f"{e.message} ({e.code})", file=sys.stderr)
        return 1
    print(f"{name} exited {exit_code}")
    return (exit_code or 0) & 0xFF
# [/doc]


# [doc: stop]
def stop(inst: rata.Install, name: str) -> int:
    """Stop a job's run, if one is going."""
    try:
        stopped = inst.job_stop(name)
    except rata.Error as e:
        print(f"{e.message} ({e.code})", file=sys.stderr)
        return 1
    print(f"{name}: {'stopped' if stopped else 'not running'}")
    return 0
# [/doc]


def main(argv: list[str]) -> int:
    try:
        inst = rata.Install.open()
    except rata.Error as e:
        print(f"{e.message} ({e.code})", file=sys.stderr)
        return 1
    if len(argv) == 3 and argv[1] == "run":
        return run(inst, argv[2])
    if len(argv) == 3 and argv[1] == "stop":
        return stop(inst, argv[2])
    return monitor(inst) or jobs(inst)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
