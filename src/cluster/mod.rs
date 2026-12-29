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
pub mod machine;
pub mod map;
pub mod state;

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
