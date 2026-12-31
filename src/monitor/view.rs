//! What `rata mon` shows, built from the monitor's files: the newest
//! sample, the check items with when each reached its level, and the jobs.
//! `rata mon` renders it; `to_json` is both `rata mon --json` and the
//! document the monitor serves on its RMP `status` topic.

use std::time::Duration;

use serde_json::{Value, json};

use crate::config::{Config, Service};
use crate::datetime::RataTime;
use crate::env::Rata;
use crate::monitor::check::{Level, Metric};
use crate::monitor::format::duration;
use crate::monitor::jobs::{self, JobState};
use crate::monitor::sample::{AlertRow, CheckRow, ServiceRow};
use crate::monitor::{self, MonitorConfig, Sample, store};
use crate::service::{self, State};

/// Whether the service that runs rata-monitor is running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MonitorState {
    Running(String),
    Stopped(String),
    NotConfigured,
}

impl MonitorState {
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            MonitorState::Running(_) => "running",
            MonitorState::Stopped(_) => "stopped",
            MonitorState::NotConfigured => "not configured",
        }
    }
}

/// One check item as `rata mon` shows it.
pub(crate) struct Item {
    pub(crate) row: CheckRow,
    /// When it reached its level, from the alert files.
    pub(crate) since: Option<RataTime>,
    /// It is about something shown (always, without names).
    pub(crate) shown: bool,
}

/// Everything one screen of `rata mon` shows.
pub(crate) struct View {
    pub(crate) sample: Option<Sample>,
    pub(crate) interval: Duration,
    pub(crate) age: Option<Duration>,
    pub(crate) fresh: bool,
    pub(crate) monitor: MonitorState,
    /// Host sections are shown (no names given, and host stats recorded).
    pub(crate) host: bool,
    pub(crate) services: Vec<(Service, Option<ServiceRow>)>,
    /// Names were given.
    #[cfg_attr(not(feature = "cli"), allow(dead_code))]
    pub(crate) filtered: bool,
    /// Services configured in all.
    #[cfg_attr(not(feature = "cli"), allow(dead_code))]
    pub(crate) total_services: usize,
    /// The check items of the newest sample.
    pub(crate) items: Vec<Item>,
    /// The jobs' state files (without names).
    pub(crate) jobs: Vec<JobState>,
}

impl View {
    /// The system status: the worst level of every item, or `error` when
    /// the data cannot be verified.
    pub(crate) fn level(&self) -> Level {
        if !self.fresh {
            return Level::Error;
        }
        self.items
            .iter()
            .map(|i| i.row.level)
            .max()
            .unwrap_or(Level::Ok)
    }

    /// The worst level of what is shown.
    pub(crate) fn shown_level(&self) -> Level {
        if !self.fresh {
            return Level::Error;
        }
        self.items
            .iter()
            .filter(|i| i.shown)
            .map(|i| i.row.level)
            .max()
            .unwrap_or(Level::Ok)
    }

    /// Bring the parts that depend on the time up to date: the sample's
    /// age and whether it is fresh.
    pub(crate) fn refresh(&mut self, now: jiff::Timestamp) {
        self.age = self.sample.as_ref().map(|s| {
            let d = now.duration_since(s.time.timestamp);
            Duration::from_secs(d.as_secs().max(0) as u64)
        });
        self.fresh = self.age.is_some_and(|a| a <= self.interval * 2)
            && !matches!(self.monitor, MonitorState::Stopped(_));
    }

    /// The one-line summary: why the data can't be verified, or the items
    /// that are not ok, worst first, or how many checks there are.
    pub(crate) fn summary(&self) -> String {
        if let Some(w) = self.warning() {
            return w;
        }
        let problems: Vec<(Level, &str)> = self
            .items
            .iter()
            .map(|i| (i.row.level, i.row.message.as_str()))
            .collect();
        let n = self.items.len();
        let ok = format!("{n} check{} ok", if n == 1 { "" } else { "s" });
        crate::monitor::format::summary(&problems, &ok)
    }

    /// Why the data is missing or out of date, if it is.
    pub(crate) fn warning(&self) -> Option<String> {
        if self.fresh {
            return None;
        }
        let why = match &self.monitor {
            MonitorState::Running(name) => {
                format!("{name} is running but has not recorded a sample since; see its log")
            }
            MonitorState::Stopped(name) => {
                format!("{name} is not running (start it with: rata start {name})")
            }
            MonitorState::NotConfigured => {
                "no service in service.toml runs rata-monitor (see 'rata help mon')".to_string()
            }
        };
        Some(match self.age {
            None => match &self.monitor {
                MonitorState::Running(name) => format!(
                    "no samples recorded yet; {name} takes its first one within {}s of starting",
                    (monitor::FIRST_SAMPLE_DELAY + self.interval).as_secs()
                ),
                _ => format!("no samples recorded yet; {why}"),
            },
            Some(age) => format!("latest sample is {} ago; {why}", duration(age.as_secs())),
        })
    }
}

/// The `rata mon --json` document, which the monitor also serves on its
/// RMP `status` topic: the system's level and summary, the check items,
/// the newest sample, and the jobs. `names` limits it to those services
/// (matched as [`Config::select`] does), as `rata mon NAME...` does;
/// empty, it covers everything. Reads `monitor.toml` and the monitor's
/// files in `work/monitor`.
pub fn status_json(rata: &Rata, config: &Config, names: &[String]) -> crate::Result<Value> {
    let services = config.select(names)?;
    let mcfg = MonitorConfig::load(rata)?;
    let view = build(rata, config, &services, &mcfg, names.is_empty());
    Ok(to_json(&view))
}

pub(crate) fn build(
    rata: &Rata,
    config: &Config,
    services: &[&Service],
    mcfg: &MonitorConfig,
    all: bool,
) -> View {
    let sample = monitor::latest(rata);
    let age = sample.as_ref().map(|s| {
        let d = jiff::Timestamp::now().duration_since(s.time.timestamp);
        Duration::from_secs(d.as_secs().max(0) as u64)
    });
    let monitor = monitor_state(rata, config);
    // Recent data from a monitor that has stopped will not be updated.
    let fresh =
        age.is_some_and(|a| a <= mcfg.interval * 2) && !matches!(monitor, MonitorState::Stopped(_));
    let rows = |name: &str| {
        sample
            .as_ref()
            .and_then(|s| s.services.iter().find(|r| r.service == name).cloned())
    };
    let shown: Vec<(Service, Option<ServiceRow>)> = services
        .iter()
        .map(|s| ((*s).clone(), rows(&s.name)))
        .collect();
    let items = items(rata, config, &shown, sample.as_ref(), !all);
    View {
        host: all && sample.as_ref().is_some_and(|s| s.system.is_some()),
        services: shown,
        monitor,
        sample,
        interval: mcfg.interval,
        age,
        fresh,
        filtered: !all,
        total_services: config.services.len(),
        items,
        jobs: if all {
            jobs::read_all(rata)
        } else {
            Vec::new()
        },
    }
}

/// The check items of the newest sample, each with when it reached its
/// level. With names (`filtered`), only items about the shown services count
/// as shown, and a shown service that is stopped is an error even if no
/// check covers it (such as one that sets explicit_start).
fn items(
    rata: &Rata,
    config: &Config,
    shown: &[(Service, Option<ServiceRow>)],
    sample: Option<&Sample>,
    filtered: bool,
) -> Vec<Item> {
    let Some(sample) = sample else {
        return Vec::new();
    };
    let dir = rata.monitor_dir();
    let same = |t: RataTime| t.timestamp == sample.time.timestamp;
    let mut rows: Vec<CheckRow> = store::latest_rows::<CheckRow>(&dir)
        .into_iter()
        .filter(|r| same(r.time))
        .collect();
    if store::files(&dir, "check").is_empty() {
        // A monitor from before 0.5 records no checks: judge the services.
        rows = config
            .services
            .iter()
            .filter(|s| !s.explicit_start && !monitor::is_monitor(rata, s))
            .filter_map(|s| {
                let r = sample.services.iter().find(|r| r.service == s.name)?;
                Some(running_row(sample.time, &s.name, r.state))
            })
            .collect();
    }
    let service_metric =
        |m: &str| Metric::parse(m).is_some_and(|m| m.scope() == monitor::check::Scope::Service);
    if filtered {
        for (svc, r) in shown {
            let covered = rows
                .iter()
                .any(|c| c.metric == Metric::ServiceRunning.name() && c.item == svc.name);
            if !covered && let Some(r) = r {
                rows.push(running_row(sample.time, &svc.name, r.state));
            }
        }
    }
    let today = sample.time.datetime().date();
    let dates = [today.yesterday().unwrap_or(today), today];
    let alerts: Vec<AlertRow> = store::rows_on(&dir, &dates);
    rows.into_iter()
        .map(|row| {
            let since = alerts
                .iter()
                .rev()
                .find(|a| a.check == row.check && a.item == row.item && a.to == row.level)
                .map(|a| a.time);
            let shown = !filtered
                || (service_metric(&row.metric) && shown.iter().any(|(s, _)| s.name == row.item));
            Item { row, since, shown }
        })
        .collect()
}

pub(crate) fn running_row(time: RataTime, name: &str, state: State) -> CheckRow {
    let running = state.ok();
    CheckRow {
        time,
        check: Metric::ServiceRunning.name().into(),
        metric: Metric::ServiceRunning.name().into(),
        item: name.into(),
        level: if running { Level::Ok } else { Level::Error },
        value: Some(if running { 1.0 } else { 0.0 }),
        threshold: Some(1.0),
        message: match state {
            State::Running => format!("{name} running"),
            State::Held => format!("{name} held"),
            _ => format!("{name} not running"),
        },
    }
}

/// Find the service that runs rata-monitor and whether it is running.
pub(crate) fn monitor_state(rata: &Rata, config: &Config) -> MonitorState {
    let is_monitor = |svc: &&Service| monitor::is_monitor(rata, svc);
    let Some(svc) = config.services.iter().find(is_monitor) else {
        return MonitorState::NotConfigured;
    };
    match service::status(rata, &[svc]).first().map(|r| r.state) {
        Some(State::Running) => MonitorState::Running(svc.name.clone()),
        _ => MonitorState::Stopped(svc.name.clone()),
    }
}

// ---------------------------------------------------------------- JSON

/// The `rata mon --json` document (also the monitor's RMP `status`).
pub(crate) fn to_json(v: &View) -> Value {
    let sample = v.sample.as_ref();
    let host = if v.host {
        sample.and_then(|s| s.system.as_ref()).map(|sys| {
            json!({
                "name": sysinfo::System::host_name(),
                "os": sysinfo::System::long_os_version(),
                "uptime_secs": sys.uptime_s,
                "cpu_pct": sys.cpu_pct,
                "load": sys.load,
                "cores": sys.cores,
                "mem_total": sys.mem_total,
                "mem_used": sys.mem_used,
                "mem_avail": sys.mem_avail,
                "swap_total": sys.swap_total,
                "swap_used": sys.swap_used,
            })
        })
    } else {
        None
    };
    let disks: Vec<Value> = if v.host {
        sample
            .map(|s| &s.disks[..])
            .unwrap_or_default()
            .iter()
            .map(|d| {
                json!({
                    "mount": d.mount, "fs": d.fs, "total": d.total, "used": d.used,
                    "avail": d.avail, "read": d.read, "written": d.written,
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let net: Vec<Value> = if v.host {
        sample
            .map(|s| &s.net[..])
            .unwrap_or_default()
            .iter()
            .map(|n| {
                json!({
                    "iface": n.iface, "rx_bytes": n.rx_bytes, "tx_bytes": n.tx_bytes,
                    "rx_packets": n.rx_packets, "tx_packets": n.tx_packets,
                    "rx_errors": n.rx_errors, "tx_errors": n.tx_errors,
                    "rx_dropped": n.rx_dropped, "tx_dropped": n.tx_dropped,
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let services: Vec<Value> = v
        .services
        .iter()
        .map(|(svc, r)| match r {
            Some(r) => json!({
                "name": svc.name, "state": r.state, "pid": r.pid, "procs": r.procs,
                "cpu_pct": r.cpu_pct, "rss": r.rss, "disk_read": r.disk_read,
                "disk_written": r.disk_written, "uptime_secs": r.uptime_s,
            }),
            None => json!({
                "name": svc.name, "state": null, "pid": null, "procs": null,
                "cpu_pct": null, "rss": null, "disk_read": null,
                "disk_written": null, "uptime_secs": null,
            }),
        })
        .collect();
    let checks: Vec<Value> = v
        .items
        .iter()
        .map(|i| {
            json!({
                "check": i.row.check, "metric": i.row.metric, "item": i.row.item,
                "level": i.row.level, "value": i.row.value, "threshold": i.row.threshold,
                "message": i.row.message, "since": i.since, "shown": i.shown,
            })
        })
        .collect();
    let status = json!({
        "level": v.level(),
        "shown_level": v.shown_level(),
        "reason": v.warning(),
        "checks": checks,
    });
    json!({
        "version": 1,
        "level": v.level(),
        "summary": v.summary(),
        "status": status,
        "time": sample.map(|s| s.time),
        "age_secs": v.age.map(|a| a.as_secs()),
        "interval_secs": v.interval.as_secs(),
        "fresh": v.fresh,
        "monitor": v.monitor.as_str(),
        "host": host,
        "disks": disks,
        "net": net,
        "services": services,
        "jobs": v.jobs.iter().map(|st| json!({
            "name": st.job,
            "running": st.running().is_some(),
            "state": st,
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(items: &[(Level, &str)], fresh: bool) -> View {
        let time = RataTime::now();
        View {
            sample: None,
            interval: Duration::from_secs(30),
            age: None,
            fresh,
            monitor: MonitorState::Running("RATA_MONITOR".into()),
            host: false,
            services: Vec::new(),
            filtered: false,
            total_services: 0,
            items: items
                .iter()
                .map(|(level, message)| Item {
                    row: CheckRow {
                        time,
                        check: "service.running".into(),
                        metric: "service.running".into(),
                        item: "X".into(),
                        level: *level,
                        value: None,
                        threshold: None,
                        message: message.to_string(),
                    },
                    since: None,
                    shown: true,
                })
                .collect(),
            jobs: Vec::new(),
        }
    }

    #[test]
    fn summary_and_level() {
        let v = view(&[(Level::Ok, "WEB running")], true);
        assert_eq!((v.level(), v.summary().as_str()), (Level::Ok, "1 check ok"));
        let v = view(&[], true);
        assert_eq!(v.summary(), "0 checks ok");
        let v = view(
            &[
                (Level::Warn, "/data disk 85% full (over 80%)"),
                (Level::Ok, "WEB running"),
                (Level::Error, "API not running"),
            ],
            true,
        );
        assert_eq!(v.level(), Level::Error);
        assert_eq!(
            v.summary(),
            "API not running, /data disk 85% full (over 80%)"
        );
        let doc = to_json(&v);
        assert_eq!(doc["level"], "error");
        assert_eq!(doc["summary"], v.summary());
        // Data that can't be verified: the reason, at error.
        let v = view(&[(Level::Ok, "WEB running")], false);
        assert_eq!(v.level(), Level::Error);
        assert_eq!(Some(v.summary()), v.warning());
        assert!(v.summary().contains("no samples recorded yet"));
    }
}
