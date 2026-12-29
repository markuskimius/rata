//! The program of docs/develop/rust/cluster.md: this node of a cluster,
//! as a program sees it, in the rata install in $RATA.
//!
//!     node                        this node's state, and every node's
//!     node where SERVICE          where SERVICE runs on each node
//!     node watch SERVICE [N]      print each change of state (N of them)
//!     node fail SERVICE REASON    report a failure only a failover fixes
//!     node failover [--force]     fail over, as `rata failover` does
//!
//! Exit code: 0, or 1 if the monitor refused or couldn't be reached.

use std::process::ExitCode;
use std::time::Duration;

use rata::Rata;
use rata::cluster::node;

// [doc: state]
/// This node's state, and every node of the cluster.
fn show(rata: &Rata) -> rata::Result<()> {
    let st = node::state(rata)?;
    println!(
        "{} is {} (epoch {}, {})",
        st.node, st.state, st.epoch, st.phase
    );
    // What `rata node --json` prints: this node, and a row per node.
    let doc = node::document(rata)?;
    for n in doc["nodes"].as_array().into_iter().flatten() {
        println!(
            "  {} {} DEFAULT_{}",
            n["node"].as_str().unwrap_or(""),
            n["state"].as_str().unwrap_or(""),
            n["default_role"].as_str().unwrap_or("").to_uppercase()
        );
    }
    Ok(())
}
// [/doc]

// [doc: where]
/// Where a service runs on each node: its host and port.
fn where_is(rata: &Rata, service: &str) -> rata::Result<()> {
    let doc = node::document(rata)?;
    let names: Vec<&str> = doc["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n["node"].as_str())
        .collect();
    if names.is_empty() {
        println!("not in a cluster");
    }
    for name in names {
        match node::service_on(rata, name, service) {
            Some((host, port)) => println!("{name}: {host}:{port}"),
            None => println!("{name}: not there"),
        }
    }
    Ok(())
}
// [/doc]

// [doc: watch]
/// Print each new state of the node (`states` of them), as `service`; a
/// service with `state = "ack"` says it is ready each time.
fn watch(rata: &Rata, service: &str, states: usize) -> rata::Result<()> {
    let (mut seq, mut last, mut seen) = (0, None, 0);
    while seen < states {
        // At once the first time (seq 0), then when the document changes;
        // after a minute without a change, the same document again.
        let change = node::wait(rata, seq, Some(service), Duration::from_secs(60))?;
        let st = &change.state;
        if st.seq == seq {
            continue;
        }
        seq = st.seq;
        if change.ack {
            node::ack(rata, service, st.seq, &[])?;
        }
        // The document also changes within a state (during a failover,
        // say): print only new states.
        if last != Some(st.state) {
            last = Some(st.state);
            seen += 1;
            let role = st.role.map_or("none", |r| r.as_str());
            println!("{} is {} (role {role}): {}", st.node, st.state, st.reason);
        }
    }
    Ok(())
}
// [/doc]

// [doc: fail]
/// Report a failure that only a failover fixes, and say what the monitor
/// did: `failover` (the primary hands over to the secondary), `alert`
/// (a primary with no secondary to hand over to stays PRIMARY), `failed`
/// (any other node goes to FAILED), or `none` (already stopped or failed).
fn fail(rata: &Rata, service: &str, reason: &str) -> rata::Result<()> {
    let done = node::report_failure(rata, service, reason)?;
    println!("reported: {}", done["action"].as_str().unwrap_or(""));
    Ok(())
}
// [/doc]

// [doc: failover]
/// Fail over, as `rata failover [--force]`. A warning (such as a
/// secondary that isn't ready) stops it unless `force`.
fn failover(rata: &Rata, force: bool) -> rata::Result<()> {
    match node::failover(rata, force, Some("node example")) {
        Ok(doc) => {
            println!(
                "the primary is {}",
                doc["primary"].as_str().unwrap_or("this node")
            );
            Ok(())
        }
        Err(rata::Error::Cluster {
            warning: true,
            message,
            ..
        }) => {
            println!("stopped by a warning: {message}; --force goes ahead");
            Ok(())
        }
        Err(e) => Err(e),
    }
}
// [/doc]

fn run(args: &[String]) -> rata::Result<()> {
    let rata = Rata::from_env()?;
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        [] => show(&rata),
        ["where", service] => where_is(&rata, service),
        ["watch", service] => watch(&rata, service, usize::MAX),
        ["watch", service, n] => watch(&rata, service, n.parse().unwrap_or(1)),
        ["fail", service, reason] => fail(&rata, service, reason),
        ["failover"] => failover(&rata, false),
        ["failover", "--force"] => failover(&rata, true),
        _ => {
            eprintln!(
                "usage: node [where SERVICE | watch SERVICE [N] | fail SERVICE REASON | failover [--force]]"
            );
            Ok(())
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e} ({})", e.code());
            ExitCode::from(1)
        }
    }
}
