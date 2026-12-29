# 43. RMP in Rust

<!-- nav -->
[← 42. Embedding REX](embedding-rex.md) · [Contents](../../README.md) · [44. Getting started with C →](../c/getting-started.md)
<!-- /nav -->

RMP is one feature of the `rata` crate. With the `rmp` feature, its
`rmp` module (`rata::rmp`) has a blocking client and a server whose
network thread serves every connection. [Getting started with
Rust](getting-started.md) sets up a project with it, and its first
program is a client; [The rata crate](crate.md) covers the rest of the
library.

This chapter builds the PRICES example service and its client; the
chapters of [RMP in depth](../rmp/prices.md) explain the ideas
behind each section, and each section here links to its chapter there.

The complete programs are in
[dev/examples/rust](../../../dev/examples/rust): `quickstart.rs`, `prices.rs`
(the service's state, topics, and tests), `prices_server.rs`, and
`prices_client.rs`. In this repository, they are the examples
`rmp-quickstart`, `prices-server`, and `prices-client`
(`cargo run --example prices-client`).

## A first service

A service with one topic, run by hand:

<!-- example: dev/examples/rust/quickstart.rs#server -->
```rust
use rata::rmp::server::{self, Reply, ServerOptions, Topics};

let mut topics = Topics::new();
topics.add("hello", |req| match req.content::<String>() {
    Ok(name) => Reply::json(&format!("hello, {name}")),
    Err(invalid) => invalid, // the content isn't a string: invalid_content
})?;
let opts = ServerOptions {
    service: "HELLO".into(),
    listen: vec![SocketAddr::from(([127, 0, 0, 1], port))],
    ..ServerOptions::default()
};
let server = server::start(opts, topics)?; // serves on its own thread until server.stop()
```

And a client for it:

<!-- example: dev/examples/rust/quickstart.rs#client -->
```rust
use rata::rmp::client::{Client, ClientOptions};

let mut client = Client::connect(ClientOptions::new("127.0.0.1", port))?;
let reply = client.request("hello", Some("world"))?;
println!("{} {}", reply.status.as_str(), reply.content::<String>()?); // ok hello, world
client.close();
```

The rest of this chapter builds something closer to a real service.

## Connecting

([The ideas](../rmp/connecting.md).) By name, with the settings `rata
install` wrote for PRICES:

<!-- example: dev/examples/rust/prices_client.rs#connect -->
```rust
/// Connect to PRICES with its settings from the rata install in $RATA:
/// host, port, TLS, and the secret to prove.
fn connect() -> Result<Client, rmp::Error> {
    Client::connect_service("PRICES")
}
```

`Client::connect_service(name)` reads the rata install `$RATA` names,
finds the service in its `work/cfg/service.toml` (a local service with a
port, reached over loopback, or a remote one), and connects with its
host, port, TLS, secret, and timeouts. Names match as `rata` commands
match them: exactly, or case-insensitively when that is unique. Its
error is the `rata::rmp::Error` every client call returns: a problem
with the install or the name (`RATA` not set, the service not
configured, or one with no port) has the code `invalid_argument` and a
message saying what is missing. `ClientOptions::for_service(name)` gives
the options without connecting, to change some first;
`Client::connect_service_in(&rata, name)` and
`ClientOptions::for_service_in(&rata, name)` take the install
(`rata::Rata::from_path(dir)`) instead of reading `$RATA`.

Directly, with the options written out. This connects to the same
service; the TLS and secret settings are what connecting by name would
have used:

<!-- example: dev/examples/rust/prices_client.rs#connect-direct -->
```rust
/// The same connection, with the options written out.
fn connect_direct(port: u16) -> Result<Client, Box<dyn Error>> {
    let root = PathBuf::from(std::env::var_os("RATA").ok_or("RATA is not set")?);
    let public = root.join("work").join("public");
    let mut opts = ClientOptions::new("localhost", port);
    // The OS's authorities, plus this install's own (ca.crt in `public`).
    opts.tls = Some(setup::client_tls(Trust::Default(&public))?);
    // A client proves the first secret in the file.
    opts.secret = Some(auth::read_secret(&root.join("work/private/prices.secret"))?);
    opts.request_timeout = Duration::from_secs(5);
    Ok(Client::connect(opts)?)
}
```

`ClientOptions::new(host, port)` gives no TLS, no secret, 5 s to connect,
and 10 s per request. Its fields are public: `host`, `port`, `tls` (an
`Arc<rustls::ClientConfig>`, or `None` for plain), `secret` (the secret's
text, `rmp1_…`), `connect_timeout`, `request_timeout`, `max_message`,
`tuning` (TCP settings, such as `nodelay`), and `partition` (for generated
ids).

`client.close()` closes the connection politely; dropping a `Client`
closes it without the close message. Every call takes `&mut self`, so a
client is used from one thread at a time; to share one, put it in a
`Mutex`, or use a `SharedClient` instead.

`rata::rmp::shared::SharedClient` is a client that many threads use at
once: a thread of its own does the connection's reading and writing, and
hands each reply to the request waiting for its id, so a slow reply holds up no other
request. `SharedClient::connect(opts)` (or `connect_service(name)`, or
`from_client(client)`) connects as `Client` does; `c.request(topic,
&ignore, content)` takes `&self` and waits up to the request timeout;
`c.request_then(topic, &ignore, content, f)` returns the id at once and
calls `f` with the reply (or the error that ended the connection) on the
client's thread, which is how an event loop waits without a thread per
request, and `c.cancel(&id)` stops waiting; `c.send` and `c.recv` work
alongside, with `c.on_unclaimed(f)` to have replies no request waits for
passed to `f`.

The same thread writes: `request`, `request_then`, and `send` only queue
the message, so a caller (an event loop's thread, say) never waits for
the network, even when the server is slow to read and the socket's send
buffer is full. Messages go out in the order they were queued. The
thread's socket is non-blocking (mio, as the server's): it waits only for
the socket to be ready or for a caller to wake it, never inside a read
or a write, so closing takes a bounded time on every platform. A function
given to `request_then` or `on_unclaimed` runs on that thread, so it must
be quick: the client reads and writes nothing until it returns. The queue has no limit of its own, as with
Node's and asyncio's sockets: a server takes it as fast as it reads, and
the server's `max_inflight` bounds how many requests it is worth sending
before reading replies. A write that makes no progress for the request
timeout ends the connection with `timeout`. `c.close()` still sends what
is queued, then the WebSocket close, and waits for the server to close
its side, at most 2 seconds in all; called from a reply's function, it
returns at once and the client's thread finishes the close. When the connection ends, by a read or a write
failing, every waiting request fails with the same error, and so does
every later call. Python's `AsyncClient` and the Node and Java clients
are built on it.

## Sending requests

([The ideas](../rmp/sending-requests.md).) `client.request(topic,
content)` sends a request and waits for its reply. The content is
`Option<&T>` for any `T: Serialize`: `Some("AAPL")`, `Some(&json!({...}))`,
or `None::<&()>` for none (or `request::<()>(topic, None)`).

<!-- example: dev/examples/rust/prices_client.rs#price -->
```rust
fn show_price(client: &mut Client, symbol: &str) -> Result<(), Box<dyn Error>> {
    let reply = client.request("price", Some(symbol))?;
    match reply.status {
        Status::Ok => println!("{symbol}: {}", reply.content::<Quote>()?.price),
        _ => print_issues(symbol, &reply.error),
    }
    Ok(())
}

fn print_issues(what: &str, issues: &[Issue]) {
    for issue in issues {
        println!(
            "{what}: {}: {} ({})",
            issue.level, issue.message, issue.code
        );
    }
}
```

A `Reply` has `status` (`Status::Ok`, `Warn`, or `Error`), `error` (a
`Vec<Issue>`: `level`, `code`, `message`, `detail`), `topic`, and `id`.
`reply.content::<T>()` parses the content as any `T: Deserialize` (a
missing content parses as `null`); `content_raw()` gives the JSON text.
`Status` and `msg::Level` (an issue's level: `Warn` or `Error`) print as
their wire names, and `as_str()` gives them as `&'static str`.

To have several requests in flight, `send` them, then `recv` the replies,
which come back in any order. Each request gets an id of its own; here,
the symbol. `send` takes an `Outgoing` whose content is already JSON
(`serde_json::value::to_raw_value`); requests are queued, and go out at
the next `recv` (or `send_now`):

<!-- example: dev/examples/rust/prices_client.rs#pipeline -->
```rust
/// Send every request first, then read the replies. They may come back in
/// any order, so each request gets its own id.
fn show_prices(client: &mut Client, symbols: &[&str]) -> Result<(), Box<dyn Error>> {
    for symbol in symbols {
        let content = to_raw_value(symbol)?;
        client.send(&Outgoing {
            topic: "price",
            id: Some(symbol),
            ignore: &[],
            content: Some(&content),
        });
    }
    let mut prices = BTreeMap::new();
    for _ in symbols {
        let reply = client.recv()?;
        let price = match reply.status {
            Status::Ok => Some(reply.content::<Quote>()?.price),
            _ => None,
        };
        prices.insert(reply.id.unwrap_or_default(), price);
    }
    let shown: Vec<String> = symbols
        .iter()
        .map(|s| match prices.get(*s) {
            Some(Some(p)) => format!("{s} {p}"),
            _ => format!("{s} none"),
        })
        .collect();
    println!("{}", shown.join(", "));
    Ok(())
}
```

Anything that keeps a request from getting a reply (no connection, a
wrong secret, a timeout, the service stopping) returns
`Err(rmp::Error)`, whose `code` is one of those in
[Errors a client sees](../../reference/rmp-errors.md) and whose `Display` is
"message (code)". Replies with status `warn` or `error` are `Ok`: they are
answers. The client's `main`:

<!-- example: dev/examples/rust/prices_client.rs#main -->
```rust
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("PRICES: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), Box<dyn Error>> {
    let mut client = match args.iter().position(|a| a == "--direct") {
        Some(i) => connect_direct(args.get(i + 1).ok_or("--direct PORT")?.parse()?)?,
        None => connect()?,
    };
    show_node(&client);
    show_price(&mut client, "AAPL")?;
    show_price(&mut client, "XYZ")?;
    set_price(
        &mut client,
        "AAPL",
        250.0,
        args.iter().any(|a| a == "--yes"),
    )?;
    show_prices(&mut client, &["AAPL", "MSFT", "NVDA"])?;
    let report = client.request::<()>("report", None)?;
    println!(
        "report: {}",
        report.content_raw().map_or("none", |c| c.get())
    );
    show_status(&mut client)?;
    client.close();
    Ok(())
}
```

There is no async client. In async code, run the blocking client on a
thread of its own (such as tokio's `spawn_blocking`), one connection per
thread.

## Serving topics

([The ideas](../rmp/serving-topics.md).) The service's state, which every
handler shares, is behind a lock, because handlers run on several threads
at once:

<!-- example: dev/examples/rust/prices.rs#state -->
```rust
/// The service's state. Handlers run on several threads at once, so it is
/// shared behind a lock: `Arc<Mutex<Prices>>`.
pub struct Prices {
    pub table: BTreeMap<String, f64>,
    pub changed: Instant,
}

impl Prices {
    pub fn new() -> Arc<Mutex<Prices>> {
        let table = [("AAPL", 187.5), ("MSFT", 410.25), ("NVDA", 129.0)];
        Arc::new(Mutex::new(Prices {
            table: table.map(|(s, p)| (s.to_string(), p)).into(),
            changed: Instant::now(),
        }))
    }
}
```

A server takes `ServerOptions` and `Topics`. In the service, the options
come from `rata install`'s settings, by name (see
[Running under rata](#running-under-rata)); in tests, they are written
out. `ServerOptions::for_service(name)` reads `$RATA` as
`Client::connect_service` does, and fails the same way, with
`invalid_argument`, if the service isn't configured, is remote, or has
no port (`for_service_in(&rata, name)` takes the install). Its `server`,
the program name the `info` topic reports, is the library's; set your
own with struct update syntax:

<!-- example: dev/examples/rust/prices_server.rs#server -->
```rust
// The settings from $RATA: where to listen, TLS, secrets, and limits.
let opts = ServerOptions {
    server: prices::SERVER.into(), // what `info` reports
    ..ServerOptions::for_service("PRICES")?
};
let state = Prices::new();
let server = server::start(opts, prices::topics(&state)?)?;
```

`topics.add(name, handler)` registers a handler: a closure that is `Fn(&Request)
-> Reply + Send + Sync + 'static`, so it moves in what it needs (here, a
clone of the `Arc`). A `Request` has `content::<T>()` (the content parsed
as `T`, or the `invalid_content` reply to return), `content_raw()`,
`ignored_codes()`, `secret()` (the name of the secret file the client
proved, or `None`), `id()`, `topic()`, and `peer()`. A handler returns
`Reply::json(&value)` for an `ok` reply, `Reply::ok()` for one with no
content, `Reply::error(code, message)` for one error,
`Reply::error_with_detail(code, message, detail)` for one with `detail`
(any `Serialize` value, such as `json!({...})`), or
`Reply::issues(vec![...])` for several (`Issue::error(code, message)`,
`Issue::warn(…)`, each with `.with_detail(value)` if it has detail):

<!-- example: dev/examples/rust/prices.rs#price -->
```rust
let state = Arc::clone(prices);
topics.add("price", move |req| {
    let Ok(symbol) = req.content::<String>() else {
        return Reply::error("invalid_content", r#"send a symbol, such as "AAPL""#);
    };
    let Some(price) = state.lock().unwrap().table.get(&symbol).copied() else {
        let msg = format!("no price for {symbol}");
        return Reply::error_with_detail("unknown_symbol", msg, json!({"symbol": symbol}));
    };
    Reply::json(&json!({"symbol": symbol, "price": price}))
})?;
```

`add` returns an error for a name that isn't valid, is built in (`info`,
`ping`), or is taken. A handler that panics gives the client a
`handler_failed` reply, and the server goes on; a `Mutex` it held is then
poisoned, so the next `lock().unwrap()` panics too. `server::start(opts,
topics)` listens and returns a `ServerHandle`; the server runs on its own
thread until `handle.stop()`, or until the handle is dropped.

## Warnings and errors

([The ideas](../rmp/warnings-and-errors.md).) `req.checks()` collects
problems with `warn(code, message)`, `error(code, message)`, their
`warn_with_detail` and `error_with_detail` forms (with a third argument,
the detail), and `push(issue)`; `finish()` returns `Ok(())` if the
request may go ahead, or `Err(reply)` with the reply to return: every
error, and every warning the client didn't ignore.

<!-- example: dev/examples/rust/prices.rs#set -->
```rust
let state = Arc::clone(prices);
topics.add("set", move |req| {
    // `Change` is {"symbol": String, "price": f64}, with serde's Deserialize.
    let change = match req.content::<Change>() {
        Ok(c) if c.price > 0.0 => c,
        _ => {
            let msg = r#"send {"symbol": ..., "price": ...} with a positive price"#;
            return Reply::error("invalid_content", msg);
        }
    };
    let (symbol, new) = (change.symbol, change.price);
    let mut checks = req.checks();
    let mut prices = state.lock().unwrap();
    match prices.table.get(&symbol).copied() {
        None => {
            checks.warn("new_symbol", format!("{symbol} has no price yet"));
        }
        Some(old) if (new - old).abs() / old > 0.10 => {
            let pct = (new - old).abs() / old * 100.0;
            checks.warn(
                "big_move",
                format!("{symbol} moves {pct:.0}%, from {old} to {new}"),
            );
        }
        Some(_) => {}
    }
    if let Err(stop) = checks.finish() {
        return stop; // errors, or warnings the client didn't ignore
    }
    prices.table.insert(symbol.clone(), new);
    prices.changed = Instant::now();
    Reply::json(&json!({"symbol": symbol, "price": new}))
})?;
```

The client shows the warnings and, if the user agrees, sends the request
again with their codes, through `request_ignoring`:

<!-- example: dev/examples/rust/prices_client.rs#set -->
```rust
fn set_price(
    client: &mut Client,
    symbol: &str,
    price: f64,
    confirmed: bool,
) -> Result<bool, Box<dyn Error>> {
    let content = json!({"symbol": symbol, "price": price});
    let mut reply = client.request("set", Some(&content))?;
    if reply.status == Status::Warn {
        // Not carried out. If the user agrees, send it again, ignoring the warnings.
        print_issues(symbol, &reply.error);
        if !confirmed {
            return Ok(false);
        }
        let codes: Vec<&str> = reply.error.iter().map(|i| i.code.as_str()).collect();
        reply = client.request_ignoring("set", &codes, Some(&content))?;
    }
    if reply.status != Status::Ok {
        print_issues(symbol, &reply.error);
        return Ok(false);
    }
    println!("{symbol}: set to {}", reply.content::<Quote>()?.price);
    Ok(true)
}
```

## Slow work

([The ideas](../rmp/slow-work.md).) One network thread reads every
connection and runs the handlers added with `add` there, so while one
runs, no other client is served: those must be quick. `add_slow` runs a
handler on a pool of `workers` threads (2 by default) instead, so a slow
`report` holds up no one:

<!-- example: dev/examples/rust/prices.rs#report -->
```rust
let state = Arc::clone(prices);
topics.add_slow("report", move |_req| {
    thread::sleep(Duration::from_millis(200)); // stands for slow work: a database, a file, another service
    let prices = state.lock().unwrap();
    let count = prices.table.len();
    let average = prices.table.values().sum::<f64>() / count as f64;
    Reply::json(&json!({"count": count, "average": (average * 100.0).round() / 100.0}))
})?;
```

`server::start` fails if there are slow topics and `workers` is 0.

`add_deferred` is for handlers that do their work elsewhere, such as on
an event loop of their own: its function is called on the network thread
with the request and a `server::Deferred`, and must return at once; the
reply goes out when `deferred.reply(reply)` is called, from any thread (a
`Deferred` dropped without a reply answers `handler_failed`). rata-dev
for Node and Java serve their topics this way.

A slow request counts toward its connection's `max_inflight` (64 by
default) while it waits for a worker or runs; a deferred one, from when
its function is called until its `Deferred` is answered or dropped.
Beyond that, the network thread answers `busy` itself. Quick handlers
never count.

## Status

([The ideas](../rmp/status.md).) `topics.add_status(f)` registers the
status handler: `f` takes no arguments and returns a `ServiceStatus`.
`ServiceStatus::ok`, `warn`, and `error` take the summary; `.field(name,
value)` adds the service's own fields:

<!-- example: dev/examples/rust/prices.rs#status -->
```rust
let state = Arc::clone(prices);
topics.add_status(move || {
    let prices = state.lock().unwrap();
    let (count, age) = (prices.table.len(), prices.changed.elapsed());
    let secs = age.as_secs_f64();
    let status = if age > STALE_AFTER {
        ServiceStatus::warn(format!("prices stale: no change for {secs:.0}s"))
    } else {
        ServiceStatus::ok(format!("{count} prices, changed {secs:.0}s ago"))
    };
    status
        .field("symbols", count)
        .field("age_secs", secs.round() as u64)
})?;
```

`add_status` runs `f` on the network thread; use `add_status_slow` for
one that waits.

`client.status()` returns the `ServiceStatus` (`level`, a
`status::Level`; `summary`; `fields`, a JSON map), or an error:
`unknown_topic` if the service has no `status` topic, `invalid_status` if
its answer has no valid level.

<!-- example: dev/examples/rust/prices_client.rs#status -->
```rust
fn show_status(client: &mut Client) -> Result<(), Box<dyn Error>> {
    match client.status() {
        Ok(st) => {
            let fields = serde_json::Value::Object(st.fields);
            println!("status: {} {} {fields}", st.level, st.summary);
        }
        Err(e) if e.code == msg::code::UNKNOWN_TOPIC => println!("PRICES has no status topic"),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
```

## TLS and secrets

([The ideas](../../rmp/tls-and-secrets.md).) By name, both come from `rata
install`'s settings, on both ends. Written out:

- Client: `opts.tls = Some(setup::client_tls(Trust::Default(&public))?)`
  trusts the system's authorities and `ca.crt` in `public`;
  `Trust::File(&path)` trusts only that file's; `None` turns TLS off.
  `opts.secret` is the secret's text: `auth::read_secret(&path)?` reads
  the first one in a `.secret` file, the one a client proves.
- Server: `ServerOptions { tls: Some(setup::server_tls_files(&cert,
  &key)?), secrets: auth::read_secrets(&path)?, .. }`.
  `server_tls_files` makes the `rustls::ServerConfig` from PEM files;
  `read_secrets` reads every secret in the file, each named by the file's
  name, which is what `req.secret()` reports (`auth::parse_secrets(name,
  &text)` reads them from text). Both fail with `invalid_argument` if
  the file can't be read or holds no valid secret. With TLS, the server
  still accepts plain connections from the same machine.

`auth::new_secret()` makes a new secret's text.

## Testing

([The ideas](../rmp/testing.md).) The tests, at the end of `prices.rs`,
start the server in each test on a free port with no TLS or secret, and
check each topic through a client:

<!-- example: dev/examples/rust/prices.rs#test -->
```rust
#[cfg(test)]
mod tests {
    use super::*;
    use rata::rmp::client::{Client, ClientOptions};
    use rata::rmp::msg::Status;
    use rata::rmp::server::{self, ServerHandle, ServerOptions};
    use rata::rmp::status::Level;
    use serde_json::Value;

    /// Start PRICES on a free port (port 0: the system picks one), with no
    /// TLS and no secret, and connect a client to it.
    pub fn start() -> (Arc<Mutex<Prices>>, ServerHandle, Client) {
        let prices = Prices::new();
        let opts = ServerOptions {
            service: "PRICES".into(),
            server: SERVER.into(),
            listen: vec!["127.0.0.1:0".parse().unwrap()],
            ..ServerOptions::default()
        };
        let server = server::start(opts, topics(&prices).unwrap()).unwrap();
        let port = server.local_addrs()[0].port();
        let client = Client::connect(ClientOptions::new("127.0.0.1", port)).unwrap();
        (prices, server, client)
    }

    #[test]
    fn price() {
        let (_prices, _server, mut client) = start(); // the server stops when dropped
        let reply = client.request("price", Some("AAPL")).unwrap();
        assert_eq!(reply.status, Status::Ok);
        let content: Value = reply.content().unwrap();
        assert_eq!(content, json!({"symbol": "AAPL", "price": 187.5}));
    }

    #[test]
    fn unknown_symbol() {
        let (_prices, _server, mut client) = start();
        let reply = client.request("price", Some("XYZ")).unwrap();
        assert_eq!(reply.status, Status::Error);
        assert_eq!(reply.error[0].code, "unknown_symbol");
    }

    #[test]
    fn big_move_needs_confirming() {
        let (_prices, _server, mut client) = start();
        let change = json!({"symbol": "AAPL", "price": 250});
        let reply = client.request("set", Some(&change)).unwrap();
        assert_eq!(reply.status, Status::Warn);
        assert_eq!(reply.error[0].code, "big_move");
        let price = |c: &mut Client| {
            let reply = c.request("price", Some("AAPL")).unwrap();
            reply.content::<Value>().unwrap()["price"].as_f64().unwrap()
        };
        assert_eq!(price(&mut client), 187.5); // unchanged

        let reply = client
            .request_ignoring("set", &["big_move"], Some(&change))
            .unwrap();
        assert_eq!(reply.status, Status::Ok);
        assert_eq!(price(&mut client), 250.0);
    }

    #[test]
    fn status() {
        let (prices, _server, mut client) = start();
        assert_eq!(client.status().unwrap().level, Level::Ok);
        let long_ago = Instant::now().checked_sub(STALE_AFTER + Duration::from_secs(1));
        prices.lock().unwrap().changed = long_ago.unwrap();
        let st = client.status().unwrap();
        assert_eq!(st.level, Level::Warn);
        assert!(st.summary.contains("stale"), "{}", st.summary);
    }
}
```

```sh
cargo test --test rmp_examples   # in this repository; in yours, cargo test
```

`topics` builds the topics without reading `$RATA`, which is what lets
the tests run them with their own options and state. Dropping the
`ServerHandle` at the end of each test stops its server. Here,
`tests/rmp_examples.rs` includes `prices.rs` to run these tests, then runs
PRICES under rata in a scratch install, as below, with the client against
it.

## Running under rata

([The ideas](../rmp/running-under-rata.md).) The program takes its settings
by name, starts the server, and waits for `rata stop`:

<!-- example: dev/examples/rust/prices_server.rs#main -->
```rust
fn main() -> ExitCode {
    match serve() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("PRICES: {e}");
            ExitCode::FAILURE
        }
    }
}

fn serve() -> Result<(), Box<dyn Error>> {
    // `rata stop` sends SIGTERM on Unix and CTRL_BREAK on Windows. Catch
    // them (and ^C) first, so a stop while starting isn't lost.
    signal::catch_stop()?;

    // The settings from $RATA: where to listen, TLS, secrets, and limits.
    let opts = ServerOptions {
        server: prices::SERVER.into(), // what `info` reports
        ..ServerOptions::for_service("PRICES")?
    };
    let state = Prices::new();
    let server = server::start(opts, prices::topics(&state)?)?;
    println!("PRICES serving on {:?}", server.local_addrs());

    signal::wait_for_stop()?; // until `rata stop`
    server.stop(); // clients get an abort with `shutdown`
    println!("PRICES stopped");
    Ok(())
}
```

`rata::rmp::signal` catches what `rata stop` sends (SIGTERM on Unix,
CTRL_BREAK on Windows) and ^C (SIGINT, CTRL_C). `signal::catch_stop()`
starts catching them, so they no longer end the process; call it before
starting the server, so a stop while starting isn't lost.
`signal::wait_for_stop()` blocks until a stop is requested (at once if
one already was); `wait_for_stop_timeout(duration)` returns `true` for a
stop and `false` when the time is up, for a service with periodic work
between waits; `stop_requested()` checks without waiting; and
`request_stop()` asks for a stop from the program itself (a topic, or a
test). Without catching them, the process still ends, but clients see a
dropped connection instead of `shutdown`.

Build it with `cargo build --release`, and copy the program to
`$RATA/bin`. In `$RATA/core/cfg/service.toml`:

```toml
[[service]]
name   = "PRICES"
start  = "${RATA}/bin/prices-server"   # prices-server.exe on Windows
port   = 7770
secret = "prices.secret"
```

Then `rata secret $RATA/core/private/prices.secret`, `rata install`, and
`rata start PRICES`. `rmp test PRICES status` and `rata status -v PRICES`
show its status. The service reads its TLS certificate and secrets when
it starts and rereads them as clients connect after a `rata install`
changed them, so a new secret needs no restart.

## In a cluster

In a [cluster](../rmp/following-the-primary.md), a client connected by
name to a service with a `run_in`, such as PRICES with `run_in =
["primary"]`, follows the primary: `ClientOptions::for_service` sets
`want` to `Want::Primary`, lists the service's other nodes in
`alternates`, and sets `reconnect_timeout`. `Client::connect` tries each
place until one says it is PRIMARY, and `client.node()` says which
answered:

<!-- example: dev/examples/rust/prices_client.rs#node -->
```rust
/// Which node's copy of PRICES answers, in a cluster.
fn show_node(client: &Client) {
    match client.node() {
        Some(n) => println!("PRICES on {} ({}, epoch {})", n.node, n.state, n.epoch),
        None => println!("PRICES isn't in a cluster"),
    }
}
```

A `SharedClient` follows the primary across failovers: when its
connection ends, or a reply says `not_primary`, it connects again on a
thread of its own; requests in flight fail and are never sent again, and
new ones wait up to `reconnect_timeout` (then `no_primary`). A blocking
`Client` reconnects at its next request. `opts.local_only()` asks for
this node's copy only, whatever its state.

A server started with `ServerOptions::for_service` in a cluster install
follows its node's state (`opts.node`), reports it to clients, and
refuses those that want the primary while its node isn't. A topic that
only the primary may serve says so with `topics.primary_only`:

<!-- example: dev/examples/rust/prices.rs#primary-only -->
```rust
// In a cluster, only the primary's copy changes prices: on any other
// node, `set` answers `not_primary`, and a client that follows the
// primary connects to it. Outside a cluster, this changes nothing.
topics.primary_only("set")?;
```

## API summary

| | |
|---|---|
| `Client::connect(opts)` | Connect |
| `Client::connect_service(name)`, `Client::connect_service_in(&rata, name)` | Connect to a service by name, with its settings from `$RATA` (or `rata`) |
| `ClientOptions::for_service(name)`, `ClientOptions::for_service_in(&rata, name)` | Options for a service by name |
| `client.request(topic, Some(&content))`, `client.request_ignoring(topic, &[codes], …)` | Send and wait: a `Reply` |
| `client.send(&Outgoing { topic, id, ignore, content })`, `client.recv()` | Several in flight; replies in any order |
| `client.status()` | The service's `ServiceStatus` |
| `client.close()` | Close |
| `SharedClient::connect(opts)`, `c.request(…)`, `c.request_then(…, f)`, `c.cancel(id)`, `c.send(…)`, `c.recv()`, `c.on_unclaimed(f)`, `c.close()` | A client many threads use at once (`rata::rmp::shared`) |
| `ClientOptions::new(host, port)` and its fields | How to connect |
| `reply.status`, `reply.error`, `reply.id`, `reply.content::<T>()`, `reply.content_raw()` | A reply |
| `Topics::new()`, `topics.add(name, f)`, `topics.add_slow(name, f)` | Register handlers: `&Request` → `Reply` |
| `topics.add_status(f)`, `topics.add_status_slow(f)` | Register the status handler: `()` → `ServiceStatus` |
| `server::start(opts, topics)`, `handle.local_addrs()`, `handle.stop()` | Run a server (dropping the handle stops it too) |
| `ServerOptions { service, server, listen, tls, secrets, workers, .. }` | How to serve |
| `ServerOptions::for_service(name)`, `ServerOptions::for_service_in(&rata, name)` | Options for serving a local service by name |
| `opts.want`, `opts.alternates`, `opts.reconnect_timeout`, `opts.local_only()`; `client.node()`, `c.node()`, `c.follows()` | In a cluster: which node's copy, where else it is, reconnecting; which node answered |
| `topics.primary_only(name)`; `ServerOptions { node, close_on_role_change, .. }`, `setup::follow_node` | In a cluster: a topic only the primary serves; the node's state, for a server |
| `signal::catch_stop()`, `signal::wait_for_stop()`, `signal::wait_for_stop_timeout(d)`, `signal::stop_requested()`, `signal::request_stop()` | Wait for `rata stop` or ^C |
| `req.content::<T>()`, `req.content_raw()`, `req.ignored_codes()`, `req.secret()`, `req.checks()` | The request, in a handler |
| `checks.warn(code, msg)`, `checks.error(…)`, `checks.warn_with_detail(code, msg, detail)`, `checks.error_with_detail(…)`, `checks.push(issue)`, `checks.finish()` | Collect problems; `Ok(())` or `Err(reply)` |
| `Reply::json(&v)`, `Reply::ok()`, `Reply::raw(bytes)`, `Reply::error(code, msg)`, `Reply::error_with_detail(code, msg, detail)`, `Reply::issues(vec)` | Replies a handler returns |
| `Issue::error(code, msg)`, `Issue::warn(…)`, `issue.with_detail(v)` | Issues; `issue.level` and `reply.status` print as `warn`, `error`, `ok` |
| `ServiceStatus::ok/warn/error(summary).field(name, value)` | A status |
| `rmp::Error` (`code`, `message`) | Every failure a client or a by-name helper returns |
| `setup::client_tls(Trust::Default(&dir) / Trust::File(&path))`, `setup::server_tls_files(cert, key)` | rustls configurations |
| `auth::new_secret()`, `auth::read_secret(&path)`, `auth::read_secrets(&path)`, `auth::parse_secrets(name, &text)` | Secrets |

<!-- nav -->
[← 42. Embedding REX](embedding-rex.md) · [Contents](../../README.md) · [44. Getting started with C →](../c/getting-started.md)
<!-- /nav -->
