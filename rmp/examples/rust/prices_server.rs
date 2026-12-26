//! PRICES: an example RMP service that keeps a table of prices.
//!
//! docs/develop/languages/rust.md walks through it. Run it under rata (see "Running under
//! rata" there), or by hand with RATA set to a rata install whose
//! service.toml has a PRICES service with a port:
//!
//!     cargo run --example prices-server

mod prices;

use prices::Prices;
use rata::rmp::server::{self, ServerOptions};
use rata::rmp::signal;
use std::error::Error;
use std::process::ExitCode;

// [doc: main]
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

    // [doc: server]
    // The settings from $RATA: where to listen, TLS, secrets, and limits.
    let opts = ServerOptions {
        server: prices::SERVER.into(), // what `info` reports
        ..ServerOptions::for_service("PRICES")?
    };
    let state = Prices::new();
    let server = server::start(opts, prices::topics(&state)?)?;
    // [/doc]
    println!("PRICES serving on {:?}", server.local_addrs());

    signal::wait_for_stop()?; // until `rata stop`
    server.stop(); // clients get an abort with `shutdown`
    println!("PRICES stopped");
    Ok(())
}
// [/doc]
