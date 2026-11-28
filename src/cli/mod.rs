//! The `rata` command-line interface.
//!
//! [`run`] parses arguments, calls into [`crate::service`], and formats the
//! results. Exit codes (the Nagios plugin convention):
//!
//! | Code | Meaning |
//! |---|---|
//! | 0 | Success; `mon`: everything is ok |
//! | 1 | `mon`: the worst level is warn |
//! | 2 | `mon`: the worst level is error. `status`: a service is not running |
//! | 3 | Action failed: a service failed to start or stop, `archive` could not handle a file, a notifier failed, or a config, environment, or usage error |

use std::process::ExitCode;
use std::time::Duration;

use clap::{ArgAction, ColorChoice, CommandFactory, Parser, Subcommand};

use crate::config::{Action, Config, MAX_STOP_TIMEOUT};
use crate::env::Rata;
use crate::error::Error;
use crate::lock::Lock;
use crate::service;

mod mon;
mod output;

use output::Printer;

/// Exit code: success, or (`mon`) everything is ok.
pub const EXIT_OK: u8 = 0;
/// Exit code: `mon` found a check at warn (and none at error).
pub const EXIT_WARN: u8 = 1;
/// Exit code: `mon` found a check at error, or `status` found a service
/// that is not running.
pub const EXIT_ERROR: u8 = 2;
/// Exit code: action failed. A service failed to start or stop, `archive`
/// could not handle a file, a notifier failed, or there was a config,
/// environment, or usage error.
pub const EXIT_FAILED: u8 = 3;

const TOP_TEMPLATE: &str = "\
{name} {version}
{about}

{usage-heading} {usage}

{all-args}{after-help}";

const SUB_TEMPLATE: &str = "\
{about}

{usage-heading} {usage}

{all-args}{after-help}";

const TOP_AFTER_HELP: &str = "\
Services:
  Commands act on all configured services, in config order (stop uses
  reverse order). Name one or more services to act on only those; a name
  ignores case when only one service matches it:

    rata start WEB_API WORKER

  Without names, start, stop, and restart skip services that set
  explicit_start or explicit_stop. Name them, or pass --all, to include them.

Monitoring:
  The RATA_MONITOR service (rata-monitor, set up by 'rata init') records
  host and per-service stats every 30 seconds as CSV files in
  $RATA/work/monitor, checks them against the thresholds in monitor.toml,
  and can run a command when a check changes level. 'rata mon' shows the
  system status and the latest sample.

Archiving:
  'rata archive' compresses, moves, or deletes old files as
  $RATA/work/cfg/archive.toml says. 'rata init' sets it to compress logs and
  monitor files after 3 days and delete them after 90. Run it from cron.

Environment:
  RATA  Required. Absolute path to the root directory of this rata install.
        Config is read from $RATA/work/cfg/service.toml, monitor.toml,
        and archive.toml
        Logs are written to $RATA/work/log/<name>_YYYYMMDD_HHMMSS.n.log

Exit codes:
  0  Success. mon: every check is ok
  1  mon: a check is at warn
  2  mon: a check is at error, the data is out of date, or a service shown
     is not running. status: one or more services are not running
  3  Action failed: a service failed to start or stop, archive could not
     handle a file, a notifier failed, or a config, environment, or usage
     error (e.g. RATA not set, invalid service.toml)

Run 'rata help <command>' for more on a specific command.";

const START_AFTER_HELP: &str = "\
Starts each service whose start command (or psline) does not match a running
process. Each start writes a new log file in $RATA/work/log. A service that
exits within 500ms, or whose process does not match its psline, is reported
as FAILED. Without names, services that set explicit_start are skipped.";

const STOP_AFTER_HELP: &str = "\
Stops every process whose command line exactly matches the service's
psline (or start, if psline is not set), including processes that were
started without rata. Without names, services that set explicit_stop are
skipped.";

const RESTART_AFTER_HELP: &str = "\
Stops the services in reverse config order, then starts the ones that
stopped in config order. A service that fails to stop is not started.
Without names, services that set explicit_start or explicit_stop are
skipped.";

const STATUS_AFTER_HELP: &str = "\
Exit status is 0 if all listed services are running, 2 if any are stopped.";

const MON_AFTER_HELP: &str = "\
Shows the system status, then the newest sample that rata-monitor (the
RATA_MONITOR service) recorded in $RATA/work/monitor: host CPU, memory,
disks, and network, and each service's state, CPU, memory (RSS), and uptime.
Rates are per second, averaged over the sample interval. Naming services
shows only those, without host stats.

The system status is the worst level (OK, WARN, or ERROR) of the checks in
$RATA/work/cfg/monitor.toml, plus a built-in check that every service is
running (services that set explicit_start are left out unless named). The
items that are not ok are listed below it. The status is ERROR when the data
is out of date (older than two intervals) or the monitor is not running.

The monitor runs each [[notify]] command when levels change, and the
[heartbeat] command on a timer. --test-notify runs each of them once now.

Exit status is 0 if everything shown is ok, 1 for a warning, 2 for an
error, and 3 if nothing could be checked (or a --test-notify command
failed).";

const ARCHIVE_AFTER_HELP: &str = "\
Applies the rules in $RATA/work/cfg/archive.toml. Each rule names a
directory and file name patterns, and can compress files with gzip after
one age, then either delete them or move them to a permanent archive after
another. Ages count from each file's last-modified time. Every action
applies only to files in the rule's directory; rata never changes or
deletes anything it moved. The current log of a running service and today's
monitor files are never touched.

archive never asks questions, so it can run from cron, for example:

  0 3 * * *  RATA=/opt/rata /usr/local/bin/rata archive -q

An interrupted run is finished by the next one. Without archive.toml,
nothing is done. Exit status is 0 if every file was handled, 3 if any
failed, for a config error, or if another archive is running.";

const INIT_AFTER_HELP: &str = "\
Creates the work/ tree, a service.toml that runs the rata monitor
(RATA_MONITOR), a commented monitor.toml, and an archive.toml that compresses
old logs and monitor files after 3 days and deletes them after 90. The directory must not exist
or must be empty; hidden files (names starting with a dot) do not count.
rata init never changes an existing install.";

const CHECK_AFTER_HELP: &str = "\
Validates $RATA/work/cfg/service.toml, monitor.toml, and archive.toml, then shows each
service's start command and psline as rata splits them, the processes
matching right now, and near misses: processes running the same program with
different arguments. Exit status is 0 if the config is valid, 3 if not.";

#[derive(Parser, Debug)]
#[command(
    name = "rata",
    version,
    about = "Start, stop, and monitor long-running services",
    override_usage = "rata <COMMAND> [OPTIONS]",
    help_template = TOP_TEMPLATE,
    after_help = TOP_AFTER_HELP,
    disable_help_flag = true,
    disable_version_flag = true,
    disable_help_subcommand = true,
    color = ColorChoice::Never,
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// Only print errors
    #[arg(short, long, global = true)]
    quiet: bool,

    /// Show help
    #[arg(short = 'h', long, global = true, action = ArgAction::Help)]
    help: Option<bool>,

    /// Show version
    #[arg(short = 'V', long, action = ArgAction::Version)]
    version: Option<bool>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Start services that are not already running
    #[command(help_template = SUB_TEMPLATE, after_help = START_AFTER_HELP)]
    Start {
        /// Services to start (default: all except explicit_start ones, in
        /// config order)
        #[arg(value_name = "NAME")]
        names: Vec<String>,

        /// Also start services that set explicit_start
        #[arg(short, long, conflicts_with = "names")]
        all: bool,
    },

    /// Stop running services
    #[command(help_template = SUB_TEMPLATE, after_help = STOP_AFTER_HELP)]
    Stop {
        /// Services to stop (default: all except explicit_stop ones, in
        /// reverse config order)
        #[arg(value_name = "NAME")]
        names: Vec<String>,

        /// Also stop services that set explicit_stop
        #[arg(short, long, conflicts_with = "names")]
        all: bool,

        /// Seconds to wait after a graceful stop before force-killing
        /// [default: 10, or the service's stop_timeout]
        #[arg(short, long, value_name = "SECS", value_parser = parse_timeout, verbatim_doc_comment)]
        timeout: Option<u64>,
    },

    /// Stop, then start services
    #[command(help_template = SUB_TEMPLATE, after_help = RESTART_AFTER_HELP)]
    Restart {
        /// Services to restart (default: all except explicit_start and
        /// explicit_stop ones)
        #[arg(value_name = "NAME")]
        names: Vec<String>,

        /// Also restart services that set explicit_start or explicit_stop
        #[arg(short, long, conflicts_with = "names")]
        all: bool,

        /// Seconds to wait after a graceful stop before force-killing
        /// [default: 10, or the service's stop_timeout]
        #[arg(short, long, value_name = "SECS", value_parser = parse_timeout, verbatim_doc_comment)]
        timeout: Option<u64>,
    },

    /// Show whether each service is running
    #[command(help_template = SUB_TEMPLATE, after_help = STATUS_AFTER_HELP)]
    Status {
        /// Services to show (default: all)
        #[arg(value_name = "NAME")]
        names: Vec<String>,

        /// Show matched PIDs, full command lines, and near misses
        #[arg(short, long)]
        verbose: bool,

        /// Output as JSON
        #[arg(long)]
        json: bool,
    },

    /// Show the system status and the latest stats from the rata monitor
    #[command(help_template = SUB_TEMPLATE, after_help = MON_AFTER_HELP)]
    Mon {
        /// Services to show (default: all, with host stats)
        #[arg(value_name = "NAME")]
        names: Vec<String>,

        /// Output as JSON
        #[arg(long, conflicts_with = "watch")]
        json: bool,

        /// Redraw every second until interrupted (Ctrl-C)
        #[arg(short, long)]
        watch: bool,

        /// Run every [[notify]] with a test message, and the heartbeat once
        #[arg(long, conflicts_with_all = ["json", "watch", "names"])]
        test_notify: bool,
    },

    /// Compress, move, or delete old files, as archive.toml says
    #[command(help_template = SUB_TEMPLATE, after_help = ARCHIVE_AFTER_HELP)]
    Archive {
        /// Show what would be done, without changing anything
        #[arg(short = 'n', long)]
        dry_run: bool,
    },

    /// Set up a new rata install in an empty directory
    #[command(help_template = SUB_TEMPLATE, after_help = INIT_AFTER_HELP)]
    Init {
        /// Directory to set up (default: $RATA). Must be absolute; it is
        /// created if missing
        #[arg(value_name = "DIR")]
        dir: Option<std::path::PathBuf>,
    },

    /// Validate the config and show what each service matches
    #[command(help_template = SUB_TEMPLATE, after_help = CHECK_AFTER_HELP)]
    Check,

    /// Show this help, or help for a command
    #[command(help_template = SUB_TEMPLATE)]
    Help {
        /// Command to show help for
        #[arg(value_name = "COMMAND")]
        command: Option<String>,
    },

    /// Windows graceful-stop helper (internal)
    #[command(name = "__ctrl-break", hide = true)]
    CtrlBreak { pid: u32, allowed: Vec<u32> },
}

fn parse_timeout(s: &str) -> Result<u64, String> {
    let n: u64 = s
        .parse()
        .map_err(|_| format!("'{s}' is not a number of seconds"))?;
    if (1..=MAX_STOP_TIMEOUT).contains(&n) {
        Ok(n)
    } else {
        Err(format!("must be between 1 and {MAX_STOP_TIMEOUT}"))
    }
}

/// Run the `rata` CLI with the process's arguments and return its exit code.
pub fn run() -> ExitCode {
    run_from(std::env::args_os())
}

/// Run the `rata` CLI with the given arguments (program name first).
pub fn run_from<I, T>(args: I) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        crate::process::set_ctrl_break_helper(exe);
    }

    let cli = match Cli::try_parse_from(args) {
        Ok(c) => c,
        Err(e) => {
            let _ = e.print();
            // --help and --version exit 0; usage errors are an action that
            // failed (clap's own code, 2, means error here).
            return ExitCode::from(if e.exit_code() == 0 {
                EXIT_OK
            } else {
                EXIT_FAILED
            });
        }
    };
    ExitCode::from(match dispatch(cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            EXIT_FAILED
        }
    })
}

fn load() -> Result<(Rata, Config), Error> {
    let rata = Rata::from_env()?;
    let config = Config::load(&rata)?;
    Ok((rata, config))
}

fn dispatch(cli: Cli) -> Result<u8, Error> {
    let quiet = cli.quiet;
    let Some(command) = cli.command else {
        eprintln!("error: no command given\nRun 'rata help' for usage.");
        return Ok(EXIT_FAILED);
    };
    match command {
        Command::Help { command } => Ok(help(command.as_deref())),
        Command::CtrlBreak { pid, allowed } => Ok(ctrl_break(pid, &allowed)),
        Command::Start { names, all } => {
            let (rata, config) = load()?;
            let sel = config.select_for(Action::Start, &names, all)?;
            let p = Printer::for_selection(&rata, &sel, quiet);
            if sel.services.is_empty() && sel.skipped.is_empty() {
                p.note("no services configured");
                return Ok(EXIT_OK);
            }
            let _lock = Lock::acquire(&rata, Lock::wait_limit())?;
            let reports = service::start(&rata, &sel.services)?;
            reports.iter().for_each(|r| p.start(r));
            p.skipped(Action::Start, &sel.skipped);
            Ok(if reports.iter().all(|r| r.ok()) {
                EXIT_OK
            } else {
                EXIT_FAILED
            })
        }
        Command::Stop {
            names,
            all,
            timeout,
        } => {
            let (rata, config) = load()?;
            let sel = config.select_for(Action::Stop, &names, all)?;
            let p = Printer::for_selection(&rata, &sel, quiet);
            if sel.services.is_empty() && sel.skipped.is_empty() {
                p.note("no services configured");
                return Ok(EXIT_OK);
            }
            let _lock = Lock::acquire(&rata, Lock::wait_limit())?;
            let reports = service::stop(
                &rata,
                &sel.services,
                timeout.map(Duration::from_secs),
                |r| p.stop(r),
            );
            p.skipped(Action::Stop, &sel.skipped);
            Ok(if reports.iter().all(|r| r.ok()) {
                EXIT_OK
            } else {
                EXIT_FAILED
            })
        }
        Command::Restart {
            names,
            all,
            timeout,
        } => {
            let (rata, config) = load()?;
            let sel = config.select_for(Action::Restart, &names, all)?;
            let p = Printer::for_selection(&rata, &sel, quiet);
            if sel.services.is_empty() && sel.skipped.is_empty() {
                p.note("no services configured");
                return Ok(EXIT_OK);
            }
            let _lock = Lock::acquire(&rata, Lock::wait_limit())?;
            let report = service::restart(
                &rata,
                &sel.services,
                timeout.map(Duration::from_secs),
                |r| p.stop(r),
            )?;
            report.started.iter().for_each(|r| p.start(r));
            p.skipped(Action::Restart, &sel.skipped);
            Ok(if report.ok() { EXIT_OK } else { EXIT_FAILED })
        }
        Command::Status {
            names,
            verbose,
            json,
        } => {
            let (rata, config) = load()?;
            let services = config.select(&names)?;
            let p = Printer::new(&rata, &services, quiet);
            let reports = service::status(&rata, &services);
            if json {
                p.status_json(&reports);
            } else if services.is_empty() {
                p.note("no services configured");
            } else {
                p.status(&reports, verbose);
            }
            Ok(
                if reports.iter().all(|r| r.state == service::State::Running) {
                    EXIT_OK
                } else {
                    EXIT_ERROR
                },
            )
        }
        Command::Mon {
            names,
            json,
            watch,
            test_notify,
        } => mon::run(&mon::Options {
            names,
            json,
            watch,
            quiet,
            test_notify,
        }),
        Command::Archive { dry_run } => {
            let (rata, config) = load()?;
            let rules = crate::archive::ArchiveConfig::load(&rata)?;
            let p = Printer::new(&rata, &[], quiet);
            if !rules.exists {
                p.note(&format!(
                    "{} not found; nothing to archive",
                    rata.display_path(&rules.path)
                ));
                return Ok(EXIT_OK);
            }
            let _lock = if dry_run {
                None
            } else {
                Some(crate::archive::lock(&rata)?)
            };
            let protected = crate::archive::protected_files(&rata, &config);
            let now = jiff::ZonedDateTime::now();
            let report = crate::archive::run(&rata, &rules, &protected, &now, dry_run, |e| {
                p.archive_entry(e, dry_run)
            });
            p.archive_summary(&report, dry_run);
            Ok(if report.ok() { EXIT_OK } else { EXIT_FAILED })
        }
        Command::Init { dir } => {
            let root = crate::init::target_dir(dir)?;
            let report = crate::init::init(&root)?;
            output::init(&report, quiet);
            Ok(EXIT_OK)
        }
        Command::Check => {
            let (rata, config) = load()?;
            let all: Vec<_> = config.services.iter().collect();
            let monitor = crate::monitor::MonitorConfig::load(&rata)?;
            let archive = crate::archive::ArchiveConfig::load(&rata)?;
            let p = Printer::new(&rata, &all, quiet);
            p.check(&config, &service::check(&rata, &config));
            p.check_monitor(&monitor);
            p.check_archive(&archive);
            Ok(EXIT_OK)
        }
    }
}

fn help(command: Option<&str>) -> u8 {
    let mut cmd = Cli::command();
    cmd.build();
    match command {
        None => {
            let _ = cmd.print_help();
            EXIT_OK
        }
        Some(name) => match cmd.find_subcommand_mut(name).filter(|c| !c.is_hide_set()) {
            Some(sub) => {
                let _ = sub.print_help();
                EXIT_OK
            }
            None => {
                eprintln!("error: unknown command '{name}'\nRun 'rata help' for usage.");
                EXIT_FAILED
            }
        },
    }
}

#[cfg(windows)]
fn ctrl_break(pid: u32, allowed: &[u32]) -> u8 {
    crate::process::ctrl_break_helper_main(pid, allowed) as u8
}

#[cfg(not(windows))]
fn ctrl_break(_pid: u32, _allowed: &[u32]) -> u8 {
    eprintln!("error: __ctrl-break is only used on Windows");
    EXIT_FAILED
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clap_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
