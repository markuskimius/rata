//! A rata install: its folders, its services (local and remote), their
//! status, starting, stopping, and restarting them, as `rata status`,
//! `rata start`, `rata stop`, and `rata restart` do; the monitor's and
//! the scheduler's documents and jobs, as `rata mon --json`, `rata job
//! --json`, `rata job start`, and `rata job stop` do; and the node in a
//! cluster, as `rata node`, `rata failover`, and `rata promote` do
//! (`rata_rs::cluster::node`).

use pyo3::prelude::*;
use rata_rs::cluster::{Role, node};
use rata_rs::config::{Action, Config};
use rata_rs::cron::CronConfig;
use rata_rs::cron::control;
use rata_rs::lock::Lock;
use rata_rs::service::{self, ForceReason, StartOutcome, StopFailureKind, StopOutcome};
use rata_rs::{Rata, Service};
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::Duration;

use crate::{Fail, fail};

/// The names `Install.path` takes, in the order of `rata_path` in
/// librata.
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

/// A rata install, with its service configuration read when it is opened
/// and by `reload`.
#[pyclass(frozen, module = "rata._rata")]
pub struct Install {
    loaded: RwLock<Loaded>,
}

/// (name, description, start command, port, explicit_start, explicit_stop)
type ServiceTuple = (String, Option<String>, Vec<String>, Option<u16>, bool, bool);
/// (name, description, host, port)
type RemoteTuple = (String, Option<String>, String, u16);
/// (name, state, pids, uptime in seconds, newest log)
type StatusTuple = (String, &'static str, Vec<u32>, Option<u64>, Option<String>);
/// (action, name, outcome, message, pids, log)
type EntryTuple = (
    &'static str,
    String,
    &'static str,
    String,
    Vec<u32>,
    Option<String>,
);

impl Install {
    fn read(&self) -> std::sync::RwLockReadGuard<'_, Loaded> {
        self.loaded.read().unwrap_or_else(|e| e.into_inner())
    }
}

#[pymethods]
impl Install {
    /// Open the install at `root`, or the one `$RATA` names.
    #[staticmethod]
    #[pyo3(signature = (root=None))]
    fn open(root: Option<PathBuf>) -> PyResult<Install> {
        let rata = match root {
            None => Rata::from_env().map_err(Fail::from)?,
            Some(r) => Rata::from_path(&r).map_err(Fail::from)?,
        };
        Ok(Install {
            loaded: RwLock::new(load(rata)?),
        })
    }

    /// Read the service configuration again.
    fn reload(&self) -> PyResult<()> {
        let rata = self.read().rata.clone();
        let fresh = load(rata)?;
        *self.loaded.write().unwrap_or_else(|e| e.into_inner()) = fresh;
        Ok(())
    }

    #[getter]
    fn root(&self) -> String {
        self.read().rata.root_str().to_string()
    }

    /// The names `path` takes.
    #[staticmethod]
    fn path_names() -> Vec<&'static str> {
        PATHS.to_vec()
    }

    /// A folder or file of the install.
    fn path(&self, name: &str) -> PyResult<String> {
        let l = self.read();
        let r = &l.rata;
        let (private, public) = rata_rs::rmp::keys::paths(r);
        let p = match name {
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
            _ => {
                return Err(pyo3::exceptions::PyValueError::new_err(format!(
                    "no path {name:?} (one of: {})",
                    PATHS.join(", ")
                )));
            }
        };
        Ok(text(&p))
    }

    fn services(&self) -> Vec<ServiceTuple> {
        let l = self.read();
        l.config
            .services
            .iter()
            .map(|s| {
                (
                    s.name.clone(),
                    s.description.clone(),
                    s.start_command(&l.rata)
                        .args()
                        .iter()
                        .map(|a| a.to_string())
                        .collect(),
                    s.port,
                    s.explicit_start,
                    s.explicit_stop,
                )
            })
            .collect()
    }

    /// The index in `services()` of the service `name`, matched as rata's
    /// commands match names.
    fn find_service(&self, name: &str) -> PyResult<usize> {
        let l = self.read();
        let svc = l.config.lookup(name).map_err(Fail::from)?;
        Ok(l.config
            .services
            .iter()
            .position(|s| s.name == svc.name)
            .expect("found"))
    }

    fn remotes(&self) -> Vec<RemoteTuple> {
        self.read()
            .config
            .remotes
            .iter()
            .map(|r| {
                (
                    r.name.clone(),
                    r.description.clone(),
                    r.host.clone(),
                    r.port,
                )
            })
            .collect()
    }

    fn find_remote(&self, name: &str) -> Option<usize> {
        let l = self.read();
        let r = l.config.remote(name)?;
        l.config.remotes.iter().position(|x| x.name == r.name)
    }

    /// Which services are running, from the processes.
    fn status(&self, py: Python<'_>, names: Vec<String>) -> PyResult<Vec<StatusTuple>> {
        let out = py.detach(|| -> Result<Vec<StatusTuple>, Fail> {
            let l = self.read();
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
            Ok(reports
                .iter()
                .map(|r| {
                    (
                        r.name.clone(),
                        r.state.as_str(),
                        r.processes.iter().map(|p| p.pid).collect(),
                        r.processes
                            .first()
                            .and_then(|p| started.get(&p.pid))
                            .map(|t| now.saturating_sub(*t)),
                        r.log.as_deref().map(text),
                    )
                })
                .collect())
        })?;
        Ok(out)
    }

    /// What `rata status --json` prints, as JSON text.
    fn status_document(&self, py: Python<'_>, names: Vec<String>) -> PyResult<String> {
        Ok(py.detach(|| -> Result<String, Fail> {
            let l = self.read();
            let services = l.config.select(&names)?;
            Ok(service::status_json(&l.rata, &l.config, &services).to_string())
        })?)
    }

    /// Start, stop, or restart services, as the commands do.
    #[pyo3(signature = (action, names, all, timeout=None))]
    fn act(
        &self,
        py: Python<'_>,
        action: &str,
        names: Vec<String>,
        all: bool,
        timeout: Option<f64>,
    ) -> PyResult<Vec<EntryTuple>> {
        let action = match action {
            "start" => Action::Start,
            "stop" => Action::Stop,
            "restart" => Action::Restart,
            _ => return Err(fail("invalid_argument", format!("no action {action:?}")).into()),
        };
        let timeout = match timeout {
            Some(t) if t.is_finite() && t >= 0.0 => Some(Duration::from_secs_f64(t)),
            _ => None,
        };
        Ok(py.detach(|| act(&self.read(), action, &names, all, timeout))?)
    }

    /// What `rata mon --json` prints, as JSON text.
    fn mon_document(&self, py: Python<'_>, names: Vec<String>) -> PyResult<String> {
        Ok(py.detach(|| -> Result<String, Fail> {
            let l = self.read();
            Ok(rata_rs::monitor::status_json(&l.rata, &l.config, &names)?.to_string())
        })?)
    }

    /// What `rata job --json` prints, as JSON text.
    fn job_document(&self, py: Python<'_>, names: Vec<String>) -> PyResult<String> {
        Ok(py.detach(|| -> Result<String, Fail> {
            let l = self.read();
            let cfg = CronConfig::load(&l.rata)?;
            Ok(rata_rs::cron::status_json(&l.rata, &cfg, &names)?.to_string())
        })?)
    }

    /// Start a run of a job; with `wait`, its exit code when it ends.
    fn job_start(&self, py: Python<'_>, name: &str, wait: bool) -> PyResult<Option<i64>> {
        Ok(py.detach(|| -> Result<Option<i64>, Fail> {
            let l = self.read();
            let cfg = CronConfig::load(&l.rata)?;
            let job = cfg.lookup(name)?;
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
        })?)
    }

    /// Stop a job's run: whether one was going.
    fn job_stop(&self, py: Python<'_>, name: &str) -> PyResult<bool> {
        Ok(py.detach(|| -> Result<bool, Fail> {
            let l = self.read();
            let cfg = CronConfig::load(&l.rata)?;
            let job = cfg.lookup(name)?;
            ctrl_break_helper();
            match control::stop(&l.rata, job) {
                control::StopOutcome::NotRunning => Ok(false),
                control::StopOutcome::Stopped { .. } => Ok(true),
                control::StopOutcome::Failed(why) => {
                    Err(fail("job_stop_failed", format!("{}: {why}", job.name)))
                }
            }
        })?)
    }

    // ------------------------------------------------------------ the node

    /// The node's state document, as JSON text.
    fn node_state(&self, py: Python<'_>) -> PyResult<String> {
        let rata = self.read().rata.clone();
        Ok(py
            .detach(|| -> Result<String, Fail> { Ok(node::state(&rata)?.to_json().to_string()) })?)
    }

    /// What `rata node --json` prints, as JSON text.
    fn node_document(&self, py: Python<'_>) -> PyResult<String> {
        let rata = self.read().rata.clone();
        Ok(py.detach(|| -> Result<String, Fail> { Ok(node::document(&rata)?.to_string()) })?)
    }

    /// The node's state once its `seq` passes `after` (or `timeout`
    /// seconds have passed), as JSON text, with `ack` and `deadline_ms`.
    #[pyo3(signature = (after, service, timeout))]
    fn node_wait(
        &self,
        py: Python<'_>,
        after: u64,
        service: Option<&str>,
        timeout: f64,
    ) -> PyResult<String> {
        let rata = self.read().rata.clone();
        let timeout = seconds("timeout", timeout)?;
        Ok(py.detach(|| -> Result<String, Fail> {
            let change = node::wait(&rata, after, service, timeout)?;
            let mut doc = change.state.to_json();
            if let Some(o) = doc.as_object_mut() {
                o.insert("ack".into(), change.ack.into());
                let ms = u64::try_from(change.deadline.as_millis()).unwrap_or(u64::MAX);
                o.insert("deadline_ms".into(), ms.into());
            }
            Ok(doc.to_string())
        })?)
    }

    /// Acknowledge the state `seq` for `service`, with warnings (code,
    /// message).
    fn node_ack(
        &self,
        py: Python<'_>,
        service: &str,
        seq: u64,
        warnings: Vec<(String, String)>,
    ) -> PyResult<()> {
        let rata = self.read().rata.clone();
        Ok(py.detach(|| -> Result<(), Fail> { Ok(node::ack(&rata, service, seq, &warnings)?) })?)
    }

    /// Report a failure only a failover fixes: the answer, as JSON text.
    fn report_failure(&self, py: Python<'_>, service: &str, reason: &str) -> PyResult<String> {
        let rata = self.read().rata.clone();
        Ok(py.detach(|| -> Result<String, Fail> {
            Ok(node::report_failure(&rata, service, reason)?.to_string())
        })?)
    }

    /// Start the node, as `rata start` does in a cluster: the node's
    /// document, as JSON text.
    #[pyo3(signature = (role, force))]
    fn start_node(&self, py: Python<'_>, role: Option<&str>, force: bool) -> PyResult<String> {
        let rata = self.read().rata.clone();
        let role = role_of(role)?;
        Ok(py.detach(|| -> Result<String, Fail> {
            Ok(node::start(&rata, role, force)?.to_string())
        })?)
    }

    /// Stop the node, as `rata stop [--failover]` does in a cluster.
    fn stop_node(&self, py: Python<'_>, failover: bool) -> PyResult<String> {
        let rata = self.read().rata.clone();
        Ok(py.detach(|| -> Result<String, Fail> { Ok(node::stop(&rata, failover)?.to_string()) })?)
    }

    /// Fail over, as `rata failover [--force] [--reason TEXT]`.
    #[pyo3(signature = (force, reason))]
    fn failover(&self, py: Python<'_>, force: bool, reason: Option<&str>) -> PyResult<String> {
        let rata = self.read().rata.clone();
        Ok(py.detach(|| -> Result<String, Fail> {
            Ok(node::failover(&rata, force, reason)?.to_string())
        })?)
    }

    /// Make this TERTIARY the SECONDARY, as `rata promote [--force]`.
    fn promote(&self, py: Python<'_>, force: bool) -> PyResult<String> {
        let rata = self.read().rata.clone();
        Ok(py.detach(|| -> Result<String, Fail> { Ok(node::promote(&rata, force)?.to_string()) })?)
    }

    /// Where `service` runs on `node`: its host and port, or None.
    fn service_on(&self, node: &str, service: &str) -> Option<(String, u16)> {
        node::service_on(&self.read().rata, node, service)
    }
}

/// `timeout` in seconds as a `Duration`: an error unless it is finite and
/// not negative.
fn seconds(what: &str, t: f64) -> Result<Duration, Fail> {
    if t.is_finite() && t >= 0.0 {
        Ok(Duration::from_secs_f64(t.min(1e9)))
    } else {
        Err(fail(
            "invalid_argument",
            format!("{what} must be a number of seconds, 0 or more, not {t}"),
        ))
    }
}

fn role_of(role: Option<&str>) -> Result<Option<Role>, Fail> {
    role.map(|r| {
        Role::parse(r).ok_or_else(|| {
            fail(
                "invalid_argument",
                format!("no role {r:?} (one of: primary, secondary, tertiary)"),
            )
        })
    })
    .transpose()
}

fn pid_list(pids: &[u32]) -> String {
    pids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn start_entry(r: &service::StartReport) -> EntryTuple {
    let (outcome, message, pids, log) = match &r.outcome {
        StartOutcome::Started { pids, log } => (
            "started",
            format!("started, pid {}", pid_list(pids)),
            pids.clone(),
            Some(log),
        ),
        StartOutcome::AlreadyRunning { pids } => (
            "already_running",
            format!("already running, pid {}", pid_list(pids)),
            pids.clone(),
            None,
        ),
        StartOutcome::Unmatched { pid, field, log } => (
            "unmatched",
            format!(
                "started pid {pid}, but no process matches its {field}; rata cannot detect or stop it"
            ),
            vec![*pid],
            Some(log),
        ),
        StartOutcome::Failed { reason, log } => {
            ("start_failed", reason.clone(), Vec::new(), log.as_ref())
        }
        StartOutcome::Held { .. } => (
            "held",
            format!("held ({})", r.outcome.held_reason().unwrap_or_default()),
            Vec::new(),
            None,
        ),
    };
    (
        "start",
        r.name.clone(),
        outcome,
        message,
        pids,
        log.map(|l| text(l)),
    )
}

fn stop_entry(r: &service::StopReport) -> EntryTuple {
    let (outcome, message, pids) = match &r.outcome {
        StopOutcome::NotRunning => ("not_running", "not running".to_string(), vec![]),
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
                "stopped",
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
            ("stop_failed", why.join("; "), pids)
        }
    };
    ("stop", r.name.clone(), outcome, message, pids, None)
}

/// On Windows, a graceful stop (CTRL_BREAK) goes through a helper program,
/// which `rata` is for itself: here, `rata-cron` or `rata` next to Python
/// or on `PATH`. Without one, services are force-stopped.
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
) -> Result<Vec<EntryTuple>, Fail> {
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
        (
            verb,
            s.service.name.clone(),
            "skipped",
            format!(
                "skipped: it sets {} (name it, or ask for all)",
                s.reason.field()
            ),
            Vec::new(),
            None,
        )
    }));
    Ok(entries)
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Install>()?;
    Ok(())
}
