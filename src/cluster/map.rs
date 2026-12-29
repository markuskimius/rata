//! `work/cfg/cluster.json`: which node this install is, and where every
//! node's services are.
//!
//! `rata install` writes it from `cluster.toml`, rendering `service.toml`
//! once per node, so a client on one node can find a service on another
//! even when their base ports differ. Without it, the install is
//! standalone, with the default base port.
//!
//! ```json
//! {"version": 1, "cluster": "PRICES", "this_node": "NY1", "base_port": 7700,
//!  "nodes": {"NY1": {"host": "ny1.example.com", "base_port": 7700, "port": 7769,
//!                    "default_role": "primary", "services": {"PRICES": 7770}}}}
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::state::Role;
use crate::config::BasePorts;

/// The file's name in `work/cfg`.
pub const FILE: &str = "cluster.json";

/// One node's entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeEntry {
    /// Where the other nodes reach it.
    pub host: String,
    /// Its base port.
    pub base_port: u16,
    /// Its cluster port.
    pub port: u16,
    /// Its default role.
    pub default_role: Role,
    /// Its services that serve RMP, and their ports.
    #[serde(default)]
    pub services: BTreeMap<String, u16>,
}

/// The whole file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterMap {
    /// The format version: 1.
    pub version: u32,
    /// The cluster's name; empty for a standalone install.
    pub cluster: String,
    /// This install's node; empty for a standalone install.
    pub this_node: String,
    /// This install's base port.
    pub base_port: u16,
    /// Every node, by name.
    #[serde(default)]
    pub nodes: BTreeMap<String, NodeEntry>,
}

impl ClusterMap {
    /// Read `cluster.json` from a `work/cfg` folder, if it is there and
    /// valid.
    pub fn load(dir: &Path) -> Option<ClusterMap> {
        let text = fs::read_to_string(dir.join(FILE)).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// The base ports relative ports resolve against.
    pub fn bases(&self) -> BasePorts {
        BasePorts {
            this: self.base_port,
            nodes: self
                .nodes
                .iter()
                .map(|(n, e)| (n.clone(), e.base_port))
                .collect(),
        }
    }

    /// Whether the install is in a cluster.
    pub fn is_cluster(&self) -> bool {
        !self.nodes.is_empty()
    }

    /// Where a service runs on a node: its host and port.
    pub fn service_on(&self, node: &str, service: &str) -> Option<(&str, u16)> {
        let n = self.nodes.get(node)?;
        n.services.get(service).map(|p| (n.host.as_str(), *p))
    }
}
