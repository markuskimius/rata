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

mod job;
mod mon;
mod output;
mod tls;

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
  system status and the latest sample. With a port (rata init sets 7767), the
  monitor also serves that status over RMP: rmp test RATA_MONITOR status.
  It asks every service with a port for its own RMP status too.

Jobs:
  The RATA_CRON service (rata-cron, set up by 'rata init') runs the jobs in
  $RATA/work/cfg/cron.toml on cron schedules, logs each run, and records
  its exit code and run time. rata-monitor reports runs that failed, ran
  past max_runtime, or were skipped. 'rata job' lists, starts, and stops
  them. With a port (rata init sets 7768), it serves the jobs' status over
  RMP: rmp test RATA_CRON status.

Archiving:
  'rata archive' compresses, moves, or deletes old files as
  $RATA/work/cfg/archive.toml says. 'rata init' sets it to compress logs and
  monitor files after 3 days and delete them after 90, and adds an ARCHIVE
  job that runs it every night.

Messaging (RMP):
  A service with a port serves RMP, the rata messaging protocol (JSON over
  WebSocket, TLS by default); a [[service]] without start is a remote one.
  'rata cert' shows this install's certificates, 'rata secret' makes shared
  secrets, and the rmp command sends requests ('rmp test'). The rata book
  explains RMP in docs/rmp/README.md, and programming with it in
  docs/develop/README.md.

Config:
  Edit the config sources in $RATA/core/cfg (and other $RATA/*/cfg
  directories), then run 'rata install' to render them into the read-only
  $RATA/work/cfg. The sources are TOML templates that can use rex
  expressions ({{ ... }}); see docs/rex/README.md.

Environment:
  RATA  Required. Absolute path to the root directory of this rata install.
        Config is read from $RATA/work/cfg/service.toml, monitor.toml,
        archive.toml, and cron.toml
        Logs are written to $RATA/work/log/<name>_YYYYMMDD_HHMMSS.n.log

Exit codes:
  0  Success. mon, job: every check is ok
  1  mon, job: a check is at warn
  2  mon: a check is at error, the data is out of date, or a service shown
     is not running. status: one or more services are not running. job: a
     job is at error
  3  Action failed: a service or job failed to start or stop, archive could
     not handle a file, a notifier failed, or a config, environment, or
     usage error (e.g. RATA not set, invalid service.toml)

Run 'rata help <command>' for more on a specific command.";

const CERT_AFTER_HELP: &str = "\
rata install creates this install's certificate authority once, and issues
and renews the server certificate its RMP services use (when it is missing,
the host's names change, or a third of its lifetime is left). Other hosts
trust this one through the authority's public certificate: copy
work/public/ca.crt into a package's public/ folder there, and name it in the
remote service's cert setting.

  rata cert             show the authority and the server certificate
  rata cert --pem       print work/public/ca.crt
  rata cert new         create what is missing or due
  rata cert new --host  issue a new server key and certificate now
  rata cert new --ca    replace the authority (after a break-in, or near its
                        expiry); copy the new ca.crt to every host that
                        connects to this one

rata never replaces the authority by itself; it warns a year before it
expires.";

const SECRET_AFTER_HELP: &str = "\
A secret is a random value a client proves it holds, without sending it.
Put secret files in a package's private/ folder (owner-only), and name them
in a service's secret setting; rata install copies them to work/private.

  rata secret FILE           create FILE, or show its secrets' fingerprints
  rata secret FILE --rotate  add a new secret as the first line (clients
                             prove the first; services accept every line)
  rata secret -              print a new secret

A secret itself is never shown: compare fingerprints to check that two hosts
hold the same one.";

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
With -v, a service that serves RMP also shows where it listens, whether it
uses TLS, and which secrets it accepts; without NAMEs, remote services
(entries without start) are listed after the local ones. Each running local
service with a port, and each remote service, is also asked for its RMP
status (at most 3 seconds), and the level and summary it reports are shown:
ERROR and why if it can't be reached or its answer has no level, none if it
has no status topic.

--json always includes rmp_status for each running local service with a
port: result answered (with level, summary, and fields), none, or failed
(with message).

Exit status is 0 if all listed services are running, 2 if any are stopped,
whatever the services report.";

const MON_AFTER_HELP: &str = "\
Shows the system status, then the newest sample that rata-monitor (the
RATA_MONITOR service) recorded in $RATA/work/monitor: host CPU, memory,
disks, and network, and each service's state, CPU, memory (RSS), and uptime.
Rates are per second, averaged over the sample interval. Naming services
shows only those, without host stats.

The system status is the worst level (OK, WARN, or ERROR) of the checks in
$RATA/work/cfg/monitor.toml, plus a built-in check that every service is
running (services that set explicit_start are left out unless named),
built-in checks of each job's last run (see 'rata help job'), and a
built-in check of each service with a port, which the monitor asks for its
RMP status (service.status: the level the service reports; RATA_CRON is
left out). Without names, the jobs are listed too. The items that are not
ok are listed below it. The status is ERROR when the data
is out of date (older than two intervals) or the monitor is not running.

The monitor runs each [[notify]] command when levels change, and the
[heartbeat] command on a timer. --test-notify runs each of them once now.

Exit status is 0 if everything shown is ok, 1 for a warning, 2 for an
error, and 3 if nothing could be checked (or a --test-notify command
failed).";

const JOB_AFTER_HELP: &str = "\
Jobs are the commands in $RATA/work/cfg/cron.toml. The RATA_CRON service
(rata-cron, set up by 'rata init') runs each on its schedule; rata job runs
them by hand. Either way, a run's output goes to
$RATA/work/log/cron/<JOB>_YYYYMMDD_HHMMSS.n.log, and its start, end, exit
code, and duration to $RATA/work/cron/run_YYYYMMDD.csv. A job never runs
twice at once. start works whether or not RATA_CRON is running, and a
run stopped with stop counts as failed.

A job's level comes from three checks, which rata-monitor also reports:
  job.failed   ERROR when the last run's exit code is not in ok_exit, or it
               was stopped, timed out, or lost; clears on the next ok run
  job.runtime  ERROR while a run is past max_runtime; WARN after a run that
               went past it; clears when the job next starts
  job.skipped  ERROR when a timed run was skipped because the previous run
               was still going; clears when the job next starts

Exit status of status (the default) is 0 if every job is ok, 1 for a
warning, 2 for an error; of start, stop, and restart, 0 if done, 3 if not.";

const JOB_START_AFTER_HELP: &str = "\
Starts a run of each job, with trigger 'manual'. A job that is already
running is not started again (exit status 3). With --wait, the run's
output is shown until it ends, and the exit status is the job's own (128 +
n for a signal); Ctrl-C stops watching and leaves the job running.";

const JOB_STOP_AFTER_HELP: &str = "\
Asks each job's run to stop, then waits until it has: a graceful stop
(SIGTERM, or CTRL_BREAK on Windows), then, after the job's stop_timeout, a
forced one. A job that is not running is left alone. Exit status is 0 if
every run stopped, 3 if not.";

const ARCHIVE_AFTER_HELP: &str = "\
Applies the rules in $RATA/work/cfg/archive.toml. Each rule names a
directory and file name patterns, and can compress files with gzip after
one age, then either delete them or move them to a permanent archive after
another. Ages count from each file's last-modified time. Every action
applies only to files in the rule's directory; rata never changes or
deletes anything it moved. Files that may still be written are never
touched: the current log of each running service and job, and today's
monitor and job-run files.

archive never asks questions, so it can run from cron, for example:

  0 3 * * *  RATA=/opt/rata /usr/local/bin/rata archive -q

An interrupted run is finished by the next one. Without archive.toml,
nothing is done. Exit status is 0 if every file was handled, 3 if any
failed, for a config error, or if another archive is running.";

const INIT_AFTER_HELP: &str = "\
Creates the work/ tree and the config sources in core/cfg: a service.toml
that runs the rata monitor (RATA_MONITOR) and scheduler (RATA_CRON), a
commented monitor.toml, an archive.toml that compresses old logs and
monitor files after 3 days and deletes them after 90, and a cron.toml
whose ARCHIVE job runs rata archive every night. Then it runs rata install,
which renders them into work/cfg. The directory must not exist or must be
empty; hidden files (names starting with a dot) do not count.
rata init never changes an existing install.";

const INSTALL_AFTER_HELP: &str = "\
Renders every $RATA/<package>/cfg/*.toml (core/cfg comes from rata init)
into $RATA/work/cfg/*.toml, evaluating the rex expressions in them
({{ ... }}, {% ... %}; see docs/rex/README.md). Every file is rendered
and checked first, with the same checks as rata check; if any fails,
nothing changes. Otherwise the new files replace the old ones, a file
whose source is gone is removed, and work/cfg is made read-only: edit the
sources, not the output. Each output file ends with a '#@ generated from'
line, and '#@' lines in it name the source line of what follows.

Sources may include other files ({% include path %}, relative to $RATA).
The cron.toml and service.toml that rata init writes include every
$RATA/<package>/include/cron.toml and service.toml, so other packages can
add jobs and services; run rata install after adding or removing one.
Each output lists the files its source included.

Two sources with the same file name are an error. Files in work/cfg that
rata install did not write stop it; --adopt moves them into core/cfg.
Running services are not restarted. Exit status is 0 if every file was
installed (or, with --check, is valid), 3 if not.";

const CHECK_AFTER_HELP: &str = "\
Validates $RATA/work/cfg/service.toml, monitor.toml, archive.toml, and
cron.toml, then shows each job's schedule and next run, and each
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

    /// Only print errors (mon: print nothing, only the exit status)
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

        /// Also show PIDs, command lines, near misses, and RMP settings and status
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

    /// List, start, and stop scheduled jobs
    #[command(
        help_template = SUB_TEMPLATE,
        after_help = JOB_AFTER_HELP,
        override_usage = "rata job [status] [NAME]...\n       rata job start [-w] NAME...\n       rata job stop NAME...\n       rata job restart NAME...\n       rata job log [-f] [--path] NAME",
        args_conflicts_with_subcommands = true
    )]
    Job {
        #[command(subcommand)]
        action: Option<JobCommand>,

        /// Jobs to show (default: all)
        #[arg(value_name = "NAME")]
        names: Vec<String>,

        /// Output as JSON
        #[arg(long)]
        json: bool,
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

    /// Render the config sources into work/cfg
    #[command(help_template = SUB_TEMPLATE, after_help = INSTALL_AFTER_HELP)]
    Install {
        /// Render and check every file, but change nothing
        #[arg(long, conflicts_with_all = ["print", "adopt"])]
        check: bool,

        /// Print one rendered file (such as service.toml), and change
        /// nothing
        #[arg(long, value_name = "FILE", conflicts_with = "adopt")]
        print: Option<String>,

        /// First move files in work/cfg that rata install did not write
        /// into core/cfg
        #[arg(long)]
        adopt: bool,
    },

    /// Validate the config and show what each service matches
    #[command(help_template = SUB_TEMPLATE, after_help = CHECK_AFTER_HELP)]
    Check,

    /// Show or replace this install's TLS certificates
    #[command(help_template = SUB_TEMPLATE, after_help = CERT_AFTER_HELP)]
    Cert {
        #[command(subcommand)]
        action: Option<CertCommand>,

        /// Print the authority's public certificate (work/public/ca.crt),
        /// to copy to other hosts
        #[arg(long)]
        pem: bool,
    },

    /// Create a secret, or show a secret file's fingerprints
    #[command(help_template = SUB_TEMPLATE, after_help = SECRET_AFTER_HELP)]
    Secret {
        /// The .secret file (- prints a new secret instead)
        #[arg(value_name = "FILE")]
        file: String,

        /// Add a new secret as the first line, keeping the others
        #[arg(long)]
        rotate: bool,
    },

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

#[derive(Subcommand, Debug)]
enum CertCommand {
    /// Create what is missing or due; with --host or --ca, replace it now
    #[command(help_template = SUB_TEMPLATE)]
    New {
        /// Issue a new server key and certificate under the same authority
        #[arg(long)]
        host: bool,

        /// Create a new authority (and server certificate). Every host that
        /// connects to this one needs the new work/public/ca.crt
        #[arg(long, conflicts_with = "host")]
        ca: bool,
    },
}

#[derive(Subcommand, Debug)]
enum JobCommand {
    /// Show each job's schedule, last run, and level
    #[command(help_template = SUB_TEMPLATE)]
    Status {
        /// Jobs to show (default: all)
        #[arg(value_name = "NAME")]
        names: Vec<String>,

        /// Output as JSON
        #[arg(long)]
        json: bool,
    },

    /// Run jobs now
    #[command(help_template = SUB_TEMPLATE, after_help = JOB_START_AFTER_HELP)]
    Start {
        /// Jobs to start
        #[arg(value_name = "NAME", required = true)]
        names: Vec<String>,

        /// Show the run's output until it ends, and exit with its exit code
        #[arg(short, long)]
        wait: bool,
    },

    /// Stop runs that are going
    #[command(help_template = SUB_TEMPLATE, after_help = JOB_STOP_AFTER_HELP)]
    Stop {
        /// Jobs to stop
        #[arg(value_name = "NAME", required = true)]
        names: Vec<String>,
    },

    /// Stop jobs' runs, then start them again
    #[command(help_template = SUB_TEMPLATE)]
    Restart {
        /// Jobs to restart
        #[arg(value_name = "NAME", required = true)]
        names: Vec<String>,
    },

    /// Print a job's latest log
    #[command(help_template = SUB_TEMPLATE)]
    Log {
        /// The job
        #[arg(value_name = "NAME")]
        name: String,

        /// Keep printing until a run that is going ends
        #[arg(short, long)]
        follow: bool,

        /// Print only the log file's path
        #[arg(long)]
        path: bool,
    },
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
            if let Some(src) = crate::install::error_source(&e) {
                eprintln!("  = source: {src}");
            }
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
            // Running local services with a port are asked for their RMP
            // status (for JSON always, for text with -v).
            let local_asks: Vec<&str> = services
                .iter()
                .zip(&reports)
                .filter(|(s, r)| s.port.is_some() && r.state == service::State::Running)
                .map(|(s, _)| s.name.as_str())
                .collect();
            if json {
                p.status_json(&reports, &ask_statuses(&rata, &config, &local_asks));
            } else if services.is_empty()
                && !(verbose && names.is_empty() && !config.remotes.is_empty())
            {
                p.note("no services configured");
            } else {
                let endpoints: std::collections::BTreeMap<String, String> = if verbose {
                    services
                        .iter()
                        .filter_map(|s| Some((s.name.clone(), rmp_endpoint(&config, s)?)))
                        .collect()
                } else {
                    Default::default()
                };
                let with_remotes = verbose && names.is_empty();
                let statuses = if verbose {
                    // And remote services.
                    let mut ask = local_asks.clone();
                    if with_remotes {
                        ask.extend(config.remotes.iter().map(|r| r.name.as_str()));
                    }
                    ask_statuses(&rata, &config, &ask)
                } else {
                    Default::default()
                };
                if !services.is_empty() {
                    p.status(&reports, verbose, &endpoints, &statuses);
                }
                if with_remotes {
                    p.remotes(&config, &statuses);
                }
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
        Command::Job {
            action,
            names,
            json,
        } => {
            let action = match action {
                None => job::Action::Status { names, json },
                Some(JobCommand::Status { names, json }) => job::Action::Status { names, json },
                Some(JobCommand::Start { names, wait }) => job::Action::Start { names, wait },
                Some(JobCommand::Stop { names }) => job::Action::Stop { names },
                Some(JobCommand::Restart { names }) => job::Action::Restart { names },
                Some(JobCommand::Log { name, follow, path }) => {
                    job::Action::Log { name, follow, path }
                }
            };
            job::run(action, quiet)
        }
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
            let rata = Rata::from_path(&root)?;
            let installed = crate::install::install(&rata, false)?;
            if !installed.ok() {
                output::install(&installed, false, quiet);
                return Ok(EXIT_FAILED);
            }
            output::init(&report, quiet);
            Ok(EXIT_OK)
        }
        Command::Install {
            check,
            print,
            adopt,
        } => {
            let rata = Rata::from_env()?;
            if let Some(name) = print {
                return Ok(match crate::install::print(&rata, &name)? {
                    Ok(text) => {
                        output::raw(&text);
                        EXIT_OK
                    }
                    Err(message) => {
                        eprintln!("{message}");
                        EXIT_FAILED
                    }
                });
            }
            let _lock = if check {
                None
            } else {
                rata.ensure_runtime_dirs()?;
                Some(Lock::acquire(&rata, Lock::wait_limit())?)
            };
            if adopt {
                let moved = crate::install::adopt(&rata)?;
                output::adopted(&rata, &moved, quiet);
            }
            let report = crate::install::install(&rata, check)?;
            output::install(&report, check, quiet);
            Ok(if report.ok() { EXIT_OK } else { EXIT_FAILED })
        }
        Command::Cert { action, pem } => {
            let rata = Rata::from_env()?;
            match action {
                None => tls::show(&rata, pem),
                Some(CertCommand::New { host, ca }) => tls::new(&rata, host, ca),
            }
        }
        Command::Secret { file, rotate } => tls::secret(&file, rotate),
        Command::Check => {
            let (rata, config) = load()?;
            let all: Vec<_> = config.services.iter().collect();
            let monitor = crate::monitor::MonitorConfig::load(&rata)?;
            let archive = crate::archive::ArchiveConfig::load(&rata)?;
            let cron = crate::cron::CronConfig::load(&rata)?;
            let p = Printer::new(&rata, &all, quiet);
            p.check(&config, &service::check(&rata, &config));
            p.check_monitor(&monitor);
            p.check_archive(&archive);
            p.check_cron(&cron);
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

/// How long `rata status -v` waits for each service's `status`.
const STATUS_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Ask each of `names` for its RMP `status`, all at once, for `rata status
/// -v`.
fn ask_statuses(
    rata: &Rata,
    config: &crate::config::Config,
    names: &[&str],
) -> std::collections::BTreeMap<String, crate::rmp::status::Answer> {
    use crate::rmp::status::{self, Answer};
    let asks: Vec<_> = names
        .iter()
        .map(|&name| {
            let opts = crate::rmp::setup::client_options(rata, config, name);
            let handle = std::thread::spawn(move || match opts {
                Ok(mut o) => {
                    o.connect_timeout = o.connect_timeout.min(STATUS_WAIT);
                    o.request_timeout = o.request_timeout.min(STATUS_WAIT);
                    status::ask(o)
                }
                Err(e) => Answer::Failed(format!("cannot ask for status: {e}")),
            });
            (name.to_string(), handle)
        })
        .collect();
    asks.into_iter()
        .map(|(name, h)| {
            let a = h
                .join()
                .unwrap_or_else(|_| Answer::Failed("asking for status failed".into()));
            (name, a)
        })
        .collect()
}

/// The `status` line of `rata status -v`: the level and summary a service
/// reported, or why there is none.
fn status_line(a: &crate::rmp::status::Answer) -> String {
    use crate::rmp::status::{Answer, Level};
    match a {
        Answer::Status(s) => {
            let level = match s.level {
                Level::Ok => "OK",
                Level::Warn => "WARN",
                Level::Error => "ERROR",
            };
            format!("{level:<5}  {}", s.summary).trim_end().to_string()
        }
        Answer::NotOffered => "none (the service has no status topic)".into(),
        Answer::Failed(why) => format!("ERROR  {why}"),
    }
}

/// A reported status in `rata status --json`: `answered` with the level,
/// summary, and the service's own fields; `none` (no status topic); or
/// `failed` with why.
fn status_json(a: &crate::rmp::status::Answer) -> serde_json::Value {
    use crate::rmp::status::Answer;
    match a {
        Answer::Status(s) => serde_json::json!({
            "result": "answered",
            "level": s.level.as_str(),
            "summary": s.summary,
            "fields": s.fields,
        }),
        Answer::NotOffered => serde_json::json!({ "result": "none" }),
        Answer::Failed(why) => serde_json::json!({ "result": "failed", "message": why }),
    }
}

/// Where a local service serves RMP, for `rata status -v`: its listen
/// addresses, TLS, and the secrets it accepts.
fn rmp_endpoint(config: &crate::config::Config, svc: &crate::config::Service) -> Option<String> {
    let port = svc.port?;
    let eff = config.rmp_for(&svc.rmp);
    Some(format!(
        "port {port} on {}; {}; {}",
        config.listen_hosts(svc).join(", "),
        rmp_tls(&eff.cert),
        rmp_secret(&eff.secret)
    ))
}

fn rmp_tls(cert: &Option<crate::config::CertSetting>) -> String {
    use crate::config::CertSetting;
    match cert {
        Some(CertSetting::Off) => "no TLS".into(),
        Some(CertSetting::File(f)) => format!("TLS, trusting {f}"),
        _ => "TLS".into(),
    }
}

fn rmp_secret(secret: &Option<crate::config::SecretSetting>) -> String {
    use crate::config::SecretSetting;
    match secret {
        Some(SecretSetting::Files(f)) if !f.is_empty() => format!("secret {}", f.join(", ")),
        _ => "no secret".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_json_shapes() {
        use crate::rmp::status::{Answer, ServiceStatus};
        assert_eq!(
            status_json(&Answer::Status(
                ServiceStatus::warn("feed behind").field("lag_ms", 4120)
            )),
            serde_json::json!({
                "result": "answered", "level": "warn", "summary": "feed behind",
                "fields": {"lag_ms": 4120},
            })
        );
        assert_eq!(
            status_json(&Answer::NotOffered),
            serde_json::json!({"result": "none"})
        );
        assert_eq!(
            status_json(&Answer::Failed("does not answer on RMP: x".into())),
            serde_json::json!({"result": "failed", "message": "does not answer on RMP: x"})
        );
    }

    #[test]
    fn status_lines() {
        use crate::rmp::status::{Answer, ServiceStatus};
        assert_eq!(
            status_line(&Answer::Status(ServiceStatus::warn("feed behind"))),
            "WARN   feed behind"
        );
        assert_eq!(status_line(&Answer::Status(ServiceStatus::ok(""))), "OK");
        assert_eq!(
            status_line(&Answer::NotOffered),
            "none (the service has no status topic)"
        );
        assert_eq!(
            status_line(&Answer::Failed("does not answer on RMP: x".into())),
            "ERROR  does not answer on RMP: x"
        );
    }

    #[test]
    fn clap_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
