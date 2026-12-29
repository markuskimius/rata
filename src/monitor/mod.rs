//! The rata monitor: host and per-service stats recorded as CSV.
//!
//! `rata-monitor` (run as the `RATA_MONITOR` service) takes a sample every
//! `interval` seconds (default 30), on the clock, and appends it to daily
//! CSV files in `$RATA/work/monitor`:
//!
//! | File | One row per |
//! |---|---|
//! | `system_YYYYMMDD.csv` | sample: CPU, load, memory, swap, uptime |
//! | `disk_YYYYMMDD.csv` | mounted filesystem: space, bytes read and written |
//! | `net_YYYYMMDD.csv` | network interface: bytes, packets, errors, drops |
//! | `service_YYYYMMDD.csv` | configured service: state, CPU, memory, I/O, uptime |
//! | `check_YYYYMMDD.csv` | check item: its level ([`check`]) |
//! | `alert_YYYYMMDD.csv` | level change |
//!
//! Each sample is evaluated against the checks in `monitor.toml`; level
//! changes run the notifiers ([`notify`]), and the heartbeat, if set, runs
//! on its own timer.
//!
//! See [`sample`] for the columns. Times use the
//! [rata datetime format](crate::datetime). `rata mon` shows the newest
//! sample ([`store::latest`]).
//!
//! The monitor never deletes files. Only today's files are written
//! ([`store::live_files`]); older files never change.

pub mod check;
pub mod collect;
pub mod config;
pub mod csv;
pub mod format;
pub mod jobs;
pub mod netdrops;
pub mod notify;
#[cfg(feature = "rmp")]
mod poll;
pub mod sample;
#[cfg(feature = "rmp")]
mod serve;
pub mod signal;
pub mod store;
// Without the CLI or RMP, only `status_json` is used.
#[cfg_attr(not(any(feature = "cli", feature = "rmp")), allow(dead_code))]
pub(crate) mod view;

use std::io::Write;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use config::MonitorConfig;
pub use sample::Sample;
pub use view::status_json;

use crate::config::Config;
use crate::env::Rata;
use crate::error::{Error, Result};

/// The least time between startup and the first sample.
pub const FIRST_SAMPLE_DELAY: Duration = Duration::from_secs(5);

/// The name of the monitor's program, as written in `service.toml`.
pub const PROGRAM: &str = "rata-monitor";

/// The monitor files in `$RATA/work/monitor` that may still change.
pub fn live_files(rata: &Rata) -> Vec<std::path::PathBuf> {
    store::live_files(&rata.monitor_dir())
}

/// Whether `svc` runs rata-monitor: its start program's file name is
/// `rata-monitor` (ignoring case and `.exe` on Windows).
pub fn is_monitor(rata: &Rata, svc: &crate::config::Service) -> bool {
    runs_program(rata, svc, PROGRAM)
}

/// Whether `svc`'s start program's file name is `program` (ignoring case
/// and `.exe` on Windows).
pub fn runs_program(rata: &Rata, svc: &crate::config::Service, program: &str) -> bool {
    let cmd = svc.start_command(rata);
    std::path::Path::new(cmd.program())
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| {
            if cfg!(windows) {
                s.eq_ignore_ascii_case(program)
            } else {
                s == program
            }
        })
}

/// The newest sample recorded in `$RATA/work/monitor`, if any.
pub fn latest(rata: &Rata) -> Option<Sample> {
    store::latest(&rata.monitor_dir())
}

/// The next time after `now` that is a whole multiple of `interval` since
/// the Unix epoch.
pub fn next_boundary(now: SystemTime, interval: Duration) -> SystemTime {
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let step = interval.as_nanos().max(1);
    let next = (since.as_nanos() / step + 1) * step;
    UNIX_EPOCH + Duration::from_nanos(next as u64)
}

/// Run the monitor until a stop is requested. Messages go to stderr, which
/// is the service's log file when rata starts it.
pub fn run(rata: &Rata) -> Result<()> {
    let cfg = MonitorConfig::load(rata)?;
    let dir = rata.monitor_dir();
    let mut writer = store::Writer::new(&dir)
        .map_err(|e| Error::io(format!("cannot create {}", dir.display()), e))?;
    signal::install();

    log(&format!(
        "rata-monitor {} started: every {}s, host stats {}, {} check{}, {} notifier{}, heartbeat {}, writing to {}",
        env!("CARGO_PKG_VERSION"),
        cfg.interval.as_secs(),
        if cfg.system { "on" } else { "off" },
        cfg.checks.len(),
        if cfg.checks.len() == 1 { "" } else { "s" },
        cfg.notifiers.len(),
        if cfg.notifiers.len() == 1 { "" } else { "s" },
        cfg.heartbeat
            .as_ref()
            .map_or("off".to_string(), |h| format!(
                "every {}",
                format::short_duration(h.every)
            )),
        rata.display_path(&dir)
    ));

    let mut evaluator = check::Evaluator::new(
        &cfg.checks,
        jiff::Timestamp::now(),
        cfg.startup_grace,
        cfg.interval,
    );
    let graces = evaluator.checks().iter().map(|c| c.notify_grace).collect();
    let mut dispatcher = notify::Dispatcher::new(
        &cfg.notifiers,
        graces,
        cfg.host_name(),
        rata.root_str().to_string(),
        log,
    );
    let status = notify::SharedStatus::default();
    if let Some(hb) = &cfg.heartbeat {
        notify::heartbeat(hb.clone(), status.clone(), signal::stop_requested, log);
    }

    let mut services = Services::new();
    services.reload(rata);
    // The node's part: a cluster node's state machine and cluster port, or
    // a standalone install's saved state.
    #[cfg(feature = "cluster")]
    let node = match services.config.as_ref() {
        Some(c) => Some(crate::cluster::runtime::Node::start(rata, c, cfg.interval)?),
        None => None,
    };
    #[cfg(feature = "cluster")]
    let node_ref = node.as_ref();
    #[cfg(not(feature = "cluster"))]
    let node_ref: Option<&()> = None;
    #[cfg(feature = "rmp")]
    let rmp = std::cell::RefCell::new(serve::Status::start(
        rata,
        &cfg,
        services.config.as_ref(),
        node_ref,
    )?);
    #[cfg(not(feature = "rmp"))]
    let _ = node_ref;
    let mut collector = collect::Collector::new();
    #[cfg(feature = "rmp")]
    let mut poller = poll::Poller::default();
    // The first sample comes at the first boundary at least FIRST_SAMPLE_DELAY
    // after startup, so its CPU figures are measured over a few seconds.
    // Its interval amounts are left empty (see Collector::sample).
    let mut next = next_boundary(
        SystemTime::now() + FIRST_SAMPLE_DELAY - Duration::from_nanos(1),
        cfg.interval,
    );
    let mut last_error: Option<String> = None;

    #[cfg(feature = "rmp")]
    let mut tick = || {
        if let Some(r) = rmp.borrow_mut().as_mut() {
            r.tick();
        }
    };
    #[cfg(not(feature = "rmp"))]
    let mut tick = || {};
    while wait_until(next, &mut tick) {
        services.reload(rata);
        #[cfg(feature = "rmp")]
        let asked = services
            .config
            .as_ref()
            .map(|c| poller.start(rata, c, cfg.interval / 3));
        let sample = collector.sample(rata, &cfg, &services.list);
        #[cfg(feature = "rmp")]
        let statuses = asked.map(poll::Poll::finish).unwrap_or_default();
        #[cfg(not(feature = "rmp"))]
        let statuses = Vec::new();
        let monitor = services
            .list
            .iter()
            .find(|s| is_monitor(rata, s))
            .map(|s| s.name.clone());
        let jobs = jobs::items(rata, sample.time.timestamp);
        #[cfg(feature = "cluster")]
        let nodes = node
            .as_ref()
            .map(|n| n.facts(node_transition(rata)))
            .unwrap_or_default();
        #[cfg(not(feature = "cluster"))]
        let nodes = Vec::new();
        let eval = evaluator.evaluate_with(
            &sample,
            &services.list,
            monitor.as_deref(),
            &jobs,
            &statuses,
            &nodes,
        );
        // A `failover = true` check reaching error fails the node.
        #[cfg(feature = "cluster")]
        if let Some(n) = &node {
            for c in &eval.changes {
                if c.status.level == check::Level::Error
                    && c.from != Some(check::Level::Error)
                    && evaluator.checks()[c.status.check].failover
                {
                    log(&format!("failing the node: {}", c.status.message));
                    n.fail(c.status.message.clone());
                }
            }
        }
        let date = sample.time.datetime().date();
        let checks: Vec<sample::CheckRow> = eval
            .statuses
            .iter()
            .map(|s| sample::CheckRow::new(sample.time, s))
            .collect();
        let alerts: Vec<sample::AlertRow> = eval
            .changes
            .iter()
            .map(|c| sample::AlertRow::new(sample.time, c))
            .collect();
        let written = writer
            .write(&sample)
            .and(writer.append(date, &checks))
            .and(writer.append(date, &alerts));
        // If the sample cannot be saved, `rata mon` will see out-of-date
        // data, which is an error; report the same to the notifiers.
        let level = if written.is_ok() {
            eval.worst()
        } else {
            check::Level::Error
        };
        status.set(level);
        dispatcher.notify(&eval, level, sample.time);
        match written {
            Ok(()) => {
                if last_error.take().is_some() {
                    log("writing samples again");
                }
            }
            Err(e) => {
                let msg = format!("cannot write a sample to {}: {e}", rata.display_path(&dir));
                if last_error.as_deref() != Some(msg.as_str()) {
                    log(&msg);
                    last_error = Some(msg);
                }
            }
        }
        #[cfg(feature = "rmp")]
        if let (Some(r), Some(c)) = (rmp.borrow_mut().as_mut(), services.config.as_ref()) {
            r.update(rata, c, &cfg);
        }
        next += cfg.interval;
        let now = SystemTime::now();
        if next <= now {
            // The clock jumped or the machine slept: resume on the clock.
            next = next_boundary(now, cfg.interval);
        }
    }
    log("rata-monitor stopping");
    #[cfg(feature = "cluster")]
    if let Some(n) = node {
        n.stop();
    }
    signal::mark_done();
    Ok(())
}

/// The cluster's `transition_timeout`, for how long a start may take
/// before `node.state` warns.
#[cfg(feature = "cluster")]
fn node_transition(rata: &Rata) -> Duration {
    crate::cluster::ClusterConfig::load(rata)
        .ok()
        .flatten()
        .map_or(Duration::from_secs(30), |c| c.transition_timeout)
}

/// Sleep until `t`, calling `tick` every 200 ms or so. Returns false if a
/// stop was requested first.
fn wait_until(t: SystemTime, tick: &mut dyn FnMut()) -> bool {
    loop {
        if signal::stop_requested() {
            return false;
        }
        tick();
        match t.duration_since(SystemTime::now()) {
            Ok(left) if !left.is_zero() => thread::sleep(left.min(Duration::from_millis(200))),
            _ => return !signal::stop_requested(),
        }
    }
}

fn log(msg: &str) {
    let time = crate::datetime::RataTime::now();
    let _ = writeln!(std::io::stderr().lock(), "{time} {msg}");
}

/// The services to record, re-read from `service.toml` before each sample.
/// If the file becomes invalid, the last valid list is kept.
struct Services {
    list: Vec<crate::config::Service>,
    config: Option<Config>,
    error: Option<String>,
}

impl Services {
    fn new() -> Self {
        Services {
            list: Vec::new(),
            config: None,
            error: None,
        }
    }

    fn reload(&mut self, rata: &Rata) {
        match Config::load(rata) {
            Ok(c) => {
                if self.error.take().is_some() {
                    log("service config is valid again");
                }
                self.list = c.services.clone();
                self.config = Some(c);
            }
            Err(e) => {
                let msg = e.to_string();
                if self.error.as_deref() != Some(msg.as_str()) {
                    log(&format!(
                        "cannot read the service config ({msg}); recording the last valid list"
                    ));
                    self.error = Some(msg);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boundaries() {
        let t = |s: u64, ms: u64| UNIX_EPOCH + Duration::from_secs(s) + Duration::from_millis(ms);
        let i = Duration::from_secs(30);
        assert_eq!(next_boundary(t(1000, 0), i), t(1020, 0));
        assert_eq!(next_boundary(t(1019, 999), i), t(1020, 0));
        assert_eq!(next_boundary(t(1020, 0), i), t(1050, 0));
    }
}
