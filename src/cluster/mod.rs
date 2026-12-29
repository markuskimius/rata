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
