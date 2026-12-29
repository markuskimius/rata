//! A rata install: its folders, its services (local and remote), their
//! status, starting, stopping, and restarting them, as `rata status`,
//! `rata start`, `rata stop`, and `rata restart` do; and the monitor's and
//! the scheduler's documents and jobs, as `rata mon --json`, `rata job
//! --json`, `rata job start`, and `rata job stop` do; and the node in a
//! cluster (`rata_rs::cluster::node`), as `rata node --json`, `rata start`,
//! `rata stop`, `rata failover`, and `rata promote` do. Lists and
//! documents cross as JSON text. Every call runs on the calling Java
//! thread.

use jni::objects::{JClass, JObjectArray, JString};
use jni::{Env, EnvUnowned};
use rata_rs::cluster::node;
use rata_rs::cluster::state::Role;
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

use crate::{Fail, fail, handles, jstring, run, string, strings};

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

/// An install, with its service configuration read when it is opened and
/// by `reload`.
struct NativeInstall {
    loaded: RwLock<Loaded>,
}

fn read(i: &NativeInstall) -> RwLockReadGuard<'_, Loaded> {
    i.loaded.read().unwrap_or_else(|e| e.into_inner())
}

fn get(id: i64) -> Result<Arc<NativeInstall>, Fail> {
    handles::get(id, || fail("closed", "the install was closed"))
}

/// Open the install at `root`, or the one `$RATA` names: its id.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installOpen<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    root: JString<'l>,
) -> i64 {
    run(&mut env, |env| {
        let rata = match crate::opt_string(env, &root)? {
            None => Rata::from_env()?,
            Some(r) => Rata::from_path(PathBuf::from(r))?,
        };
        Ok(handles::put(NativeInstall {
            loaded: RwLock::new(load(rata)?),
        }))
    })
}

/// Read the service configuration again (on failure, keep what it had).
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installReload<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) {
    run(&mut env, |_| {
        let i = get(id)?;
        let rata = read(&i).rata.clone();
        let fresh = load(rata)?;
        *i.loaded.write().unwrap_or_else(|e| e.into_inner()) = fresh;
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installRoot<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> JString<'l> {
    run(&mut env, |env| {
        let i = get(id)?;
        let root = read(&i).rata.root_str().to_string();
        jstring(env, Some(&root))
    })
}

/// A folder or file of the install by its name (`root`, `core`,
/// `core_cfg`, … as `rata_path` in librata), or null for a name it
/// doesn't know.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installPath<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    name: JString<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        let i = get(id)?;
        let name = string(env, &name, "the name")?;
        let p = {
            let l = read(&i);
            let r = &l.rata;
            let (private, public) = rata_rs::rmp::keys::paths(r);
            match name.as_str() {
                "root" => Some(r.root().to_path_buf()),
                "core" => Some(r.core_dir()),
                "core_cfg" => Some(r.core_cfg_dir()),
                "work" => Some(r.work_dir()),
                "cfg" => Some(r.cfg_dir()),
                "log" => Some(r.log_dir()),
                "run" => Some(r.run_dir()),
                "monitor" => Some(r.monitor_dir()),
                "cron" => Some(r.cron_dir()),
                "cron_state" => Some(r.cron_state_dir()),
                "cron_log" => Some(r.cron_log_dir()),
                "cron_run" => Some(r.cron_run_dir()),
                "service_toml" => Some(r.config_path()),
                "monitor_toml" => Some(r.monitor_config_path()),
                "archive_toml" => Some(r.archive_config_path()),
                "cron_toml" => Some(r.cron_config_path()),
                "private" => Some(private),
                "public" => Some(public),
                _ => None,
            }
        };
        jstring(env, p.as_deref().map(text).as_deref())
    })
}

/// The services rata runs, as JSON: [{name, description, start, port,
/// explicitStart, explicitStop}].
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installServices<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> JString<'l> {
    run(&mut env, |env| {
        let i = get(id)?;
        let v: Vec<Value> = {
            let l = read(&i);
            l.config
                .services
                .iter()
                .map(|s| service_json(&l.rata, s))
                .collect()
        };
        jstring(env, Some(&Value::Array(v).to_string()))
    })
}

/// The service `name`, matched as rata's commands match names, as JSON.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installService<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    name: JString<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        let i = get(id)?;
        let name = string(env, &name, "the name")?;
        let v = {
            let l = read(&i);
            let svc = l.config.lookup(&name)?;
            service_json(&l.rata, svc).to_string()
        };
        jstring(env, Some(&v))
    })
}

/// The remote services, as JSON: [{name, description, host, port}].
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installRemotes<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> JString<'l> {
    run(&mut env, |env| {
        let i = get(id)?;
        let v: Vec<Value> = read(&i).config.remotes.iter().map(remote_json).collect();
        jstring(env, Some(&Value::Array(v).to_string()))
    })
}

/// The remote service `name` as JSON, or null.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installRemote<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    name: JString<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        let i = get(id)?;
        let name = string(env, &name, "the name")?;
        let v = read(&i)
            .config
            .remote(&name)
            .map(|r| remote_json(r).to_string());
        jstring(env, v.as_deref())
    })
}

/// Which services are running, from the processes, as JSON:
/// [{name, running, state, pids, uptime, log}]; `state` is `running`,
/// `stopped`, `held`, or `crashed`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installStatus<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    names: JObjectArray<'l, JString<'l>>,
) -> JString<'l> {
    run(&mut env, |env| {
        let i = get(id)?;
        let names = strings(env, &names)?;
        let out = status_json(&read(&i), &names)?;
        jstring(env, Some(&out))
    })
}

fn status_json(l: &Loaded, names: &[String]) -> Result<String, Fail> {
    let services = l.config.select(names)?;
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
}

/// What `rata status --json` prints, as JSON text.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installStatusDocument<
    'l,
>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    names: JObjectArray<'l, JString<'l>>,
) -> JString<'l> {
    run(&mut env, |env| {
        let i = get(id)?;
        let names = strings(env, &names)?;
        let out = {
            let l = read(&i);
            let services = l.config.select(&names)?;
            service::status_json(&l.rata, &l.config, &services).to_string()
        };
        jstring(env, Some(&out))
    })
}

/// Start, stop, or restart services, as the commands do: the report's
/// entries as JSON, [{action, name, outcome, message, pids, log}].
/// `timeout` is in seconds; negative for each service's own.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installAct<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    action: JString<'l>,
    names: JObjectArray<'l, JString<'l>>,
    all: bool,
    timeout: f64,
) -> JString<'l> {
    run(&mut env, |env| {
        let i = get(id)?;
        let action = string(env, &action, "the action")?;
        let names = strings(env, &names)?;
        let action = match action.as_str() {
            "start" => Action::Start,
            "stop" => Action::Stop,
            "restart" => Action::Restart,
            _ => return Err(fail("invalid_argument", format!("no action {action:?}"))),
        };
        let timeout =
            (timeout.is_finite() && timeout >= 0.0).then(|| Duration::from_secs_f64(timeout));
        let entries = act(&read(&i), action, &names, all, timeout)?;
        jstring(env, Some(&Value::Array(entries).to_string()))
    })
}

/// What `rata mon --json` prints, as JSON text.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installMonDocument<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    names: JObjectArray<'l, JString<'l>>,
) -> JString<'l> {
    run(&mut env, |env| {
        let i = get(id)?;
        let names = strings(env, &names)?;
        let out = {
            let l = read(&i);
            rata_rs::monitor::status_json(&l.rata, &l.config, &names)?.to_string()
        };
        jstring(env, Some(&out))
    })
}

/// What `rata job --json` prints, as JSON text.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installJobDocument<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    names: JObjectArray<'l, JString<'l>>,
) -> JString<'l> {
    run(&mut env, |env| {
        let i = get(id)?;
        let names = strings(env, &names)?;
        let out = {
            let l = read(&i);
            let cfg = CronConfig::load(&l.rata)?;
            rata_rs::cron::status_json(&l.rata, &cfg, &names)?.to_string()
        };
        jstring(env, Some(&out))
    })
}

/// Start a run of a job; with `wait`, its exit code when it ends (else 0
/// once it has started).
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installJobStart<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    name: JString<'l>,
    wait: bool,
) -> i64 {
    run(&mut env, |env| {
        let i = get(id)?;
        let name = string(env, &name, "the name")?;
        job_start(&read(&i), &name, wait)
    })
}

fn job_start(l: &Loaded, name: &str, wait: bool) -> Result<i64, Fail> {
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
        return Ok(0);
    }
    let end =
        control::wait(&l.rata, &job.name, &run, || {}).map_err(|why| fail("job_lost", why))?;
    match end.exit_code {
        Some(code) => Ok(code),
        None => {
            let why = end.message.unwrap_or_else(|| "no exit code".into());
            Err(fail("job_lost", format!("{}: {why}", job.name)))
        }
    }
}

/// Stop a job's run: whether one was going.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installJobStop<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    name: JString<'l>,
) -> bool {
    run(&mut env, |env: &mut Env<'l>| {
        let i = get(id)?;
        let name = string(env, &name, "the name")?;
        let l = read(&i);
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

// ---------------------------------------------------------------- the node

/// The install's `Rata`, out of the lock: a node call may wait (for the
/// monitor, or a change of state), and `reload` must not wait for it.
fn rata_of(id: i64) -> Result<Rata, Fail> {
    let i = get(id)?;
    let rata = read(&i).rata.clone();
    Ok(rata)
}

/// The node's state document, as JSON text: from the monitor in a
/// cluster, or the standalone node's.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installNodeState<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> JString<'l> {
    run(&mut env, |env| {
        let out = node::state(&rata_of(id)?)?.to_json().to_string();
        jstring(env, Some(&out))
    })
}

/// What `rata node --json` prints, as JSON text.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installNodeDocument<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> JString<'l> {
    run(&mut env, |env| {
        let out = node::document(&rata_of(id)?)?.to_string();
        jstring(env, Some(&out))
    })
}

/// Wait for the node's state to change past `after`, up to `timeout`
/// seconds: {state, ack, deadline_ms} as JSON text.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installNodeWait<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    after: i64,
    service: JString<'l>,
    timeout: f64,
) -> JString<'l> {
    run(&mut env, |env| {
        let service = crate::opt_string(env, &service)?;
        let after = u64::try_from(after)
            .map_err(|_| fail("invalid_argument", "after must be 0 or more"))?;
        let timeout = if timeout.is_finite() && timeout > 0.0 {
            Duration::try_from_secs_f64(timeout)
                .map_err(|_| fail("invalid_argument", "the timeout is too long"))?
        } else {
            Duration::ZERO
        };
        let c = node::wait(&rata_of(id)?, after, service.as_deref(), timeout)?;
        let out = json!({
            "state": c.state.to_json(),
            "ack": c.ack,
            "deadline_ms": u64::try_from(c.deadline.as_millis()).unwrap_or(u64::MAX),
        })
        .to_string();
        jstring(env, Some(&out))
    })
}

/// Acknowledge the state `seq` for `service`, with warnings as code and
/// message, one after the other.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installNodeAck<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    service: JString<'l>,
    seq: i64,
    warnings: JObjectArray<'l, JString<'l>>,
) {
    run(&mut env, |env| {
        let service = string(env, &service, "the service")?;
        let seq =
            u64::try_from(seq).map_err(|_| fail("invalid_argument", "seq must be 0 or more"))?;
        let flat = strings(env, &warnings)?;
        if flat.len() % 2 != 0 {
            return Err(fail(
                "invalid_argument",
                "warnings are pairs of a code and a message",
            ));
        }
        let pairs: Vec<(String, String)> = flat
            .chunks(2)
            .map(|p| (p[0].clone(), p[1].clone()))
            .collect();
        node::ack(&rata_of(id)?, &service, seq, &pairs)?;
        Ok(())
    })
}

/// Report a failure only a failover fixes: the answer's document (with
/// `action`) as JSON text.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installReportFailure<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    service: JString<'l>,
    reason: JString<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        let service = string(env, &service, "the service")?;
        let reason = string(env, &reason, "the reason")?;
        let out = node::report_failure(&rata_of(id)?, &service, &reason)?.to_string();
        jstring(env, Some(&out))
    })
}

/// Start the node, as `rata start` does in a cluster: `role` null,
/// `primary`, `secondary`, or `tertiary`. The node's state document as
/// JSON text.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installStartNode<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    role: JString<'l>,
    force: bool,
) -> JString<'l> {
    run(&mut env, |env| {
        let role = match crate::opt_string(env, &role)? {
            None => None,
            Some(r) => Some(Role::parse(&r.to_ascii_lowercase()).ok_or_else(|| {
                fail(
                    "invalid_argument",
                    format!("no role {r:?} (primary, secondary, or tertiary)"),
                )
            })?),
        };
        let out = node::start(&rata_of(id)?, role, force)?.to_string();
        jstring(env, Some(&out))
    })
}

/// Stop the node, as `rata stop [--failover]` does in a cluster.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installStopNode<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    failover: bool,
) -> JString<'l> {
    run(&mut env, |env| {
        ctrl_break_helper();
        let out = node::stop(&rata_of(id)?, failover)?.to_string();
        jstring(env, Some(&out))
    })
}

/// Fail over, as `rata failover [--force] [--reason TEXT]` does.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installFailover<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    force: bool,
    reason: JString<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        let reason = crate::opt_string(env, &reason)?;
        let out = node::failover(&rata_of(id)?, force, reason.as_deref())?.to_string();
        jstring(env, Some(&out))
    })
}

/// Make this TERTIARY the SECONDARY, as `rata promote [--force]` does.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installPromote<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    force: bool,
) -> JString<'l> {
    run(&mut env, |env| {
        let out = node::promote(&rata_of(id)?, force)?.to_string();
        jstring(env, Some(&out))
    })
}

/// Where `service` runs on `node`: {host, port} as JSON text, or null.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_installServiceOn<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    node_name: JString<'l>,
    service: JString<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        let node_name = string(env, &node_name, "the node")?;
        let service = string(env, &service, "the service")?;
        let out = node::service_on(&rata_of(id)?, &node_name, &service)
            .map(|(host, port)| json!({"host": host, "port": port}).to_string());
        jstring(env, out.as_deref())
    })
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
/// which `rata` is for itself: here, `rata-cron` or `rata` next to the
/// `java` program or on `PATH`. Without one, services are force-stopped.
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
