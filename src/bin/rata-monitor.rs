//! `rata-monitor`: records host and per-service stats for a rata install.
//!
//! Run it as the `RATA_MONITOR` service (`rata init` sets this up); see
//! `rata::monitor`.

use std::process::ExitCode;

const USAGE: &str = "\
rata-monitor records host and per-service stats for the rata install in
$RATA, every 30 seconds by default, as CSV files in $RATA/work/monitor.

Run it as a rata service rather than by hand:

  [[service]]
  name          = \"RATA_MONITOR\"
  start         = \"rata-monitor\"
  explicit_stop = true
  port          = 7767

It also checks the stats against the thresholds in
$RATA/work/cfg/monitor.toml, records each check's level, and runs the
[[notify]] and [heartbeat] commands there. View the status and stats with
'rata mon'. With a port, it also serves the status over RMP, the rata
messaging protocol, as the topic 'status' (try: rmp test RATA_MONITOR status),
and asks every other service with a port for its own status.

Usage: rata-monitor

Options:
  -h, --help     Show help
  -V, --version  Show version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => {}
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some("-V" | "--version") => {
            println!("rata-monitor {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some(other) => {
            eprintln!("error: unexpected argument '{other}'\nRun 'rata-monitor --help' for usage.");
            return ExitCode::from(3);
        }
    }
    let result = rata::Rata::from_env().and_then(|rata| rata::monitor::run(&rata));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(3)
        }
    }
}
