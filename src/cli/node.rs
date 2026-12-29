//! The node's commands in a cluster: `rata start`, `stop`, and `restart`
//! without names (the monitor starts and stops the node), `rata
//! failover`, `rata promote`, and `rata node`.
//!
//! They talk to this node's monitor on the cluster port.

use std::time::Duration;

use serde_json::{Value, json};

use super::{EXIT_FAILED, EXIT_OK, EXIT_WARN};
use crate::cluster::{ClusterConfig, Role};
use crate::config::Config;
use crate::env::Rata;
use crate::error::Error;
use crate::lock::Lock;
use crate::rmp::msg::Status;
use crate::service;

pub(super) use crate::cluster::node::user;
use crate::cluster::node::{Answer, long_wait, rows};

trait Explain {
    fn code(&self) -> Option<&str>;
    fn message(&self) -> String;
}

impl Explain for Answer {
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
    crate::cluster::node::ask(rata, cc, topic, content, ignore, connect_for, long_wait(cc))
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
        return Err(Error::Cluster {
            code: "monitor_down",
            message: "no service runs rata-monitor; a cluster node needs RATA_MONITOR".into(),
            warning: false,
        });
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
