//! A rata install: its folders, its services (local and remote), their
//! status, starting, stopping, and restarting them, as `rata status`,
//! `rata start`, `rata stop`, and `rata restart` do; and the monitor's and
//! the scheduler's documents and jobs, as `rata mon --json`, `rata job
//! --json`, `rata job start`, and `rata job stop` do; and the node in a
//! cluster, as `rata node --json`, `rata start`, `rata stop`, `rata
//! failover`, and `rata promote` do (`rata_rs::cluster::node`). Lists and
//! documents cross as JSON text.

use napi::bindgen_prelude::AsyncTask;
use napi_derive::napi;
use rata_rs::cluster::{Role, node};
use rata_rs::config::{Action, Config};
use rata_rs::cron::CronConfig;
use rata_rs::cron::control;
use rata_rs::lock::Lock;
use rata_rs::service::{self, ForceReason, StartOutcome, State, StopFailureKind, StopOutcome};
use rata_rs::{Rata, Service};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock, RwLockReadGuard};
use std::time::Duration;

use crate::{Blocking, Fail, blocking, fail};

/// The names `Install.path` takes, in the order of `rata_path` in librata.
const PATHS: [&str; 18] = [
    "root",
    "core",
    "core_cfg",
    "work",
    "cfg",
    "log",
    "run",
    "monitor",
    "cron",
    "cron_state",
    "cron_log",
    "cron_run",
    "service_toml",
    "monitor_toml",
    "archive_toml",
    "cron_toml",
    "private",
    "public",
];

struct Loaded {
    rata: Rata,
    config: Config,
}

fn load(rata: Rata) -> Result<Loaded, Fail> {
    let config = Config::load(&rata)?;
    Ok(Loaded { rata, config })
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

type Shared = Arc<RwLock<Loaded>>;

fn read(l: &Shared) -> RwLockReadGuard<'_, Loaded> {
    l.read().unwrap_or_else(|e| e.into_inner())
}

/// A rata install, with its service configuration read when it is opened
/// and by `reload`.
#[napi]
pub struct NativeInstall {
    loaded: Shared,
}

/// Open the install at `root`, or the one `$RATA` names.
#[napi]
pub fn install_open(root: Option<String>) -> napi::Result<NativeInstall> {
    let rata = match root {
        None => Rata::from_env().map_err(Fail::from)?,
        Some(r) => Rata::from_path(PathBuf::from(r)).map_err(Fail::from)?,
    };
    Ok(NativeInstall {
        loaded: Arc::new(RwLock::new(load(rata)?)),
    })
}

#[napi]
impl NativeInstall {
    /// Read the service configuration again.
    #[napi]
    pub fn reload(&self) -> napi::Result<()> {
        let rata = read(&self.loaded).rata.clone();
        let fresh = load(rata)?;
        *self.loaded.write().unwrap_or_else(|e| e.into_inner()) = fresh;
        Ok(())
    }

    #[napi(getter)]
    pub fn root(&self) -> String {
        read(&self.loaded).rata.root_str().to_string()
    }

    /// The names `path` takes.
    #[napi]
    pub fn path_names() -> Vec<&'static str> {
        PATHS.to_vec()
    }

    /// A folder or file of the install, or null for a name it doesn't know.
    #[napi]
    pub fn path(&self, name: String) -> Option<String> {
        let l = read(&self.loaded);
        let r = &l.rata;
        let (private, public) = rata_rs::rmp::keys::paths(r);
        let p = match name.as_str() {
            "root" => r.root().to_path_buf(),
            "core" => r.core_dir(),
            "core_cfg" => r.core_cfg_dir(),
            "work" => r.work_dir(),
            "cfg" => r.cfg_dir(),
            "log" => r.log_dir(),
            "run" => r.run_dir(),
            "monitor" => r.monitor_dir(),
            "cron" => r.cron_dir(),
            "cron_state" => r.cron_state_dir(),
            "cron_log" => r.cron_log_dir(),
            "cron_run" => r.cron_run_dir(),
            "service_toml" => r.config_path(),
            "monitor_toml" => r.monitor_config_path(),
            "archive_toml" => r.archive_config_path(),
            "cron_toml" => r.cron_config_path(),
            "private" => private,
            "public" => public,
            _ => return None,
        };
        Some(text(&p))
    }

    /// The services rata runs, as JSON: [{name, description, start, port,
    /// explicitStart, explicitStop}].
    #[napi]
    pub fn services(&self) -> String {
        let l = read(&self.loaded);
        let v: Vec<Value> = l
            .config
            .services
            .iter()
            .map(|s| service_json(&l.rata, s))
            .collect();
        Value::Array(v).to_string()
    }

    /// The service `name`, matched as rata's commands match names, as JSON.
    #[napi]
    pub fn service(&self, name: String) -> napi::Result<String> {
        let l = read(&self.loaded);
        let svc = l.config.lookup(&name).map_err(Fail::from)?;
        Ok(service_json(&l.rata, svc).to_string())
    }

    /// The remote services, as JSON: [{name, description, host, port}].
    #[napi]
    pub fn remotes(&self) -> String {
        let l = read(&self.loaded);
        let v: Vec<Value> = l.config.remotes.iter().map(remote_json).collect();
        Value::Array(v).to_string()
    }

    /// The remote service `name` as JSON, or null.
    #[napi]
    pub fn remote(&self, name: String) -> Option<String> {
        let l = read(&self.loaded);
        l.config.remote(&name).map(|r| remote_json(r).to_string())
    }

    /// Which services are running, from the processes, as JSON:
    /// [{name, running, state, pids, uptime, log}].
    #[napi(ts_return_type = "Promise<string>")]
    pub fn status(&self, names: Vec<String>) -> AsyncTask<Blocking<String>> {
        let loaded = self.loaded.clone();
        blocking(move || {
            let l = read(&loaded);
            let services = l.config.select(&names)?;
            let reports = service::status(&l.rata, &services);
            let firsts: Vec<u32> = reports
                .iter()
                .filter_map(|r| r.processes.first().map(|p| p.pid))
                .collect();
            let started = rata_rs::process::start_times(&firsts);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let v: Vec<Value> = reports
                .iter()
                .map(|r| {
                    json!({
                        "name": r.name,
                        "running": r.state == State::Running,
                        "state": r.state.as_str(),
                        "pids": r.processes.iter().map(|p| p.pid).collect::<Vec<_>>(),
                        "uptime": r.processes
                            .first()
                            .and_then(|p| started.get(&p.pid))
                            .map(|t| now.saturating_sub(*t)),
                        "log": r.log.as_deref().map(text),
                    })
                })
                .collect();
            Ok(Value::Array(v).to_string())
        })
    }

    /// What `rata status --json` prints, as JSON text.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn status_document(&self, names: Vec<String>) -> AsyncTask<Blocking<String>> {
        let loaded = self.loaded.clone();
        blocking(move || {
            let l = read(&loaded);
            let services = l.config.select(&names)?;
            Ok(service::status_json(&l.rata, &l.config, &services).to_string())
        })
    }

    /// Start, stop, or restart services, as the commands do: the report's
    /// entries as JSON, [{action, name, outcome, message, pids, log}].
    /// `timeout` is in seconds; negative for each service's own.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn act(
        &self,
        action: String,
        names: Vec<String>,
        all: bool,
        timeout: f64,
    ) -> napi::Result<AsyncTask<Blocking<String>>> {
        let action = match action.as_str() {
            "start" => Action::Start,
            "stop" => Action::Stop,
            "restart" => Action::Restart,
            _ => return Err(fail("invalid_argument", format!("no action {action:?}")).into()),
        };
        let timeout =
            (timeout.is_finite() && timeout >= 0.0).then(|| Duration::from_secs_f64(timeout));
        let loaded = self.loaded.clone();
        Ok(blocking(move || {
            let entries = act(&read(&loaded), action, &names, all, timeout)?;
            Ok(Value::Array(entries).to_string())
        }))
    }

    /// What `rata mon --json` prints, as JSON text.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn mon_document(&self, names: Vec<String>) -> AsyncTask<Blocking<String>> {
        let loaded = self.loaded.clone();
        blocking(move || {
            let l = read(&loaded);
            Ok(rata_rs::monitor::status_json(&l.rata, &l.config, &names)?.to_string())
        })
    }

    /// What `rata job --json` prints, as JSON text.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn job_document(&self, names: Vec<String>) -> AsyncTask<Blocking<String>> {
        let loaded = self.loaded.clone();
        blocking(move || {
            let l = read(&loaded);
            let cfg = CronConfig::load(&l.rata)?;
            Ok(rata_rs::cron::status_json(&l.rata, &cfg, &names)?.to_string())
        })
    }

    /// Start a run of a job; with `wait`, its exit code when it ends (else
    /// null once it has started).
    #[napi(ts_return_type = "Promise<number | null>")]
    pub fn job_start(&self, name: String, wait: bool) -> AsyncTask<Blocking<Option<i64>>> {
        let loaded = self.loaded.clone();
        blocking(move || {
            let l = read(&loaded);
            let cfg = CronConfig::load(&l.rata)?;
            let job = cfg.lookup(&name)?;
            let run = match control::start(&l.rata, job) {
                control::StartOutcome::Started { run, .. } => run,
                control::StartOutcome::AlreadyRunning { pid } => {
                    let pid = pid.map(|p| format!(" (pid {p})")).unwrap_or_default();
                    return Err(fail(
                        "job_running",
                        format!("{} is already running{pid}", job.name),
                    ));
                }
                control::StartOutcome::Failed(why) => {
                    return Err(fail("job_failed", format!("{}: {why}", job.name)));
                }
            };
            if !wait {
                return Ok(None);
            }
            let end = control::wait(&l.rata, &job.name, &run, || {})
                .map_err(|why| fail("job_lost", why))?;
            match end.exit_code {
                Some(code) => Ok(Some(code)),
                None => {
                    let why = end.message.unwrap_or_else(|| "no exit code".into());
                    Err(fail("job_lost", format!("{}: {why}", job.name)))
                }
            }
        })
    }

    /// Stop a job's run: whether one was going.
    #[napi(ts_return_type = "Promise<boolean>")]
    pub fn job_stop(&self, name: String) -> AsyncTask<Blocking<bool>> {
        let loaded = self.loaded.clone();
        blocking(move || {
            let l = read(&loaded);
            let cfg = CronConfig::load(&l.rata)?;
            let job = cfg.lookup(&name)?;
            ctrl_break_helper();
            match control::stop(&l.rata, job) {
                control::StopOutcome::NotRunning => Ok(false),
                control::StopOutcome::Stopped { .. } => Ok(true),
                control::StopOutcome::Failed(why) => {
                    Err(fail("job_stop_failed", format!("{}: {why}", job.name)))
                }
            }
        })
    }

    /// The node's state document (`rata_rs::cluster::NodeState`), as
    /// JSON text: from the monitor in a cluster, or the standalone node's.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn node_state(&self) -> AsyncTask<Blocking<String>> {
        let rata = self.rata();
        blocking(move || Ok(node::state(&rata)?.to_json().to_string()))
    }

    /// What `rata node --json` prints, as JSON text.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn node_document(&self) -> AsyncTask<Blocking<String>> {
        let rata = self.rata();
        blocking(move || Ok(node::document(&rata)?.to_string()))
    }

    /// Wait for the node's state document to change past `after` (its
    /// `seq`; 0 for the current state at once), up to `timeout`
    /// milliseconds, as `service` (or none): the document, with `ack` and
    /// `deadline_ms`, as JSON text.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn node_wait(
        &self,
        after: f64,
        service: Option<String>,
        timeout: f64,
    ) -> napi::Result<AsyncTask<Blocking<String>>> {
        let after = whole("after", after)?;
        let timeout = millis("timeout", timeout)?;
        let rata = self.rata();
        Ok(blocking(move || {
            let change = node::wait(&rata, after, service.as_deref(), timeout)?;
            let mut v = change.state.to_json();
            v["ack"] = json!(change.ack);
            v["deadline_ms"] = json!(change.deadline.as_millis() as u64);
            Ok(v.to_string())
        }))
    }

    /// Acknowledge the state `seq` for `service`, with warnings (JSON:
    /// [[code, message]]).
    #[napi(ts_return_type = "Promise<void>")]
    pub fn node_ack(
        &self,
        service: String,
        seq: f64,
        warnings_json: String,
    ) -> napi::Result<AsyncTask<Blocking<()>>> {
        let seq = whole("seq", seq)?;
        let warnings: Vec<(String, String)> = serde_json::from_str(&warnings_json)
            .map_err(|e| fail("invalid_argument", format!("the warnings: {e}")))?;
        let rata = self.rata();
        Ok(blocking(move || {
            Ok(node::ack(&rata, &service, seq, &warnings)?)
        }))
    }

    /// Report a failure only a failover fixes: the monitor's answer (with
    /// `action`), as JSON text.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn node_report_failure(
        &self,
        service: String,
        reason: String,
    ) -> AsyncTask<Blocking<String>> {
        let rata = self.rata();
        blocking(move || Ok(node::report_failure(&rata, &service, &reason)?.to_string()))
    }

    /// Start the node, as `rata start` without names does in a cluster:
    /// `role` is "primary", "secondary", "tertiary", or null. The node's
    /// state document, as JSON text.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn node_start(
        &self,
        role: Option<String>,
        force: bool,
    ) -> napi::Result<AsyncTask<Blocking<String>>> {
        let role = match role {
            None => None,
            Some(r) => Some(Role::parse(&r.to_ascii_lowercase()).ok_or_else(|| {
                fail(
                    "invalid_argument",
                    format!("no role {r:?} (primary, secondary, or tertiary)"),
                )
            })?),
        };
        let rata = self.rata();
        Ok(blocking(move || {
            Ok(node::start(&rata, role, force)?.to_string())
        }))
    }

    /// Stop the node, as `rata stop [--failover]` without names does in a
    /// cluster: the monitor's answer, as JSON text.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn node_stop(&self, failover: bool) -> AsyncTask<Blocking<String>> {
        let rata = self.rata();
        blocking(move || Ok(node::stop(&rata, failover)?.to_string()))
    }

    /// Fail over, as `rata failover [--force] [--reason TEXT]`: the
    /// monitor's answer, as JSON text.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn node_failover(
        &self,
        force: bool,
        reason: Option<String>,
    ) -> AsyncTask<Blocking<String>> {
        let rata = self.rata();
        blocking(move || Ok(node::failover(&rata, force, reason.as_deref())?.to_string()))
    }

    /// Make this TERTIARY the SECONDARY, as `rata promote [--force]`: the
    /// monitor's answer, as JSON text.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn node_promote(&self, force: bool) -> AsyncTask<Blocking<String>> {
        let rata = self.rata();
        blocking(move || Ok(node::promote(&rata, force)?.to_string()))
    }

    /// Where `service` runs on `node`: [host, port], or null.
    #[napi(ts_return_type = "Promise<[string, number] | null>")]
    pub fn node_service_on(
        &self,
        node: String,
        service: String,
    ) -> AsyncTask<Blocking<Option<String>>> {
        let rata = self.rata();
        blocking(move || {
            Ok(node::service_on(&rata, &node, &service)
                .map(|(host, port)| json!([host, port]).to_string()))
        })
    }
}

impl NativeInstall {
    /// The install, for a call that may wait: a copy, so `reload` never
    /// waits for it.
    fn rata(&self) -> Rata {
        read(&self.loaded).rata.clone()
    }
}

/// A whole number of at least 0 from JavaScript.
fn whole(what: &str, v: f64) -> Result<u64, Fail> {
    if v.is_finite() && v >= 0.0 && v.fract() == 0.0 && v <= 9_007_199_254_740_991.0 {
        Ok(v as u64)
    } else {
        Err(fail(
            "invalid_argument",
            format!("{what} must be a whole number of at least 0, not {v}"),
        ))
    }
}

/// Milliseconds (at least 0) from JavaScript.
fn millis(what: &str, v: f64) -> Result<Duration, Fail> {
    if v.is_finite() && v >= 0.0 {
        Duration::try_from_secs_f64(v / 1000.0)
            .map_err(|e| fail("invalid_argument", format!("{what}: {e}")))
    } else {
        Err(fail(
            "invalid_argument",
            format!("{what} must be a number of milliseconds of at least 0, not {v}"),
        ))
    }
}

fn service_json(rata: &Rata, s: &Service) -> Value {
    json!({
        "name": s.name,
        "description": s.description,
        "start": s.start_command(rata).args().iter().map(|a| a.to_string()).collect::<Vec<_>>(),
        "port": s.port,
        "explicitStart": s.explicit_start,
        "explicitStop": s.explicit_stop,
    })
}

fn remote_json(r: &rata_rs::config::Remote) -> Value {
    json!({
        "name": r.name,
        "description": r.description,
        "host": r.host,
        "port": r.port,
    })
}

fn pid_list(pids: &[u32]) -> String {
    pids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn entry(
    action: &str,
    name: &str,
    outcome: &str,
    message: String,
    pids: &[u32],
    log: Option<&Path>,
) -> Value {
    json!({
        "action": action,
        "name": name,
        "outcome": outcome,
        "message": message,
        "pids": pids,
        "log": log.map(text),
    })
}

fn start_entry(r: &service::StartReport) -> Value {
    match &r.outcome {
        StartOutcome::Started { pids, log } => entry(
            "start",
            &r.name,
            "started",
            format!("started, pid {}", pid_list(pids)),
            pids,
            Some(log),
        ),
        StartOutcome::AlreadyRunning { pids } => entry(
            "start",
            &r.name,
            "already_running",
            format!("already running, pid {}", pid_list(pids)),
            pids,
            None,
        ),
        StartOutcome::Unmatched { pid, field, log } => entry(
            "start",
            &r.name,
            "unmatched",
            format!(
                "started pid {pid}, but no process matches its {field}; rata cannot detect or stop it"
            ),
            &[*pid],
            Some(log),
        ),
        StartOutcome::Failed { reason, log } => entry(
            "start",
            &r.name,
            "start_failed",
            reason.clone(),
            &[],
            log.as_deref(),
        ),
        StartOutcome::Held { .. } => entry(
            "start",
            &r.name,
            "held",
            format!("held ({})", r.outcome.held_reason().unwrap_or_default()),
            &[],
            None,
        ),
    }
}

fn stop_entry(r: &service::StopReport) -> Value {
    match &r.outcome {
        StopOutcome::NotRunning => entry(
            "stop",
            &r.name,
            "not_running",
            "not running".into(),
            &[],
            None,
        ),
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
            entry(
                "stop",
                &r.name,
                "stopped",
                format!("stopped, pid {}{note}", pid_list(pids)),
                pids,
                None,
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
            entry("stop", &r.name, "stop_failed", why.join("; "), &pids, None)
        }
    }
}

/// On Windows, a graceful stop (CTRL_BREAK) goes through a helper program,
/// which `rata` is for itself: here, `rata-cron` or `rata` next to Node or
/// on `PATH`. Without one, services are force-stopped.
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

fn act(
    l: &Loaded,
    action: Action,
    names: &[String],
    all: bool,
    timeout: Option<Duration>,
) -> Result<Vec<Value>, Fail> {
    let sel = l.config.select_for(action, names, all)?;
    let mut entries = Vec::new();
    if action != Action::Start {
        ctrl_break_helper();
    }
    if !sel.services.is_empty() {
        let _lock = Lock::acquire(&l.rata, Lock::wait_limit())?;
        let services: Vec<&Service> = sel.services.clone();
        match action {
            Action::Start => {
                let r = service::start(&l.rata, &services)?;
                entries.extend(r.iter().map(start_entry));
            }
            Action::Stop => {
                let r = service::stop(&l.rata, &services, timeout, |_| {});
                entries.extend(r.iter().map(stop_entry));
            }
            Action::Restart => {
                let r = service::restart(&l.rata, &services, timeout, |_| {})?;
                entries.extend(r.stopped.iter().map(stop_entry));
                entries.extend(r.started.iter().map(start_entry));
            }
        }
    }
    let verb = match action {
        Action::Start => "start",
        Action::Stop => "stop",
        Action::Restart => "restart",
    };
    entries.extend(sel.skipped.iter().map(|s| {
        entry(
            verb,
            &s.service.name,
            "skipped",
            format!(
                "skipped: it sets {} (name it, or ask for all)",
                s.reason.field()
            ),
            &[],
            None,
        )
    }));
    Ok(entries)
}
