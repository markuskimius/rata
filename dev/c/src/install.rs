//! A rata install: its folders, its services (local and remote), their
//! status, and starting, stopping, and restarting them, as `rata status`,
//! `rata start`, `rata stop`, and `rata restart` do.

use rata_rs::config::{Action, Config};
use rata_rs::lock::Lock;
use rata_rs::service::{self, ForceReason, StartOutcome, State, StopFailureKind, StopOutcome};
use rata_rs::{Rata, Service};
use std::ffi::{CStr, CString, c_char, c_int};
use std::path::Path;
use std::time::Duration;

use crate::{Fail, bad_arg, cstring, guard, opt_ptr, owned, rata_error, string_list, text};

/// A configured service that rata runs (a `[[service]]` with `start`).
/// It belongs to its install.
pub struct rata_service {
    name: CString,
    description: Option<CString>,
    start: Vec<CString>,
    port: u16,
    explicit_start: bool,
    explicit_stop: bool,
}

/// A remote service: a `[[service]]` without `start`, reached over RMP.
/// It belongs to its install.
pub struct rata_remote {
    name: CString,
    description: Option<CString>,
    host: CString,
    port: u16,
}

/// A rata install: its root folder and its service configuration
/// (`work/cfg/service.toml`), read when it is opened and by
/// rata_install_reload. Its functions may be called from several threads
/// at once, except rata_install_reload and rata_install_free.
pub struct rata_install {
    pub(crate) rata: Rata,
    pub(crate) config: Config,
    root: CString,
    paths: Vec<CString>,
    services: Vec<rata_service>,
    remotes: Vec<rata_remote>,
}

/// A folder or file of an install, for rata_install_path.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum rata_path {
    /// The root: `$RATA`.
    Root = 0,
    /// `core`, rata's own package.
    Core = 1,
    /// `core/cfg`: the configuration sources users edit.
    CoreCfg = 2,
    /// `work`.
    Work = 3,
    /// `work/cfg`: the rendered configuration `rata install` writes.
    Cfg = 4,
    /// `work/log`: the services' logs.
    Log = 5,
    /// `work/run`: locks and other run-time files.
    Run = 6,
    /// `work/monitor`: the monitor's samples.
    Monitor = 7,
    /// `work/cron`: the scheduler's run files.
    Cron = 8,
    /// `work/cron/state`: each job's state file.
    CronState = 9,
    /// `work/log/cron`: the jobs' logs.
    CronLog = 10,
    /// `work/run/cron`: the jobs' locks.
    CronRun = 11,
    /// `work/cfg/service.toml`.
    ServiceToml = 12,
    /// `work/cfg/monitor.toml`.
    MonitorToml = 13,
    /// `work/cfg/archive.toml`.
    ArchiveToml = 14,
    /// `work/cfg/cron.toml`.
    CronToml = 15,
    /// `work/private`: secrets and keys.
    Private = 16,
    /// `work/public`: certificates.
    Public = 17,
}

fn path_cstring(p: &Path) -> CString {
    cstring(&p.to_string_lossy())
}

fn load(rata: Rata) -> Result<rata_install, Fail> {
    let config = Config::load(&rata)?;
    let (private, public) = rata_rs::rmp::keys::paths(&rata);
    let paths = [
        rata.root().to_path_buf(),
        rata.core_dir(),
        rata.core_cfg_dir(),
        rata.work_dir(),
        rata.cfg_dir(),
        rata.log_dir(),
        rata.run_dir(),
        rata.monitor_dir(),
        rata.cron_dir(),
        rata.cron_state_dir(),
        rata.cron_log_dir(),
        rata.cron_run_dir(),
        rata.config_path(),
        rata.monitor_config_path(),
        rata.archive_config_path(),
        rata.cron_config_path(),
        private,
        public,
    ]
    .iter()
    .map(|p| path_cstring(p))
    .collect();
    let services = config
        .services
        .iter()
        .map(|s| rata_service {
            name: cstring(&s.name),
            description: s.description.as_deref().map(cstring),
            start: s
                .start_command(&rata)
                .args()
                .iter()
                .map(|a| cstring(a))
                .collect(),
            port: s.port.unwrap_or(0),
            explicit_start: s.explicit_start,
            explicit_stop: s.explicit_stop,
        })
        .collect();
    let remotes = config
        .remotes
        .iter()
        .map(|r| rata_remote {
            name: cstring(&r.name),
            description: r.description.as_deref().map(cstring),
            host: cstring(&r.host),
            port: r.port,
        })
        .collect();
    Ok(rata_install {
        root: cstring(rata.root_str()),
        rata,
        config,
        paths,
        services,
        remotes,
    })
}

/// Open the rata install at `root`, an absolute path, or, if `root` is
/// NULL, the one `$RATA` names, and read its service configuration. NULL
/// on failure: `rata_not_set`, `rata_invalid` (not absolute, missing, not
/// a folder), `config_not_found`, `config_invalid` (with the line and
/// column), or `config_read`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_install_open(
    root: *const c_char,
    err: *mut rata_error,
) -> *mut rata_install {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let rata = if root.is_null() {
                Rata::from_env()?
            } else {
                Rata::from_path(text(root).ok_or_else(|| bad_arg("root"))?)?
            };
            Ok(Box::into_raw(Box::new(load(rata)?)))
        })
    }
}

/// Read the service configuration again, as after `rata install`. Every
/// rata_service and rata_remote of the install, and the strings they
/// returned, are then invalid. On failure the install is left as it was.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_install_reload(i: *mut rata_install, err: *mut rata_error) -> c_int {
    unsafe {
        guard(err, -1, || {
            let i = i.as_mut().ok_or_else(|| bad_arg("install"))?;
            *i = load(i.rata.clone())?;
            Ok(0)
        })
    }
}

/// Release an install.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_install_free(i: *mut rata_install) {
    if !i.is_null() {
        drop(unsafe { Box::from_raw(i) });
    }
}

/// The install's root folder.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_install_root(i: *const rata_install) -> *const c_char {
    unsafe { i.as_ref() }.map_or(std::ptr::null(), |i| i.root.as_ptr())
}

/// A folder or file of the install (it may not exist yet); NULL if
/// `which` isn't a rata_path.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_install_path(i: *const rata_install, which: c_int) -> *const c_char {
    unsafe { i.as_ref() }
        .and_then(|i| usize::try_from(which).ok().and_then(|w| i.paths.get(w)))
        .map_or(std::ptr::null(), |p| p.as_ptr())
}

// ---------------------------------------------------------------- config

/// How many services rata runs: the `[[service]]` entries with `start`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_service_count(i: *const rata_install) -> usize {
    unsafe { i.as_ref() }.map_or(0, |i| i.services.len())
}

/// Service number `index`, in the configuration's order; NULL if there is
/// none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_service_at(
    i: *const rata_install,
    index: usize,
) -> *const rata_service {
    unsafe { i.as_ref() }
        .and_then(|i| i.services.get(index))
        .map_or(std::ptr::null(), |s| s as *const _)
}

/// The service named `name`: an exact match, or else the only service
/// whose name matches ignoring ASCII case, as rata's commands match names.
/// NULL on failure: `unknown_service`, `ambiguous_service`, or
/// `remote_service` (a remote service has no start; see rata_remote_find).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_service_find(
    i: *const rata_install,
    name: *const c_char,
    err: *mut rata_error,
) -> *const rata_service {
    unsafe {
        guard(err, std::ptr::null(), || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let name = text(name).ok_or_else(|| bad_arg("name"))?;
            let svc = i.config.lookup(name)?;
            let at = i.config.services.iter().position(|s| s.name == svc.name);
            Ok(at.map_or(std::ptr::null(), |n| &i.services[n] as *const _))
        })
    }
}

/// The service's name.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_service_name(s: *const rata_service) -> *const c_char {
    unsafe { s.as_ref() }.map_or(std::ptr::null(), |s| s.name.as_ptr())
}

/// The service's description, or NULL if it has none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_service_description(s: *const rata_service) -> *const c_char {
    unsafe { s.as_ref() }.map_or(std::ptr::null(), |s| opt_ptr(&s.description))
}

/// How many arguments the service's start command has (the program
/// first), split and with `${RATA}` expanded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_service_start_argc(s: *const rata_service) -> usize {
    unsafe { s.as_ref() }.map_or(0, |s| s.start.len())
}

/// Argument number `index` of the service's start command; NULL if there
/// is none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_service_start_arg(
    s: *const rata_service,
    index: usize,
) -> *const c_char {
    unsafe { s.as_ref() }
        .and_then(|s| s.start.get(index))
        .map_or(std::ptr::null(), |a| a.as_ptr())
}

/// The port the service serves RMP on, or 0 if it has none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_service_port(s: *const rata_service) -> u16 {
    unsafe { s.as_ref() }.map_or(0, |s| s.port)
}

/// Whether a start or restart without names skips the service (1) or not
/// (0): its `explicit_start`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_service_explicit_start(s: *const rata_service) -> c_int {
    unsafe { s.as_ref() }.map_or(0, |s| c_int::from(s.explicit_start))
}

/// Whether a stop or restart without names skips the service (1) or not
/// (0): its `explicit_stop`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_service_explicit_stop(s: *const rata_service) -> c_int {
    unsafe { s.as_ref() }.map_or(0, |s| c_int::from(s.explicit_stop))
}

/// How many remote services the configuration has.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_remote_count(i: *const rata_install) -> usize {
    unsafe { i.as_ref() }.map_or(0, |i| i.remotes.len())
}

/// Remote service number `index`; NULL if there is none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_remote_at(
    i: *const rata_install,
    index: usize,
) -> *const rata_remote {
    unsafe { i.as_ref() }
        .and_then(|i| i.remotes.get(index))
        .map_or(std::ptr::null(), |r| r as *const _)
}

/// The remote service named `name` (exactly, or the only one matching
/// ignoring ASCII case); NULL if there is none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_remote_find(
    i: *const rata_install,
    name: *const c_char,
) -> *const rata_remote {
    let (Some(i), Some(name)) = (unsafe { i.as_ref() }, unsafe { text(name) }) else {
        return std::ptr::null();
    };
    i.config
        .remote(name)
        .and_then(|r| i.config.remotes.iter().position(|x| x.name == r.name))
        .map_or(std::ptr::null(), |n| &i.remotes[n] as *const _)
}

/// The remote service's name.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_remote_name(r: *const rata_remote) -> *const c_char {
    unsafe { r.as_ref() }.map_or(std::ptr::null(), |r| r.name.as_ptr())
}

/// The remote service's description, or NULL if it has none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_remote_description(r: *const rata_remote) -> *const c_char {
    unsafe { r.as_ref() }.map_or(std::ptr::null(), |r| opt_ptr(&r.description))
}

/// The host the remote service is reached at.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_remote_host(r: *const rata_remote) -> *const c_char {
    unsafe { r.as_ref() }.map_or(std::ptr::null(), |r| r.host.as_ptr())
}

/// The port the remote service is reached at.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_remote_port(r: *const rata_remote) -> u16 {
    unsafe { r.as_ref() }.map_or(0, |r| r.port)
}

// ---------------------------------------------------------------- status

/// `n` names at `names`, as a list.
pub(crate) unsafe fn names(p: *const *const c_char, n: usize) -> Result<Vec<String>, Fail> {
    unsafe { string_list(p, n, "names list", "a name") }
}

/// Whether a service is running.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum rata_state {
    /// No process matches it.
    Stopped = 0,
    /// At least one process matches it.
    Running = 1,
    /// Not running because the node's role keeps it stopped (its `run_in`
    /// leaves the role out). Not an error.
    Held = 2,
    /// Not running, and rata started it and didn't stop it: it ended
    /// without a clean stop.
    Crashed = 3,
}

struct StatusEntry {
    name: CString,
    state: rata_state,
    pids: Vec<u32>,
    uptime: i64,
    log: Option<CString>,
}

/// The status of some services, at one moment: which are running, their
/// processes, and their logs.
pub struct rata_status {
    entries: Vec<StatusEntry>,
}

/// The status of the services named in `names` (`n_names` of them,
/// matched as rata_service_find matches them), or of every service if
/// `n_names` is 0, in the configuration's order. This looks at the running
/// processes only (it asks no service anything); rata_status_document
/// gives all of `rata status --json`. NULL on failure (such as
/// `unknown_service`); release the result with rata_status_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_status_get(
    i: *const rata_install,
    names: *const *const c_char,
    n_names: usize,
    err: *mut rata_error,
) -> *mut rata_status {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let names = self::names(names, n_names)?;
            let services = i.config.select(&names)?;
            let reports = service::status(&i.rata, &services);
            let firsts: Vec<u32> = reports
                .iter()
                .filter_map(|r| r.processes.first().map(|p| p.pid))
                .collect();
            let started = rata_rs::process::start_times(&firsts);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let entries = reports
                .iter()
                .map(|r| StatusEntry {
                    name: cstring(&r.name),
                    state: match r.state {
                        State::Running => rata_state::Running,
                        State::Stopped => rata_state::Stopped,
                        State::Held => rata_state::Held,
                        State::Crashed => rata_state::Crashed,
                    },
                    pids: r.processes.iter().map(|p| p.pid).collect(),
                    uptime: r
                        .processes
                        .first()
                        .and_then(|p| started.get(&p.pid))
                        .map_or(-1, |t| {
                            i64::try_from(now.saturating_sub(*t)).unwrap_or(i64::MAX)
                        }),
                    log: r.log.as_deref().map(path_cstring),
                })
                .collect();
            Ok(Box::into_raw(Box::new(rata_status { entries })))
        })
    }
}

/// How many services the status has.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_status_count(st: *const rata_status) -> usize {
    unsafe { st.as_ref() }.map_or(0, |s| s.entries.len())
}

fn entry<'a>(st: *const rata_status, index: usize) -> Option<&'a StatusEntry> {
    // SAFETY: the caller passes a status from rata_status_get, or NULL.
    unsafe { st.as_ref() }.and_then(|s| s.entries.get(index))
}

/// The name of service number `index`; NULL if there is none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_status_name(st: *const rata_status, index: usize) -> *const c_char {
    entry(st, index).map_or(std::ptr::null(), |e| e.name.as_ptr())
}

/// Whether service number `index` is running.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_status_state(st: *const rata_status, index: usize) -> rata_state {
    entry(st, index).map_or(rata_state::Stopped, |e| e.state)
}

/// How many processes match service number `index`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_status_process_count(st: *const rata_status, index: usize) -> usize {
    entry(st, index).map_or(0, |e| e.pids.len())
}

/// The PID of process number `process` of service number `index`; 0 if
/// there is none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_status_pid(
    st: *const rata_status,
    index: usize,
    process: usize,
) -> u32 {
    entry(st, index)
        .and_then(|e| e.pids.get(process).copied())
        .unwrap_or(0)
}

/// How long service number `index`'s first process has been running, in
/// seconds; -1 if it isn't running (or its start time is unknown).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_status_uptime(st: *const rata_status, index: usize) -> i64 {
    entry(st, index).map_or(-1, |e| e.uptime)
}

/// The newest log file of service number `index`, or NULL if it has none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_status_log(st: *const rata_status, index: usize) -> *const c_char {
    entry(st, index).map_or(std::ptr::null(), |e| opt_ptr(&e.log))
}

/// Release a status.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_status_free(st: *mut rata_status) {
    if !st.is_null() {
        drop(unsafe { Box::from_raw(st) });
    }
}

/// The document `rata status --json` prints, as JSON text, for the
/// services named in `names` (all if `n_names` is 0): each service's
/// state, processes, and log, and, for a running service with a port,
/// what it answered on RMP's `status` topic (waiting at most 3 seconds).
/// NULL on failure; release the result with rata_string_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_status_document(
    i: *const rata_install,
    names: *const *const c_char,
    n_names: usize,
    err: *mut rata_error,
) -> *mut c_char {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let names = self::names(names, n_names)?;
            let services = i.config.select(&names)?;
            let doc = service::status_json(&i.rata, &i.config, &services);
            Ok(owned(&doc.to_string()))
        })
    }
}

// ---------------------------------------------------------------- start, stop

/// What happened to one service in a start, stop, or restart.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum rata_outcome {
    /// It was started, and its process matches the configuration.
    Started = 0,
    /// It was already running; nothing was started.
    AlreadyRunning = 1,
    /// It was started and is still running, but no process matches its
    /// psline (or start command), so rata can't see or stop it.
    Unmatched = 2,
    /// It could not be started.
    StartFailed = 3,
    /// Every matching process stopped.
    Stopped = 4,
    /// No matching process was running.
    NotRunning = 5,
    /// A matching process is still running.
    StopFailed = 6,
    /// Without names, its explicit_start or explicit_stop left it out.
    Skipped = 7,
    /// Not started: in a cluster, its run_in leaves out the node's role.
    /// Not an error.
    Held = 8,
}

struct ReportEntry {
    name: CString,
    action: &'static CStr,
    outcome: rata_outcome,
    message: CString,
    pids: Vec<u32>,
    log: Option<CString>,
}

impl ReportEntry {
    fn ok(&self) -> bool {
        !matches!(
            self.outcome,
            rata_outcome::Unmatched | rata_outcome::StartFailed | rata_outcome::StopFailed
        )
    }
}

/// What a start, stop, or restart did: one entry per service and action,
/// in the order they were done (a restart's stops, in reverse order, then
/// its starts), then the services it skipped.
pub struct rata_report {
    entries: Vec<ReportEntry>,
}

fn pid_list(pids: &[u32]) -> String {
    pids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn start_entry(r: &service::StartReport) -> ReportEntry {
    let (outcome, message, pids, log) = match &r.outcome {
        StartOutcome::Started { pids, log } => (
            rata_outcome::Started,
            format!("started, pid {}", pid_list(pids)),
            pids.clone(),
            Some(log),
        ),
        StartOutcome::AlreadyRunning { pids } => (
            rata_outcome::AlreadyRunning,
            format!("already running, pid {}", pid_list(pids)),
            pids.clone(),
            None,
        ),
        StartOutcome::Unmatched { pid, field, log } => (
            rata_outcome::Unmatched,
            format!(
                "started pid {pid}, but no process matches its {field}; rata cannot detect or stop it"
            ),
            vec![*pid],
            Some(log),
        ),
        StartOutcome::Failed { reason, log } => (
            rata_outcome::StartFailed,
            reason.clone(),
            Vec::new(),
            log.as_ref(),
        ),
        StartOutcome::Held { .. } => (
            rata_outcome::Held,
            format!("held ({})", r.outcome.held_reason().unwrap_or_default()),
            Vec::new(),
            None,
        ),
    };
    ReportEntry {
        name: cstring(&r.name),
        action: c"start",
        outcome,
        message: cstring(&message),
        pids,
        log: log.map(|l| path_cstring(l)),
    }
}

fn stop_entry(r: &service::StopReport) -> ReportEntry {
    let (outcome, message, pids) = match &r.outcome {
        StopOutcome::NotRunning => (rata_outcome::NotRunning, "not running".to_string(), vec![]),
        StopOutcome::Stopped { pids, forced } => {
            let note = match forced {
                None => String::new(),
                Some(ForceReason::Timeout(t)) => {
                    format!("; did not exit within {}s, killed", t.as_secs())
                }
                Some(ForceReason::NoGraceful(why)) => {
                    format!("; no graceful stop possible ({why}), killed")
                }
            };
            (
                rata_outcome::Stopped,
                format!("stopped, pid {}{note}", pid_list(pids)),
                pids.clone(),
            )
        }
        StopOutcome::Failed { stopped, failures } => {
            let why: Vec<String> = failures
                .iter()
                .map(|f| {
                    let kind = match &f.kind {
                        StopFailureKind::PermissionDenied { signal } => {
                            format!("{signal} not permitted")
                        }
                        StopFailureKind::StillRunning { waited } => {
                            format!("still running {}s after being killed", waited.as_secs())
                        }
                        StopFailureKind::Other(m) => m.clone(),
                    };
                    format!("pid {}: {kind}", f.pid)
                })
                .collect();
            let mut pids = stopped.clone();
            pids.extend(failures.iter().map(|f| f.pid));
            (rata_outcome::StopFailed, why.join("; "), pids)
        }
    };
    ReportEntry {
        name: cstring(&r.name),
        action: c"stop",
        outcome,
        message: cstring(&message),
        pids,
        log: None,
    }
}

fn skipped_entries(action: Action, sel: &rata_rs::config::Selection<'_>) -> Vec<ReportEntry> {
    sel.skipped
        .iter()
        .map(|s| ReportEntry {
            name: cstring(&s.service.name),
            action: match action {
                Action::Start => c"start",
                Action::Stop => c"stop",
                Action::Restart => c"restart",
            },
            outcome: rata_outcome::Skipped,
            message: cstring(&format!(
                "skipped: it sets {} (name it, or ask for all)",
                s.reason.field()
            )),
            pids: Vec::new(),
            log: None,
        })
        .collect()
}

/// On Windows, a graceful stop (CTRL_BREAK) goes through a helper program,
/// which `rata` is for itself: here, `rata-cron` or `rata` next to this
/// program or on `PATH`. Without one, services are force-stopped.
pub(crate) fn ctrl_break_helper() {
    #[cfg(windows)]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let here = std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(Path::to_path_buf));
            let path = std::env::var_os("PATH").unwrap_or_default();
            let found = here
                .into_iter()
                .chain(std::env::split_paths(&path))
                .flat_map(|d| [d.join("rata-cron.exe"), d.join("rata.exe")])
                .find(|p| p.is_file());
            if let Some(helper) = found {
                rata_rs::process::set_ctrl_break_helper(helper);
            }
        });
    }
}

/// Select the services, take the rata lock (waiting as long as rata's
/// commands do: RATA_LOCK_TIMEOUT seconds, or 30), and act.
unsafe fn act(
    i: *const rata_install,
    names: *const *const c_char,
    n_names: usize,
    all: c_int,
    action: Action,
    timeout_secs: i64,
    err: *mut rata_error,
) -> *mut rata_report {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let names = self::names(names, n_names)?;
            let sel = i.config.select_for(action, &names, all != 0)?;
            let timeout = u64::try_from(timeout_secs).ok().map(Duration::from_secs);
            let mut entries = Vec::new();
            if action != Action::Start {
                ctrl_break_helper();
            }
            if !sel.services.is_empty() {
                let _lock = Lock::acquire(&i.rata, Lock::wait_limit())?;
                let services: Vec<&Service> = sel.services.clone();
                match action {
                    Action::Start => {
                        let r = service::start(&i.rata, &services)?;
                        entries.extend(r.iter().map(start_entry));
                    }
                    Action::Stop => {
                        let r = service::stop(&i.rata, &services, timeout, |_| {});
                        entries.extend(r.iter().map(stop_entry));
                    }
                    Action::Restart => {
                        let r = service::restart(&i.rata, &services, timeout, |_| {})?;
                        entries.extend(r.stopped.iter().map(stop_entry));
                        entries.extend(r.started.iter().map(start_entry));
                    }
                }
            }
            entries.extend(skipped_entries(action, &sel));
            Ok(Box::into_raw(Box::new(rata_report { entries })))
        })
    }
}

/// Start the services named in `names` (`n_names` of them), or, if
/// `n_names` is 0, every service except those that set explicit_start
/// (unless `all` is nonzero), in the configuration's order, as `rata
/// start` does. It holds the install's lock (`work/run/rata.lock`) while
/// it works, waiting for it as rata's commands do (`lock_busy` if another
/// command holds it too long). NULL on failure (nothing was done);
/// otherwise a report, even if a service failed to start: check
/// rata_report_ok. Release it with rata_report_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_start(
    i: *const rata_install,
    names: *const *const c_char,
    n_names: usize,
    all: c_int,
    err: *mut rata_error,
) -> *mut rata_report {
    unsafe { act(i, names, n_names, all, Action::Start, -1, err) }
}

/// Stop the services named in `names`, or, if `n_names` is 0, every
/// service except those that set explicit_stop (unless `all` is nonzero),
/// in reverse order, as `rata stop` does: gracefully, then by force after
/// `timeout_secs` seconds (each service's stop_timeout if it is negative).
/// The lock and the result are as for rata_start.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_stop(
    i: *const rata_install,
    names: *const *const c_char,
    n_names: usize,
    all: c_int,
    timeout_secs: i64,
    err: *mut rata_error,
) -> *mut rata_report {
    unsafe { act(i, names, n_names, all, Action::Stop, timeout_secs, err) }
}

/// Stop the services, then start the ones that stopped, as `rata restart`
/// does; without names, services that set explicit_start or explicit_stop
/// are left out unless `all` is nonzero. `timeout_secs`, the lock, and the
/// result are as for rata_stop.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_restart(
    i: *const rata_install,
    names: *const *const c_char,
    n_names: usize,
    all: c_int,
    timeout_secs: i64,
    err: *mut rata_error,
) -> *mut rata_report {
    unsafe { act(i, names, n_names, all, Action::Restart, timeout_secs, err) }
}

fn report_entry<'a>(r: *const rata_report, index: usize) -> Option<&'a ReportEntry> {
    // SAFETY: the caller passes a report from rata_start and the like, or
    // NULL.
    unsafe { r.as_ref() }.and_then(|r| r.entries.get(index))
}

/// How many entries the report has.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_report_count(r: *const rata_report) -> usize {
    unsafe { r.as_ref() }.map_or(0, |r| r.entries.len())
}

/// Whether every entry went as asked (1) or not (0): no service failed to
/// start or stop. Skipped services and ones already running (or not
/// running, for a stop) count as fine.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_report_ok(r: *const rata_report) -> c_int {
    unsafe { r.as_ref() }.map_or(0, |r| c_int::from(r.entries.iter().all(ReportEntry::ok)))
}

/// The service of entry number `index`; NULL if there is none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_report_name(r: *const rata_report, index: usize) -> *const c_char {
    report_entry(r, index).map_or(std::ptr::null(), |e| e.name.as_ptr())
}

/// The action of entry number `index`: "start", "stop", or (for a skipped
/// service) "restart"; NULL if there is none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_report_action(r: *const rata_report, index: usize) -> *const c_char {
    report_entry(r, index).map_or(std::ptr::null(), |e| e.action.as_ptr())
}

/// What happened in entry number `index` (RATA_OUTCOME_STOP_FAILED if
/// there is no such entry).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_report_outcome(r: *const rata_report, index: usize) -> rata_outcome {
    report_entry(r, index).map_or(rata_outcome::StopFailed, |e| e.outcome)
}

/// What happened in entry number `index`, in one line for people, as
/// rata's commands say it; NULL if there is no such entry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_report_message(r: *const rata_report, index: usize) -> *const c_char {
    report_entry(r, index).map_or(std::ptr::null(), |e| e.message.as_ptr())
}

/// The first PID of entry number `index` (the started process first, for
/// a start), or 0 if it has none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_report_pid(r: *const rata_report, index: usize) -> u32 {
    report_entry(r, index)
        .and_then(|e| e.pids.first().copied())
        .unwrap_or(0)
}

/// The new log file of entry number `index` (a start), or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_report_log(r: *const rata_report, index: usize) -> *const c_char {
    report_entry(r, index).map_or(std::ptr::null(), |e| opt_ptr(&e.log))
}

/// Release a report.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_report_free(r: *mut rata_report) {
    if !r.is_null() {
        drop(unsafe { Box::from_raw(r) });
    }
}
