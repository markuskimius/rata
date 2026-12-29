# 61. RMP in Python

<!-- nav -->
[← 60. Evaluating REX](rex.md) · [Contents](../../README.md) · [62. Getting started with JavaScript →](../js/getting-started.md)
<!-- /nav -->

RMP is one feature of rata-dev for Python: `rata.rmp`, a blocking
client, an asyncio client, and a server, on the same Rust code as rata's
own services and clients. [Getting started with
Python](getting-started.md) covers installing it, setting up a project,
and a first program. This chapter builds the PRICES example service and
its clients; the chapters of [RMP in depth](../rmp/prices.md)
explain the ideas behind each section, and each section here links to
its chapter there.

The complete programs are in
[dev/examples/python](../../../dev/examples/python):
`prices_server.py`, `prices_client.py`, `prices_async.py`, and
`test_prices.py`.

## A first service

A service with one topic, run by hand:

<!-- example: dev/examples/python/quickstart.py#server -->
```python
from rata.rmp import Request, Server, ServerOptions

server = Server(ServerOptions(service="HELLO", listen=[f"127.0.0.1:{PORT}"]))


@server.topic("hello")
def hello(req: Request) -> str:
    return f"hello, {req.content}"


server.start()  # serves on its own threads until server.stop()
```

And a client for it:

<!-- example: dev/examples/python/quickstart.py#client -->
```python
from rata.rmp import Client, ClientOptions

with Client.connect(ClientOptions("127.0.0.1", PORT)) as client:
    reply = client.request("hello", "world")
    print(reply.status, reply.content)  # ok hello, world
```

The rest of this chapter builds something closer to a real service.

## Connecting

([The ideas](../rmp/connecting.md).) By name, with the settings `rata
install` wrote for PRICES:

<!-- example: dev/examples/python/prices_client.py#connect -->
```python
def connect() -> Client:
    """Connect to PRICES with its settings from the rata install in $RATA:
    host, port, TLS, and the secret to prove."""
    return Client.connect_service("PRICES")
```

Directly, with the options written out. This connects to the same
service; the TLS and secret settings are what connecting by name would
have used:

<!-- example: dev/examples/python/prices_client.py#connect-direct -->
```python
def connect_direct(port: int) -> Client:
    """The same connection, with the options written out."""
    public = os.path.join(os.environ["RATA"], "work", "public")
    secret_file = os.path.join(os.environ["RATA"], "work", "private", "prices.secret")
    opts = ClientOptions(
        "localhost",
        port,
        tls="default",  # the OS's authorities, plus ca.crt in own_ca_dir
        own_ca_dir=public,  # this install's own authority
        secret=read_secrets(secret_file)[0],  # a client proves the first one
        request_timeout=5.0,
    )
    return Client.connect(opts)
```

`ClientOptions` fields: `host`, `port` (7767), `tls` (`"plain"`,
`"default"`, the path of a PEM file whose authorities alone are trusted,
or a `ClientTls` from `client_tls`), `own_ca_dir`, `secret` (the
secret's text, `rmp1_…`), `connect_timeout` (5.0 s), `request_timeout`
(10.0 s), `max_message`, `partition` (for generated ids), `nodelay`.
`ClientOptions.for_service(name)` fills them in from the install, as
connecting by name does.

`read_secrets(path)` returns the secrets in a `.secret` file, in order; a
client proves the first.

`Client` is a context manager; `close()` closes the connection. Calls on
one client from several threads take turns; for requests from many
threads at once, use `AsyncClient` (or a client per thread).

## Sending requests

([The ideas](../rmp/sending-requests.md).) `request(topic, content,
ignore=...)` sends a request and waits for its reply. Content is any value
`json.dumps` accepts; leave it out to send none.

<!-- example: dev/examples/python/prices_client.py#price -->
```python
def show_price(client: Client, symbol: str) -> None:
    reply = client.request("price", symbol)
    if reply.status == "ok":
        print(f"{symbol}: {reply.content['price']}")
    else:
        print_issues(symbol, reply.error)


def print_issues(what: str, issues: list[Issue]) -> None:
    for issue in issues:
        print(f"{what}: {issue.level}: {issue.message} ({issue.code})")
```

A `Reply` has `status` (`"ok"`, `"warn"`, or `"error"`), `content`
(parsed; `None` if there is none), `content_json` (the text received),
`error` (a list of `Issue`: `level`, `code`, `message`, `detail`), `topic`,
and `id`.

To have several requests in flight, `send` them, then `recv` the replies,
which come back in any order. Each request gets an id of its own; here,
the symbol:

<!-- example: dev/examples/python/prices_client.py#pipeline -->
```python
def show_prices(client: Client, symbols: list[str]) -> None:
    """Send every request first, then read the replies. They may come back
    in any order, so each request gets its own id."""
    for symbol in symbols:
        client.send("price", id=symbol, content=symbol)
    prices: dict[str | None, float | None] = {}  # by id
    for _ in symbols:
        reply = client.recv()
        prices[reply.id] = reply.content["price"] if reply.status == "ok" else None
    print(", ".join(f"{s} {prices[s]}" for s in symbols))
```

Anything that keeps a request from getting a reply (no connection, a
wrong secret, a timeout, the service stopping) raises `RmpError`, whose
`code` is one of those in [Errors a client sees](../../reference/rmp-errors.md).
After any of them but `timeout`, the connection is over, and every later
call raises the same error. Replies with status `warn` or `error` are not
exceptions: they are answers. A call waits with Python's GIL released, so
other threads run meanwhile; `^C` takes effect when it returns (its
timeouts bound the wait). The client's `main`:

<!-- example: dev/examples/python/prices_client.py#main -->
```python
def main(argv: list[str]) -> int:
    try:
        client = connect_direct(int(argv[argv.index("--direct") + 1])) if "--direct" in argv else connect()
        with client:
            show_node(client)
            show_price(client, "AAPL")
            show_price(client, "XYZ")
            set_price(client, "AAPL", 250.0, confirmed="--yes" in argv)
            show_prices(client, ["AAPL", "MSFT", "NVDA"])
            print("report:", client.request("report").content)
            show_status(client)
    except RmpError as e:
        print(f"PRICES: {e.message} ({e.code})", file=sys.stderr)
        return 1
    return 0
```

### asyncio

`AsyncClient` has the same calls, awaited, and closes at the end of an
`async with`. A thread of its own reads and writes the connection and
hands each reply to the request waiting for its id, completing its future
on the event loop, so any number of `request` calls can be awaited at
once, as with `asyncio.gather`, from any task on the event loop that
connected. `request` and `send` only queue the message for that thread,
so a service that is slow to read never blocks the event loop:

<!-- example: dev/examples/python/prices_async.py#async -->
```python
async def main() -> int:
    try:
        async with await AsyncClient.connect_service("PRICES") as client:
            reply = await client.request("price", "MSFT")
            print("MSFT:", reply.content["price"])

            # Several at once on the one connection: each reply goes to its own request.
            symbols = ["AAPL", "MSFT", "NVDA"]
            replies = await asyncio.gather(*(client.request("price", s) for s in symbols))
            print(", ".join(f"{s} {r.content['price']}" for s, r in zip(symbols, replies)))

            st = await client.status()
            print(f"status: {st.level} {st.summary}")
    except RmpError as e:
        print(f"PRICES: {e.message} ({e.code})", file=sys.stderr)
        return 1
    return 0
```

- Each `request` waits up to `request_timeout` for its reply, then raises
  `RmpError` `timeout`. The connection stays open, and a reply that comes
  later is dropped. Cancelling a waiting `request` (as `asyncio.wait_for`
  or a task group does) is the same: the other requests, and the
  connection, go on.
- `send` and `recv` work alongside: `recv` returns the replies no
  `request` is waiting for (the replies to `send`), in the order they
  arrive. Messages go out in the order they were sent.
- The queue of messages not yet written has no limit: send at most the
  service's `max_inflight` (its `info` reports it) before awaiting
  replies, or the extra requests get `busy` anyway. If the service takes
  nothing for `request_timeout`, the connection ends with `timeout`.
  `close()` still sends what is queued, waiting at most 2 seconds in
  all for it to go out and for the service to close its side.
- When the connection ends (the service stops, the network fails, or
  `close()`), every waiting `request` and `recv` raises the same
  `RmpError`, and so does every later call.
- Use an `AsyncClient` only on the event loop that connected it.

## Serving topics

([The ideas](../rmp/serving-topics.md).) The service's state, which every
handler shares, has its own lock, because handlers run on several threads
at once:

<!-- example: dev/examples/python/prices_server.py#state -->
```python
class Prices:
    """The service's state. Handlers run on several threads at once, so
    every use of it holds the lock."""

    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.table = {"AAPL": 187.5, "MSFT": 410.25, "NVDA": 129.0}
        self.changed = time.monotonic()
```

A `Server` takes `ServerOptions`. In the service, they come from `rata
install`'s settings, by name (`ServerOptions.for_service("PRICES")`, see
[Running under rata](#running-under-rata)); in tests, they are written out.
`server` is the program name the `info` topic reports (by default
`rata-dev X.Y.Z (python)`, with the library's version):

<!-- example: dev/examples/python/prices_server.py#server -->
```python
options.server = "prices-example 1.0"  # what `info` reports as the program
server = Server(options)
```

`@server.topic(name)` registers a handler; a name that isn't valid, is
built in, or is already taken raises `ValueError`. It gets a `Request`
(`content`, `content_json`, `ignore`, `secret`: the name of the secret
file the client proved, or `None`; `peer`; a `null` content reads as no
content) and returns any JSON value, or `None`, for an `ok` reply; or a
`Reply`. `Reply.failure(code, message, detail)` is a reply with one
error:

<!-- example: dev/examples/python/prices_server.py#price -->
```python
@server.topic("price")
def price(req: Request) -> Reply | dict[str, Any]:
    symbol = req.content
    if not isinstance(symbol, str):
        return Reply.failure("invalid_content", 'send a symbol, such as "AAPL"')
    with prices.lock:
        value = prices.table.get(symbol)
    if value is None:
        return Reply.failure("unknown_symbol", f"no price for {symbol}", {"symbol": symbol})
    return {"symbol": symbol, "price": value}
```

An exception in a handler, or a result that isn't JSON, becomes a
`handler_failed` reply with the exception's text, and the server goes on.
`server.start()` listens and returns (or raises `RmpError`
`connect_failed` if it can't listen, such as on a port in use); the
server runs on its own threads until `server.stop()`, which aborts every
client with `shutdown` and waits for the handlers still running, so none
runs after it returns. Add topics before `start()`.

## Warnings and errors

([The ideas](../rmp/warnings-and-errors.md).) `req.checks()` collects
problems; `finish()` returns `None` if the request may go ahead, or the
`Reply` to return: every error, and every warning the client didn't
ignore.

<!-- example: dev/examples/python/prices_server.py#set -->
```python
@server.topic("set")
def set_price(req: Request) -> Reply | dict[str, Any] | None:
    content = req.content if isinstance(req.content, dict) else {}
    symbol, value = content.get("symbol"), content.get("price")
    checks = req.checks()
    if not isinstance(symbol, str) or isinstance(value, bool) or not isinstance(value, (int, float)) or value <= 0:
        checks.error("invalid_content", 'send {"symbol": ..., "price": ...} with a positive price')
        return checks.finish()
    with prices.lock:
        old = prices.table.get(symbol)
        if old is None:
            checks.warn("new_symbol", f"{symbol} has no price yet")
        elif abs(value - old) / old > 0.10:
            checks.warn("big_move", f"{symbol} moves {abs(value - old) / old:.0%}, from {old} to {value}")
        if (stop := checks.finish()) is not None:
            return stop  # errors, or warnings the client didn't ignore
        prices.table[symbol] = value
        prices.changed = time.monotonic()
    return {"symbol": symbol, "price": value}
```

The client shows the warnings and, if the user agrees, sends the request
again with their codes in `ignore`:

<!-- example: dev/examples/python/prices_client.py#set -->
```python
def set_price(client: Client, symbol: str, price: float, confirmed: bool) -> bool:
    content = {"symbol": symbol, "price": price}
    reply = client.request("set", content)
    if reply.status == "warn":
        # Not carried out. If the user agrees, send it again, ignoring the warnings.
        print_issues(symbol, reply.error)
        if not confirmed:
            return False
        reply = client.request("set", content, ignore=[i.code for i in reply.error])
    if reply.status != "ok":
        print_issues(symbol, reply.error)
        return False
    print(f"{symbol}: set to {reply.content['price']}")
    return True
```

## Slow work

([The ideas](../rmp/slow-work.md).) The server reads every connection on
one network thread, and runs a handler there unless it is `slow=True`:
while one runs, no other client is served, so a handler there must be
quick. Slow handlers run on a pool of `workers` threads (2 by default),
so a slow `report` holds up neither the next request on the same
connection nor other clients. Each handler takes Python's GIL while it
runs.

<!-- example: dev/examples/python/prices_server.py#report -->
```python
@server.topic("report", slow=True)
def report(req: Request) -> dict[str, Any]:
    time.sleep(0.2)  # stands for slow work: a database, a file, another service
    with prices.lock:
        values = list(prices.table.values())
    return {"count": len(values), "average": round(sum(values) / len(values), 2)}
```

## Status

([The ideas](../rmp/status.md).) `@server.status` registers the status
handler, which takes no arguments and returns a `ServiceStatus`.
`ServiceStatus.ok`, `.warn`, and `.error` take the summary and the
service's own fields as keywords:

<!-- example: dev/examples/python/prices_server.py#status -->
```python
@server.status
def status() -> ServiceStatus:
    with prices.lock:
        count, age = len(prices.table), time.monotonic() - prices.changed
    if age > STALE_AFTER:
        return ServiceStatus.warn(f"prices stale: no change for {age:.0f}s", symbols=count, age_secs=round(age))
    return ServiceStatus.ok(f"{count} prices, changed {age:.0f}s ago", symbols=count, age_secs=round(age))
```

A status handler that raises, or returns something else, gives
`handler_failed`. Use `server.status(fn, slow=True)` for one that waits.

`client.status()` returns the `ServiceStatus` (`level`, `summary`,
`fields`), or raises `RmpError`: `unknown_topic` if the service has no
`status` topic, `invalid_status` if its answer has no valid level.

<!-- example: dev/examples/python/prices_client.py#status -->
```python
def show_status(client: Client) -> None:
    try:
        st = client.status()
    except RmpError as e:
        if e.code != "unknown_topic":
            raise
        print("PRICES has no status topic")
        return
    print(f"status: {st.level} {st.summary} {st.fields}")
```

## TLS and secrets

([The ideas](../../rmp/tls-and-secrets.md).) By name, both come from `rata
install`'s settings, on both ends. Written out:

- Client: `tls="default"` trusts the system's authorities and `ca.crt` in
  `own_ca_dir`; `tls="/path/ca.crt"` trusts only that file's;
  `tls="plain"` turns TLS off. `secret` is the secret's text (the first
  one in the file: `read_secrets(path)[0]`; see [Connecting](#connecting)).
- Client: `client_tls(ca_file=None, own_dir=None)` makes a `ClientTls`
  for `tls=` from the same choices, ready to reuse (`"default"` and file
  paths are kept loaded too, while their files are unchanged).
- Server: `ServerOptions(tls=server_tls(cert_file, key_file), secrets=[(name,
  text), ...])`. `server_tls` makes a `ServerTls` from PEM files; `name`
  is what `req.secret` reports. A server with TLS still serves plain
  connections from this machine. Options from `for_service` also pick up
  new certificates and secrets after `rata install`, from the next
  connection on.

## Testing

([The ideas](../rmp/testing.md).) `test_prices.py` starts the server in
each test, on a free port with no TLS or secret, and checks each topic
through a client:

<!-- example: dev/examples/python/test_prices.py#test -->
```python
class PricesTest(unittest.TestCase):
    def setUp(self) -> None:
        # Port 0: the system picks a free port. No TLS and no secret.
        self.prices = Prices()
        self.server = make_server(ServerOptions(service="PRICES", listen=["127.0.0.1:0"]), self.prices)
        self.server.start()
        self.client = Client.connect(ClientOptions("127.0.0.1", self.server.port()))

    def tearDown(self) -> None:
        self.client.close()
        self.server.stop()

    def test_price(self) -> None:
        reply = self.client.request("price", "AAPL")
        self.assertEqual(reply.status, "ok")
        self.assertEqual(reply.content, {"symbol": "AAPL", "price": 187.5})

    def test_unknown_symbol(self) -> None:
        reply = self.client.request("price", "XYZ")
        self.assertEqual(reply.status, "error")
        self.assertEqual(reply.error[0].code, "unknown_symbol")

    def test_big_move_needs_confirming(self) -> None:
        change = {"symbol": "AAPL", "price": 250}
        reply = self.client.request("set", change)
        self.assertEqual((reply.status, [i.code for i in reply.error]), ("warn", ["big_move"]))
        self.assertEqual(self.client.request("price", "AAPL").content["price"], 187.5)  # unchanged

        reply = self.client.request("set", change, ignore=["big_move"])
        self.assertEqual(reply.status, "ok")
        self.assertEqual(self.client.request("price", "AAPL").content["price"], 250)

    def test_status(self) -> None:
        self.assertEqual(self.client.status().level, "ok")
        self.prices.changed = time.monotonic() - STALE_AFTER - 1
        st = self.client.status()
        self.assertEqual(st.level, "warn")
        self.assertIn("stale", st.summary)
```

```sh
cd dev/examples/python
python -m unittest test_prices
```

`make_server` builds the server without starting it or reading `$RATA`,
which is what lets the tests run it with their own options and state.

## Running under rata

([The ideas](../rmp/running-under-rata.md).) The program takes its settings
by name, starts the server, and waits for `rata stop`:

<!-- example: dev/examples/python/prices_server.py#main -->
```python
def main() -> None:
    server = make_server(ServerOptions.for_service("PRICES"))  # settings from $RATA

    stop = threading.Event()
    signal.signal(signal.SIGTERM, lambda *_: stop.set())  # `rata stop` on Unix
    if hasattr(signal, "SIGBREAK"):
        signal.signal(signal.SIGBREAK, lambda *_: stop.set())  # `rata stop` on Windows

    server.start()
    print(f"PRICES serving on port {server.port()}", flush=True)
    try:
        while not stop.wait(1):  # a timeout, so Windows delivers signals
            pass
    except KeyboardInterrupt:
        pass
    server.stop()  # clients get an abort with `shutdown`
```

In `$RATA/core/cfg/service.toml`, with the program copied to
`$RATA/bin`:

```toml
[[service]]
name   = "PRICES"
start  = ["python3", "${RATA}/bin/prices_server.py"]
port   = 7770
secret = "prices.secret"
```

- `python3` must be on `PATH` for rata, with `rata-dev` installed. A
  virtual environment's Python, given by its full path, keeps the service's
  packages its own.
- **macOS:** the python.org and Homebrew builds of Python re-launch
  themselves as `…/Python.app/Contents/MacOS/Python`, so the process
  doesn't match `start`, and `rata start` reports `FAILED`. Add
  `psline = ["Python", "${RATA}/bin/prices_server.py"]`.

Then `rata secret $RATA/core/private/prices.secret`, `rata install`, and
`rata start PRICES`. `rmp test PRICES status` and `rata status -v PRICES`
show its status.

## In a cluster

([The ideas](../rmp/following-the-primary.md).) In a cluster, a client
connected by name to a service with a `run_in`, such as PRICES with
`run_in = ["primary"]`, follows the primary: `ClientOptions.for_service`
sets `want` to `"primary"`, lists the service's other nodes in
`alternates`, and sets `reconnect_timeout`. Connecting tries each place
until one says it is PRIMARY, and `client.node`, a `NodeInfo` (`cluster`,
`node`, `state`, `epoch`, `primary`), says which answered; it is None
outside a cluster. The client's `main` calls this first:

<!-- example: dev/examples/python/prices_client.py#node -->
```python
def show_node(client: Client) -> None:
    """Which node's copy of PRICES answers, in a cluster."""
    node = client.node
    if node is None:
        print("PRICES isn't in a cluster")
    else:
        print(f"PRICES on {node.node} ({node.state}, epoch {node.epoch})")
```

With those options, an `AsyncClient` follows the primary across
failovers (its `follows` is True): when its connection ends, or a reply
says `not_primary`, it connects again on its own thread; requests in
flight fail and are never sent again, and new ones wait up to
`reconnect_timeout` seconds (then `no_primary`). A blocking `Client`
reconnects at its next request: the request that failed doesn't end it.
`opts.local_only()` gives options for this node's copy only, whatever
its state. Options written by hand set `want` (`"primary"`, `"local"`,
`"any"`, or None, the type `rata.rmp.Want`), `alternates` (host and port
pairs), `min_epoch`, and `reconnect_timeout` (seconds, or None for no
reconnecting) themselves.

A server started with `ServerOptions.for_service` in a cluster install
follows its node's state, reports it to clients, and refuses those that
want the primary while its node isn't. A topic that only the primary may
serve says so with `server.primary_only`, after it is added and before
the server starts:

<!-- example: dev/examples/python/prices_server.py#primary-only -->
```python
# In a cluster, only the primary's copy changes prices: on any other
# node, `set` answers `not_primary`, and a client that follows the
# primary connects to it. Outside a cluster, this changes nothing.
server.primary_only("set")
```

## API summary

| | |
|---|---|
| `Client.connect(opts)`, `Client.connect_service(name, rata=None)` | Connect directly, or by name from `$RATA` (or `rata`) |
| `client.request(topic, content=…, ignore=[…])` | Send and wait: a `Reply` |
| `client.send(topic, id=…, content=…, ignore=[…])`, `client.recv()` | Several in flight; replies in any order |
| `client.status()` | The service's `ServiceStatus` |
| `client.close()` | Close (or use `with`) |
| `AsyncClient` | The same, awaited (and `async with`); many `request`s at once, as with `asyncio.gather` |
| `ClientOptions(host, port, tls=…, own_ca_dir=…, secret=…, …)`, `ClientOptions.for_service(name)` | How to connect |
| `read_secrets(path)` | The secrets in a `.secret` file; a client proves the first |
| `Server(options)`, `server.start()`, `server.stop()`, `server.port()` | Run a server (or use `with`) |
| `@server.topic(name, slow=False)` | Register a handler: `Request` → value or `Reply` |
| `@server.status`, `server.status(fn, slow=True)` | Register the status handler: `() → ServiceStatus` |
| `ServerOptions(service, listen=[…], tls=…, secrets=[…], …)`, `ServerOptions.for_service(name)` | How to serve |
| `req.content`, `req.content_json`, `req.ignore`, `req.secret`, `req.checks()` | The request, in a handler |
| `checks.warn(code, msg, detail)`, `checks.error(…)`, `checks.finish()` | Collect problems; `None` or the reply |
| `Reply.ok(content)`, `Reply.raw(json_text)`, `Reply.failure(code, msg, detail)`, `Reply.issues([…])` | Replies a handler returns |
| `ServiceStatus.ok/warn/error(summary, **fields)` | A status |
| `Level`, `LEVELS`, `IssueLevel` | The level names (`"ok"`, `"warn"`, `"error"`), as types and in order |
| `Handler`, `StatusHandler` | The handlers' types, for annotations |
| `RmpError` (`code`, `message` and `detail`), a `rata.Error` | Every failure a client raises |
| `client_tls(…)`, `server_tls(cert, key)` | TLS settings: `ClientTls`, `ServerTls` |
| `new_secret()`, `proof(secret, nonce)` | A new secret's text; the proof a client sends |
| `IdGen(prefix=None, partition=None)`, `default_id_prefix(user=None)` | Generated request ids |
| `ClientOptions(…, want=…, alternates=[…], min_epoch=…, reconnect_timeout=…)`, `opts.local_only()`; `client.node`, `async_client.node`, `async_client.follows` | In a cluster: which node's copy, where else it is, reconnecting; which node answered (a `NodeInfo`, or None) |
| `server.primary_only(name)` | In a cluster: a topic only the primary serves |

<!-- nav -->
[← 60. Evaluating REX](rex.md) · [Contents](../../README.md) · [62. Getting started with JavaScript →](../js/getting-started.md)
<!-- /nav -->
