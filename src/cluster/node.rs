//! A program's view of its node in a cluster: the node's state, waiting
//! for it to change, acknowledging it, reporting a failure, the node's
//! commands (`rata start`, `stop`, `failover`, `promote`), and where a
//! service runs.
//!
//! Each function talks to this node's monitor on the cluster port (on
//! loopback, with the cluster's TLS and secret). In an install without a
//! cluster, [`state`] and [`wait`] give the standalone node (always the
//! primary), [`document`] lists no other node, and the commands fail
//! with `not_in_cluster`.
//!
//! ```no_run
//! use std::time::Duration;
//! let rata = rata::Rata::from_env()?;
//! let mut doc = rata::cluster::node::state(&rata)?;
//! loop {
//!     println!("{} is {}", doc.node, doc.state);
//!     let change = rata::cluster::node::wait(&rata, doc.seq, Some("PRICES"), Duration::from_secs(60))?;
//!     doc = change.state;
//! }
//! # Ok::<(), rata::Error>(())
//! ```

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::config::ClusterConfig;
use super::runtime::WAIT_LIMIT;
use super::state::{NodeState, Role};
use crate::env::Rata;
use crate::error::{Error, Result};
use crate::rmp::client::Client;
use crate::rmp::msg::{Issue, Status};

/// The codes the monitor answers with, as `&'static str`.
const CODES: &[&str] = &[
    "role_taken",
    "not_primary",
    "not_secondary",
    "not_ready",
    "stale_epoch",
    "in_progress",
    "unknown_txn",
    "stale_seq",
    "peer_unreachable",
    "already_running",
    "not_tertiary",
    "no_primary",
    "unknown_topic",
    "invalid_content",
    "busy",
    "handler_failed",
];

/// A code as `&'static str`: the monitor's own, or one a service gave
/// (such as a readiness warning's), kept once per distinct code.
fn code_of(c: &str) -> &'static str {
    if let Some(k) = CODES.iter().find(|k| **k == c) {
        return k;
    }
    if c.is_empty() || c.len() > 64 || !c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return "cluster_failed";
    }
    static OTHERS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut others = OTHERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = others.iter().find(|k| **k == c) {
        return k;
    }
    let k: &'static str = Box::leak(c.to_string().into_boxed_str());
    others.push(k);
    k
}

fn cluster_error(code: &'static str, message: impl Into<String>) -> Error {
    Error::Cluster {
        code,
        message: message.into(),
        warning: false,
    }
}

fn not_in_cluster() -> Error {
    cluster_error(
        "not_in_cluster",
        "this install isn't in a cluster (there is no cluster.toml)",
    )
}

/// Who runs the command, for the reasons the monitor records.
pub fn user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default()
}

/// The cluster's configuration, if the install is in one.
fn cluster(rata: &Rata) -> Result<Option<ClusterConfig>> {
    Ok(ClusterConfig::load(rata)?.filter(|c| c.is_cluster()))
}

/// How long the node may take to start or stop, with margin.
pub fn long_wait(cc: &ClusterConfig) -> Duration {
    let base = cc.transition_timeout * 4 + Duration::from_secs(30);
    match cc.prestart_timeout {
        Some(p) => base + p,
        None => Duration::from_secs(24 * 3600),
    }
}

/// An answer from the monitor.
#[derive(Debug, Clone)]
pub struct Answer {
    /// `ok`, `warn`, or `error`.
    pub status: Status,
    /// The reply's content.
    pub content: Value,
    /// Its warnings or errors.
    pub issues: Vec<Issue>,
}

impl Answer {
    /// The content if it is `ok`; otherwise the first issue as an
    /// [`Error::Cluster`] (with `warning` set for a warning).
    pub fn into_result(self) -> Result<Value> {
        if self.status == Status::Ok {
            return Ok(self.content);
        }
        let message = self
            .issues
            .iter()
            .map(|i| i.message.clone())
            .collect::<Vec<_>>()
            .join("; ");
        Err(Error::Cluster {
            code: code_of(self.issues.first().map_or("", |i| i.code.as_str())),
            message,
            warning: self.status == Status::Warn,
        })
    }
}

/// Ask this node's monitor, waiting up to `connect_for` for it to come
/// up (it may have just been started) and up to `wait` for the answer.
pub fn ask(
    rata: &Rata,
    cc: &ClusterConfig,
    topic: &str,
    content: &Value,
    ignore: &[&str],
    connect_for: Duration,
    wait: Duration,
) -> Result<Answer> {
    let opts = super::local_client_options(rata, cc, wait)
        .map_err(|e| cluster_error("monitor_down", e))?;
    let deadline = Instant::now() + connect_for;
    let mut client = loop {
        match Client::connect(opts.clone()) {
            Ok(c) => break c,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(200)),
            Err(e) => {
                return Err(cluster_error(
                    "monitor_down",
                    format!(
                        "can't reach this node's monitor on the cluster port {} ({e}); is RATA_MONITOR running?",
                        opts.port
                    ),
                ));
            }
        }
    };
    let r = client
        .request_ignoring(topic, ignore, Some(content))
        .map_err(|e| cluster_error("monitor_down", format!("{topic}: {e}")))?;
    client.close();
    Ok(Answer {
        status: r.status,
        content: r.content().unwrap_or(Value::Null),
        issues: r.error,
    })
}

fn quick(rata: &Rata, cc: &ClusterConfig, topic: &str, content: &Value) -> Result<Value> {
    ask(
        rata,
        cc,
        topic,
        content,
        &[],
        Duration::from_secs(1),
        Duration::from_secs(10),
    )?
    .into_result()
}

fn parse_state(v: Value) -> Result<NodeState> {
    serde_json::from_value(v).map_err(|e| {
        cluster_error(
            "cluster_failed",
            format!("the monitor's state document: {e}"),
        )
    })
}

/// The node's state now: from the monitor in a cluster, or the
/// standalone node's.
pub fn state(rata: &Rata) -> Result<NodeState> {
    match cluster(rata)? {
        None => Ok(super::standalone_doc(rata)),
        Some(cc) => parse_state(quick(rata, &cc, "node_state", &Value::Null)?),
    }
}

/// What [`wait`] gives: the node's state, and whether the service that
/// asked must acknowledge it.
#[derive(Debug, Clone)]
pub struct Change {
    /// The node's state now.
    pub state: NodeState,
    /// The service has `state = "ack"`: the monitor waits for its
    /// [`ack`] of this state (by `deadline`).
    pub ack: bool,
    /// How long the monitor waits for acknowledgements (the cluster's
    /// `transition_timeout`).
    pub deadline: Duration,
}

/// Wait for the node's state to change past `after` (a state document's
/// `seq`; 0 for the current state at once), up to `timeout`; then the
/// state, changed or not. `service` names the service asking: a service
/// with `state = "ack"` then acknowledges the state with [`ack`].
pub fn wait(rata: &Rata, after: u64, service: Option<&str>, timeout: Duration) -> Result<Change> {
    let deadline = Instant::now() + timeout;
    let Some(cc) = cluster(rata)? else {
        // Standalone: the state changes only with rata start and stop.
        loop {
            let doc = super::standalone_doc(rata);
            // 0 asks for the state now, whatever its `seq` (a standalone
            // install that never started has 0).
            if after == 0 || doc.seq > after || Instant::now() >= deadline {
                return Ok(Change {
                    state: doc,
                    ack: false,
                    deadline: Duration::ZERO,
                });
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    };
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        // The monitor answers by WAIT_LIMIT at the latest; ask again
        // until the time is up.
        let v = ask(
            rata,
            &cc,
            "node_wait",
            &json!({"after": after, "service": service.unwrap_or("")}),
            &[],
            Duration::from_secs(1),
            WAIT_LIMIT + Duration::from_secs(10),
        )?
        .into_result()?;
        let ack = v["ack"].as_bool().unwrap_or(false);
        let ms = v["deadline_ms"].as_u64().unwrap_or(0);
        let doc = parse_state(v)?;
        if after == 0 || doc.seq > after || left < WAIT_LIMIT {
            return Ok(Change {
                state: doc,
                ack,
                deadline: Duration::from_millis(ms),
            });
        }
    }
}

/// Acknowledge the state `seq` for `service` (one with `state = "ack"`):
/// the service is ready in it. `warnings` (code and message), on a
/// secondary, say why it shouldn't take over now (such as replication
/// lag): a `rata failover` without `--force` then stops with them.
pub fn ack(rata: &Rata, service: &str, seq: u64, warnings: &[(String, String)]) -> Result<()> {
    let cc = cluster(rata)?.ok_or_else(not_in_cluster)?;
    let warnings: Vec<Value> = warnings
        .iter()
        .map(|(c, m)| json!({"code": c, "message": m}))
        .collect();
    quick(
        rata,
        &cc,
        "node_ack",
        &json!({"service": service, "seq": seq, "warnings": warnings}),
    )?;
    Ok(())
}

/// Report that `service` failed in a way only a failover fixes: the
/// primary fails over to the secondary (if the secondary agrees); any
/// other node goes to FAILED. The answer's `action` says what the monitor
/// did: `failover` (with the attempt's `txn`), `alert` (a primary with no
/// secondary to hand over to, or within `failover_cooldown` of the last
/// failover, stays PRIMARY and alerts), `failed`, or `none` (the node is
/// already stopped or failed).
pub fn report_failure(rata: &Rata, service: &str, reason: &str) -> Result<Value> {
    let cc = cluster(rata)?.ok_or_else(not_in_cluster)?;
    quick(
        rata,
        &cc,
        "node_fail",
        &json!({"service": service, "reason": reason, "by": user()}),
    )
}

/// Start the monitor, if it isn't running (it runs the node).
fn ensure_monitor(rata: &Rata) -> Result<()> {
    let config = crate::config::Config::load(rata)?;
    let Some(m) = config
        .services
        .iter()
        .find(|s| crate::monitor::is_monitor(rata, s))
    else {
        return Err(cluster_error(
            "monitor_down",
            "no service runs rata-monitor; a cluster node needs RATA_MONITOR",
        ));
    };
    let _lock = crate::lock::Lock::acquire(rata, crate::lock::Lock::wait_limit())?;
    let reports = crate::service::start(rata, &[m])?;
    if reports.iter().all(|r| r.ok()) {
        Ok(())
    } else {
        Err(cluster_error(
            "monitor_down",
            "RATA_MONITOR failed to start",
        ))
    }
}

/// Start the node, as `rata start` without names does in a cluster:
/// `role` as `--primary`, `--secondary`, or `--tertiary`, and `force` as
/// `--force`. Starts the monitor first if needed. The node's state
/// document once it has started.
pub fn start(rata: &Rata, role: Option<Role>, force: bool) -> Result<Value> {
    let cc = cluster(rata)?.ok_or_else(not_in_cluster)?;
    ensure_monitor(rata)?;
    ask(
        rata,
        &cc,
        "node_start",
        &json!({"role": role, "force": force, "by": user()}),
        &[],
        Duration::from_secs(20),
        long_wait(&cc),
    )?
    .into_result()
}

/// Stop the node, as `rata stop` without names does in a cluster; with
/// `failover`, as `rata stop --failover`.
pub fn stop(rata: &Rata, failover: bool) -> Result<Value> {
    let cc = cluster(rata)?.ok_or_else(not_in_cluster)?;
    ask(
        rata,
        &cc,
        "node_stop",
        &json!({"failover": failover, "by": user()}),
        &[],
        Duration::from_secs(1),
        long_wait(&cc),
    )?
    .into_result()
}

/// Fail over, as `rata failover [--force] [--reason TEXT]`. A warning
/// (nothing changed) is an [`Error::Cluster`] with `warning` set.
pub fn failover(rata: &Rata, force: bool, reason: Option<&str>) -> Result<Value> {
    let cc = cluster(rata)?.ok_or_else(not_in_cluster)?;
    let ignore: &[&str] = if force { &["*"] } else { &[] };
    ask(
        rata,
        &cc,
        "node_failover",
        &json!({"force": force, "reason": reason, "by": user()}),
        ignore,
        Duration::from_secs(1),
        long_wait(&cc),
    )?
    .into_result()
}

/// Make this TERTIARY the SECONDARY, as `rata promote [--force]`.
pub fn promote(rata: &Rata, force: bool) -> Result<Value> {
    let cc = cluster(rata)?.ok_or_else(not_in_cluster)?;
    ask(
        rata,
        &cc,
        "node_promote",
        &json!({"force": force, "by": user()}),
        &[],
        Duration::from_secs(1),
        long_wait(&cc),
    )?
    .into_result()
}

/// The rows of `rata node`: every node, this one with its own state and
/// the others as this node's monitor last heard from them.
pub fn rows(rata: &Rata, cc: &ClusterConfig, doc: &Value) -> Vec<Value> {
    let map = super::map::ClusterMap::load(&rata.cfg_dir());
    let me = doc["node"].as_str().unwrap_or("").to_string();
    let mut out = Vec::new();
    for n in &cc.nodes {
        let port = map
            .as_ref()
            .and_then(|m| m.nodes.get(&n.name))
            .map_or_else(|| cc.cluster_port_of(n), |e| e.port);
        let row = if n.name == me {
            json!({
                "node": n.name, "host": n.host, "port": port,
                "state": doc["state"], "since": doc["since"], "epoch": doc["epoch"],
                "default_role": n.default_role, "this_node": true,
                "reachable": true, "last_answer": doc["since"],
            })
        } else {
            let p = &doc["peers"][&n.name];
            json!({
                "node": n.name, "host": n.host, "port": port,
                "state": if p["state"].is_null() { json!("UNKNOWN") } else { p["state"].clone() },
                "since": null, "epoch": p["epoch"],
                "default_role": n.default_role, "this_node": false,
                "reachable": p["reachable"], "last_answer": p["last_answer"],
            })
        };
        out.push(row);
    }
    out
}

/// What `rata node --json` prints: `node`, this node's state document,
/// and `nodes`, every node's row (none without a cluster).
pub fn document(rata: &Rata) -> Result<Value> {
    let Some(cc) = cluster(rata)? else {
        return Ok(json!({"node": super::standalone_doc(rata).to_json(), "nodes": []}));
    };
    let doc = quick(rata, &cc, "node_state", &Value::Null)?;
    let rows = rows(rata, &cc, &doc);
    Ok(json!({"node": doc, "nodes": rows}))
}

/// Where `service` runs on `node` (by name, as in `cluster.toml`): its
/// host and port, from `work/cfg/cluster.json`. `None` if the node or the
/// service (with a port) isn't there, or the install isn't in a cluster.
pub fn service_on(rata: &Rata, node: &str, service: &str) -> Option<(String, u16)> {
    let map = super::map::ClusterMap::load(&rata.cfg_dir())?;
    let name = map
        .nodes
        .keys()
        .find(|n| n.eq_ignore_ascii_case(node))?
        .clone();
    let e = map.nodes.get(&name)?;
    let svc = e
        .services
        .keys()
        .find(|s| s.eq_ignore_ascii_case(service))?;
    Some((e.host.clone(), e.services[svc]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_become_results() {
        let a = Answer {
            status: Status::Warn,
            content: Value::Null,
            issues: vec![Issue::warn("not_ready", "PRICES is 4 s behind")],
        };
        match a.into_result() {
            Err(Error::Cluster {
                code,
                message,
                warning,
            }) => {
                assert_eq!(code, "not_ready");
                assert_eq!(message, "PRICES is 4 s behind");
                assert!(warning);
            }
            other => panic!("{other:?}"),
        }
        // A service's own code is kept; one that isn't a code isn't.
        let a = Answer {
            status: Status::Warn,
            content: Value::Null,
            issues: vec![Issue::warn("replication_lag", "4 s behind")],
        };
        assert_eq!(a.into_result().unwrap_err().code(), "replication_lag");
        let a = Answer {
            status: Status::Error,
            content: Value::Null,
            issues: vec![Issue::error("not a code!", "x")],
        };
        assert_eq!(a.into_result().unwrap_err().code(), "cluster_failed");
        let a = Answer {
            status: Status::Ok,
            content: json!({"state": "PRIMARY"}),
            issues: vec![],
        };
        assert_eq!(a.into_result().unwrap()["state"], "PRIMARY");
    }
}
