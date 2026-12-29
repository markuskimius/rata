//! The node's commands in a cluster: `rata start`, `stop`, and `restart`
//! without names (the monitor starts and stops the node), `rata
//! failover`, `rata promote`, and `rata node`.
//!
//! They talk to this node's monitor on the cluster port.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{EXIT_FAILED, EXIT_OK, EXIT_WARN};
use crate::cluster::{ClusterConfig, Role};
use crate::config::{CertSetting, Config};
use crate::env::Rata;
use crate::error::Error;
use crate::lock::Lock;
use crate::rmp::client::{Client, ClientOptions};
use crate::rmp::msg::Status;
use crate::service;

/// Who runs the command, for the reasons the monitor records.
pub(super) fn user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default()
}

/// An answer from the monitor.
pub(super) struct Answer {
    pub status: Status,
    pub content: Value,
    pub issues: Vec<crate::rmp::msg::Issue>,
}

impl Answer {
    fn code(&self) -> Option<&str> {
        self.issues.first().map(|i| i.code.as_str())
    }

    fn message(&self) -> String {
        self.issues
            .iter()
            .map(|i| i.message.clone())
            .collect::<Vec<_>>()
            .join("; ")
    }
}

/// How long the node may take to start or stop, with margin.
fn long_wait(cc: &ClusterConfig) -> Duration {
    let base = cc.transition_timeout * 4 + Duration::from_secs(30);
    match cc.prestart_timeout {
        Some(p) => base + p,
        None => Duration::from_secs(24 * 3600),
    }
}

/// Options for this node's cluster port, on loopback.
fn options(rata: &Rata, cc: &ClusterConfig, wait: Duration) -> Result<ClientOptions, Error> {
    let map = crate::cluster::map::ClusterMap::load(&rata.cfg_dir())
        .ok_or_else(|| Error::Rmp("work/cfg/cluster.json is missing; run rata install".into()))?;
    let me = cc
        .node(&map.this_node)
        .ok_or_else(|| Error::Rmp(format!("cluster.toml has no node {}", map.this_node)))?;
    let (private, public) = crate::rmp::keys::paths(rata);
    let mut o = ClientOptions::new("localhost", cc.cluster_port_of(me));
    o.tls = match &me.cert {
        Some(CertSetting::Off) => None,
        _ => Some(
            crate::rmp::setup::client_tls(crate::rmp::setup::Trust::Default(&public))
                .map_err(Error::Rmp)?,
        ),
    };
    o.secret =
        crate::rmp::setup::client_secret(cc.secret.as_ref(), &private).map_err(Error::Rmp)?;
    o.connect_timeout = Duration::from_secs(3);
    o.request_timeout = wait;
    Ok(o)
}

/// Ask this node's monitor, waiting up to `connect_for` for it to come
/// up (it may have just been started).
pub(super) fn ask(
    rata: &Rata,
    cc: &ClusterConfig,
    topic: &str,
    content: &Value,
    ignore: &[&str],
    connect_for: Duration,
) -> Result<Answer, Error> {
    let opts = options(rata, cc, long_wait(cc))?;
    let deadline = Instant::now() + connect_for;
    let mut client = loop {
        match Client::connect(opts.clone()) {
            Ok(c) => break c,
            Err(e) if Instant::now() < deadline => {
                let _ = e;
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(e) => {
                return Err(Error::Rmp(format!(
                    "can't reach this node's monitor on the cluster port {} ({e}); is RATA_MONITOR running?",
                    opts.port
                )));
            }
        }
    };
    let r = client
        .request_ignoring(topic, ignore, Some(content))
        .map_err(|e| Error::Rmp(format!("{topic}: {e}")))?;
    client.close();
    Ok(Answer {
        status: r.status,
        content: r.content().unwrap_or(Value::Null),
        issues: r.error,
    })
}

fn print(quiet: bool, line: &str) {
    if !quiet {
        println!("{line}");
    }
}

fn report_error(a: &Answer) {
    for i in &a.issues {
        eprintln!("{}: {} ({})", i.level.as_str(), i.message, i.code);
    }
}

fn state_line(doc: &Value) -> String {
    let node = doc["node"].as_str().unwrap_or("");
    let state = doc["state"].as_str().unwrap_or("");
    let epoch = doc["epoch"].as_u64().unwrap_or(0);
    let reason = doc["reason"].as_str().unwrap_or("");
    if reason.is_empty() {
        format!("{node} is {state} (epoch {epoch})")
    } else {
        format!("{node} is {state} (epoch {epoch}): {reason}")
    }
}

/// Start the monitor itself, if it isn't running.
fn ensure_monitor(rata: &Rata, config: &Config, quiet: bool) -> Result<bool, Error> {
    let Some(m) = config
        .services
        .iter()
        .find(|s| crate::monitor::is_monitor(rata, s))
    else {
        return Err(Error::Rmp(
            "no service runs rata-monitor; a cluster node needs RATA_MONITOR".into(),
        ));
    };
    let _lock = Lock::acquire(rata, Lock::wait_limit())?;
    let reports = service::start(rata, &[m])?;
    for r in &reports {
        if matches!(r.outcome, service::StartOutcome::Started { .. }) {
            print(quiet, &format!("{} started", r.name));
        }
    }
    Ok(reports.iter().all(|r| r.ok()))
}

/// `rata start` without names, in a cluster.
pub(super) fn start(
    rata: &Rata,
    config: &Config,
    cc: &ClusterConfig,
    role: Option<Role>,
    force: bool,
    quiet: bool,
) -> Result<u8, Error> {
    if !ensure_monitor(rata, config, quiet)? {
        return Ok(EXIT_FAILED);
    }
    let a = ask(
        rata,
        cc,
        "node_start",
        &json!({"role": role, "force": force, "by": user()}),
        &[],
        Duration::from_secs(20),
    )?;
    if a.status == Status::Ok {
        print(quiet, &state_line(&a.content));
        Ok(EXIT_OK)
    } else {
        report_error(&a);
        Ok(EXIT_FAILED)
    }
}

/// `rata stop` without names, in a cluster.
pub(super) fn stop(
    rata: &Rata,
    cc: &ClusterConfig,
    failover: bool,
    quiet: bool,
) -> Result<u8, Error> {
    let a = match ask(
        rata,
        cc,
        "node_stop",
        &json!({"failover": failover, "by": user()}),
        &[],
        Duration::from_secs(1),
    ) {
        Ok(a) => a,
        Err(e) => {
            // No monitor: the node isn't running as part of the cluster.
            eprintln!("warn: {e}");
            return Ok(EXIT_OK);
        }
    };
    if a.status != Status::Ok {
        report_error(&a);
        return Ok(EXIT_FAILED);
    }
    if a.content["primary"].is_string() {
        print(
            quiet,
            &format!(
                "handed over to {} (epoch {})",
                a.content["primary"].as_str().unwrap_or(""),
                a.content["epoch"]
            ),
        );
    } else {
        print(quiet, &state_line(&a.content));
    }
    if let Some(w) = a.content["warning"].as_str() {
        eprintln!("warn: {w}");
    }
    if let Some(h) = a.content["hint"].as_str() {
        eprintln!("hint: {h}");
    }
    Ok(EXIT_OK)
}

/// `rata failover`.
pub(super) fn failover(
    rata: &Rata,
    cc: &ClusterConfig,
    force: bool,
    reason: Option<String>,
    quiet: bool,
) -> Result<u8, Error> {
    let ignore: &[&str] = if force { &["*"] } else { &[] };
    let a = ask(
        rata,
        cc,
        "node_failover",
        &json!({"force": force, "reason": reason, "by": user()}),
        ignore,
        Duration::from_secs(1),
    )?;
    match a.status {
        Status::Ok => {
            match a.content["primary"].as_str() {
                Some(p) => print(
                    quiet,
                    &format!(
                        "failed over to {p} (epoch {}, {})",
                        a.content["epoch"],
                        a.content["txn"].as_str().unwrap_or("")
                    ),
                ),
                None if a.content["state"].is_string() => print(quiet, &state_line(&a.content)),
                None => print(quiet, "this node is FAILED (no handoff)"),
            }
            Ok(EXIT_OK)
        }
        Status::Warn => {
            report_error(&a);
            eprintln!("hint: nothing changed; to fail over anyway, run: rata failover --force");
            Ok(EXIT_WARN)
        }
        Status::Error => {
            report_error(&a);
            if a.code() == Some("peer_unreachable") && !a.message().contains("--force") {
                eprintln!("hint: if the other node is down, run: rata failover --force");
            }
            Ok(EXIT_FAILED)
        }
    }
}

/// `rata promote`.
pub(super) fn promote(
    rata: &Rata,
    cc: &ClusterConfig,
    force: bool,
    quiet: bool,
) -> Result<u8, Error> {
    let a = ask(
        rata,
        cc,
        "node_promote",
        &json!({"force": force, "by": user()}),
        &[],
        Duration::from_secs(1),
    )?;
    if a.status == Status::Ok {
        print(quiet, &state_line(&a.content));
        Ok(EXIT_OK)
    } else {
        report_error(&a);
        Ok(EXIT_FAILED)
    }
}

/// The rows of `rata node`: this node, then the others.
fn rows(rata: &Rata, cc: &ClusterConfig, doc: &Value) -> Vec<Value> {
    let map = crate::cluster::map::ClusterMap::load(&rata.cfg_dir());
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

/// `rata node`.
pub(super) fn show(rata: &Rata, json_out: bool, watch: bool) -> Result<u8, Error> {
    let cc = ClusterConfig::load(rata)?.filter(|c| c.is_cluster());
    let Some(cc) = cc else {
        let doc = crate::cluster::standalone_doc(rata).to_json();
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({"node": doc, "nodes": []})).expect("JSON")
            );
        } else {
            println!(
                "{}  PRIMARY  (no cluster: a standalone install is always the primary; its state is {})",
                doc["node"].as_str().unwrap_or(""),
                doc["state"].as_str().unwrap_or("")
            );
        }
        return Ok(EXIT_OK);
    };
    loop {
        let a = ask(
            rata,
            &cc,
            "node_state",
            &Value::Null,
            &[],
            Duration::from_secs(1),
        );
        let doc = match a {
            Ok(a) => a.content,
            Err(e) => {
                eprintln!("error: {e}");
                return Ok(EXIT_FAILED);
            }
        };
        let rows = rows(rata, &cc, &doc);
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({"node": doc, "nodes": rows})).expect("JSON")
            );
            return Ok(EXIT_OK);
        }
        if watch {
            print!("\x1b[H\x1b[2J");
        }
        println!(
            "Cluster {}   epoch {}",
            doc["cluster"].as_str().unwrap_or(""),
            doc["epoch"]
        );
        println!();
        let cells: Vec<[String; 6]> = rows
            .iter()
            .map(|r| {
                let st = r["state"].as_str().unwrap_or("").to_string();
                [
                    r["node"].as_str().unwrap_or("").to_string(),
                    format!("{}:{}", r["host"].as_str().unwrap_or(""), r["port"]),
                    st,
                    format!(
                        "DEFAULT_{}",
                        r["default_role"]
                            .as_str()
                            .unwrap_or("")
                            .to_ascii_uppercase()
                    ),
                    if r["this_node"].as_bool() == Some(true) {
                        format!(
                            "this node, since {}",
                            short_time(r["since"].as_str().unwrap_or(""))
                        )
                    } else if r["reachable"].as_bool() == Some(true) {
                        format!(
                            "last answer {}",
                            short_time(r["last_answer"].as_str().unwrap_or(""))
                        )
                    } else {
                        match r["last_answer"].as_str() {
                            Some(t) => format!("unreachable; last answer {}", short_time(t)),
                            None => "unreachable".to_string(),
                        }
                    },
                    String::new(),
                ]
            })
            .collect();
        let w: Vec<usize> = (0..4)
            .map(|i| {
                cells
                    .iter()
                    .map(|c| c[i].len())
                    .max()
                    .unwrap_or(0)
                    .max([4, 4, 5, 7][i])
            })
            .collect();
        println!(
            "{:<w0$}  {:<w1$}  {:<w2$}  {:<w3$}  NOTE",
            "NODE",
            "HOST",
            "STATE",
            "DEFAULT",
            w0 = w[0],
            w1 = w[1],
            w2 = w[2],
            w3 = w[3]
        );
        for c in &cells {
            println!(
                "{:<w0$}  {:<w1$}  {:<w2$}  {:<w3$}  {}",
                c[0],
                c[1],
                c[2],
                c[3],
                c[4],
                w0 = w[0],
                w1 = w[1],
                w2 = w[2],
                w3 = w[3]
            );
        }
        if let Some(r) = doc["reason"].as_str().filter(|r| !r.is_empty()) {
            println!();
            println!("{}: {r}", doc["node"].as_str().unwrap_or(""));
        }
        if !watch {
            return Ok(EXIT_OK);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// `14:30:02` from a rata datetime of today, else the date and time.
fn short_time(t: &str) -> String {
    let today = crate::datetime::RataTime::now().to_string();
    match (t.get(..10), today.get(..10), t.get(11..19)) {
        (Some(d), Some(n), Some(time)) if d == n => time.to_string(),
        (Some(d), _, Some(time)) => format!("{d} {time}"),
        _ => t.to_string(),
    }
}
