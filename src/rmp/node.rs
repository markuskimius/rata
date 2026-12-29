//! In a cluster: what a server knows of its node's state, and the
//! headers that carry it in the WebSocket upgrade.
//!
//! A server started by name in a cluster install follows its node's
//! state and reports it in its upgrade response, as
//! `Rmp-Node: cluster=PRICES; node=NY1; state=PRIMARY; epoch=7`. A client
//! says which copy of a service it wants with `Rmp-Node-Want` (`primary`,
//! `local`, or `any`); a server whose node isn't PRIMARY refuses a client
//! that wants the primary with HTTP 421 and, when it knows it, an
//! `Rmp-Primary` header naming the node that is.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

pub use crate::config::Want;

/// The response header that carries the node's state.
pub const NODE_HEADER: &str = "Rmp-Node";
/// The request header that says which copy a client wants.
pub const WANT_HEADER: &str = "Rmp-Node-Want";
/// The refusal's header naming the primary, when the server knows it.
pub const PRIMARY_HEADER: &str = "Rmp-Primary";

/// A node's state, as `Rmp-Node` gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeInfo {
    /// The cluster's name.
    pub cluster: String,
    /// The node's name.
    pub node: String,
    /// Its state, such as `PRIMARY`.
    pub state: String,
    /// Its epoch.
    pub epoch: u64,
    /// The node that is PRIMARY, as far as this node knows.
    pub primary: Option<String>,
}

impl NodeInfo {
    /// Whether the node is PRIMARY.
    pub fn is_primary(&self) -> bool {
        self.state == "PRIMARY"
    }

    /// The `Rmp-Node` header's value.
    pub fn header(&self) -> String {
        format!(
            "cluster={}; node={}; state={}; epoch={}",
            self.cluster, self.node, self.state, self.epoch
        )
    }

    /// Parse an `Rmp-Node` header's value; `None` if it isn't one.
    pub fn parse(value: &str) -> Option<NodeInfo> {
        let mut info = NodeInfo {
            cluster: String::new(),
            node: String::new(),
            state: String::new(),
            epoch: 0,
            primary: None,
        };
        for part in value.split(';') {
            let Some((k, v)) = part.split_once('=') else {
                continue;
            };
            let v = v.trim().to_string();
            match k.trim().to_ascii_lowercase().as_str() {
                "cluster" => info.cluster = v,
                "node" => info.node = v,
                "state" => info.state = v.to_ascii_uppercase(),
                "epoch" => info.epoch = v.parse().ok()?,
                _ => {}
            }
        }
        (!info.node.is_empty() && !info.state.is_empty()).then_some(info)
    }
}

/// Whether a server whose node is in `info` serves a client that wants
/// `want`: `Err` with the reason to refuse it.
pub fn serves(info: Option<&NodeInfo>, want: Option<Want>) -> Result<(), String> {
    match (want, info) {
        (Some(Want::Primary), Some(i)) if !i.is_primary() => Err(format!(
            "{} is {}, not PRIMARY{}",
            i.node,
            i.state,
            i.primary
                .as_ref()
                .map(|p| format!("; the primary is {p}"))
                .unwrap_or_default()
        )),
        (Some(Want::Primary), None) => Err("this node's state isn't known yet".into()),
        _ => Ok(()),
    }
}

type Listener = Box<dyn Fn() + Send + Sync>;

/// What a server knows of its node's state, kept up to date by whoever
/// follows the node (the monitor itself, or a thread that waits on the
/// monitor's `node_wait`). Shared by the server's threads.
#[derive(Default)]
pub struct NodeView {
    info: RwLock<Option<NodeInfo>>,
    /// Counts changes, so a reader can tell it missed one.
    generation: AtomicU64,
    listeners: Mutex<Vec<Listener>>,
}

impl std::fmt::Debug for NodeView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeView")
            .field("info", &self.get())
            .finish_non_exhaustive()
    }
}

impl NodeView {
    /// A view that knows nothing yet.
    pub fn new() -> Arc<NodeView> {
        Arc::new(NodeView::default())
    }

    /// The node's state, if known.
    pub fn get(&self) -> Option<NodeInfo> {
        self.info.read().map(|i| i.clone()).unwrap_or(None)
    }

    /// How many times the state has changed.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Record the node's state; tells every listener if it changed.
    pub fn set(&self, info: Option<NodeInfo>) {
        {
            let mut cur = self.info.write().unwrap_or_else(|e| e.into_inner());
            if *cur == info {
                return;
            }
            *cur = info;
        }
        self.generation.fetch_add(1, Ordering::SeqCst);
        let ls = self.listeners.lock().unwrap_or_else(|e| e.into_inner());
        for l in ls.iter() {
            l();
        }
    }

    /// Call `f` after every change (on the thread that made it).
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        self.listeners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Box::new(f));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_round_trip() {
        let i = NodeInfo {
            cluster: "PRICES".into(),
            node: "NY1".into(),
            state: "PRIMARY".into(),
            epoch: 7,
            primary: None,
        };
        assert_eq!(
            i.header(),
            "cluster=PRICES; node=NY1; state=PRIMARY; epoch=7"
        );
        assert_eq!(NodeInfo::parse(&i.header()), Some(i));
        assert_eq!(NodeInfo::parse("nonsense"), None);
        assert_eq!(NodeInfo::parse("node=A; state=X; epoch=x"), None);
    }

    #[test]
    fn who_is_served() {
        let mut i = NodeInfo::parse("cluster=C; node=NY2; state=SECONDARY; epoch=3").unwrap();
        assert!(serves(Some(&i), None).is_ok());
        assert!(serves(Some(&i), Some(Want::Local)).is_ok());
        assert!(serves(Some(&i), Some(Want::Any)).is_ok());
        i.primary = Some("NY1".into());
        assert_eq!(
            serves(Some(&i), Some(Want::Primary)).unwrap_err(),
            "NY2 is SECONDARY, not PRIMARY; the primary is NY1"
        );
        assert!(serves(None, Some(Want::Primary)).is_err());
        assert!(serves(None, Some(Want::Local)).is_ok());
    }

    #[test]
    fn listeners_hear_changes_only() {
        let v = NodeView::new();
        let n = Arc::new(AtomicU64::new(0));
        let n2 = n.clone();
        v.on_change(move || {
            n2.fetch_add(1, Ordering::SeqCst);
        });
        let i = NodeInfo::parse("node=A; state=PRIMARY; epoch=1");
        v.set(i.clone());
        v.set(i);
        assert_eq!(n.load(Ordering::SeqCst), 1);
        assert_eq!(v.generation(), 1);
    }
}
