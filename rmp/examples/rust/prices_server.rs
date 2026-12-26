//! PRICES: an example RMP service that keeps a table of prices.
//!
//! docs/rmp/languages/rust.md walks through it. Run it under rata (see "Running under
//! rata" there), or by hand with RATA set to a rata install whose
//! service.toml has a PRICES service with a port:
//!
//!     cargo run --example prices-server

mod prices;

use prices::Prices;
use rata::rmp::{server, setup};
use rata::{Config, Rata};
use std::error::Error;
use std::process::ExitCode;
use std::sync::mpsc;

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
    // `rata stop` sends SIGTERM on Unix and CTRL_BREAK on Windows; the
    // ctrlc crate, with its "termination" feature, catches both (and ^C).
    let (stop_tx, stop) = mpsc::channel();
    ctrlc::set_handler(move || {
        let _ = stop_tx.send(());
    })?;

    // [doc: server]
    // The settings from $RATA: where to listen, TLS, secrets, and limits.
    let rata = Rata::from_env()?;
    let cfg = Config::load(&rata)?;
    let svc = cfg.lookup("PRICES")?;
    let opts = setup::server_options(&rata, &cfg, svc, prices::SERVER)?;

    let state = Prices::new();
    let server = server::start(opts, prices::topics(&state)?)?;
    // [/doc]
    println!("PRICES serving on {:?}", server.local_addrs());

    let _ = stop.recv(); // wait for `rata stop`
    server.stop(); // clients get an abort with `shutdown`
    Ok(())
}
// [/doc]
