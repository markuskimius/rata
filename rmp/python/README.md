# rata-rmp

RMP, the rata messaging protocol, for Python 3.10 and later: a client
(blocking and asyncio) and a server. Standard library only. The protocol is
described in [docs/rmp.md](https://github.com/markuskimius/rata/blob/main/docs/rmp.md).

```sh
pip install rata-rmp
```

## Client

```python
from rata_rmp import Client, ClientOptions

# By name, from the rata install in $RATA (host, port, TLS, secret):
with Client.connect_service("RATA_MONITOR") as c:
    reply = c.request("status")
    if reply.status == "ok":
        print(reply.content["status"]["level"])

# Or directly:
opts = ClientOptions("prod2.example.com", 7767, tls="/path/prod2.crt", secret="rmp1_...")
with Client.connect(opts) as c:
    r = c.request("history", {"days": 400})
    if r.status == "warn":                      # not carried out: confirm and resend
        r = c.request("history", {"days": 400}, ignore=[i.code for i in r.error])
```

`tls` is `"plain"`, `"default"` (the operating system's authorities, plus
`ca.crt` in `own_ca_dir`), or the path of a PEM file whose authorities alone
are trusted.

- `request(topic, content=..., ignore=...)` sends a request with a
  generated id and waits for its reply.
- `send(...)` and `recv()` keep several requests in flight; replies come in
  any order.
- A `Reply` has `status` (`"ok"`, `"warn"`, `"error"`), `content` (parsed),
  `content_json` (as received), `error` (a list of `Issue`), `topic`, and
  `id`.
- Failures raise `RmpError` with a `code` from docs/rmp.md, such as
  `connect_failed`, `untrusted_cert`, `auth_invalid`, or `timeout`.

`AsyncClient` has the same calls, awaited.

## Server

```python
from rata_rmp import Server, ServerOptions

server = Server(ServerOptions(service="HELLO", listen=["127.0.0.1:7768"]))

@server.topic("hello")
def hello(req):
    checks = req.checks()
    if req.content is None:
        checks.warn("empty", "no name given")
    if (stop := checks.finish()) is not None:   # errors, or warnings not ignored
        return stop
    return f"hello, {req.content}"             # any JSON value, or a Reply

@server.topic("report", slow=True)              # runs on a worker thread
def report(req):
    ...

server.start()
```

`ServerOptions.for_service("NAME")` takes a service's listen addresses, TLS,
secrets, and limits from the rata install in `$RATA`.

Handlers may run on several threads at once. An exception in a handler
becomes a `handler_failed` reply. A server with TLS also accepts plain
connections, but only from this machine.

## Tests

```sh
cargo build                                   # the rata and rmp binaries, from the repository root
python -m unittest discover -s rmp/python/tests
```

The tests run the conformance suite against a Python server, run the
clients against `rmp conformance-server`, and use scratch installs made by
`rata init` for TLS and `connect_service`.
