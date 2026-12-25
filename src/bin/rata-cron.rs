//! `rata-cron`: runs the scheduled jobs of a rata install.
//!
//! Run it as the `RATA_CRON` service (`rata init` sets this up); see
//! `rata::cron`.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
rata-cron runs the scheduled jobs in $RATA/work/cfg/cron.toml. Each run's
output goes to $RATA/work/log/cron, and each run's start, end, exit code,
and duration to $RATA/work/cron/run_YYYYMMDD.csv. rata-monitor reports
failed, overlong, and skipped runs.

Run it as a rata service rather than by hand:

  [[service]]
  name          = \"RATA_CRON\"
  start         = \"rata-cron\"
  explicit_stop = true
  port          = 7768

Stopping it never stops a job that is running. List, start, and stop jobs
with 'rata job'. With a port, it serves the jobs' status over RMP, the rata
messaging protocol: rmp test RATA_CRON status.

Usage: rata-cron

Options:
  -h, --help     Show help
  -V, --version  Show version";

fn main() -> ExitCode {
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        rata::process::set_ctrl_break_helper(exe);
    }
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let first = args.first().and_then(|a| a.to_str()).map(str::to_string);
    match first.as_deref() {
        None => {}
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some("-V" | "--version") => {
            println!("rata-cron {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("__launch") => {
            return ExitCode::from(with_rata(|r| {
                rata::cron::launch::launcher_main(r, &args[1..])
            }));
        }
        Some("__run") => return ExitCode::from(run(&args[1..])),
        Some("__ctrl-break") => return ExitCode::from(ctrl_break(&args[1..])),
        Some(other) => {
            eprintln!("error: unexpected argument '{other}'\nRun 'rata-cron --help' for usage.");
            return ExitCode::from(3);
        }
    }
    let result = rata::Rata::from_env().and_then(|rata| rata::cron::run(&rata));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(3)
        }
    }
}

fn with_rata(f: impl FnOnce(&rata::Rata) -> u8) -> u8 {
    match rata::Rata::from_env() {
        Ok(r) => f(&r),
        Err(e) => {
            eprintln!("error: {e}");
            3
        }
    }
}

/// `__run <JOB> --trigger <T> [--ready <FILE>]`
fn run(args: &[OsString]) -> u8 {
    let mut job = None;
    let mut trigger = None;
    let mut ready = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.to_str() {
            Some("--trigger") => trigger = it.next().and_then(|v| v.to_str()).map(String::from),
            Some("--ready") => ready = it.next().map(PathBuf::from),
            Some(name) if job.is_none() => job = Some(name.to_string()),
            _ => return 3,
        }
    }
    let (Some(job), Some(trigger)) = (job, trigger) else {
        return 3;
    };
    with_rata(|r| rata::cron::runner::main(r, &job, &trigger, ready.as_deref()))
}

#[cfg(windows)]
fn ctrl_break(args: &[OsString]) -> u8 {
    let nums: Vec<u32> = args
        .iter()
        .filter_map(|a| a.to_str()?.parse().ok())
        .collect();
    match nums.split_first() {
        Some((pid, allowed)) => rata::process::ctrl_break_helper_main(*pid, allowed) as u8,
        None => 3,
    }
}

#[cfg(not(windows))]
fn ctrl_break(_args: &[OsString]) -> u8 {
    3
}
