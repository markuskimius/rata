# 40. Getting started with Python

<!-- nav -->
[← 39. RMP in C++](../cpp/rmp.md) · [Contents](../../README.md) · [41. RMP in Python →](rmp.md)
<!-- /nav -->

This chapter sets up a Python project that uses rata, and ends with a
first program: one that asks a service of your rata install for its
status.

## The library

rata's library for Python is the `rata-rmp` package on PyPI; you import
it as `rata_rmp`. Today it offers one thing: RMP, the rata messaging
protocol, with a blocking client, an asyncio client, and a server. The
next chapter, [RMP in Python](rmp.md), covers it. A later release will
add more to the library, under a new name.

## Requirements

- **Python 3.10 or later**, on Linux, macOS, or Windows. The package uses
  the standard library only, so it brings in no other packages.
- **A rata install**, for programs that connect to services by name, as
  the first program here does. [Installing rata](../../intro/installing.md)
  and [the tour](../../intro/tour.md) set one up. Tests that start their
  own server need no install.

## Installing

Install the package into a virtual environment, so each project keeps its
own packages and versions:

```sh
python3 -m venv .venv
. .venv/bin/activate          # Windows: .venv\Scripts\activate
pip install rata-rmp
```

Check it:

```console
$ python -c "import rata_rmp; print(rata_rmp.__version__)"
0.0.6
```

The library is young: before 1.0, any release may change its API. Pin
the version you test with (`rata-rmp==0.0.6`), and read the
[changelog](../../../CHANGELOG.md) before moving to a newer one.

If you use [uv](https://docs.astral.sh/uv/), `uv add rata-rmp` adds the
package to the project and its virtual environment in one step.

## The rata install

A program connects to a service **by name**: it asks for `PRICES`, not
for a host and a port. The library finds the service's settings in the
rata install named by the `RATA` environment variable:

- `$RATA/work/cfg/rmp.json`: each RMP service's host, port, and TLS
  setting, and the name of its secret file. `rata install` writes it.
- `$RATA/work/public`: this install's certificate authority, which the
  client trusts for TLS.
- `$RATA/work/private`: the secrets, which the client proves to services
  that ask for one. This folder is readable by its owner only, so a
  program that connects to a service with a secret runs as the install's
  owner.

Set `RATA` in the shell that runs the program:

```sh
export RATA=~/rata
```

rata sets `RATA` for the services it starts, so a program run as a
service needs nothing more. To use another install, pass its folder:
`Client.connect_service("PRICES", rata="/srv/rata")`.

See [A rata install](../../intro/install-layout.md) for the rest of the
install's layout, and [RMP services in a rata
install](../../rmp/services.md) for how RMP services are configured.

## A first program

`monitor_status.py` asks a service for its status, by name. Every service
rata ships answers the `status` topic ([The status topic](../../rmp/status.md)),
and so can yours. The program asks `RATA_MONITOR`, the monitor, unless it
is given another name:

<!-- example: rmp/examples/python/monitor_status.py#program -->
```python
import sys

from rata_rmp import Client, RmpError


def main(argv: list[str]) -> int:
    name = argv[1] if len(argv) > 1 else "RATA_MONITOR"
    try:
        # Host, port, TLS, and secret: from the settings `rata install` wrote.
        with Client.connect_service(name) as client:
            st = client.status()
    except RmpError as e:
        print(f"{name}: {e.message} ({e.code})", file=sys.stderr)
        return 1
    print(f"{name}: {st.level}  {st.summary}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
```

- `Client.connect_service(name)` reads the service's settings from
  `$RATA` and connects. The name matches exactly or, if only one service
  matches, ignoring case.
- `client.status()` sends a request on the `status` topic and returns a
  `ServiceStatus`: its `level` (`ok`, `warn`, or `error`), a one-line
  `summary`, and the service's own `fields`.
- The `with` block closes the connection.
- Anything that keeps the program from getting an answer (`RATA` not
  set, no such service, the service not running, a wrong secret) raises
  `RmpError`, with a `code` from
  [RMP errors a client sees](../../reference/rmp-errors.md). A `warn` or
  `error` level is not an exception: it is the service's answer.

Run it with the monitor running. Given a name, it asks that service;
here, PRICES, the example service of the next chapter:

```console
$ python monitor_status.py
RATA_MONITOR: ok  3 checks ok
$ python monitor_status.py PRICES
PRICES: warn  prices stale: no change for 77s
```

When it can't get an answer, it says why and exits with 1. Here, the
scheduler isn't running, and there is no service named NOPE:

```console
$ python monitor_status.py RATA_CRON
RATA_CRON: localhost:7768: [Errno 61] Connection refused (connect_failed)
$ python monitor_status.py NOPE
NOPE: no RMP service 'NOPE' in /Users/me/rata (configured: PRICES, RATA_CRON, RATA_MONITOR) (invalid_argument)
```

`rmp test RATA_MONITOR status` asks the same question from the command
line ([Trying services with rmp test](../../rmp/rmp-test.md)).

The program is in
[rmp/examples/python](../../../rmp/examples/python/monitor_status.py), and
the library's tests run it against a service under rata.

## A project

A project with its own package, its tests, and its virtual environment:

```text
myproject/
├── .venv/                       (not checked in)
├── pyproject.toml
├── src/
│   └── myproject/
│       ├── __init__.py
│       └── monitor_status.py
└── tests/
    └── test_monitor_status.py
```

`pyproject.toml` names `rata-rmp` as a dependency:

```toml
[build-system]
requires = ["setuptools>=77"]
build-backend = "setuptools.build_meta"

[project]
name = "myproject"
version = "0.1.0"
requires-python = ">=3.10"
dependencies = ["rata-rmp==0.0.6"]

[tool.mypy]
strict = true
files = ["src", "tests"]
```

Install the project into its environment, editable, so changes to `src`
take effect without installing again; this also installs `rata-rmp`:

```sh
pip install -e .
python -m myproject.monitor_status PRICES
```

To run a program of the project as a rata service, give the environment's
Python by its full path in `start`, as [Running under
rata](rmp.md#running-under-rata) shows.

## Types and editors

The package is typed: it has a `py.typed` marker, and `mypy --strict`
passes on it and on this book's examples. Type checkers and editors
(mypy, pyright, and the editors built on them, such as VS Code with
Pylance) read its types with no setup, so they check your calls and
complete names.

```sh
pip install mypy
python -m mypy                   # with [tool.mypy] in pyproject.toml
```

A reply's `content` is whatever JSON the service sent, so its type is
`Any`: check its shape before you use it.

## Testing

The library needs no test framework of its own. Tests written with
`unittest` run under both `unittest` and pytest:

```sh
python -m unittest discover -s tests
python -m pytest                 # after pip install pytest
```

A test that starts its own server, on a free port with no TLS or secret,
needs no rata install and no `RATA`; [Testing](rmp.md#testing) in the
next chapter shows one. A test of a program that connects by name, like
the first program here, needs an install with the service running: make
a scratch one with `rata init` in a temporary folder, start the service
by name, and set `RATA` for the program. The library's own tests do this
for the examples, in
[rmp/python/tests/test_examples.py](../../../rmp/python/tests/test_examples.py).

## Going further

- [RMP in Python](rmp.md): a complete service, PRICES, and its clients.
- [RMP in depth](../rmp/prices.md): the ideas behind each part,
  for every language.

<!-- nav -->
[← 39. RMP in C++](../cpp/rmp.md) · [Contents](../../README.md) · [41. RMP in Python →](rmp.md)
<!-- /nav -->
