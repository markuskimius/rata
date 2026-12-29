//! RATA_CRON's RMP service: the `status` topic, which returns the same
//! document as `rata job --json`, for every job in the `cron.toml` it
//! loaded.
//!
//! Runners write the job state files at any time, so the document is
//! rebuilt from them once a second; a request only copies bytes.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{CronConfig, is_cron, log, view};
use crate::config::Config;
use crate::env::Rata;
use crate::error::{Error, Result};
use crate::rmp::server::{self, Reply, ServerHandle, Topics};

/// How often the served document is rebuilt.
const REFRESH: Duration = Duration::from_secs(1);

/// The running `status` service.
pub(super) struct Status {
    _server: ServerHandle,
    doc: Arc<Mutex<Arc<[u8]>>>,
    refreshed: Instant,
}

impl Status {
    /// Start serving if RATA_CRON's service in `service.toml` has a port.
    pub(super) fn start(rata: &Rata, cfg: &CronConfig) -> Result<Option<Status>> {
        let config = match Config::load(rata) {
            Ok(c) => c,
            Err(e) => {
                log(&format!("not serving RMP: {e}"));
                return Ok(None);
            }
        };
        let Some(svc) = config.services.iter().find(|s| is_cron(rata, s)) else {
            return Ok(None);
        };
        if svc.port.is_none() {
            return Ok(None);
        }
        let opts = crate::rmp::setup::server_options(
            rata,
            &config,
            svc,
            &format!("rata-cron {}", env!("CARGO_PKG_VERSION")),
        )
        .map_err(Error::Rmp)?;
        let mut opts = opts;
        crate::rmp::setup::follow_node(rata, &mut opts);
        let addrs = opts.listen.clone();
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
            doc,
            refreshed: Instant::now(),
        };
        s.publish(rata, cfg);
        Ok(Some(s))
    }

    /// Rebuild the document, at most once a second.
    pub(super) fn tick(&mut self, rata: &Rata, cfg: &CronConfig) {
        if self.refreshed.elapsed() >= REFRESH {
            self.publish(rata, cfg);
        }
    }

    fn publish(&mut self, rata: &Rata, cfg: &CronConfig) {
        let now = jiff::ZonedDateTime::now();
        let all: Vec<&super::Job> = cfg.jobs.iter().collect();
        let rows = view::rows(rata, &all, &now);
        let bytes = serde_json::to_vec(&view::to_json(&rows, now.timestamp()))
            .expect("JSON is serializable");
        if let Ok(mut d) = self.doc.lock() {
            *d = Arc::from(bytes);
        }
        self.refreshed = Instant::now();
    }
}
