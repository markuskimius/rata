# rata-dev

rata's library for Python 3.10 and later, part of rata-dev, rata's
libraries for developers. It is a native extension over the Rust code that
rata itself runs, so a Python program gets the same behavior as rata's own
commands:

- **A rata install and its services** (`rata.Install`): its configuration,
  which services are running, and starting, stopping, and restarting them,
  as `rata status`, `rata start`, `rata stop`, and `rata restart` do.
- **The monitor and jobs**: the documents `rata mon --json` and `rata job
  --json` print, and starting and stopping jobs, as `rata job` does.
- **The node in a cluster**: its state, waiting for it to change, and the
  node's commands, as `rata node`, `rata failover`, and `rata promote` do.
- **REX** (`rata.rex`): evaluating an expression, and rendering a TOML
  template, as `rata install` does; and the rata datetime format
  (`rata.datetime`).
- **RMP** (`rata.rmp`), the rata messaging protocol: a client (blocking and
  asyncio) and a server, TLS and secrets, connecting to a service by its
  name in a rata install, and the `status` topic.

```sh
pip install rata-dev
```

Wheels are built for Linux (x86-64 and ARM64, glibc and musl), macOS
(Intel and Apple silicon), and Windows (x86-64 and ARM64); one wheel per
platform serves every Python from 3.10. Elsewhere, pip builds it from the
source distribution, which needs Rust 1.89 or later and a C compiler.

The package is imported as `rata`. (An unrelated project on PyPI, `rata`,
uses the same import name; don't install both in one environment.)

## Quick start

```python
from rata.rmp import Server, ServerOptions, Client, ClientOptions

server = Server(ServerOptions(service="HELLO", listen=["127.0.0.1:7771"]))

@server.topic("hello")
def hello(req):
    return f"hello, {req.content}"

server.start()

with Client.connect(ClientOptions("127.0.0.1", 7771)) as client:
    reply = client.request("hello", "world")
    print(reply.status, reply.content)  # ok hello, world

server.stop()
```

With a rata install in `$RATA`:

```python
import rata

inst = rata.Install.open()
for st in inst.status():
    print(st.name, st.state)
print(inst.mon_level(), inst.mon_document()["summary"])
```

The package is typed (PEP 561, with stubs for its native module) and
passes `mypy --strict`.

## Documentation

- [Getting started with Python](https://github.com/markuskimius/rata/blob/main/docs/develop/python/getting-started.md):
  installing, a project, a first program; then [The install and its
  services](https://github.com/markuskimius/rata/blob/main/docs/develop/python/install-and-services.md),
  [The monitor and jobs](https://github.com/markuskimius/rata/blob/main/docs/develop/python/monitor-and-jobs.md),
  [Evaluating REX](https://github.com/markuskimius/rata/blob/main/docs/develop/python/rex.md), and
  [RMP in Python](https://github.com/markuskimius/rata/blob/main/docs/develop/python/rmp.md), each with
  an API summary.
- [The rata book](https://github.com/markuskimius/rata/blob/main/docs/README.md): rata itself, REX, and RMP, with a glossary and an index.

## Building and testing

In a virtual environment, from the repository root:

```sh
python -m pip install maturin mypy
(cd dev/python && maturin develop)            # builds the native module in place
cargo build --bin rata --bin rmp --bin rata-cron --bin rata-monitor --example testsvc
python -m unittest discover -s dev/python/tests
(cd dev/python && python -m mypy)              # strict: the package and the examples
```

`pip install -e dev/python` builds it in place too (it runs maturin). The
tests run the RMP conformance suite against a Python server, run the
clients against `rmp conformance-server`, start and stop services and jobs
in scratch installs, and run the examples in `dev/examples/python`, which
the book shows. In `dev/python`, `cargo fmt --check` and `cargo clippy
--all-targets -- -D warnings` check the native module's code.
