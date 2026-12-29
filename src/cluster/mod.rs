//! Clusters: nodes, their roles, and the states the monitor moves them
//! through.
//!
//! A **node** is one rata install; a **cluster** is the nodes listed in
//! `work/cfg/cluster.toml` ([`config`]). Each node has a [`state::Role`]
//! and is in a [`state::State`]; the monitor (RATA_MONITOR) runs the
//! node's [`machine::Machine`], which negotiates with the other nodes'
//! monitors and decides when the node's services start and stop.
//!
//! The design is in the rata book's appendix, `docs/design/cluster.md`.

pub mod config;
#[cfg(feature = "cluster")]
pub mod follow;
#[cfg(feature = "cluster")]
pub mod machine;
pub mod map;
#[cfg(feature = "cluster")]
pub mod node;
#[cfg(feature = "cluster")]
pub mod runtime;
pub mod state;
#[cfg(feature = "cluster")]
pub mod topics;

pub use config::{ClusterConfig, NodeConfig};
pub use state::{NodeState, Phase, Role, State};

use std::path::PathBuf;

use crate::env::Rata;

/// `work/cluster/state.json`: the node's state, which the monitor saves
/// on every change.
pub fn state_path(rata: &Rata) -> PathBuf {
    rata.work_dir().join("cluster").join("state.json")
}

/// The node's saved state, if the monitor has saved one.
pub fn saved_state(rata: &Rata) -> Option<State> {
    let text = std::fs::read_to_string(state_path(rata)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    State::parse(v.get("state")?.as_str()?)
}

/// The role the node's services run as now: the role of its state while
/// it starts, holds, or stops a role; `None` while it is stopped, failed,
/// or negotiating. A standalone install whose monitor hasn't saved a state
/// is the primary.
pub fn current_role(rata: &Rata) -> Option<Role> {
    match saved_state(rata) {
        Some(st) => match st.phase() {
            Phase::Starting | Phase::Settled | Phase::Stopping => st.role(),
            _ => None,
        },
        None => {
            let in_cluster = map::ClusterMap::load(&rata.cfg_dir()).is_some_and(|m| m.is_cluster());
            (!in_cluster).then_some(Role::Primary)
        }
    }
}

/// Who runs a command, for the reasons a node's state records
/// (`started (rata start by USER)`): `$USER`, or `$USERNAME` on Windows.
pub fn user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default()
}

/// This machine's host name, lowercase (`localhost` if it has none).
#[cfg(feature = "service")]
pub fn host_name() -> String {
    sysinfo::System::host_name()
        .filter(|h| !h.is_empty())
        .map(|h| h.to_ascii_lowercase())
        .unwrap_or_else(|| "localhost".into())
}

/// A standalone install's state document: what `rata start` and `rata
/// stop` saved, or PRIMARY if they saved nothing.
#[cfg(feature = "service")]
pub fn standalone_doc(rata: &Rata) -> NodeState {
    let saved: serde_json::Value = std::fs::read_to_string(state_path(rata))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(serde_json::Value::Null);
    let state = saved["state"]
        .as_str()
        .and_then(State::parse)
        .unwrap_or(State::Primary);
    let host = host_name();
    let role = match state.phase() {
        Phase::Starting | Phase::Settled | Phase::Stopping => state.role(),
        _ => None,
    };
    NodeState {
        cluster: String::new(),
        node: host.clone(),
        host,
        default_role: Role::Primary,
        start_role: None,
        state,
        previous: saved["previous"].as_str().and_then(State::parse),
        phase: state.phase(),
        role,
        writable: state.writable(),
        epoch: 0,
        // At least 1, so `node_wait` with `after` 0 always means "the
        // state now".
        seq: saved["seq"].as_u64().unwrap_or(0).max(1),
        since: saved["since"].as_str().unwrap_or("").to_string(),
        reason: saved["reason"].as_str().unwrap_or("").to_string(),
        services: match state.phase() {
            Phase::Starting => state::Services::Starting,
            Phase::Settled => state::Services::Running,
            Phase::Stopping => state::Services::Stopping,
            _ => state::Services::Stopped,
        },
        takeover: None,
        grant: None,
        handoff: None,
        peers: Default::default(),
    }
}

/// Save a standalone install's state (`rata start` and `rata stop` do).
#[cfg(feature = "service")]
pub fn save_standalone(rata: &Rata, state: State, reason: &str) {
    let old = standalone_doc(rata);
    let v = serde_json::json!({
        "state": state,
        "previous": old.state,
        "reason": reason,
        "seq": old.seq + 1,
        "since": crate::datetime::RataTime::now().to_string(),
    });
    let path = state_path(rata);
    if let Some(dir) = path.parent()
        && std::fs::create_dir_all(dir).is_ok()
    {
        let tmp = dir.join(".state.json.tmp");
        let text = serde_json::to_string_pretty(&v).expect("JSON") + "\n";
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Whether this install is a node of a cluster (its `cluster.json` lists
/// nodes and names this one).
pub fn in_cluster(rata: &Rata) -> bool {
    map::ClusterMap::load(&rata.cfg_dir())
        .is_some_and(|m| m.is_cluster() && !m.this_node.is_empty())
}

/// Options for connecting to this node's monitor on its cluster port
/// (loopback), with the cluster's TLS and secret; `wait` is the request
/// timeout.
#[cfg(feature = "cluster")]
pub fn local_client_options(
    rata: &Rata,
    cc: &ClusterConfig,
    wait: std::time::Duration,
) -> Result<crate::rmp::client::ClientOptions, String> {
    use crate::config::CertSetting;
    let map = map::ClusterMap::load(&rata.cfg_dir())
        .ok_or_else(|| "work/cfg/cluster.json is missing; run rata install".to_string())?;
    let me = cc
        .node(&map.this_node)
        .ok_or_else(|| format!("cluster.toml has no node {}", map.this_node))?;
    let (private, public) = crate::rmp::keys::paths(rata);
    let mut o = crate::rmp::client::ClientOptions::new("localhost", cc.cluster_port_of(me));
    o.tls = match &me.cert {
        Some(CertSetting::Off) => None,
        _ => Some(crate::rmp::setup::client_tls(
            crate::rmp::setup::Trust::Default(&public),
        )?),
    };
    o.secret = crate::rmp::setup::client_secret(cc.secret.as_ref(), &private)?;
    o.connect_timeout = std::time::Duration::from_secs(3);
    o.request_timeout = wait;
    Ok(o)
}
