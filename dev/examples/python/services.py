"""The program of docs/develop/python/install-and-services.md: list the
services of the rata install in $RATA and whether each is running, or
start, stop, or restart one, as rata's own commands do.

    python services.py                  every service, and its state
    python services.py start NAME       or stop, or restart

Exit code: 0 if all went well; 1 if not.
"""

from __future__ import annotations

import sys

import rata


# [doc: list]
def list_services(inst: rata.Install) -> None:
    """The services in service.toml: the ones rata runs, then remote ones."""
    print(f"install {inst.root}")
    for svc in inst.services():
        notes = f" [port {svc.port}]" if svc.port else ""
        if svc.explicit_start:
            notes += " [started only by name]"
        print(f"  {svc.name:<14} {svc.description or ''}{notes}")
    for remote in inst.remotes():
        print(f"  {remote.name:<14} [remote, {remote.host}:{remote.port}]")
# [/doc]


# [doc: status]
def status(inst: rata.Install) -> int:
    """Whether each service is running: from the processes, as `rata status`."""
    for st in inst.status():  # every service; or inst.status(["WEB", "WORKER"])
        if st.running:
            print(f"{st.name:<14} running  pid {st.pids[0]}, up {st.uptime}s")
        else:
            print(f"{st.name:<14} {st.state}")  # stopped, held, or crashed
    return 0
# [/doc]


# [doc: act]
def act(inst: rata.Install, action: str, name: str) -> int:
    """Start, stop, or restart one service, as `rata start NAME` does."""
    try:
        if action == "start":
            report = inst.start(name)
        elif action == "stop":
            report = inst.stop(name)  # timeout=None: its stop_timeout
        else:
            report = inst.restart(name)
    except rata.Error as e:  # nothing was done: an unknown name, or the lock is busy
        print(f"{name}: {e.message} ({e.code})", file=sys.stderr)
        return 1
    for entry in report:
        print(f"{entry.action} {entry.name}: {entry.message}")
    return 0 if report.ok else 1
# [/doc]


# [doc: main]
def main(argv: list[str]) -> int:
    try:
        inst = rata.Install.open()  # the install in $RATA
    except rata.Error as e:
        print(f"{e.message} ({e.code})", file=sys.stderr)
        return 1
    if len(argv) == 3:
        return act(inst, argv[1], argv[2])
    list_services(inst)
    return status(inst)
# [/doc]


if __name__ == "__main__":
    sys.exit(main(sys.argv))
