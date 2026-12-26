//! The first program in docs/develop/rust/getting-started.md: ask a service
//! of the rata install in $RATA for its status, or list the install's
//! services and whether each is running.
//!
//!     cargo run --example monitor-status                # RATA_MONITOR
//!     cargo run --example monitor-status -- SERVICE
//!     cargo run --example monitor-status -- --services

// [doc: main]
use std::error::Error;
use std::process::ExitCode;

use rata::rmp::client::Client;
use rata::{Config, Rata};

fn main() -> ExitCode {
    let arg = std::env::args().nth(1);
    let (what, done) = match arg.as_deref() {
        Some("--services") => ("services", list_services()),
        name => {
            let name = name.unwrap_or("RATA_MONITOR");
            (name, print_status(name))
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{what}: {e}");
            ExitCode::FAILURE
        }
    }
}
// [/doc]

// [doc: status]
/// Print the level and summary the service `name` reports.
fn print_status(name: &str) -> Result<(), Box<dyn Error>> {
    // The host, port, TLS, and secret come from the install $RATA names.
    let mut client = Client::connect_service(name)?;
    let status = client.status()?;
    println!("{name}: {}  {}", status.level, status.summary);
    client.close();
    Ok(())
}
// [/doc]

// [doc: services]
/// Print each service of the install, and whether it is running.
fn list_services() -> Result<(), Box<dyn Error>> {
    let rata = Rata::from_env()?; // the install $RATA names
    let config = Config::load(&rata)?; // its work/cfg/service.toml
    let services = config.select(&[])?; // every service rata runs
    let reports = rata::service::status(&rata, &services); // one process scan
    for (service, report) in services.iter().zip(&reports) {
        let state = report.state.as_str();
        match service.port {
            Some(port) => println!("{}: {state}, port {port}", service.name),
            None => println!("{}: {state}", service.name),
        }
    }
    for remote in &config.remotes {
        println!("{}: remote, {}:{}", remote.name, remote.host, remote.port);
    }
    Ok(())
}
// [/doc]
