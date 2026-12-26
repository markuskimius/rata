# rata-rmp

RMP, the rata messaging protocol, for Python 3.10 and later: a client
(blocking and asyncio) and a server. Standard library only.
[Getting started with Python](https://github.com/markuskimius/rata/blob/main/docs/develop/python/getting-started.md)
walks through a complete example service and its clients; the protocol is
described in [the RMP book](https://github.com/markuskimius/rata/blob/main/docs/rmp/README.md).

```sh
pip install rata-rmp
```

## Quick start

```python
from rata_rmp import Server, ServerOptions, Client, ClientOptions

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

In a rata install, clients and servers take their settings by name from
`$RATA` (`Client.connect_service("PRICES")`,
`ServerOptions.for_service("PRICES")`): host, port, TLS, and secrets.

`AsyncClient` is the asyncio client: any number of requests can wait on
one connection at once (`asyncio.gather`), each getting its own reply. The
package is typed (PEP 561) and passes `mypy --strict`.

## Documentation

- [Getting started with Python](https://github.com/markuskimius/rata/blob/main/docs/develop/python/getting-started.md): installing, a project, a first program; then [RMP in Python](https://github.com/markuskimius/rata/blob/main/docs/develop/python/rmp.md): connecting, sending requests,
  serving topics, warnings and `ignore`, slow handlers, the `status`
  topic, TLS and secrets, testing, running under rata, and an API summary,
  with a complete example service.
- [The RMP book](https://github.com/markuskimius/rata/blob/main/docs/rmp/README.md): the ideas, for every language, with a glossary and an index.
- [The protocol](https://github.com/markuskimius/rata/blob/main/docs/reference/rmp-protocol.md): the wire format.

## Tests

```sh
cargo build                                   # the rata and rmp binaries, from the repository root
python -m unittest discover -s rmp/python/tests
cd rmp/python && python -m mypy                # strict: the package and the examples
```

The tests run the conformance suite against a Python server, run the
clients against `rmp conformance-server`, and use scratch installs made by
`rata init` for TLS and `connect_service`. They also run the examples in
`rmp/examples/python`, which the guide shows: their own tests, and the
PRICES service started by `rata start`, with its clients run against it.
