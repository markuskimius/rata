//! Ask the example PRICES service for prices, change one, and read its
//! status.
//!
//! docs/rmp/languages/rust.md walks through it. RATA must name the rata install that
//! runs PRICES.
//!
//!     cargo run --example prices-client                    # connect by name, from $RATA
//!     cargo run --example prices-client -- --yes           # also confirm warnings
//!     cargo run --example prices-client -- --direct PORT   # build the options by hand

use rata::rmp::client::{Client, ClientOptions, Outgoing};
use rata::rmp::msg::{Issue, Level, Status};
use rata::rmp::setup::{self, Trust};
use rata::rmp::{auth, msg};
use rata::{Config, Rata};
use serde::Deserialize;
use serde_json::json;
use serde_json::value::to_raw_value;
use std::collections::BTreeMap;
use std::error::Error;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

/// A `price` reply's content.
#[derive(Deserialize)]
struct Quote {
    price: f64,
}

// [doc: connect]
/// Connect to PRICES with its settings from the rata install in $RATA:
/// host, port, TLS, and the secret to prove.
fn connect() -> Result<Client, Box<dyn Error>> {
    let rata = Rata::from_env()?;
    let cfg = Config::load(&rata)?;
    let opts = setup::client_options(&rata, &cfg, "PRICES")?;
    Ok(Client::connect(opts)?)
}
// [/doc]

// [doc: connect-direct]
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
// [/doc]

// [doc: price]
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
// [/doc]

// [doc: set]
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
// [/doc]

// [doc: pipeline]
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
// [/doc]

// [doc: status]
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
// [/doc]

// [doc: main]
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
// [/doc]
