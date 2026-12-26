# 7. Commands and processes

<!-- nav -->
[← 6. Configuring services](configuring.md) · [Contents](../README.md) · [8. Starting and stopping →](starting-and-stopping.md)
<!-- /nav -->

This chapter explains how rata turns a service's `start` into a running
process, and how it later finds that process again. Both follow from one
idea: rata keeps no list of the processes it started. Each command looks
at the processes running now and picks out the ones whose command line is
exactly the service's.

## How commands run

- **`${RATA}` is replaced** with the install's directory, in `start` and
  `psline`. No other variables are expanded: `$HOME` or `%TEMP%` stay as
  written.
- **A string is split into arguments** using Unix shell quoting on Linux
  and macOS (`'...'`, `"..."`, and `\`), and Windows quoting on Windows,
  where only `"` quotes and a backslash is literal (except before a `"`).
  An unclosed quote is an error. An array is used exactly as written.
- **No shell is involved.** There are no pipes, `&&`, redirection,
  wildcards, or variables. For those, run a shell explicitly, such as
  `["sh", "-c", "..."]` or `["cmd", "/c", "..."]`, and set `psline` (see
  below).
- **The program** is found the usual way: a bare name such as `java` is
  looked up on the `PATH`, and a full path is used as written. A relative
  path such as `bin/api` is taken from `$RATA`, but `rata check` warns
  about it, because a copy started by hand from another directory would
  not match; write `${RATA}/bin/api` instead.
- **The environment.** Services run in `$RATA` as their working directory,
  inherit rata's environment, with `RATA` set to the install, and have
  stdin closed.
- **Output.** stdout and stderr go to a new log file for every start:
  `$RATA/work/log/<name>_YYYYMMDD_HHMMSS.n.log`, in local time; `n`
  starts at 0 and increases if the name is taken. Old logs are left for
  [`rata archive`](../archive/README.md) to compress and delete.
- **Detached.** Each service is started in a session of its own (on
  Windows, a new process group), so it keeps running after the terminal
  that started it closes, and Ctrl-C there doesn't reach it.

`rata check` shows each command as rata will run it, split and with
`${RATA}` replaced:

```console
$ rata check
...
WEB_API  Web API Server
  start      ["/opt/rata/bin/api", "--port", "8080"]
  psline     (same as start)
  matches    1 process: pid 4121
...
```

## How rata finds a service's process

A process belongs to a service when its command line **exactly** matches
the service's `psline`, or its `start` if there is no `psline`. This works
for processes started by hand, too: rata detects them, and `rata stop`
stops them.

- Only processes owned by the current user are considered.
- The arguments after the program must match exactly, with case mattering.
  Extra or missing arguments do not match.
- A program given as a path (`/opt/rata/bin/api`) must match that path
  exactly. A bare program name (`java`) matches any directory.
- On Windows, the program name ignores case and an optional `.exe`
  extension.
- For programs that rewrite their own process title (such as nginx), put
  the title in `psline`. A process also matches when its whole command
  line equals the whole `psline`.

Writing `start` with a full path, such as `${RATA}/bin/api`, makes each
install's services distinct even when several installs share a machine.
With a bare name, two installs that both run `java -jar worker.jar` would
each see the other's process as their own.

### When the process isn't the command

Some programs don't keep the command line they were started with:

- A **shell wrapper** (`["sh", "-c", "exec ${RATA}/bin/proxy ..."]`) runs
  as the program it starts, so the process shows the inner command. Set
  `psline` to it. Use `exec` so the shell doesn't stay behind as a second
  process.
- A program that **re-launches itself**, such as a script interpreter that
  re-runs under another name (Python on macOS does), shows that name.
- A program that **rewrites its title**, such as nginx's `nginx: master
  process /usr/sbin/nginx`.

In each case, set `psline` to what the process actually shows. If you
don't, `rata start` notices: when, half a second after starting it, no
process matches the service, it reports `FAILED` and says to set
`psline`:

```console
$ rata start PROXY
PROXY  FAILED            started pid 5120, but no process matches its start command; rata cannot detect or stop it
error: PROXY: set psline to the process's actual command line (see 'rata check'); log work/log/PROXY_20261126_143207.0.log
```

The process it started is still running, and rata can't stop it until
`psline` matches it, so stop it by hand (here, `kill 5120`), set
`psline`, run `rata install`, and start the service again.

### Near misses

When a service isn't detected, `rata status -v` and `rata check` list
**near misses**: processes running the same program with different
arguments, with their full command lines. Copy the one you meant into
`psline`, or fix `start`:

```console
$ rata status -v WORKER
NAME    STATE    PID  DESCRIPTION
WORKER  stopped  -    Background Job Worker
    match      /opt/rata/bin/worker
    log        work/log/WORKER_20261126_142952.0.log
    near miss  pid 5588 /opt/rata/bin/worker --verbose
```

Here someone started the worker by hand with an extra argument, so it is
not the service: `rata stop WORKER` leaves it alone.

## Checking with `rata check`

`rata check` validates every config file (`service.toml`, and
`monitor.toml`, `archive.toml`, and `cron.toml` if present) and shows,
for each service, what it runs, what identifies it, which processes match
now, and whether it sets `explicit_start` or `explicit_stop`. It warns
about things that are allowed but likely wrong:

- `start` runs a relative path;
- `start` or `psline` matches more than one process;
- a `description` longer than 60 characters.

`rata check` changes nothing, never waits for the lock, and exits with 0
when the config is valid and 3 when it isn't.

<!-- nav -->
[← 6. Configuring services](configuring.md) · [Contents](../README.md) · [8. Starting and stopping →](starting-and-stopping.md)
<!-- /nav -->
