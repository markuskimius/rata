# 11. Rust

<!-- nav -->
[← 10. Running under rata](../concepts/running-under-rata.md) · [Contents](../README.md) · [12. C →](c.md)
<!-- /nav -->

The `rata` crate's `rmp` module (`rata::rmp`): a blocking client and a
server whose network thread serves every connection. This chapter builds the
PRICES example service and its client; [Part I](../README.md#part-i-concepts) explains
the ideas behind each section, and each section here links to its chapter
there.

The complete programs are in
[rmp/examples/rust](../../../rmp/examples/rust): `quickstart.rs`, `prices.rs`
(the service's state, topics, and tests), `prices_server.rs`, and
`prices_client.rs`. In this repository, they are the examples
`rmp-quickstart`, `prices-server`, and `prices-client`
(`cargo run --example prices-client`).

## Install

```sh
cargo add rata --no-default-features --features rmp
cargo add serde --features derive
cargo add serde_json
cargo add ctrlc --features termination   # for the server's stop signal
```

The `rmp` feature brings in TLS through rustls on aws-lc-rs, whose build
needs CMake and a C compiler. The library needs Rust 1.89 or later. To
connect to services by name, set `RATA` to the rata install (the folder
`rata init` made).

## Quick start

A service with one topic, run by hand:

<!-- example: rmp/examples/rust/quickstart.rs#server -->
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

<!-- example: rmp/examples/rust/quickstart.rs#client -->
```rust
use rata::rmp::client::{Client, ClientOptions};

let mut client = Client::connect(ClientOptions::new("127.0.0.1", port))?;
let reply = client.request("hello", Some("world"))?;
println!("{} {}", reply.status.as_str(), reply.content::<String>()?); // ok hello, world
client.close();
```

The rest of this chapter builds something closer to a real service.

## Connecting

([The ideas](../concepts/connecting.md).) By name, with the settings `rata
install` wrote for PRICES:

<!-- example: rmp/examples/rust/prices_client.rs#connect -->
```rust
/// Connect to PRICES with its settings from the rata install in $RATA:
/// host, port, TLS, and the secret to prove.
fn connect() -> Result<Client, Box<dyn Error>> {
    let rata = Rata::from_env()?;
    let cfg = Config::load(&rata)?;
    let opts = setup::client_options(&rata, &cfg, "PRICES")?;
    Ok(Client::connect(opts)?)
}
```

`Rata::from_env` reads `$RATA`; `Config::load` reads the install's
`work/cfg/service.toml`; `setup::client_options` finds PRICES there (a
local service with a port, or a remote one) and builds its
`ClientOptions`. Each step fails with a message saying what is missing.

Directly, with the options written out. This connects to the same
service; the TLS and secret settings are what connecting by name would
have used:

<!-- example: rmp/examples/rust/prices_client.rs#connect-direct -->
```rust
/// The same connection, with the options written out.
fn connect_direct(port: u16) -> Result<Client, Box<dyn Error>> {
    let root = PathBuf::from(std::env::var_os("RATA").ok_or("RATA is not set")?);
    let public = root.join("work").join("public");
    let secret_file = root.join("work").join("private").join("prices.secret");
    let mut opts = ClientOptions::new("localhost", port);
    // The OS's authorities, plus this install's own (ca.crt in `public`).
    opts.tls = Some(setup::client_tls(Trust::Default(&public))?);
    opts.secret = Some(first_secret(&secret_file)?);
    opts.request_timeout = Duration::from_secs(5);
    Ok(Client::connect(opts)?)
}

/// A client proves the first secret in a .secret file.
fn first_secret(path: &std::path::Path) -> Result<String, Box<dyn Error>> {
    let text = std::fs::read_to_string(path)?;
    let secrets = auth::parse_secrets("prices.secret", &text)?;
    Ok(secrets[0].text().to_string())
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
`Mutex`.

## Sending requests

([The ideas](../concepts/sending-requests.md).) `client.request(topic,
content)` sends a request and waits for its reply. The content is
`Option<&T>` for any `T: Serialize`: `Some("AAPL")`, `Some(&json!({...}))`,
or `None::<&()>` for none (or `request::<()>(topic, None)`).

<!-- example: rmp/examples/rust/prices_client.rs#price -->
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
        let level = match issue.level {
            Level::Warn => "warn",
            Level::Error => "error",
        };
        println!("{what}: {level}: {} ({})", issue.message, issue.code);
    }
}
```

A `Reply` has `status` (`Status::Ok`, `Warn`, or `Error`), `error` (a
`Vec<Issue>`: `level`, `code`, `message`, `detail`), `topic`, and `id`.
`reply.content::<T>()` parses the content as any `T: Deserialize` (a
missing content parses as `null`); `content_raw()` gives the JSON text.
`Status::as_str()` gives the wire name; `msg::Level`, an issue's level,
has no such method, so `print_issues` matches on it.

To have several requests in flight, `send` them, then `recv` the replies,
which come back in any order. Each request gets an id of its own; here,
the symbol. `send` takes an `Outgoing` whose content is already JSON
(`serde_json::value::to_raw_value`); requests are queued, and go out at
the next `recv` (or `send_now`):

<!-- example: rmp/examples/rust/prices_client.rs#pipeline -->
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
`Err(client::Error)`, whose `code` is one of those in
[Errors a client sees](../reference/client-errors.md) and whose `Display` is
"message (code)". Replies with status `warn` or `error` are `Ok`: they are
answers. The client's `main`:

<!-- example: rmp/examples/rust/prices_client.rs#main -->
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

([The ideas](../concepts/serving-topics.md).) The service's state, which every
handler shares, is behind a lock, because handlers run on several threads
at once:

<!-- example: rmp/examples/rust/prices.rs#state -->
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
out. `setup::server_options`'s last argument is the program name the
`info` topic reports:

<!-- example: rmp/examples/rust/prices_server.rs#server -->
```rust
// The settings from $RATA: where to listen, TLS, secrets, and limits.
let rata = Rata::from_env()?;
let cfg = Config::load(&rata)?;
let svc = cfg.lookup("PRICES")?;
let opts = setup::server_options(&rata, &cfg, svc, prices::SERVER)?;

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
content, `Reply::error(code, message)` for one error, or
`Reply::issues(vec![...])`; an `Issue` with `detail` is built as a struct:

<!-- example: rmp/examples/rust/prices.rs#price -->
```rust
let state = Arc::clone(prices);
topics.add("price", move |req| {
    let Ok(symbol) = req.content::<String>() else {
        return Reply::error("invalid_content", r#"send a symbol, such as "AAPL""#);
    };
    let Some(price) = state.lock().unwrap().table.get(&symbol).copied() else {
        let issue = Issue::error("unknown_symbol", format!("no price for {symbol}"));
        let detail = Some(json!({"symbol": symbol}));
        return Reply::issues(vec![Issue { detail, ..issue }]);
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

([The ideas](../concepts/warnings-and-errors.md).) `req.checks()` collects
problems with `warn(code, message)`, `error(code, message)`, and
`push(issue)` (for one with `detail`); `finish()` returns `Ok(())` if the
request may go ahead, or `Err(reply)` with the reply to return: every
error, and every warning the client didn't ignore.

<!-- example: rmp/examples/rust/prices.rs#set -->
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

<!-- example: rmp/examples/rust/prices_client.rs#set -->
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

([The ideas](../concepts/slow-work.md).) One network thread reads every
connection and runs the handlers added with `add` there, so while one
runs, no other client is served: those must be quick. `add_slow` runs a
handler on a pool of `workers` threads (2 by default) instead, so a slow
`report` holds up no one:

<!-- example: rmp/examples/rust/prices.rs#report -->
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

## Status

([The ideas](../concepts/status.md).) `topics.add_status(f)` registers the
status handler: `f` takes no arguments and returns a `ServiceStatus`.
`ServiceStatus::ok`, `warn`, and `error` take the summary; `.field(name,
value)` adds the service's own fields:

<!-- example: rmp/examples/rust/prices.rs#status -->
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

<!-- example: rmp/examples/rust/prices_client.rs#status -->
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

([The ideas](../concepts/tls-and-secrets.md).) By name, both come from `rata
install`'s settings, on both ends. Written out:

- Client: `opts.tls = Some(setup::client_tls(Trust::Default(&public))?)`
  trusts the system's authorities and `ca.crt` in `public`;
  `Trust::File(&path)` trusts only that file's; `None` turns TLS off.
  `opts.secret` is the secret's text (the first one in the file; see
  `first_secret` under [Connecting](#connecting)).
- Server: `ServerOptions { tls: Some(setup::server_tls_files(&cert,
  &key)?), secrets: auth::parse_secrets(name, &text)?, .. }`.
  `server_tls_files` makes the `rustls::ServerConfig` from PEM files;
  `name` is what `req.secret()` reports. With TLS, the server still
  accepts plain connections from the same machine.

`auth::new_secret()` makes a new secret's text.

## Testing

([The ideas](../concepts/testing.md).) The tests, at the end of `prices.rs`,
start the server in each test on a free port with no TLS or secret, and
check each topic through a client:

<!-- example: rmp/examples/rust/prices.rs#test -->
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

([The ideas](../concepts/running-under-rata.md).) The program takes its settings
by name, starts the server, and waits for `rata stop`:

<!-- example: rmp/examples/rust/prices_server.rs#main -->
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
    // `rata stop` sends SIGTERM on Unix and CTRL_BREAK on Windows; the
    // ctrlc crate, with its "termination" feature, catches both (and ^C).
    let (stop_tx, stop) = mpsc::channel();
    ctrlc::set_handler(move || {
        let _ = stop_tx.send(());
    })?;

    // The settings from $RATA: where to listen, TLS, secrets, and limits.
    let rata = Rata::from_env()?;
    let cfg = Config::load(&rata)?;
    let svc = cfg.lookup("PRICES")?;
    let opts = setup::server_options(&rata, &cfg, svc, prices::SERVER)?;

    let state = Prices::new();
    let server = server::start(opts, prices::topics(&state)?)?;
    println!("PRICES serving on {:?}", server.local_addrs());

    let _ = stop.recv(); // wait for `rata stop`
    server.stop(); // clients get an abort with `shutdown`
    Ok(())
}
```

The standard library can't catch signals; the `ctrlc` crate with its
`termination` feature catches SIGTERM (what `rata stop` sends on Unix),
CTRL_BREAK (what it sends on Windows), and ^C. Without a handler, the
process still ends, but clients see a dropped connection instead of
`shutdown`.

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

## API summary

| | |
|---|---|
| `Client::connect(opts)` | Connect |
| `setup::client_options(&rata, &cfg, name)` | Options for a service by name, from `Rata::from_env()` and `Config::load(&rata)` |
| `client.request(topic, Some(&content))`, `client.request_ignoring(topic, &[codes], …)` | Send and wait: a `Reply` |
| `client.send(&Outgoing { topic, id, ignore, content })`, `client.recv()` | Several in flight; replies in any order |
| `client.status()` | The service's `ServiceStatus` |
| `client.close()` | Close |
| `ClientOptions::new(host, port)` and its fields | How to connect |
| `reply.status`, `reply.error`, `reply.id`, `reply.content::<T>()`, `reply.content_raw()` | A reply |
| `Topics::new()`, `topics.add(name, f)`, `topics.add_slow(name, f)` | Register handlers: `&Request` → `Reply` |
| `topics.add_status(f)`, `topics.add_status_slow(f)` | Register the status handler: `()` → `ServiceStatus` |
| `server::start(opts, topics)`, `handle.local_addrs()`, `handle.stop()` | Run a server (dropping the handle stops it too) |
| `ServerOptions { service, server, listen, tls, secrets, workers, .. }`, `setup::server_options(&rata, &cfg, svc, program)` | How to serve |
| `req.content::<T>()`, `req.content_raw()`, `req.ignored_codes()`, `req.secret()`, `req.checks()` | The request, in a handler |
| `checks.warn(code, msg)`, `checks.error(…)`, `checks.push(issue)`, `checks.finish()` | Collect problems; `Ok(())` or `Err(reply)` |
| `Reply::json(&v)`, `Reply::ok()`, `Reply::raw(bytes)`, `Reply::error(code, msg)`, `Reply::issues(vec)` | Replies a handler returns |
| `ServiceStatus::ok/warn/error(summary).field(name, value)` | A status |
| `client::Error` (`code`, `message`) | Every failure a client returns |
| `setup::client_tls(Trust::Default(&dir) / Trust::File(&path))`, `setup::server_tls_files(cert, key)` | rustls configurations |
| `auth::new_secret()`, `auth::parse_secrets(name, &text)` | Secrets |

<!-- nav -->
[← 10. Running under rata](../concepts/running-under-rata.md) · [Contents](../README.md) · [12. C →](c.md)
<!-- /nav -->
