# 56. Getting started with Python

<!-- nav -->
[← 55. RMP in C++](../cpp/rmp.md) · [Contents](../../README.md) · [57. The install and its services →](install-and-services.md)
<!-- /nav -->

rata-dev for Python is rata's library for Python, part of rata-dev,
rata's libraries for developers. It is a native extension over the Rust
code that rata itself runs, so a Python program gets the same behavior as
rata's own commands. This chapter installs the library, writes and runs a
first program, and sets up a project. The chapters after it cover what
the library offers.

## The library

The library offers what the [rata crate](../rust/crate.md) offers Rust
programs, as `librata` does for C:

- **A rata install and its services** (`rata.Install`): its folders and
  its `service.toml`, which services are running, and starting, stopping,
  and restarting them, as `rata status`, `rata start`, `rata stop`, and
  `rata restart` do ([The install and its
  services](install-and-services.md)).
- **The monitor and jobs**: the documents `rata mon --json` and `rata job
  --json` print, and starting and stopping jobs, as `rata job` does ([The
  monitor and jobs](monitor-and-jobs.md)).
- **The node in a cluster**: its state, waiting for it to change,
  reporting a failure, the node's commands, as `rata node`, `rata
  failover`, and `rata promote` do, and where a service runs on each node
  ([The node in a cluster](cluster.md)).
- **REX** (`rata.rex`): evaluating an expression, and rendering a TOML
  template, as `rata install` does ([Evaluating REX](rex.md)). The [rata
  datetime format](../../intro/conventions.md#the-rata-datetime-format)
  too (`rata.datetime`).
- **[RMP](../../rmp/what-is-rmp.md)** (`rata.rmp`), the rata messaging
  protocol: a blocking client, an asyncio client, and a server, TLS and
  secrets, connecting to a service by its name in a rata install, and the
  [`status` topic](../../rmp/status.md) ([RMP in Python](rmp.md)).

The package is `rata-dev` on PyPI, and you import it as `rata`. Every
failure is a `rata.Error`, with a `code` a program can test and a
`message` for people (also named `detail`, as in JavaScript and Java;
`str(e)` adds where and the code); RMP's are `rata.rmp.RmpError`, a
subclass.

## Requirements

- **Python 3.10 or later**, on Linux (x86-64 and ARM64, with glibc 2.28
  or later, or musl), macOS 11 and later (Intel and Apple silicon), or
  Windows (x86-64 and ARM64). The package needs no other packages.
- **A rata install**, for programs that work with one, as the first
  program here does. [Installing rata](../../intro/installing.md) and
  [the tour](../../intro/tour.md) set one up. Tests that start their own
  server need no install.

## Installing

Install the package into a virtual environment, so each project keeps its
own packages and versions:

```sh
python3 -m venv .venv
. .venv/bin/activate          # Windows: .venv\Scripts\activate
pip install rata-dev
```

pip picks the wheel for your platform: one wheel per platform serves
every Python from 3.10 (an abi3 wheel), and none needs Rust or a
compiler. Check it:

```console
$ python -c "import rata; print(rata.version())"
0.12.0
```

The library is young: before 1.0, any release may change its API. Pin
the version you test with (`rata-dev==0.12.0`), and read the
[changelog](../../../CHANGELOG.md) before moving to a newer one.

If you use [uv](https://docs.astral.sh/uv/), `uv add rata-dev` adds the
package to the project and its virtual environment in one step.

**The name `rata`.** An unrelated project on PyPI, also called `rata`,
uses the same import name. Install only one of the two in an
environment: whichever was installed last would replace the other's
files.

**Upgrading from `rata-rmp`.** Up to 0.0.6, the Python library was the
pure-Python `rata-rmp`, imported as `rata_rmp`, with RMP only. Its API
lives on as `rata.rmp`; [Upgrading Python programs to
rata-dev](../../upgrading.md#upgrading-python-programs-to-rata-dev) lists
what changed.

### From source

On a platform without a wheel, pip builds the package from its source
distribution, which needs Rust 1.89 or later and a C compiler (and on
some platforms CMake, for the TLS library). From a checkout of the rata
repository, [maturin](https://www.maturin.rs/) builds it in place, which
is how the library's own tests run:

```sh
git clone https://github.com/markuskimius/rata
cd rata/dev/python
pip install maturin
maturin develop                 # builds rata._rata into python/rata
```

`pip install -e rata/dev/python` does the same through pip.

## The rata install

A program works with the rata install named by the `RATA` environment
variable, as rata's commands do. RMP programs connect to a service **by
name**, asking for `PRICES`, not for a host and a port; the library finds
the service's settings in the install:

- `$RATA/work/cfg/service.toml`: each service, and each RMP service's
  port and TLS and secret settings. `rata install` writes it from the
  sources in `$RATA/core/cfg`.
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
`rata.Install.open("/srv/rata")`, or
`Client.connect_service("PRICES", rata="/srv/rata")`.

See [A rata install](../../intro/install-layout.md) for the rest of the
install's layout, and [RMP services in a rata
install](../../rmp/services.md) for how RMP services are configured.

## A first program

`monitor_status.py` asks a service for its status, by name. Every service
rata ships answers the `status` topic ([The status topic](../../rmp/status.md)),
and so can yours. The program asks `RATA_MONITOR`, the monitor, unless it
is given another name:

<!-- example: dev/examples/python/monitor_status.py#program -->
```python
import sys

from rata.rmp import Client, RmpError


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
here, PRICES, the example service of [RMP in Python](rmp.md):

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
RATA_CRON: localhost:7768: Connection refused (os error 61) (connect_failed)
$ python monitor_status.py NOPE
NOPE: unknown service "NOPE" (RMP services: RATA_MONITOR, RATA_CRON, PRICES) (invalid_argument)
```

`rmp test RATA_MONITOR status` asks the same question from the command
line ([Trying services with rmp test](../../rmp/rmp-test.md)).

The program is in
[dev/examples/python](../../../dev/examples/python/monitor_status.py), and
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

`pyproject.toml` names `rata-dev` as a dependency:

```toml
[build-system]
requires = ["setuptools>=77"]
build-backend = "setuptools.build_meta"

[project]
name = "myproject"
version = "0.1.0"
requires-python = ">=3.10"
dependencies = ["rata-dev==0.12.0"]

[tool.mypy]
strict = true
files = ["src", "tests"]
```

Install the project into its environment, editable, so changes to `src`
take effect without installing again; this also installs `rata-dev`:

```sh
pip install -e .
python -m myproject.monitor_status PRICES
```

To run a program of the project as a rata service, give the environment's
Python by its full path in `start`, as [Running under
rata](rmp.md#running-under-rata) shows.

## Types and editors

The package is typed: it has a `py.typed` marker and stubs for its native
module (`rata/_rata.pyi`), and `mypy --strict` passes on it and on this
book's examples. Type checkers and editors (mypy, pyright, and the
editors built on them, such as VS Code with Pylance) read its types with
no setup, so they check your calls and complete names.

```sh
pip install mypy
python -m mypy                   # with [tool.mypy] in pyproject.toml
```

The documents (`Install.mon_document()` and the like), a reply's
`content`, and a REX value are whatever JSON they hold, so their type is
`Any` (or `dict[str, Any]`): check their shape before you use them.

## Testing

The library needs no test framework of its own. Tests written with
`unittest` run under both `unittest` and pytest:

```sh
python -m unittest discover -s tests
python -m pytest                 # after pip install pytest
```

A test that starts its own server, on a free port with no TLS or secret,
needs no rata install and no `RATA`; [Testing](rmp.md#testing) in the
RMP chapter shows one. A test of a program that works with an install,
like the first program here, needs one: make a scratch install with
`rata init` in a temporary folder (or write its `work/cfg` files
directly), start what it needs by name, and set `RATA` for the program.
The library's own tests do this for the examples, in
[dev/python/tests/test_examples.py](../../../dev/python/tests/test_examples.py).

## Where next

- [The install and its services](install-and-services.md): an
  install's configuration, and its services' state.
- [The monitor and jobs](monitor-and-jobs.md): the system's health, and
  running jobs.
- [The node in a cluster](cluster.md): the node's state and commands.
- [Evaluating REX](rex.md): expressions and templates in a program.
- [RMP in Python](rmp.md): a complete service, PRICES, and its clients.
- [RMP in depth](../rmp/prices.md): the ideas behind each part,
  for every language.

<!-- nav -->
[← 55. RMP in C++](../cpp/rmp.md) · [Contents](../../README.md) · [57. The install and its services →](install-and-services.md)
<!-- /nav -->
