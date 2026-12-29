//! Service operations: start, stop, restart, status, and check.
//!
//! These functions do the work and return structured results; the `rata`
//! CLI only formats them. They do not take the rata lock; callers that
//! change services (`start`, `stop`, `restart`) should hold a
//! [`Lock`](crate::lock::Lock).

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitStatus;
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::config::{Config, Service};
use crate::env::Rata;
use crate::error::Result;
use crate::logfile;
use crate::process::{self, Graceful, ProcessInfo, ProcessTable};

/// How long after starting a service rata checks that it is still running.
pub const START_CHECK_DELAY: Duration = Duration::from_millis(500);

/// How long rata waits for a process to disappear after force-stopping it.
pub const KILL_WAIT: Duration = Duration::from_secs(5);

const POLL: Duration = Duration::from_millis(50);

// ---------------------------------------------------------------- start

/// What happened when starting one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartOutcome {
    /// The service was started and its process matches the config.
    Started {
        /// Matching PIDs (the started process first, when it matches).
        pids: Vec<u32>,
        /// The new log file.
        log: PathBuf,
    },
    /// A matching process was already running; nothing was started.
    AlreadyRunning {
        /// Matching PIDs.
        pids: Vec<u32>,
    },
    /// The process started and is still running, but no process matches the
    /// service's psline (or start command), so rata cannot detect or stop it.
    /// The process is left running.
    Unmatched {
        /// The started process.
        pid: u32,
        /// `"psline"` or `"start command"`: what failed to match.
        field: &'static str,
        /// The new log file.
        log: PathBuf,
    },
    /// The service could not be started.
    Failed {
        /// Why, in one line.
        reason: String,
        /// The log file, if one was created.
        log: Option<PathBuf>,
    },
    /// Not started: in a cluster, its `run_in` leaves out the node's role.
    /// Not an error.
    Held {
        /// The roles it runs in.
        run_in: Vec<crate::cluster::Role>,
        /// The node's state, as saved (`None`: never started).
        node: Option<crate::cluster::State>,
    },
}

impl StartOutcome {
    /// For [`StartOutcome::Held`]: `runs in primary; the node is SECONDARY`.
    pub fn held_reason(&self) -> Option<String> {
        match self {
            StartOutcome::Held { run_in, node } => Some(format!(
                "runs in {}; the node is {}",
                run_in
                    .iter()
                    .map(|r| r.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                node.map_or("STOPPED", |s| s.as_str())
            )),
            _ => None,
        }
    }
}

/// The result of starting one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartReport {
    /// Service name.
    pub name: String,
    /// What happened.
    pub outcome: StartOutcome,
}

impl StartReport {
    /// Whether the service is running after the start.
    pub fn ok(&self) -> bool {
        matches!(
            self.outcome,
            StartOutcome::Started { .. }
                | StartOutcome::AlreadyRunning { .. }
                | StartOutcome::Held { .. }
        )
    }
}

/// Start each service that is not already running, in the given order.
///
/// All services are launched first; then rata waits [`START_CHECK_DELAY`]
/// once and checks every new process, so starting many services takes about
/// half a second in total.
///
/// In a cluster, a service whose `run_in` leaves out the node's role (as
/// saved in `work/cluster/state.json`) isn't started: its outcome is
/// [`StartOutcome::Held`], unless it is already running.
pub fn start(rata: &Rata, services: &[&Service]) -> Result<Vec<StartReport>> {
    let role = crate::cluster::current_role(rata);
    let node = crate::cluster::saved_state(rata);
    type Indexed<'a> = Vec<(usize, &'a Service)>;
    let (run, held): (Indexed<'_>, Indexed<'_>) = services
        .iter()
        .copied()
        .enumerate()
        .partition(|(_, s)| s.run_in.is_none() || s.runs_in(role));
    let table = process::scan();
    let mut out: Vec<(usize, StartReport)> = Vec::new();
    let mut to_start = Vec::new();
    for (i, s) in held {
        if table.find(&s.match_command(rata)).is_empty() {
            out.push((
                i,
                StartReport {
                    name: s.name.clone(),
                    outcome: StartOutcome::Held {
                        run_in: s.run_in.clone().unwrap_or_default(),
                        node,
                    },
                },
            ));
        } else {
            to_start.push((i, s));
        }
    }
    to_start.extend(run);
    to_start.sort_by_key(|(i, _)| *i);
    let list: Vec<&Service> = to_start.iter().map(|(_, s)| *s).collect();
    let reports = start_in_role(rata, &list)?;
    out.extend(to_start.iter().map(|(i, _)| *i).zip(reports));
    out.sort_by_key(|(i, _)| *i);
    Ok(out.into_iter().map(|(_, r)| r).collect())
}

/// [`start`] without holding any service: for the monitor, which starts
/// the services of the role the node is taking before it saves it.
pub fn start_in_role(rata: &Rata, services: &[&Service]) -> Result<Vec<StartReport>> {
    rata.ensure_runtime_dirs()?;
    let table = process::scan();
    let mut outcomes: Vec<Option<StartOutcome>> = vec![None; services.len()];
    let mut launched = Vec::new();

    for (i, svc) in services.iter().enumerate() {
        let matcher = svc.match_command(rata);
        let running = table.find(&matcher);
        if !running.is_empty() {
            if crate::runrec::read(rata, &svc.name).is_none_or(|r| !r.live(&table)) {
                crate::runrec::write(rata, &svc.name, &running);
            }
            outcomes[i] = Some(StartOutcome::AlreadyRunning {
                pids: running.iter().map(|p| p.pid).collect(),
            });
            continue;
        }
        let (log_path, log_file) = match logfile::create(&rata.log_dir(), &svc.name) {
            Ok(x) => x,
            Err(e) => {
                outcomes[i] = Some(StartOutcome::Failed {
                    reason: format!(
                        "cannot create log file in {}: {e}",
                        rata.display_path(&rata.log_dir())
                    ),
                    log: None,
                });
                continue;
            }
        };
        let cmd = svc.start_command(rata);
        let mut log_for_errors = log_file.try_clone().ok();
        match process::spawn_detached_with_env(&cmd, rata, log_file, &[("RATA_SERVICE", &svc.name)])
        {
            Ok(child) => launched.push((i, child, log_path)),
            Err(e) => {
                let reason = format!("cannot run {}: {}", cmd.program(), describe_io(&e));
                if let Some(f) = log_for_errors.as_mut() {
                    let _ = writeln!(f, "rata: {reason}");
                }
                outcomes[i] = Some(StartOutcome::Failed {
                    reason,
                    log: Some(log_path),
                });
            }
        }
    }

    if !launched.is_empty() {
        let deadline = Instant::now() + START_CHECK_DELAY;
        let mut exited: Vec<Option<ExitStatus>> = vec![None; launched.len()];
        loop {
            for (j, (_, child, _)) in launched.iter_mut().enumerate() {
                if exited[j].is_none()
                    && let Ok(Some(status)) = child.try_wait()
                {
                    exited[j] = Some(status);
                }
            }
            if exited.iter().all(Option::is_some) || Instant::now() >= deadline {
                break;
            }
            thread::sleep(POLL);
        }
        let table = process::scan();
        let record = |svc: &Service, pids: &[u32]| {
            let procs: Vec<&ProcessInfo> = table
                .processes()
                .iter()
                .filter(|p| pids.contains(&p.pid))
                .collect();
            crate::runrec::write(rata, &svc.name, &procs);
        };
        for ((i, child, log), status) in launched.into_iter().zip(exited) {
            let svc = services[i];
            outcomes[i] = Some(match status {
                Some(status) => StartOutcome::Failed {
                    reason: format!(
                        "exited within {}ms ({})",
                        START_CHECK_DELAY.as_millis(),
                        describe_exit(status)
                    ),
                    log: Some(log),
                },
                None => {
                    let mut pids: Vec<u32> = table
                        .find(&svc.match_command(rata))
                        .iter()
                        .map(|p| p.pid)
                        .collect();
                    if pids.is_empty() {
                        StartOutcome::Unmatched {
                            pid: child.id(),
                            field: if svc.psline.is_some() {
                                "psline"
                            } else {
                                "start command"
                            },
                            log,
                        }
                    } else {
                        if let Some(pos) = pids.iter().position(|p| *p == child.id()) {
                            pids.swap(0, pos);
                        }
                        record(svc, &pids);
                        StartOutcome::Started { pids, log }
                    }
                }
            });
        }
    }

    Ok(services
        .iter()
        .zip(outcomes)
        .map(|(svc, outcome)| StartReport {
            name: svc.name.clone(),
            outcome: outcome.expect("every service has an outcome"),
        })
        .collect())
}

fn describe_exit(status: ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("code {code}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return format!("killed by signal {sig}");
        }
    }
    status.to_string()
}

fn describe_io(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound => "program not found".into(),
        io::ErrorKind::PermissionDenied => "permission denied".into(),
        _ => e.to_string(),
    }
}

// ---------------------------------------------------------------- stop

/// Why a stop needed force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForceReason {
    /// The process did not exit within the graceful timeout.
    Timeout(Duration),
    /// No graceful stop was possible (Windows: shared or unattachable
    /// console). The text says why.
    NoGraceful(String),
}

/// Why one process could not be stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopFailureKind {
    /// The OS refused the signal or termination request.
    PermissionDenied {
        /// The signal or call that was refused (e.g. `SIGTERM`).
        signal: &'static str,
    },
    /// The process survived the forced stop.
    StillRunning {
        /// How long rata waited after the forced stop.
        waited: Duration,
    },
    /// Any other error.
    Other(String),
}

/// One process that could not be stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopFailure {
    /// Process ID.
    pub pid: u32,
    /// Why.
    pub kind: StopFailureKind,
}

/// What happened when stopping one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopOutcome {
    /// Every matching process stopped.
    Stopped {
        /// The PIDs that were stopped.
        pids: Vec<u32>,
        /// Set if any process had to be force-stopped.
        forced: Option<ForceReason>,
    },
    /// No matching process was running.
    NotRunning,
    /// At least one matching process is still running.
    Failed {
        /// The PIDs that did stop.
        stopped: Vec<u32>,
        /// The PIDs that did not, and why.
        failures: Vec<StopFailure>,
    },
}

/// The result of stopping one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopReport {
    /// Service name.
    pub name: String,
    /// What happened.
    pub outcome: StopOutcome,
}

impl StopReport {
    /// Whether the service is stopped afterwards.
    pub fn ok(&self) -> bool {
        !matches!(self.outcome, StopOutcome::Failed { .. })
    }
}

/// Stop each service, in **reverse** of the given order.
///
/// `timeout` overrides every service's `stop_timeout`. `on_report` is called
/// as each service finishes, so callers can show progress.
pub fn stop(
    rata: &Rata,
    services: &[&Service],
    timeout: Option<Duration>,
    mut on_report: impl FnMut(&StopReport),
) -> Vec<StopReport> {
    let mut reports = Vec::with_capacity(services.len());
    for svc in services.iter().rev() {
        let report = StopReport {
            name: svc.name.clone(),
            outcome: stop_one(rata, svc, timeout.unwrap_or_else(|| svc.stop_timeout())),
        };
        if report.ok() {
            crate::runrec::remove(rata, &svc.name);
        }
        on_report(&report);
        reports.push(report);
    }
    reports
}

fn stop_one(rata: &Rata, svc: &Service, timeout: Duration) -> StopOutcome {
    let table = process::scan();
    let procs: Vec<ProcessInfo> = table
        .find(&svc.match_command(rata))
        .into_iter()
        .cloned()
        .collect();
    if procs.is_empty() {
        return StopOutcome::NotRunning;
    }

    let mut failures = Vec::new();
    let mut waiting = Vec::new();
    let mut kill_now = Vec::new();
    let mut no_graceful = None;
    for p in &procs {
        match process::terminate(p, &table) {
            Ok(Graceful::Sent) => waiting.push(p.clone()),
            Ok(Graceful::Unavailable(why)) => {
                no_graceful.get_or_insert(why);
                kill_now.push(p.clone());
            }
            Err(e) => failures.push(failure(p.pid, &e, process::GRACEFUL_SIGNAL)),
        }
    }

    let timed_out = wait_for_exit(&waiting, timeout);
    let forced = if let Some(why) = no_graceful {
        Some(ForceReason::NoGraceful(why))
    } else if !timed_out.is_empty() {
        Some(ForceReason::Timeout(timeout))
    } else {
        None
    };

    let mut killed = Vec::new();
    for p in timed_out.into_iter().chain(kill_now) {
        match process::kill(&p, &table) {
            Ok(()) => killed.push(p),
            Err(e) => failures.push(failure(p.pid, &e, process::FORCE_SIGNAL)),
        }
    }
    for p in wait_for_exit(&killed, KILL_WAIT) {
        failures.push(StopFailure {
            pid: p.pid,
            kind: StopFailureKind::StillRunning { waited: KILL_WAIT },
        });
    }

    let failed: Vec<u32> = failures.iter().map(|f| f.pid).collect();
    let stopped: Vec<u32> = procs
        .iter()
        .map(|p| p.pid)
        .filter(|pid| !failed.contains(pid))
        .collect();
    if failures.is_empty() {
        StopOutcome::Stopped {
            pids: stopped,
            forced,
        }
    } else {
        StopOutcome::Failed { stopped, failures }
    }
}

fn failure(pid: u32, e: &io::Error, signal: &'static str) -> StopFailure {
    let kind = if e.kind() == io::ErrorKind::PermissionDenied {
        StopFailureKind::PermissionDenied { signal }
    } else {
        StopFailureKind::Other(format!("{signal} failed: {e}"))
    };
    StopFailure { pid, kind }
}

/// Wait up to `timeout` for `procs` to exit; return the ones still running.
fn wait_for_exit(procs: &[ProcessInfo], timeout: Duration) -> Vec<ProcessInfo> {
    let deadline = Instant::now() + timeout;
    let mut remaining = procs.to_vec();
    loop {
        remaining = process::still_running(&remaining);
        if remaining.is_empty() || Instant::now() >= deadline {
            return remaining;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

// ---------------------------------------------------------------- restart

/// The result of `restart`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestartReport {
    /// Stop results, in reverse order.
    pub stopped: Vec<StopReport>,
    /// Start results, in order, for services that stopped successfully.
    pub started: Vec<StartReport>,
}

impl RestartReport {
    /// Whether every service stopped and started again.
    pub fn ok(&self) -> bool {
        self.stopped.iter().all(StopReport::ok) && self.started.iter().all(StartReport::ok)
    }
}

/// Stop the services (reverse order), then start the ones that stopped (in order).
pub fn restart(
    rata: &Rata,
    services: &[&Service],
    timeout: Option<Duration>,
    on_stop: impl FnMut(&StopReport),
) -> Result<RestartReport> {
    let stopped = stop(rata, services, timeout, on_stop);
    let to_start: Vec<&Service> = services
        .iter()
        .copied()
        .filter(|s| stopped.iter().any(|r| r.name == s.name && r.ok()))
        .collect();
    let started = start(rata, &to_start)?;
    Ok(RestartReport { stopped, started })
}

// ---------------------------------------------------------------- act

/// Start, stop, or restart a selection under the install's lock, as
/// `rata start`, `rata stop`, and `rata restart` do (except their node
/// commands in a cluster, which go to the monitor), and as every rata
/// library's start, stop, and restart do.
///
/// `whole_node` says no names were given, so the selection is the
/// node's own. In an install that isn't a node of a cluster, the
/// standalone node's state then follows (`work/cluster/state.json`):
/// STARTING_PRIMARY then PRIMARY for a start, STOPPING_PRIMARY then
/// STOPPED (once every service stopped) for a stop, and both for a
/// restart. That state is what [`start`] holds services by, and what
/// `rata node` and `rata::cluster::node::state` report.
///
/// The lock is taken only when there is something to do. `on_stop` sees
/// each stop as it ends. A start leaves `stopped` empty, a stop
/// `started`.
///
/// ```no_run
/// use rata::config::Action;
/// use rata::{Config, Rata};
///
/// let rata = Rata::from_env()?;
/// let config = Config::load(&rata)?;
/// // A bare `rata stop`: every service but the explicit_stop ones, and
/// // outside a cluster, the node is STOPPED once they all stopped.
/// let sel = config.select_for(Action::Stop, &[], false)?;
/// let report = rata::service::act(&rata, Action::Stop, &sel.services, true, None, |r| {
///     println!("{}: {:?}", r.name, r.outcome)
/// })?;
/// assert!(report.ok());
/// # Ok::<(), rata::Error>(())
/// ```
pub fn act(
    rata: &Rata,
    action: crate::config::Action,
    services: &[&Service],
    whole_node: bool,
    timeout: Option<Duration>,
    mut on_stop: impl FnMut(&StopReport),
) -> Result<RestartReport> {
    use crate::cluster::State as S;
    use crate::config::Action;
    let standalone = whole_node && !crate::cluster::in_cluster(rata);
    let mut report = RestartReport {
        stopped: Vec::new(),
        started: Vec::new(),
    };
    if services.is_empty() && !standalone {
        return Ok(report);
    }
    let _lock = crate::lock::Lock::acquire(rata, crate::lock::Lock::wait_limit())?;
    let cmd = match action {
        Action::Start => "rata start",
        Action::Stop => "rata stop",
        Action::Restart => "rata restart",
    };
    let mark = |state: S, done: &str| {
        if standalone {
            let reason = format!("{done} ({cmd} by {})", crate::cluster::user());
            crate::cluster::save_standalone(rata, state, &reason);
        }
    };
    let mut to_start: Vec<&Service> = services.to_vec();
    if action != Action::Start {
        mark(S::StoppingPrimary, "stopping");
        report.stopped = stop(rata, services, timeout, &mut on_stop);
        if report.stopped.iter().all(StopReport::ok) {
            mark(S::Stopped, "stopped");
        }
        to_start.retain(|s| report.stopped.iter().any(|r| r.name == s.name && r.ok()));
    }
    if action != Action::Stop {
        mark(S::StartingPrimary, "starting");
        report.started = start(rata, &to_start)?;
        mark(S::Primary, "started");
    }
    Ok(report)
}

// ---------------------------------------------------------------- status

/// Whether a service is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// At least one matching process is running.
    Running,
    /// No matching process is running.
    Stopped,
    /// Not running because the node's role keeps it stopped (its `run_in`
    /// leaves the role out). Not an error.
    Held,
    /// Not running, and rata started it and didn't stop it: it ended
    /// without a clean stop (its run record is stale).
    Crashed,
}

impl State {
    /// `running`, `stopped`, `held`, or `crashed`.
    pub fn as_str(self) -> &'static str {
        match self {
            State::Running => "running",
            State::Stopped => "stopped",
            State::Held => "held",
            State::Crashed => "crashed",
        }
    }

    /// Whether this is as it should be: running, or held by the node's
    /// role.
    pub fn ok(self) -> bool {
        matches!(self, State::Running | State::Held)
    }
}

/// The status of one service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatusReport {
    /// Service name.
    pub name: String,
    /// Service description.
    pub description: Option<String>,
    /// Running or stopped.
    pub state: State,
    /// The command line processes must match, split into arguments.
    #[serde(skip)]
    pub psline: Vec<String>,
    /// Matching processes.
    pub processes: Vec<ProcessInfo>,
    /// The most recent log file, if any.
    pub log: Option<PathBuf>,
    /// Processes running the same program that do not match.
    pub near_misses: Vec<ProcessInfo>,
}

/// The status of each service, in the given order.
pub fn status(rata: &Rata, services: &[&Service]) -> Vec<StatusReport> {
    let table = process::scan();
    let role = crate::cluster::current_role(rata);
    services
        .iter()
        .map(|svc| {
            let m = svc.match_command(rata);
            let processes: Vec<ProcessInfo> = table.find(&m).into_iter().cloned().collect();
            let state = if !processes.is_empty() {
                State::Running
            } else if crate::runrec::read(rata, &svc.name).is_some_and(|r| !r.live(&table)) {
                State::Crashed
            } else if svc.run_in.is_some() && !svc.runs_in(role) {
                State::Held
            } else {
                State::Stopped
            };
            StatusReport {
                name: svc.name.clone(),
                description: svc.description.clone(),
                state,
                psline: m.args().to_vec(),
                processes,
                log: logfile::latest(&rata.log_dir(), &svc.name),
                near_misses: table.near_misses(&m).into_iter().cloned().collect(),
            }
        })
        .collect()
}

/// The `rata status --json` document for `services` (in that order):
/// `{"version": 1, "services": [...]}`, each service its
/// [`StatusReport`] plus, for a running local service with a port,
/// `rmp_status`: what it answered on RMP's `status` topic
/// ([`Answer::to_json`](crate::rmp::status::Answer::to_json)). The
/// services are asked all at once, for at most
/// [`ASK_WAIT`](crate::rmp::status::ASK_WAIT) each.
#[cfg(feature = "rmp")]
pub fn status_json(rata: &Rata, config: &Config, services: &[&Service]) -> serde_json::Value {
    use crate::rmp::status;
    let reports = self::status(rata, services);
    let asks: Vec<&str> = services
        .iter()
        .zip(&reports)
        .filter(|(s, r)| s.port.is_some() && r.state == State::Running)
        .map(|(s, _)| s.name.as_str())
        .collect();
    let answers = status::ask_all(rata, config, &asks, status::ASK_WAIT);
    status_document(&reports, &answers)
}

/// The `rata status --json` document from reports already made and the
/// services' answers, by name.
#[cfg(feature = "rmp")]
pub fn status_document(
    reports: &[StatusReport],
    answers: &std::collections::BTreeMap<String, crate::rmp::status::Answer>,
) -> serde_json::Value {
    let services: Vec<serde_json::Value> = reports
        .iter()
        .map(|r| {
            let mut v = serde_json::to_value(r).expect("status is serializable");
            if let (Some(a), Some(m)) = (answers.get(&r.name), v.as_object_mut()) {
                m.insert("rmp_status".into(), a.to_json());
            }
            v
        })
        .collect();
    serde_json::json!({ "version": 1, "services": services })
}

/// The log files that may still be written to: the newest log of each
/// service that is running. Every other file in `work/log` is closed.
pub fn current_logs(rata: &Rata, config: &Config) -> Vec<PathBuf> {
    let services: Vec<&Service> = config.services.iter().collect();
    status(rata, &services)
        .into_iter()
        .filter(|r| r.state == State::Running)
        .filter_map(|r| r.log)
        .collect()
}

// ---------------------------------------------------------------- check

/// Descriptions longer than this get a warning from `check`.
pub const LONG_DESCRIPTION: usize = 60;

/// What `check` found for one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckReport {
    /// Service name.
    pub name: String,
    /// Service description.
    pub description: Option<String>,
    /// The `start` command, split and expanded.
    pub start: Vec<String>,
    /// The `psline`, split and expanded, if set.
    pub psline: Option<Vec<String>>,
    /// Processes matching right now.
    pub matches: Vec<ProcessInfo>,
    /// Processes running the same program that do not match.
    pub near_misses: Vec<ProcessInfo>,
    /// Whether bare `start` and `restart` skip the service.
    pub explicit_start: bool,
    /// Whether bare `stop` and `restart` skip the service.
    pub explicit_stop: bool,
    /// Problems that do not make the config invalid.
    pub warnings: Vec<String>,
}

/// Inspect every service in a (valid) config against the running processes.
pub fn check(rata: &Rata, config: &Config) -> Vec<CheckReport> {
    check_with(rata, config, &process::scan())
}

/// Like [`check`], against a given process table.
pub fn check_with(rata: &Rata, config: &Config, table: &ProcessTable) -> Vec<CheckReport> {
    config
        .services
        .iter()
        .map(|svc| {
            let start = svc.start_command(rata);
            let m = svc.match_command(rata);
            let matches: Vec<ProcessInfo> = table.find(&m).into_iter().cloned().collect();
            let mut warnings = Vec::new();
            if start.program_is_relative_path() {
                warnings.push(format!(
                    "start runs a relative path (\"{}\"); a process started by hand from another directory will not match. Use ${{RATA}}/{} instead",
                    start.program(),
                    start.program()
                ));
            }
            if matches.len() > 1 {
                let what = if svc.psline.is_some() { "psline" } else { "start" };
                warnings.push(format!("{what} matches {} processes", matches.len()));
            }
            #[cfg(feature = "cluster")]
            if !svc.explicit_stop
                && crate::monitor::is_monitor(rata, svc)
                && crate::cluster::in_cluster(rata)
            {
                warnings.push(
                    "in a cluster, the monitor runs the node and must keep running when the node stops: set explicit_stop = true".to_string(),
                );
            }
            if let Some(d) = &svc.description
                && d.chars().count() > LONG_DESCRIPTION {
                    warnings.push(format!(
                        "description is longer than {LONG_DESCRIPTION} characters; it is meant as a short name"
                    ));
                }
            CheckReport {
                name: svc.name.clone(),
                description: svc.description.clone(),
                start: start.args().to_vec(),
                psline: svc.psline.as_ref().map(|_| m.args().to_vec()),
                near_misses: table.near_misses(&m).into_iter().cloned().collect(),
                matches,
                explicit_start: svc.explicit_start,
                explicit_stop: svc.explicit_stop,
                warnings,
            }
        })
        .collect()
}
