//! Following this node's state from a service: what a server started by
//! name in a cluster install reports in its upgrade response and checks
//! clients against ([`crate::rmp::node`]).

use std::sync::{Arc, Weak};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use super::config::ClusterConfig;
use super::runtime::WAIT_LIMIT;
use super::state::{NodeState, State};
use crate::env::Rata;
use crate::rmp::client::Client;
use crate::rmp::node::{NodeInfo, NodeView};

/// How long [`follow`] waits for the node's state before it returns.
const FIRST_WAIT: Duration = Duration::from_secs(2);

/// What a state document says, as `Rmp-Node` gives it: with the node
/// that is PRIMARY, as far as this node knows.
pub fn info_of(doc: &NodeState) -> NodeInfo {
    let primary = if doc.state == State::Primary {
        Some(doc.node.clone())
    } else {
        doc.peers
            .iter()
            .find(|(_, p)| p.reachable && p.state == Some(State::Primary))
            .map(|(n, _)| n.clone())
    };
    NodeInfo {
        cluster: doc.cluster.clone(),
        node: doc.node.clone(),
        state: doc.state.to_string(),
        epoch: doc.epoch,
        primary,
    }
}

/// In a cluster install: a view of this node's state, kept up to date by
/// a thread that holds a `node_wait` open on the local monitor's cluster
/// port, reconnecting as needed. Waits up to 2 seconds for the first
/// state. `None` outside a cluster.
///
/// While the monitor can't be reached, the last state it gave stays.
pub fn follow(rata: &Rata) -> Option<Arc<NodeView>> {
    if !super::in_cluster(rata) {
        return None;
    }
    let cc = ClusterConfig::load(rata).ok().flatten()?;
    let opts = super::local_client_options(rata, &cc, WAIT_LIMIT + Duration::from_secs(10)).ok()?;
    let view = NodeView::new();
    let (first_tx, first) = std::sync::mpsc::sync_channel::<()>(1);
    let weak: Weak<NodeView> = Arc::downgrade(&view);
    let started = thread::Builder::new()
        .name("rmp-node-follow".into())
        .spawn(move || {
            let mut after = 0u64;
            let mut first_tx = Some(first_tx);
            loop {
                let Ok(mut c) = Client::connect(opts.clone()) else {
                    if weak.strong_count() == 0 {
                        return;
                    }
                    thread::sleep(Duration::from_secs(1));
                    continue;
                };
                loop {
                    if weak.strong_count() == 0 {
                        c.close();
                        return;
                    }
                    let content = serde_json::json!({ "after": after });
                    let r = match c.request("node_wait", Some(&content)) {
                        Ok(r) => r,
                        Err(_) => break,
                    };
                    let doc = r
                        .content::<Value>()
                        .ok()
                        .and_then(|v| serde_json::from_value::<NodeState>(v).ok());
                    let Some(doc) = doc else {
                        thread::sleep(Duration::from_secs(1));
                        continue;
                    };
                    after = doc.seq;
                    let Some(v) = weak.upgrade() else {
                        c.close();
                        return;
                    };
                    v.set(Some(info_of(&doc)));
                    drop(v);
                    if let Some(tx) = first_tx.take() {
                        let _ = tx.send(());
                    }
                }
                thread::sleep(Duration::from_millis(500));
            }
        });
    if started.is_ok() {
        let _ = first.recv_timeout(FIRST_WAIT);
    }
    Some(view)
}
