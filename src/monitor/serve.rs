//! The monitor's RMP service: the `status` topic, which returns the same
//! document as `rata mon --json`.
//!
//! The view is built after each sample. Once a second, its time-dependent
//! parts (the sample's age and whether it is fresh) are brought up to date
//! and the document is serialized again, so a request only copies bytes.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::view::{self, MonitorState, View};
use super::{MonitorConfig, is_monitor, log};
use crate::config::Config;
use crate::env::Rata;
use crate::error::{Error, Result};
use crate::rmp::server::{self, Reply, ServerHandle, Topics};

/// The node's part of the monitor, which adds its read-only topics.
#[cfg(feature = "cluster")]
pub(super) type NodeRef = crate::cluster::runtime::Node;
#[cfg(not(feature = "cluster"))]
pub(super) type NodeRef = ();

/// How often the served document is brought up to date between samples.
const REFRESH: Duration = Duration::from_secs(1);

/// The running `status` service.
pub(super) struct Status {
    _server: ServerHandle,
    /// This monitor's service name.
    name: String,
    doc: Arc<Mutex<Arc<[u8]>>>,
    view: Option<View>,
    refreshed: Instant,
}

impl Status {
    /// Start serving if the monitor's service in `service.toml` has a port.
    pub(super) fn start(
        rata: &Rata,
        mcfg: &MonitorConfig,
        config: Option<&Config>,
        node: Option<&NodeRef>,
    ) -> Result<Option<Status>> {
        let Some(config) = config else {
            return Ok(None);
        };
        let Some(svc) = config.services.iter().find(|s| is_monitor(rata, s)) else {
            return Ok(None);
        };
        if svc.port.is_none() {
            return Ok(None);
        }
        let opts = crate::rmp::setup::server_options(
            rata,
            config,
            svc,
            &format!("rata-monitor {}", env!("CARGO_PKG_VERSION")),
        )
        .map_err(Error::Rmp)?;
        // In a cluster, the monitor's own server reports the node's state.
        #[cfg(feature = "cluster")]
        let opts = {
            let mut opts = opts;
            if let Some(n) = node
                && crate::cluster::in_cluster(rata)
            {
                opts.node = Some(n.view());
            }
            opts
        };
        let addrs = opts.listen.clone();
        #[cfg(feature = "cluster")]
        let doc: Arc<Mutex<Arc<[u8]>>> = node.map_or_else(
            || Arc::new(Mutex::new(Arc::from(&b"null"[..]))),
            |n| n.status_slot(),
        );
        #[cfg(not(feature = "cluster"))]
        let doc: Arc<Mutex<Arc<[u8]>>> = Arc::new(Mutex::new(Arc::from(&b"null"[..])));
        let mut topics = Topics::new();
        let served = doc.clone();
        topics
            .add("status", move |_req| {
                let bytes = served
                    .lock()
                    .map(|d| d.clone())
                    .unwrap_or_else(|p| p.into_inner().clone());
                Reply::shared(bytes)
            })
            .map_err(Error::Rmp)?;
        #[cfg(feature = "cluster")]
        if let Some(n) = node {
            n.add_topics(&mut topics).map_err(Error::Rmp)?;
        }
        #[cfg(not(feature = "cluster"))]
        let _ = node;
        let handle = server::start(opts, topics).map_err(|e| {
            let list: Vec<String> = addrs.iter().map(|a| a.to_string()).collect();
            Error::Rmp(format!("{} ({e})", list.join(", ")))
        })?;
        log(&format!(
            "serving RMP on {}",
            handle
                .local_addrs()
                .iter()
                .map(|a| a.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
        let mut s = Status {
            _server: handle,
            name: svc.name.clone(),
            doc,
            view: None,
            refreshed: Instant::now(),
        };
        s.update(rata, config, mcfg);
        Ok(Some(s))
    }

    /// Rebuild the view after a sample.
    pub(super) fn update(&mut self, rata: &Rata, config: &Config, mcfg: &MonitorConfig) {
        let all: Vec<_> = config.services.iter().collect();
        let mut v = view::build(rata, config, &all, mcfg, true);
        // A process scan doesn't list the scanning process itself; this
        // monitor is running, since it is the one asking.
        v.monitor = MonitorState::Running(self.name.clone());
        self.view = Some(v);
        self.publish();
    }

    /// Bring the time-dependent parts up to date, at most once a second.
    pub(super) fn tick(&mut self) {
        if self.refreshed.elapsed() >= REFRESH {
            self.publish();
        }
    }

    fn publish(&mut self) {
        let Some(v) = self.view.as_mut() else { return };
        v.refresh(jiff::Timestamp::now());
        let bytes = serde_json::to_vec(&view::to_json(v)).expect("JSON is serializable");
        if let Ok(mut d) = self.doc.lock() {
            *d = Arc::from(bytes);
        }
        self.refreshed = Instant::now();
    }
}
