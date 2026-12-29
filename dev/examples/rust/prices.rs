//! PRICES: an example RMP service that keeps a table of prices. Its state
//! and topics, which `prices_server.rs` serves and the tests below test.
//! docs/develop/rust/rmp.md walks through it.

use rata::rmp::server::{Reply, Topics};
use rata::rmp::status::ServiceStatus;
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// What `info` reports as the program.
pub const SERVER: &str = "prices-example 1.0";

/// How long without a change before `status` warns.
pub const STALE_AFTER: Duration = Duration::from_secs(60);

// [doc: state]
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
// [/doc]

/// The content of a `set` request.
#[derive(Deserialize)]
struct Change {
    symbol: String,
    price: f64,
}

/// The PRICES topics, on `prices`.
pub fn topics(prices: &Arc<Mutex<Prices>>) -> Result<Topics, String> {
    let mut topics = Topics::new();

    // [doc: price]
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
    // [/doc]

    // [doc: set]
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
    // [/doc]

    // [doc: primary-only]
    // In a cluster, only the primary's copy changes prices: on any other
    // node, `set` answers `not_primary`, and a client that follows the
    // primary connects to it. Outside a cluster, this changes nothing.
    topics.primary_only("set")?;
    // [/doc]

    // [doc: report]
    let state = Arc::clone(prices);
    topics.add_slow("report", move |_req| {
        thread::sleep(Duration::from_millis(200)); // stands for slow work: a database, a file, another service
        let prices = state.lock().unwrap();
        let count = prices.table.len();
        let average = prices.table.values().sum::<f64>() / count as f64;
        Reply::json(&json!({"count": count, "average": (average * 100.0).round() / 100.0}))
    })?;
    // [/doc]

    // [doc: status]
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
    // [/doc]

    Ok(topics)
}

// [doc: test]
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
// [/doc]

/// More tests, which the guide doesn't show.
#[cfg(test)]
mod more_tests {
    use super::tests::start;
    use super::*;
    use rata::rmp::msg::Status;
    use serde_json::Value;

    #[test]
    fn invalid_content() {
        let (_prices, _server, mut client) = start();
        for content in [
            Value::Null,
            json!({"symbol": "AAPL"}),
            json!({"symbol": "AAPL", "price": true}),
            json!({"symbol": "AAPL", "price": -1}),
        ] {
            let reply = client.request("set", Some(&content)).unwrap();
            assert_eq!(reply.status, Status::Error, "{content}");
            assert_eq!(reply.error[0].code, "invalid_content", "{content}");
        }
        let reply = client.request("price", Some(&42)).unwrap();
        assert_eq!(reply.error[0].code, "invalid_content");
        let reply = client.request::<()>("set", None).unwrap();
        assert_eq!(reply.error[0].code, "invalid_content");
    }

    #[test]
    fn unknown_symbol_has_detail() {
        let (_prices, _server, mut client) = start();
        let reply = client.request("price", Some("XYZ")).unwrap();
        assert_eq!(reply.error[0].message, "no price for XYZ");
        assert_eq!(reply.error[0].detail, Some(json!({"symbol": "XYZ"})));
    }

    #[test]
    fn new_symbol_warns() {
        let (_prices, _server, mut client) = start();
        let change = json!({"symbol": "TSLA", "price": 300});
        let reply = client.request("set", Some(&change)).unwrap();
        assert_eq!(reply.error[0].code, "new_symbol");
        let reply = client
            .request_ignoring("set", &["new_symbol"], Some(&change))
            .unwrap();
        assert_eq!(reply.status, Status::Ok);
        let reply = client.request("price", Some("TSLA")).unwrap();
        assert_eq!(reply.content::<Value>().unwrap()["price"], json!(300.0));
    }

    #[test]
    fn big_move_message() {
        let (_prices, _server, mut client) = start();
        let change = json!({"symbol": "AAPL", "price": 250});
        let reply = client.request("set", Some(&change)).unwrap();
        assert_eq!(reply.error[0].message, "AAPL moves 33%, from 187.5 to 250");
    }

    #[test]
    fn small_move_needs_no_confirming() {
        let (_prices, _server, mut client) = start();
        let change = json!({"symbol": "MSFT", "price": 420});
        let reply = client.request("set", Some(&change)).unwrap();
        assert_eq!(reply.status, Status::Ok);
    }

    #[test]
    fn report_and_info() {
        let (_prices, _server, mut client) = start();
        let reply = client.request::<()>("report", None).unwrap();
        let content: Value = reply.content().unwrap();
        assert_eq!(content, json!({"count": 3, "average": 242.25}));
        let info: Value = client
            .request::<()>("info", None)
            .unwrap()
            .content()
            .unwrap();
        assert_eq!(info["server"], SERVER);
        assert_eq!(
            info["topics"],
            json!(["info", "ping", "price", "report", "set", "status"])
        );
    }

    #[test]
    fn status_fields() {
        let (_prices, _server, mut client) = start();
        let st = client.status().unwrap();
        assert!(
            st.summary.starts_with("3 prices, changed "),
            "{}",
            st.summary
        );
        assert_eq!(st.fields["symbols"], json!(3));
        assert_eq!(st.fields["age_secs"], json!(0));
    }

    #[test]
    fn unknown_topic() {
        let (_prices, _server, mut client) = start();
        let reply = client.request::<()>("nope", None).unwrap();
        assert_eq!(reply.status, Status::Error);
        assert_eq!(reply.error[0].code, "unknown_topic");
    }

    #[test]
    fn stop_aborts_clients() {
        let (_prices, server, mut client) = start();
        server.stop();
        let err = client.request("price", Some("AAPL")).unwrap_err();
        // Usually the abort; on Windows a reset can arrive first and lose it.
        let codes = ["shutdown", "closed", "connect_failed"];
        assert!(codes.contains(&err.code.as_str()), "{err}");
    }
}
