//! Health checks: thresholds on what the monitor records.
//!
//! Each `[[check]]` in `monitor.toml` names a [`Metric`], the items it
//! applies to (mount points, interfaces, or services), and `warn` / `error`
//! thresholds. Every sample, [`Evaluator::evaluate`] gives each item a
//! [`Level`] and reports which levels changed. The monitor writes the
//! levels to `check_YYYYMMDD.csv` and the changes to `alert_YYYYMMDD.csv`;
//! `rata mon` reads them.
//!
//! The evaluator starts clean every time the monitor starts: every item's
//! level is unknown until its first sample. An item whose level is unknown
//! is not reported.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use toml::Spanned;

use super::config::{glob_match, parse_duration};
use super::format;
use super::jobs::{Fact, JobItem};
use super::sample::Sample;
use crate::config::Service;
use crate::error::{Error, Result};
use crate::service::State;

/// How healthy an item is, from best to worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Within its thresholds.
    Ok,
    /// Past its `warn` threshold.
    Warn,
    /// Past its `error` threshold, or the monitor cannot verify it.
    Error,
}

impl Level {
    /// All levels, best first.
    pub const ALL: [Level; 3] = [Level::Ok, Level::Warn, Level::Error];

    /// `ok`, `warn`, or `error`.
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Ok => "ok",
            Level::Warn => "warn",
            Level::Error => "error",
        }
    }

    /// `OK`, `WARN`, or `ERROR`.
    pub fn upper(self) -> &'static str {
        match self {
            Level::Ok => "OK",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }

    /// Parse `ok`, `warn`, or `error`.
    pub fn parse(s: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|l| l.as_str() == s)
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// `unknown` for `None`, else the level's name.
pub fn level_name(l: Option<Level>) -> &'static str {
    l.map_or("unknown", Level::as_str)
}

/// What a metric's items are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// The host: one item, with an empty name.
    Host,
    /// Mount points.
    Disk,
    /// Network interfaces.
    Net,
    /// Configured services.
    Service,
    /// Jobs that have run (have a state file).
    Job,
    /// The nodes of the cluster (or the cluster itself, for
    /// `cluster.primary`).
    Node,
}

/// What a metric's values measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// 0 to 100 (or more, for a service using several cores).
    Percent,
    /// Bytes.
    Bytes,
    /// Bytes per second.
    BytesPerSec,
    /// Packets or errors per second.
    PerSec,
    /// A plain ratio, such as load per core.
    Ratio,
    /// A count.
    Count,
    /// Running or not: 1 or 0.
    Bool,
    /// A job's problem is there or not: 1 or 0 (or, for `job.failed`, the
    /// exit code).
    Flag,
    /// Seconds.
    Seconds,
}

macro_rules! metrics {
    ($($variant:ident = $name:literal, $scope:ident, $unit:ident, $higher:literal;)*) => {
        /// Something a check can test.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Metric {
            $(
                #[doc = concat!("`", $name, "`")]
                $variant,
            )*
        }

        impl Metric {
            /// Every metric, in the order the docs list them.
            pub const ALL: &'static [Metric] = &[$(Metric::$variant),*];

            /// The name used in `monitor.toml`.
            pub fn name(self) -> &'static str {
                match self { $(Metric::$variant => $name),* }
            }

            /// What its items are.
            pub fn scope(self) -> Scope {
                match self { $(Metric::$variant => Scope::$scope),* }
            }

            /// What its values measure.
            pub fn unit(self) -> Unit {
                match self { $(Metric::$variant => Unit::$unit),* }
            }

            /// Whether a higher value is worse (the direction of a bare
            /// threshold).
            pub fn higher_is_worse(self) -> bool {
                match self { $(Metric::$variant => $higher),* }
            }
        }
    };
}

metrics! {
    CpuPct = "cpu.pct", Host, Percent, true;
    LoadPerCore = "load.per_core", Host, Ratio, true;
    MemAvailPct = "mem.avail_pct", Host, Percent, false;
    MemAvail = "mem.avail", Host, Bytes, false;
    SwapUsedPct = "swap.used_pct", Host, Percent, true;
    DiskUsedPct = "disk.used_pct", Disk, Percent, true;
    DiskAvail = "disk.avail", Disk, Bytes, false;
    NetRxRate = "net.rx_rate", Net, BytesPerSec, true;
    NetTxRate = "net.tx_rate", Net, BytesPerSec, true;
    NetDropRate = "net.drop_rate", Net, PerSec, true;
    NetErrorRate = "net.error_rate", Net, PerSec, true;
    ServiceRunning = "service.running", Service, Bool, false;
    ServiceRestarts = "service.restarts", Service, Count, true;
    ServiceCpuPct = "service.cpu_pct", Service, Percent, true;
    ServiceRss = "service.rss", Service, Bytes, true;
    ServiceStatus = "service.status", Service, Flag, true;
    JobFailed = "job.failed", Job, Flag, true;
    JobRuntime = "job.runtime", Job, Seconds, true;
    JobSkipped = "job.skipped", Job, Flag, true;
    ClusterPeer = "cluster.peer", Node, Flag, true;
    ClusterPrimary = "cluster.primary", Node, Flag, true;
    NodeStatus = "node.state", Node, Flag, true;
}

impl Metric {
    /// Look a metric up by its `monitor.toml` name.
    pub fn parse(s: &str) -> Option<Metric> {
        Metric::ALL.iter().copied().find(|m| m.name() == s)
    }

    /// Whether this platform records what the metric needs.
    pub fn available(self) -> bool {
        !(self == Metric::LoadPerCore && cfg!(windows))
    }

    /// Format a value of this metric: `96.2%`, `3.1 GiB`, `12 MiB/s`.
    pub fn format_value(self, v: f64) -> String {
        match self.unit() {
            Unit::Percent => format!("{}%", format::number(v, 1)),
            Unit::Bytes => format::bytes(v.max(0.0) as u64),
            Unit::BytesPerSec => format!("{}/s", format::bytes(v.max(0.0) as u64)),
            Unit::PerSec => format!("{}/s", format::number(v, 1)),
            Unit::Ratio => format::number(v, 2),
            Unit::Count => format::number(v, 0),
            Unit::Bool => (if v >= 1.0 { "true" } else { "false" }).into(),
            Unit::Flag => format::number(v, 0),
            Unit::Seconds => format::duration(v.max(0.0) as u64),
        }
    }
}

/// When a value counts as past a threshold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Threshold {
    /// True: past when the value is above `value`. False: below.
    pub above: bool,
    /// The threshold, in the metric's base unit.
    pub value: f64,
}

impl Threshold {
    /// Whether `v` is past the threshold.
    pub fn past(&self, v: f64) -> bool {
        if self.above {
            v > self.value
        } else {
            v < self.value
        }
    }

    /// Whether `v` has not yet come back past `clear` (so a raised level
    /// holds).
    fn holds(&self, clear: f64, v: f64) -> bool {
        if self.above { v >= clear } else { v <= clear }
    }

    /// Whether `a` is at least as bad as `b`, in this threshold's direction.
    fn at_least_as_bad(&self, a: f64, b: f64) -> bool {
        if self.above { a >= b } else { a <= b }
    }
}

/// One `[[check]]`, validated.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    /// The optional label for messages.
    pub name: Option<String>,
    /// What it tests.
    pub metric: Metric,
    /// Glob patterns of items to include; empty means every item.
    pub matches: Vec<String>,
    /// Glob patterns of items to leave out.
    pub exclude: Vec<String>,
    /// The `warn` threshold.
    pub warn: Option<Threshold>,
    /// The `error` threshold.
    pub error: Option<Threshold>,
    /// Where `warn` clears (defaults to the `warn` threshold).
    pub warn_clear: Option<f64>,
    /// Where `error` clears (defaults to the `error` threshold).
    pub error_clear: Option<f64>,
    /// How long a value must stay past a threshold before the level rises.
    pub hold: Duration,
    /// Overrides each notifier's `notify_grace` for this check's items.
    pub notify_grace: Option<Duration>,
    /// For `service.restarts`: how far back restarts are counted.
    pub window: Duration,
    /// A built-in check (`service.running`, and the three job checks), not
    /// one from `monitor.toml`.
    pub builtin: bool,
    /// In a cluster: an item of this check reaching `error` makes the node
    /// fail (the primary fails over to the secondary).
    pub failover: bool,
}

/// The threshold of `warn = true` and `error = true` on a job check.
const FLAG_THRESHOLD: Threshold = Threshold {
    above: true,
    value: 0.5,
};

/// The default `window` of `service.restarts`.
pub const DEFAULT_WINDOW: Duration = Duration::from_secs(3600);

impl Check {
    /// The built-in check: `error` when a service is not running.
    pub fn builtin_running() -> Check {
        Check {
            name: None,
            metric: Metric::ServiceRunning,
            matches: Vec::new(),
            exclude: Vec::new(),
            warn: None,
            error: Some(Threshold {
                above: false,
                value: 1.0,
            }),
            warn_clear: None,
            error_clear: None,
            hold: Duration::ZERO,
            notify_grace: None,
            window: DEFAULT_WINDOW,
            builtin: true,
            failover: false,
        }
    }

    /// The built-in job checks: `job.failed`, `job.runtime`, and
    /// `job.skipped`, at `error`.
    pub fn builtin_jobs() -> Vec<Check> {
        [Metric::JobFailed, Metric::JobRuntime, Metric::JobSkipped]
            .into_iter()
            .map(Check::builtin_flag)
            .collect()
    }

    /// The built-in `service.status` check: a service that serves RMP
    /// reports its own level.
    pub fn builtin_status() -> Check {
        Check::builtin_flag(Metric::ServiceStatus)
    }

    /// The built-in cluster checks: `cluster.peer`, `cluster.primary`, and
    /// `node.state`. They have items only in a cluster.
    pub fn builtin_cluster() -> Vec<Check> {
        [
            Metric::ClusterPeer,
            Metric::ClusterPrimary,
            Metric::NodeStatus,
        ]
        .into_iter()
        .map(Check::builtin_flag)
        .collect()
    }

    fn builtin_flag(metric: Metric) -> Check {
        Check {
            name: None,
            metric,
            matches: Vec::new(),
            exclude: Vec::new(),
            warn: None,
            error: (metric != Metric::JobRuntime).then_some(FLAG_THRESHOLD),
            warn_clear: None,
            error_clear: None,
            hold: Duration::ZERO,
            notify_grace: None,
            window: DEFAULT_WINDOW,
            builtin: true,
            failover: false,
        }
    }

    /// A job's or service's level from what it reports: for the flag
    /// metrics (`job.failed`, `job.skipped`, `service.status`), a check
    /// that sets `warn = true` reports `warn` instead of `error`.
    pub fn job_level(&self, level: Level) -> Level {
        if level == Level::Error && self.error.is_none() && self.warn.is_some() {
            Level::Warn
        } else {
            level
        }
    }

    /// The check's `name`, or its metric's name.
    pub fn label(&self) -> &str {
        self.name.as_deref().unwrap_or(self.metric.name())
    }

    /// Whether `item` is one of this check's items.
    pub fn applies_to(&self, item: &str) -> bool {
        (self.matches.is_empty() || self.matches.iter().any(|p| glob_match(p, item)))
            && !self.exclude.iter().any(|p| glob_match(p, item))
    }

    /// The items named exactly (patterns without `*` or `?`): they are an
    /// error when missing.
    pub fn exact_items(&self) -> impl Iterator<Item = &str> {
        self.matches
            .iter()
            .filter(|p| !p.contains(['*', '?']))
            .map(String::as_str)
            .filter(|p| !self.exclude.iter().any(|x| glob_match(x, p)))
    }

    /// The level for value `v`, given the item's current level.
    pub fn level_for(&self, v: f64, current: Option<Level>) -> Level {
        let current = current.unwrap_or(Level::Ok);
        if let Some(e) = &self.error {
            if e.past(v) {
                return Level::Error;
            }
            if current == Level::Error && self.error_clear.is_some_and(|c| e.holds(c, v)) {
                return Level::Error;
            }
        }
        if let Some(w) = &self.warn {
            if w.past(v) {
                return Level::Warn;
            }
            if current >= Level::Warn && self.warn_clear.is_some_and(|c| w.holds(c, v)) {
                return Level::Warn;
            }
        }
        Level::Ok
    }

    /// The threshold that goes with `level`: the one it is past, or for
    /// `ok`, the first one it would pass.
    pub fn threshold_for(&self, level: Level) -> Option<Threshold> {
        match level {
            Level::Error => self.error,
            Level::Warn => self.warn,
            Level::Ok => self.warn.or(self.error),
        }
    }
}

/// `match` or `exclude`: one pattern or a list.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    fn into_vec(self) -> Vec<String> {
        match self {
            OneOrMany::One(s) => vec![s],
            OneOrMany::Many(v) => v,
        }
    }
}

/// A `[[check]]` as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawCheck {
    metric: Spanned<String>,
    name: Option<String>,
    #[serde(rename = "match")]
    matches: Option<OneOrMany>,
    exclude: Option<OneOrMany>,
    warn: Option<Spanned<toml::Value>>,
    error: Option<Spanned<toml::Value>>,
    warn_clear: Option<Spanned<toml::Value>>,
    error_clear: Option<Spanned<toml::Value>>,
    #[serde(rename = "for")]
    hold: Option<Spanned<String>>,
    notify_grace: Option<Spanned<String>>,
    window: Option<Spanned<String>>,
    failover: Option<bool>,
}

/// Turn a config error message at a byte offset into an [`Error`].
pub(super) type Invalid<'a> = &'a dyn Fn(usize, String) -> Error;

/// Parse a duration field, reporting errors at its position.
pub(super) fn duration_field(
    v: &Spanned<String>,
    field: &str,
    invalid: Invalid,
) -> Result<Duration> {
    parse_duration(v.get_ref()).map_err(|e| invalid(v.span().start, format!("{field}: {e}")))
}

impl RawCheck {
    /// Validate one `[[check]]`. `start` is the offset of the table, for
    /// errors that belong to no one field.
    pub(super) fn validate(self, invalid: Invalid) -> Result<Check> {
        let metric = Metric::parse(self.metric.get_ref()).ok_or_else(|| {
            let names: Vec<&str> = Metric::ALL.iter().map(|m| m.name()).collect();
            invalid(
                self.metric.span().start,
                format!(
                    "unknown metric '{}' (expected one of: {})",
                    self.metric.get_ref(),
                    names.join(", ")
                ),
            )
        })?;
        let at = self.metric.span().start;
        let threshold =
            |v: &Option<Spanned<toml::Value>>, field: &str| -> Result<Option<Threshold>> {
                let Some(v) = v else { return Ok(None) };
                let (dir, value) = parse_value(metric, v.get_ref(), true)
                    .map_err(|e| invalid(v.span().start, format!("{field}: {e}")))?;
                Ok(Some(Threshold {
                    above: dir.unwrap_or(metric.higher_is_worse()),
                    value,
                }))
            };
        let warn = threshold(&self.warn, "warn")?;
        let mut error = threshold(&self.error, "error")?;
        if metric.unit() == Unit::Flag {
            if warn.is_some() && error.is_some() {
                return Err(invalid(
                    self.error.as_ref().map_or(at, |v| v.span().start),
                    format!(
                        "{}: set warn = true or error = true, not both",
                        metric.name()
                    ),
                ));
            }
            if warn.is_none() {
                error = Some(FLAG_THRESHOLD);
            }
        } else if metric.unit() == Unit::Seconds {
            // job.runtime: no thresholds (parse_value rejects them).
        } else if warn.is_none() && error.is_none() {
            return Err(invalid(
                at,
                format!("check '{}' needs warn, error, or both", metric.name()),
            ));
        }
        if let (Some(w), Some(e)) = (&warn, &error) {
            let pos = self.error.as_ref().map_or(at, |v| v.span().start);
            if w.above != e.above {
                return Err(invalid(
                    pos,
                    "error: warn and error must be in the same direction".into(),
                ));
            }
            if !e.at_least_as_bad(e.value, w.value) {
                return Err(invalid(
                    pos,
                    format!(
                        "error: must be {} warn ({})",
                        if w.above {
                            "at or above"
                        } else {
                            "at or below"
                        },
                        metric.format_value(w.value)
                    ),
                ));
            }
        }
        let clear = |v: &Option<Spanned<toml::Value>>,
                     field: &str,
                     of: Option<Threshold>,
                     of_name: &str|
         -> Result<Option<f64>> {
            let Some(v) = v else { return Ok(None) };
            let pos = v.span().start;
            let Some(t) = of else {
                return Err(invalid(pos, format!("{field}: needs {of_name}")));
            };
            if matches!(metric.unit(), Unit::Bool | Unit::Flag | Unit::Seconds) {
                return Err(invalid(
                    pos,
                    format!("{field}: not used by {}", metric.name()),
                ));
            }
            let (dir, value) = parse_value(metric, v.get_ref(), false)
                .map_err(|e| invalid(pos, format!("{field}: {e}")))?;
            if dir.is_some_and(|d| d != t.above) {
                return Err(invalid(
                    pos,
                    format!("{field}: must be in the same direction as {of_name}"),
                ));
            }
            if !t.at_least_as_bad(t.value, value) {
                return Err(invalid(
                    pos,
                    format!(
                        "{field}: must be {} {of_name} ({})",
                        if t.above {
                            "at or below"
                        } else {
                            "at or above"
                        },
                        metric.format_value(t.value)
                    ),
                ));
            }
            Ok(Some(value))
        };
        let warn_clear = clear(&self.warn_clear, "warn_clear", warn, "warn")?;
        let error_clear = clear(&self.error_clear, "error_clear", error, "error")?;
        let hold = match &self.hold {
            Some(v) => duration_field(v, "for", invalid)?,
            None => Duration::ZERO,
        };
        let notify_grace = match &self.notify_grace {
            Some(v) => Some(duration_field(v, "notify_grace", invalid)?),
            None => None,
        };
        let window = match &self.window {
            Some(v) if metric != Metric::ServiceRestarts => {
                return Err(invalid(
                    v.span().start,
                    "window: only used by service.restarts".into(),
                ));
            }
            Some(v) => {
                let w = duration_field(v, "window", invalid)?;
                if w.is_zero() {
                    return Err(invalid(
                        v.span().start,
                        "window: must be more than 0s".into(),
                    ));
                }
                w
            }
            None => DEFAULT_WINDOW,
        };
        let matches = self.matches.map(OneOrMany::into_vec).unwrap_or_default();
        if !matches.is_empty() && metric.scope() == Scope::Host {
            return Err(invalid(
                at,
                format!("match: {} has no items to match", metric.name()),
            ));
        }
        Ok(Check {
            name: self.name.filter(|n| !n.is_empty()),
            metric,
            matches,
            exclude: self.exclude.map(OneOrMany::into_vec).unwrap_or_default(),
            warn,
            error,
            warn_clear,
            error_clear,
            hold,
            notify_grace,
            window,
            builtin: false,
            failover: self.failover.unwrap_or(false),
        })
    }
}

/// Parse a threshold or clear value: a number, or a string with an
/// optional `<` / `>` and unit. Returns the direction, if stated, and the
/// value in the metric's base unit.
fn parse_value(
    metric: Metric,
    v: &toml::Value,
    is_threshold: bool,
) -> std::result::Result<(Option<bool>, f64), String> {
    if metric.unit() == Unit::Bool {
        return match v {
            toml::Value::Boolean(false) if is_threshold => Ok((Some(false), 1.0)),
            _ => Err(format!("{} takes only false", metric.name())),
        };
    }
    if metric.unit() == Unit::Flag {
        return match v {
            toml::Value::Boolean(true) if is_threshold => Ok((Some(true), 0.5)),
            _ => Err(format!("{} takes only true", metric.name())),
        };
    }
    if metric.unit() == Unit::Seconds {
        return Err(format!(
            "{} takes no thresholds: a run is an error while it is past the job's max_runtime in cron.toml, and a warning after",
            metric.name()
        ));
    }
    let s = match v {
        toml::Value::Integer(i) => return Ok((None, *i as f64)),
        toml::Value::Float(f) if f.is_finite() => return Ok((None, *f)),
        toml::Value::String(s) => s.trim(),
        _ => return Err("expected a number or a string such as \"< 15\"".into()),
    };
    let (dir, rest) = match s.strip_prefix('<') {
        Some(r) => (Some(false), r),
        None => match s.strip_prefix('>') {
            Some(r) => (Some(true), r),
            None => (None, s),
        },
    };
    let rest = rest.trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    let (num, unit) = rest.split_at(end);
    let n: f64 = num
        .parse()
        .map_err(|_| format!("'{s}' is not a number, optionally with < or > and a unit"))?;
    let unit = unit.trim();
    let scale = unit_scale(metric.unit(), unit).ok_or_else(|| {
        format!(
            "unit '{unit}' does not fit {} (expected {})",
            metric.name(),
            units_hint(metric.unit())
        )
    })?;
    Ok((dir, n * scale))
}

fn unit_scale(unit: Unit, s: &str) -> Option<f64> {
    let size = |s: &str| -> Option<f64> {
        let p = match s.to_ascii_lowercase().as_str() {
            "" | "b" => 0,
            "k" | "kb" | "kib" => 1,
            "m" | "mb" | "mib" => 2,
            "g" | "gb" | "gib" => 3,
            "t" | "tb" | "tib" => 4,
            _ => return None,
        };
        Some(1024f64.powi(p))
    };
    match unit {
        Unit::Percent => matches!(s, "" | "%").then_some(1.0),
        Unit::Bytes => size(s),
        Unit::BytesPerSec => size(s.strip_suffix("/s").unwrap_or(s).trim_end()),
        Unit::PerSec => matches!(s, "" | "/s").then_some(1.0),
        Unit::Ratio | Unit::Count => s.is_empty().then_some(1.0),
        Unit::Bool | Unit::Flag | Unit::Seconds => None,
    }
}

fn units_hint(unit: Unit) -> &'static str {
    match unit {
        Unit::Percent => "% or none",
        Unit::Bytes => "B, KB, MB, GB, or TB",
        Unit::BytesPerSec => "B/s, KB/s, MB/s, GB/s, or TB/s",
        Unit::PerSec => "/s or none",
        Unit::Ratio | Unit::Count | Unit::Bool | Unit::Flag | Unit::Seconds => "no unit",
    }
}

/// One item's level after a sample.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemStatus {
    /// The check's index in the evaluator's list.
    pub check: usize,
    /// The check's label: its `name`, or its metric's name.
    pub label: String,
    /// What was tested.
    pub metric: Metric,
    /// The mount point, interface, or service; empty for host metrics.
    pub item: String,
    /// The level.
    pub level: Level,
    /// The value, or `None` if the item is missing.
    pub value: Option<f64>,
    /// The threshold that goes with the level ([`Check::threshold_for`]).
    pub threshold: Option<Threshold>,
    /// What it is, without the threshold: `/data disk 96.2% full`.
    pub short: String,
    /// With the threshold when not ok: `/data disk 96.2% full (over 95%)`.
    pub message: String,
}

/// A level that changed in a sample.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// The level before; `None` for the first level after a start.
    pub from: Option<Level>,
    /// The item, with its new level.
    pub status: ItemStatus,
}

/// What one sample's evaluation found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Evaluation {
    /// Every item with a known level, in check order.
    pub statuses: Vec<ItemStatus>,
    /// The levels that changed.
    pub changes: Vec<Change>,
}

impl Evaluation {
    /// The worst level, or `ok` with no items.
    pub fn worst(&self) -> Level {
        self.statuses
            .iter()
            .map(|s| s.level)
            .max()
            .unwrap_or(Level::Ok)
    }
}

#[derive(Debug, Default)]
struct ItemState {
    level: Option<Level>,
    rising_since: Option<Timestamp>,
    restarts: VecDeque<Timestamp>,
    last_run: Option<(Option<u32>, Option<u64>)>,
}

/// An item's value in one sample.
enum Value {
    /// Nothing to judge this time (an interval amount on the first sample,
    /// or a stopped service's CPU).
    None,
    /// The item is named exactly but is not in the sample.
    Missing,
    /// A number.
    Num(f64),
    /// A service's state, for `service.running` and `service.restarts`.
    Run {
        running: bool,
        /// Not running because the node's role keeps it stopped: as good
        /// as running for `service.running`.
        held: bool,
        pid: Option<u32>,
        uptime: Option<u64>,
    },
    /// A level and description: a job's, worked out from its state file,
    /// or a service's, from its RMP `status`.
    Fact(Fact),
}

/// Gives items levels, sample by sample.
#[derive(Debug)]
pub struct Evaluator {
    checks: Vec<Check>,
    started: Timestamp,
    startup_grace: Duration,
    interval: Duration,
    items: HashMap<(usize, String), ItemState>,
}

impl Evaluator {
    /// An evaluator for `checks` (the built-in check is added last), for a
    /// monitor that started at `started` and samples every `interval`.
    pub fn new(
        checks: &[Check],
        started: Timestamp,
        startup_grace: Duration,
        interval: Duration,
    ) -> Self {
        let mut checks = checks.to_vec();
        checks.push(Check::builtin_running());
        checks.extend(Check::builtin_jobs());
        checks.push(Check::builtin_status());
        checks.extend(Check::builtin_cluster());
        Evaluator {
            checks,
            started,
            startup_grace,
            interval,
            items: HashMap::new(),
        }
    }

    /// The checks, the built-in ones last.
    pub fn checks(&self) -> &[Check] {
        &self.checks
    }

    /// Evaluate one sample. `services` is the service config the sample was
    /// taken with; `monitor` is the name of the monitor's own service, which
    /// the built-in check leaves out; `jobs` are the jobs as their state
    /// files say at the sample time; `statuses` are what services that
    /// serve RMP answered when asked for their `status`.
    pub fn evaluate(
        &mut self,
        sample: &Sample,
        services: &[Service],
        monitor: Option<&str>,
        jobs: &[JobItem],
        statuses: &[ServiceFact],
    ) -> Evaluation {
        self.evaluate_with(sample, services, monitor, jobs, statuses, &[])
    }

    /// [`Evaluator::evaluate`], with the cluster's facts: the peers, the
    /// primary, and this node's state.
    pub fn evaluate_with(
        &mut self,
        sample: &Sample,
        services: &[Service],
        monitor: Option<&str>,
        jobs: &[JobItem],
        statuses: &[ServiceFact],
        nodes: &[NodeFact],
    ) -> Evaluation {
        let now = sample.time.timestamp;
        let secs = self.interval.as_secs_f64().max(1.0);
        let in_grace = elapsed(self.started, now) < self.startup_grace.as_secs_f64();
        let mut out = Evaluation::default();
        for ci in 0..self.checks.len() {
            let input = Input {
                sample,
                services,
                monitor,
                jobs,
                statuses,
                nodes,
                secs,
            };
            let items = items_of(&self.checks, ci, &input);
            let check = &self.checks[ci];
            for (item, value) in items {
                let mut held = false;
                let st = self.items.entry((ci, item.clone())).or_default();
                let (level, v) = match value {
                    Value::None => continue,
                    Value::Missing => {
                        st.rising_since = None;
                        (Level::Error, None)
                    }
                    Value::Num(v) => match next_level(check, st, v, now, in_grace) {
                        Some(l) => (l, Some(v)),
                        None => continue,
                    },
                    Value::Fact(fact) => {
                        let raw = check.job_level(fact.level);
                        let Some(level) = next_raw_level(check, st, raw, now, in_grace) else {
                            continue;
                        };
                        let from = st.level.replace(level);
                        let status = job_status(ci, check, &item, level, &fact);
                        if from != Some(level) {
                            out.changes.push(Change {
                                from,
                                status: status.clone(),
                            });
                        }
                        out.statuses.push(status);
                        continue;
                    }
                    Value::Run {
                        running,
                        held: h,
                        pid,
                        uptime,
                    } => {
                        let v = if check.metric == Metric::ServiceRestarts {
                            count_restarts(st, running, pid, uptime, now, check.window)
                        } else {
                            held = h;
                            f64::from(u8::from(running || h))
                        };
                        match next_level(check, st, v, now, in_grace) {
                            Some(l) => (l, Some(v)),
                            None => continue,
                        }
                    }
                };
                let from = st.level.replace(level);
                let mut status = make_status(ci, check, &item, level, v);
                if held {
                    status.short = match &check.name {
                        Some(n) => format!("{n}: {item} held"),
                        None => format!("{item} held"),
                    };
                    status.message = status.short.clone();
                }
                if from != Some(level) {
                    out.changes.push(Change {
                        from,
                        status: status.clone(),
                    });
                }
                out.statuses.push(status);
            }
        }
        out
    }
}

/// Seconds from `a` to `b`.
fn elapsed(a: Timestamp, b: Timestamp) -> f64 {
    b.duration_since(a).as_secs_f64()
}

/// The item's next level for value `v`, or `None` while it stays unknown
/// (a first level held back by `for` or the startup grace).
fn next_level(
    check: &Check,
    st: &mut ItemState,
    v: f64,
    now: Timestamp,
    in_grace: bool,
) -> Option<Level> {
    let raw = check.level_for(v, st.level);
    next_raw_level(check, st, raw, now, in_grace)
}

/// Like [`next_level`], for a level already worked out (`raw`).
fn next_raw_level(
    check: &Check,
    st: &mut ItemState,
    raw: Level,
    now: Timestamp,
    in_grace: bool,
) -> Option<Level> {
    if raw <= st.level.unwrap_or(Level::Ok) {
        st.rising_since = None;
        return Some(raw);
    }
    if in_grace {
        st.rising_since = None;
        return st.level;
    }
    if !check.hold.is_zero() {
        let since = *st.rising_since.get_or_insert(now);
        if elapsed(since, now) < check.hold.as_secs_f64() {
            return st.level;
        }
    }
    st.rising_since = None;
    Some(raw)
}

/// Note a restart (a new PID, or uptime going down) and return the number
/// of restarts within `window`.
fn count_restarts(
    st: &mut ItemState,
    running: bool,
    pid: Option<u32>,
    uptime: Option<u64>,
    now: Timestamp,
    window: Duration,
) -> f64 {
    if running {
        if let Some((last_pid, last_uptime)) = st.last_run {
            let new_pid = pid.is_some() && last_pid.is_some() && pid != last_pid;
            let uptime_down = matches!((uptime, last_uptime), (Some(u), Some(l)) if u < l);
            if new_pid || uptime_down {
                st.restarts.push_back(now);
            }
        }
        st.last_run = Some((pid, uptime));
    }
    while st
        .restarts
        .front()
        .is_some_and(|t| elapsed(*t, now) >= window.as_secs_f64())
    {
        st.restarts.pop_front();
    }
    st.restarts.len() as f64
}

/// What one sample's items are judged on.
struct Input<'a> {
    sample: &'a Sample,
    services: &'a [Service],
    monitor: Option<&'a str>,
    jobs: &'a [JobItem],
    statuses: &'a [ServiceFact],
    nodes: &'a [NodeFact],
    /// The interval, in seconds, for rates.
    secs: f64,
}

/// A cluster fact: a peer's reachability (`cluster.peer`), whether the
/// cluster has one primary (`cluster.primary`), and this node's state
/// (`node.state`).
#[derive(Debug, Clone, PartialEq)]
pub struct NodeFact {
    /// Which metric it is for.
    pub metric: Metric,
    /// The node (or, for `cluster.primary`, the cluster).
    pub item: String,
    /// Its level, and what it said.
    pub fact: Fact,
}

/// What a service that serves RMP answered when the monitor asked for its
/// `status`.
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceFact {
    /// The service.
    pub service: String,
    /// Its level, and what it said.
    pub fact: Fact,
    /// Whether the built-in `service.status` check covers it; when false,
    /// only a `[[check]]` that matches the service does.
    pub builtin: bool,
}

/// How long a service must have been running before the monitor holds an
/// answer to `status` against it, so one still starting up isn't an error.
pub const STATUS_STARTUP: Duration = Duration::from_secs(10);

fn items_of(checks: &[Check], ci: usize, input: &Input) -> Vec<(String, Value)> {
    let Input {
        sample,
        services,
        monitor,
        jobs,
        statuses,
        nodes,
        secs,
    } = *input;
    let check = &checks[ci];
    let m = check.metric;
    if !m.available() {
        return Vec::new();
    }
    let mut items: Vec<(String, Value)> = match m.scope() {
        Scope::Host => {
            return match &sample.system {
                Some(sys) => vec![(String::new(), host_value(m, sys))],
                None => Vec::new(),
            };
        }
        Scope::Disk if sample.system.is_some() => sample
            .disks
            .iter()
            .filter(|d| check.applies_to(&d.mount))
            .map(|d| (d.mount.clone(), disk_value(m, d)))
            .collect(),
        Scope::Net if sample.system.is_some() => sample
            .net
            .iter()
            .filter(|n| check.applies_to(&n.iface))
            .map(|n| (n.iface.clone(), net_value(m, n, secs)))
            .collect(),
        Scope::Disk | Scope::Net => return Vec::new(),
        Scope::Service if m == Metric::ServiceStatus => {
            // As with jobs, a [[check]] takes the built-in one's place for
            // every service its `match` names.
            let covered = |name: &str| {
                checks.iter().any(|c| {
                    !c.builtin
                        && c.metric == m
                        && (c.matches.is_empty() || c.matches.iter().any(|p| glob_match(p, name)))
                })
            };
            services
                .iter()
                .filter(|s| {
                    if check.builtin {
                        !covered(&s.name)
                    } else {
                        check.applies_to(&s.name)
                    }
                })
                .filter_map(|s| {
                    let reply = statuses.iter().find(|f| f.service == s.name)?;
                    if check.builtin && !reply.builtin {
                        return None;
                    }
                    let row = sample.services.iter().find(|r| r.service == s.name);
                    let settled = row.is_some_and(|r| {
                        r.state == State::Running
                            && r.uptime_s.is_some_and(|u| u >= STATUS_STARTUP.as_secs())
                    });
                    let value = if settled {
                        Value::Fact(reply.fact.clone())
                    } else {
                        Value::None
                    };
                    Some((s.name.clone(), value))
                })
                .collect()
        }
        Scope::Service => {
            let covered = |name: &str| {
                checks
                    .iter()
                    .any(|c| !c.builtin && c.metric == Metric::ServiceRunning && c.applies_to(name))
            };
            services
                .iter()
                .filter(|s| {
                    if check.builtin {
                        !s.explicit_start && Some(s.name.as_str()) != monitor && !covered(&s.name)
                    } else {
                        check.applies_to(&s.name)
                    }
                })
                .map(|s| {
                    let row = sample.services.iter().find(|r| r.service == s.name);
                    (s.name.clone(), service_value(m, row))
                })
                .collect()
        }
        Scope::Node => {
            let covered = |name: &str| {
                checks.iter().any(|c| {
                    !c.builtin
                        && c.metric == m
                        && (c.matches.is_empty() || c.matches.iter().any(|p| glob_match(p, name)))
                })
            };
            nodes
                .iter()
                .filter(|f| f.metric == m)
                .filter(|f| {
                    if check.builtin {
                        !covered(&f.item)
                    } else {
                        check.applies_to(&f.item)
                    }
                })
                .map(|f| (f.item.clone(), Value::Fact(f.fact.clone())))
                .collect()
        }
        Scope::Job => {
            // A [[check]] for the metric takes the built-in one's place for
            // every job its `match` names, including the ones it then
            // excludes: that is how a job is left out.
            let covered = |name: &str| {
                checks.iter().any(|c| {
                    !c.builtin
                        && c.metric == m
                        && (c.matches.is_empty() || c.matches.iter().any(|p| glob_match(p, name)))
                })
            };
            jobs.iter()
                .filter(|j| {
                    if check.builtin {
                        !covered(&j.name)
                    } else {
                        check.applies_to(&j.name)
                    }
                })
                .map(|j| {
                    let fact = match m {
                        Metric::JobFailed => &j.failed,
                        Metric::JobRuntime => &j.runtime,
                        _ => &j.skipped,
                    };
                    let value = fact.clone().map_or(Value::None, Value::Fact);
                    (j.name.clone(), value)
                })
                .collect()
        }
    };
    if !check.builtin {
        for exact in check.exact_items() {
            if !items.iter().any(|(i, _)| i == exact) {
                items.push((exact.to_string(), Value::Missing));
            }
        }
    }
    items
}

fn pct(part: u64, whole: u64) -> Value {
    if whole == 0 {
        Value::None
    } else {
        Value::Num(part as f64 * 100.0 / whole as f64)
    }
}

fn host_value(m: Metric, sys: &super::sample::SystemRow) -> Value {
    match m {
        Metric::CpuPct => Value::Num(sys.cpu_pct),
        Metric::LoadPerCore => match sys.load {
            Some(l) => Value::Num(l[0] / sys.cores.max(1) as f64),
            None => Value::None,
        },
        Metric::MemAvailPct => pct(sys.mem_avail, sys.mem_total),
        Metric::MemAvail => Value::Num(sys.mem_avail as f64),
        Metric::SwapUsedPct => pct(sys.swap_used, sys.swap_total),
        _ => Value::None,
    }
}

fn disk_value(m: Metric, d: &super::sample::DiskRow) -> Value {
    match m {
        Metric::DiskUsedPct => pct(d.used, d.total),
        Metric::DiskAvail => Value::Num(d.avail as f64),
        _ => Value::None,
    }
}

fn net_value(m: Metric, n: &super::sample::NetRow, secs: f64) -> Value {
    let sum = |a: Option<u64>, b: Option<u64>| match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    };
    let amount = match m {
        Metric::NetRxRate => n.rx_bytes,
        Metric::NetTxRate => n.tx_bytes,
        Metric::NetDropRate => sum(n.rx_dropped, n.tx_dropped),
        Metric::NetErrorRate => sum(n.rx_errors, n.tx_errors),
        _ => None,
    };
    match amount {
        Some(a) => Value::Num(a as f64 / secs),
        None => Value::None,
    }
}

fn service_value(m: Metric, row: Option<&super::sample::ServiceRow>) -> Value {
    let running = row.is_some_and(|r| r.state == State::Running);
    match m {
        Metric::ServiceRunning | Metric::ServiceRestarts => Value::Run {
            running,
            held: row.is_some_and(|r| r.state == State::Held),
            pid: row.and_then(|r| r.pid),
            uptime: row.and_then(|r| r.uptime_s),
        },
        Metric::ServiceCpuPct if running => {
            row.and_then(|r| r.cpu_pct).map_or(Value::None, Value::Num)
        }
        Metric::ServiceRss if running => row
            .and_then(|r| r.rss)
            .map_or(Value::None, |b| Value::Num(b as f64)),
        _ => Value::None,
    }
}

fn make_status(
    ci: usize,
    check: &Check,
    item: &str,
    level: Level,
    value: Option<f64>,
) -> ItemStatus {
    let threshold = check.threshold_for(level);
    let (short, message) = describe(check, item, value, level, threshold);
    ItemStatus {
        check: ci,
        label: check.label().to_string(),
        metric: check.metric,
        item: item.to_string(),
        level,
        value,
        threshold,
        short,
        message,
    }
}

fn job_status(ci: usize, check: &Check, item: &str, level: Level, fact: &Fact) -> ItemStatus {
    let short = match &check.name {
        Some(n) => format!("{n}: {}", fact.text),
        None => fact.text.clone(),
    };
    ItemStatus {
        check: ci,
        label: check.label().to_string(),
        metric: check.metric,
        item: item.to_string(),
        level,
        value: fact.value,
        threshold: fact.threshold.map(|value| Threshold { above: true, value }),
        message: short.clone(),
        short,
    }
}

/// The short and full descriptions of an item.
pub fn describe(
    check: &Check,
    item: &str,
    value: Option<f64>,
    level: Level,
    threshold: Option<Threshold>,
) -> (String, String) {
    let m = check.metric;
    let phrase = match value {
        None => format!("{item} not found"),
        Some(v) => phrase(m, item, v, check.window),
    };
    let short = match &check.name {
        Some(n) => format!("{n}: {phrase}"),
        None => phrase,
    };
    let message = match (value, threshold) {
        (Some(_), Some(t)) if level != Level::Ok && m.unit() != Unit::Bool => format!(
            "{short} ({} {})",
            if t.above { "over" } else { "under" },
            m.format_value(t.value)
        ),
        _ => short.clone(),
    };
    (short, message)
}

fn phrase(m: Metric, item: &str, v: f64, window: Duration) -> String {
    let f = m.format_value(v);
    match m {
        Metric::CpuPct => format!("CPU {f}"),
        Metric::LoadPerCore => format!("load {f} per core"),
        Metric::MemAvailPct | Metric::MemAvail => format!("memory available {f}"),
        Metric::SwapUsedPct => format!("swap used {f}"),
        Metric::DiskUsedPct => format!("{item} disk {f} full"),
        Metric::DiskAvail => format!("{item} disk {f} free"),
        Metric::NetRxRate => format!("{item} receiving {f}"),
        Metric::NetTxRate => format!("{item} sending {f}"),
        Metric::NetDropRate => format!("{item} dropping {} packets/s", format::number(v, 1)),
        Metric::NetErrorRate => format!("{item} {} errors/s", format::number(v, 1)),
        Metric::ServiceRunning if v >= 1.0 => format!("{item} running"),
        Metric::ServiceRunning => format!("{item} not running"),
        Metric::ServiceRestarts => format!(
            "{item} restarted {} time{} in {}",
            v as u64,
            if v as u64 == 1 { "" } else { "s" },
            format::short_duration(window)
        ),
        Metric::ServiceCpuPct => format!("{item} CPU {f}"),
        Metric::ServiceRss => format!("{item} memory {f}"),
        Metric::ServiceStatus => format!("{item} status {f}"),
        Metric::JobFailed => format!("job {item} exit {f}"),
        Metric::JobRuntime => format!("job {item} ran {f}"),
        Metric::JobSkipped => format!("job {item} skipped"),
        Metric::ClusterPeer => format!("node {item} unreachable"),
        Metric::ClusterPrimary => format!("cluster {item} primary"),
        Metric::NodeStatus => format!("node {item} state"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datetime::RataTime;
    use crate::monitor::sample::{DiskRow, ServiceRow, SystemRow};

    fn t(secs: i64) -> RataTime {
        let ts = Timestamp::from_second(1_790_000_000 + secs).unwrap();
        RataTime::from_timestamp(ts)
    }

    fn checks(text: &str) -> Vec<Check> {
        crate::monitor::MonitorConfig::parse(text, std::path::Path::new("monitor.toml"))
            .unwrap()
            .checks
    }

    fn err(text: &str) -> String {
        crate::monitor::MonitorConfig::parse(text, std::path::Path::new("monitor.toml"))
            .unwrap_err()
            .to_string()
    }

    fn disk_sample(time: RataTime, used_pct: u64) -> Sample {
        Sample {
            time,
            system: Some(SystemRow {
                time,
                cpu_pct: 5.0,
                load: None,
                cores: 4,
                mem_total: 100,
                mem_used: 50,
                mem_avail: 50,
                swap_total: 0,
                swap_used: 0,
                uptime_s: 1,
            }),
            disks: vec![DiskRow {
                time,
                mount: "/data".into(),
                fs: "apfs".into(),
                total: 100,
                used: used_pct,
                avail: 100 - used_pct,
                read: None,
                written: None,
            }],
            net: Vec::new(),
            services: Vec::new(),
        }
    }

    fn run(ev: &mut Evaluator, s: &Sample) -> (Vec<(String, Level)>, Vec<String>) {
        let e = ev.evaluate(s, &[], None, &[], &[]);
        (
            e.statuses
                .iter()
                .map(|s| (s.item.clone(), s.level))
                .collect(),
            e.changes
                .iter()
                .map(|c| format!("{}->{}", level_name(c.from), c.status.level))
                .collect(),
        )
    }

    #[test]
    fn thresholds_parse() {
        let c = checks(
            "[[check]]\nmetric = \"mem.avail\"\nwarn = \"< 2GB\"\nerror = 512\n\
             [[check]]\nmetric = \"net.rx_rate\"\nwarn = \"10 MB/s\"\n\
             [[check]]\nmetric = \"cpu.pct\"\nwarn = \"< 5%\"\n\
             [[check]]\nmetric = \"service.running\"\nerror = false\nmatch = \"WEB\"\n",
        );
        assert_eq!(
            c[0].warn,
            Some(Threshold {
                above: false,
                value: 2.0 * 1024f64.powi(3)
            })
        );
        assert_eq!(
            c[0].error,
            Some(Threshold {
                above: false,
                value: 512.0
            })
        );
        assert_eq!(c[1].warn.unwrap().value, 10.0 * 1024f64.powi(2));
        assert!(c[1].warn.unwrap().above);
        assert!(!c[2].warn.unwrap().above);
        assert_eq!(c[3].matches, ["WEB"]);
    }

    #[test]
    fn check_errors() {
        assert!(
            err("[[check]]\nmetric = \"disk.full\"\nwarn = 1\n")
                .contains("unknown metric 'disk.full'")
        );
        assert!(err("[[check]]\nmetric = \"cpu.pct\"\n").contains("needs warn, error, or both"));
        assert!(
            err("[[check]]\nmetric = \"cpu.pct\"\nwarn = 90\nerror = 80\n")
                .contains("error: must be at or above warn (90%)")
        );
        assert!(
            err("[[check]]\nmetric = \"cpu.pct\"\nwarn = 80\nwarn_clear = 85\n")
                .contains("warn_clear: must be at or below warn (80%)")
        );
        assert!(
            err("[[check]]\nmetric = \"cpu.pct\"\nwarn = \"80 GB\"\n")
                .contains("unit 'GB' does not fit cpu.pct")
        );
        assert!(err("[[check]]\nmetric = \"cpu.pct\"\nwarn = 80\nfor = \"5\"\n").contains("for: "));
        assert!(
            err("[[check]]\nmetric = \"service.running\"\nerror = true\n")
                .contains("takes only false")
        );
        assert!(
            err("[[check]]\nmetric = \"cpu.pct\"\nwarn = 80\nwindow = \"1h\"\n")
                .contains("only used by service.restarts")
        );
        assert!(
            err("[[check]]\nmetric = \"cpu.pct\"\nwarn = 80\nmatch = \"x\"\n")
                .contains("has no items to match")
        );
        assert!(
            err("[[check]]\nmetric = \"cpu.pct\"\nwarn = 80\nbogus = 1\n")
                .contains("unknown field `bogus`")
        );
        assert!(
            err("[[check]]\nmetric = \"cpu.pct\"\nwarn = 80\nerror_clear = 70\n")
                .contains("error_clear: needs error")
        );
    }

    #[test]
    fn levels_with_clear_values() {
        let c = &checks(
            "[[check]]\nmetric = \"disk.used_pct\"\nwarn = 80\nwarn_clear = 75\nerror = 95\nerror_clear = 90\n",
        )[0];
        assert_eq!(c.level_for(50.0, None), Level::Ok);
        assert_eq!(c.level_for(80.0, None), Level::Ok);
        assert_eq!(c.level_for(81.0, None), Level::Warn);
        assert_eq!(c.level_for(77.0, Some(Level::Warn)), Level::Warn);
        assert_eq!(c.level_for(74.0, Some(Level::Warn)), Level::Ok);
        assert_eq!(c.level_for(96.0, Some(Level::Ok)), Level::Error);
        assert_eq!(c.level_for(91.0, Some(Level::Error)), Level::Error);
        assert_eq!(c.level_for(89.0, Some(Level::Error)), Level::Warn);
        assert_eq!(c.level_for(70.0, Some(Level::Error)), Level::Ok);
        // Lower is worse for mem.avail_pct.
        let m = &checks("[[check]]\nmetric = \"mem.avail_pct\"\nwarn = 15\nerror = 5\n")[0];
        assert_eq!(m.level_for(10.0, None), Level::Warn);
        assert_eq!(m.level_for(4.0, None), Level::Error);
        assert_eq!(m.level_for(50.0, Some(Level::Error)), Level::Ok);
    }

    #[test]
    fn changes_start_unknown() {
        let c = checks("[[check]]\nmetric = \"disk.used_pct\"\nwarn = 80\nerror = 95\n");
        let mut ev = Evaluator::new(&c, t(0).timestamp, Duration::ZERO, Duration::from_secs(30));
        let (s, ch) = run(&mut ev, &disk_sample(t(30), 50));
        assert_eq!(s, [("/data".to_string(), Level::Ok)]);
        assert_eq!(ch, ["unknown->ok"]);
        assert!(run(&mut ev, &disk_sample(t(60), 60)).1.is_empty());
        assert_eq!(run(&mut ev, &disk_sample(t(90), 96)).1, ["ok->error"]);
        assert_eq!(run(&mut ev, &disk_sample(t(120), 85)).1, ["error->warn"]);
    }

    #[test]
    fn hold_and_startup_grace() {
        let c = checks("[[check]]\nmetric = \"disk.used_pct\"\nerror = 95\nfor = \"60s\"\n");
        let mut ev = Evaluator::new(&c, t(0).timestamp, Duration::ZERO, Duration::from_secs(30));
        // Unknown while held back: not reported at all.
        assert!(run(&mut ev, &disk_sample(t(30), 99)).0.is_empty());
        assert!(run(&mut ev, &disk_sample(t(60), 99)).0.is_empty());
        assert_eq!(run(&mut ev, &disk_sample(t(90), 99)).1, ["unknown->error"]);
        // Drops are not delayed.
        assert_eq!(run(&mut ev, &disk_sample(t(120), 50)).1, ["error->ok"]);
        // A rise that does not last is never seen.
        run(&mut ev, &disk_sample(t(150), 99));
        assert!(run(&mut ev, &disk_sample(t(180), 50)).1.is_empty());

        let c = checks("[[check]]\nmetric = \"disk.used_pct\"\nerror = 95\n");
        let mut ev = Evaluator::new(
            &c,
            t(0).timestamp,
            Duration::from_secs(60),
            Duration::from_secs(30),
        );
        assert!(run(&mut ev, &disk_sample(t(30), 99)).0.is_empty());
        assert_eq!(run(&mut ev, &disk_sample(t(60), 99)).1, ["unknown->error"]);
    }

    #[test]
    fn missing_items_and_globs() {
        let c = checks(
            "[[check]]\nmetric = \"disk.used_pct\"\nmatch = [\"/data\", \"/backup\", \"/media/*\"]\nwarn = 80\n",
        );
        let mut ev = Evaluator::new(&c, t(0).timestamp, Duration::ZERO, Duration::from_secs(30));
        let e = ev.evaluate(&disk_sample(t(30), 10), &[], None, &[], &[]);
        let got: Vec<_> = e
            .statuses
            .iter()
            .map(|s| (s.item.as_str(), s.level, s.message.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("/data", Level::Ok, "/data disk 10% full"),
                ("/backup", Level::Error, "/backup not found"),
            ]
        );
    }

    fn svc(name: &str, explicit_start: bool) -> Service {
        let mut s = crate::config::Config::parse(
            &format!(
                "[[service]]\nname = \"{name}\"\nstart = \"x\"\nexplicit_start = {explicit_start}\n"
            ),
            std::path::Path::new("service.toml"),
        )
        .unwrap()
        .services
        .remove(0);
        s.name = name.into();
        s
    }

    fn svc_sample(time: RataTime, rows: &[(&str, Option<u32>)]) -> Sample {
        Sample {
            time,
            system: None,
            disks: Vec::new(),
            net: Vec::new(),
            services: rows
                .iter()
                .map(|(n, pid)| match pid {
                    None => ServiceRow::stopped(time, n),
                    Some(p) => ServiceRow {
                        state: State::Running,
                        pid: Some(*p),
                        uptime_s: Some(100),
                        ..ServiceRow::stopped(time, n)
                    },
                })
                .collect(),
        }
    }

    #[test]
    fn builtin_running_check() {
        let services = [
            svc("MON", false),
            svc("WEB", false),
            svc("IDLE", true),
            svc("BATCH", false),
        ];
        let c =
            checks("[[check]]\nmetric = \"service.running\"\nmatch = \"BATCH\"\nwarn = false\n");
        let mut ev = Evaluator::new(&c, t(0).timestamp, Duration::ZERO, Duration::from_secs(30));
        let s = svc_sample(
            t(30),
            &[
                ("MON", Some(1)),
                ("WEB", None),
                ("IDLE", None),
                ("BATCH", None),
            ],
        );
        let e = ev.evaluate(&s, &services, Some("MON"), &[], &[]);
        let got: Vec<_> = e
            .statuses
            .iter()
            .map(|s| {
                (
                    s.label.as_str(),
                    s.item.as_str(),
                    s.level,
                    s.message.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("service.running", "BATCH", Level::Warn, "BATCH not running"),
                ("service.running", "WEB", Level::Error, "WEB not running"),
            ]
        );
        assert!(ev.checks().last().unwrap().builtin);
    }

    #[test]
    fn a_held_service_is_not_an_error() {
        let services = [svc("WEB", false), svc("BATCH", false)];
        let c = checks(
            "[[check]]\nmetric = \"service.running\"\nmatch = \"BATCH\"\nname = \"batch\"\nwarn = false\n\
             [[check]]\nmetric = \"service.restarts\"\nwarn = 0\n",
        );
        let mut ev = Evaluator::new(&c, t(0).timestamp, Duration::ZERO, Duration::from_secs(30));
        let mut s = svc_sample(t(30), &[("WEB", None), ("BATCH", None)]);
        for r in &mut s.services {
            r.state = State::Held;
        }
        let e = ev.evaluate(&s, &services, None, &[], &[]);
        let got: Vec<_> = e
            .statuses
            .iter()
            .map(|s| {
                (
                    s.label.as_str(),
                    s.item.as_str(),
                    s.level,
                    s.message.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("batch", "BATCH", Level::Ok, "batch: BATCH held"),
                (
                    "service.restarts",
                    "WEB",
                    Level::Ok,
                    "WEB restarted 0 times in 1h"
                ),
                (
                    "service.restarts",
                    "BATCH",
                    Level::Ok,
                    "BATCH restarted 0 times in 1h"
                ),
                ("service.running", "WEB", Level::Ok, "WEB held"),
            ]
        );

        // When the role changes and it starts, it is running; stopped
        // without being held, it is down.
        let s = svc_sample(t(60), &[("WEB", Some(7)), ("BATCH", None)]);
        let e = ev.evaluate(&s, &services, None, &[], &[]);
        let got: Vec<_> = e
            .statuses
            .iter()
            .filter(|s| s.metric == Metric::ServiceRunning)
            .map(|s| (s.item.as_str(), s.level, s.message.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("BATCH", Level::Warn, "batch: BATCH not running"),
                ("WEB", Level::Ok, "WEB running"),
            ]
        );
    }

    #[test]
    fn service_status_check() {
        let services = [
            svc("WEB", false),
            svc("API", false),
            svc("CRON", false),
            svc("NEW", false),
            svc("DOWN", false),
            svc("PLAIN", false),
        ];
        let fact = |service: &str, level: Level, builtin: bool| ServiceFact {
            service: service.into(),
            fact: Fact {
                level,
                value: None,
                threshold: None,
                text: format!("{service} said {level}"),
            },
            builtin,
        };
        let statuses = [
            fact("WEB", Level::Error, true),
            fact("API", Level::Error, true),
            fact("CRON", Level::Error, false),
            fact("NEW", Level::Error, true),
            fact("DOWN", Level::Error, true),
        ];
        let mut s = svc_sample(
            t(30),
            &[
                ("WEB", Some(1)),
                ("API", Some(2)),
                ("CRON", Some(3)),
                ("NEW", Some(4)),
                ("DOWN", None),
                ("PLAIN", Some(5)),
            ],
        );
        // NEW only just started: not judged yet.
        s.services[3].uptime_s = Some(STATUS_STARTUP.as_secs() - 1);
        let c = checks("[[check]]\nmetric = \"service.status\"\nmatch = \"API\"\nwarn = true\n");
        let mut ev = Evaluator::new(&c, t(0).timestamp, Duration::ZERO, Duration::from_secs(30));
        let e = ev.evaluate(&s, &services, None, &[], &statuses);
        let got: Vec<_> = e
            .statuses
            .iter()
            .filter(|s| s.metric == Metric::ServiceStatus)
            .map(|s| (s.item.as_str(), s.level, s.message.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("API", Level::Warn, "API said error"),
                ("WEB", Level::Error, "WEB said error"),
            ]
        );
        // A [[check]] naming a service the built-in check leaves out covers it.
        let c = checks("[[check]]\nmetric = \"service.status\"\nmatch = \"CRON\"\n");
        let mut ev = Evaluator::new(&c, t(0).timestamp, Duration::ZERO, Duration::from_secs(30));
        let e = ev.evaluate(&s, &services, None, &[], &statuses);
        let items: Vec<_> = e
            .statuses
            .iter()
            .filter(|s| s.metric == Metric::ServiceStatus)
            .map(|s| s.item.as_str())
            .collect();
        assert_eq!(items, ["CRON", "WEB", "API"]);
    }

    #[test]
    fn restarts_are_counted_in_a_window() {
        let services = [svc("WEB", false)];
        let c = checks("[[check]]\nmetric = \"service.restarts\"\nwarn = 0\nwindow = \"1m\"\n");
        let mut ev = Evaluator::new(&c, t(0).timestamp, Duration::ZERO, Duration::from_secs(30));
        let level = |ev: &mut Evaluator, time, pid| {
            let e = ev.evaluate(
                &svc_sample(t(time), &[("WEB", pid)]),
                &services,
                None,
                &[],
                &[],
            );
            let s = e
                .statuses
                .iter()
                .find(|s| s.metric == Metric::ServiceRestarts)
                .unwrap();
            (s.level, s.short.clone())
        };
        assert_eq!(level(&mut ev, 30, Some(10)).0, Level::Ok);
        assert_eq!(level(&mut ev, 60, Some(10)).0, Level::Ok);
        assert_eq!(level(&mut ev, 90, None).0, Level::Ok);
        assert_eq!(
            level(&mut ev, 120, Some(11)),
            (Level::Warn, "WEB restarted 1 time in 1m".to_string())
        );
        assert_eq!(level(&mut ev, 180, Some(11)).0, Level::Ok);
    }

    #[test]
    fn host_and_net_metrics() {
        use crate::monitor::sample::NetRow;
        let c = checks(
            "[[check]]\nmetric = \"cpu.pct\"\nwarn = 50\n\
             [[check]]\nmetric = \"load.per_core\"\nwarn = 1\n\
             [[check]]\nmetric = \"mem.avail_pct\"\nwarn = 60\n\
             [[check]]\nmetric = \"mem.avail\"\nerror = \"< 1KB\"\n\
             [[check]]\nmetric = \"swap.used_pct\"\nwarn = 10\n\
             [[check]]\nmetric = \"disk.avail\"\nerror = \"< 50\"\nname = \"space\"\n\
             [[check]]\nmetric = \"net.rx_rate\"\nwarn = \"> 1KB/s\"\n\
             [[check]]\nmetric = \"net.tx_rate\"\nwarn = 1000000\n\
             [[check]]\nmetric = \"net.drop_rate\"\nwarn = 0\n\
             [[check]]\nmetric = \"net.error_rate\"\nwarn = 0\nexclude = \"lo*\"\n",
        );
        let mut s = disk_sample(t(30), 60);
        if let Some(sys) = &mut s.system {
            sys.cpu_pct = 75.0;
            sys.load = Some([8.0, 1.0, 1.0]);
            sys.mem_avail = 50;
        }
        let net = |iface: &str, rx: Option<u64>, drops: Option<u64>| NetRow {
            time: t(30),
            iface: iface.into(),
            rx_bytes: rx,
            tx_bytes: Some(30),
            rx_packets: None,
            tx_packets: None,
            rx_errors: Some(3),
            tx_errors: None,
            rx_dropped: drops,
            tx_dropped: None,
        };
        s.net = vec![net("en0", Some(61440), Some(30)), net("lo9", None, None)];
        let mut ev = Evaluator::new(&c, t(0).timestamp, Duration::ZERO, Duration::from_secs(30));
        let e = ev.evaluate(&s, &[], None, &[], &[]);
        let got: Vec<(&str, Level, &str)> = e
            .statuses
            .iter()
            .map(|s| (s.item.as_str(), s.level, s.message.as_str()))
            .collect();
        let load = if cfg!(windows) {
            None
        } else {
            Some(("", Level::Warn, "load 2 per core (over 1)"))
        };
        let mut want = vec![("", Level::Warn, "CPU 75% (over 50%)")];
        want.extend(load);
        want.extend([
            ("", Level::Warn, "memory available 50% (under 60%)"),
            ("", Level::Error, "memory available 50 B (under 1.0 KiB)"),
            // No swap: no item.
            (
                "/data",
                Level::Error,
                "space: /data disk 40 B free (under 50 B)",
            ),
            (
                "en0",
                Level::Warn,
                "en0 receiving 2.0 KiB/s (over 1.0 KiB/s)",
            ),
            // lo9 has no rx amount (as in a first sample): no item.
            ("en0", Level::Ok, "en0 sending 1 B/s"),
            ("lo9", Level::Ok, "lo9 sending 1 B/s"),
            ("en0", Level::Warn, "en0 dropping 1 packets/s (over 0/s)"),
            ("lo9", Level::Ok, "lo9 0.1 errors/s"),
        ]);
        // drop_rate: lo9 has no drop counts, so no item; error_rate excludes lo*.
        want.retain(|w| *w != ("lo9", Level::Ok, "lo9 0.1 errors/s"));
        want.push(("en0", Level::Warn, "en0 0.1 errors/s (over 0/s)"));
        assert_eq!(got, want);
        // With host stats off, host, disk, and net checks have no items.
        s.system = None;
        assert!(ev.evaluate(&s, &[], None, &[], &[]).statuses.is_empty());
    }

    #[test]
    fn service_metrics_and_names() {
        let services = [svc("WEB", false), svc("DB", false)];
        let c = checks(
            "[[check]]\nmetric = \"service.cpu_pct\"\nwarn = 50\nmatch = \"*\"\n\
             [[check]]\nmetric = \"service.rss\"\nerror = \"> 1MB\"\nname = \"memory\"\n\
             [[check]]\nmetric = \"service.running\"\nmatch = [\"WEB\", \"GONE\"]\nerror = false\n",
        );
        let mut ev = Evaluator::new(&c, t(0).timestamp, Duration::ZERO, Duration::from_secs(30));
        let mut s = svc_sample(t(30), &[("WEB", Some(1)), ("DB", None)]);
        s.services[0].cpu_pct = Some(150.0);
        s.services[0].rss = Some(2 * 1024 * 1024);
        let e = ev.evaluate(&s, &services, None, &[], &[]);
        let got: Vec<(&str, &str, Level, &str)> = e
            .statuses
            .iter()
            .map(|s| {
                (
                    s.label.as_str(),
                    s.item.as_str(),
                    s.level,
                    s.message.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                // A stopped service has no CPU or memory to judge.
                (
                    "service.cpu_pct",
                    "WEB",
                    Level::Warn,
                    "WEB CPU 150% (over 50%)"
                ),
                (
                    "memory",
                    "WEB",
                    Level::Error,
                    "memory: WEB memory 2.0 MiB (over 1.0 MiB)"
                ),
                ("service.running", "WEB", Level::Ok, "WEB running"),
                // A service named exactly but not configured is an error.
                ("service.running", "GONE", Level::Error, "GONE not found"),
                // The built-in check covers what the [[check]] does not.
                ("service.running", "DB", Level::Error, "DB not running"),
            ]
        );
        assert_eq!(e.worst(), Level::Error);
        assert_eq!(e.changes.len(), 5);
        assert!(e.changes.iter().all(|c| c.from.is_none()));
    }

    #[test]
    fn levels_and_thresholds() {
        assert_eq!(Level::parse("warn"), Some(Level::Warn));
        assert_eq!(Level::parse("WARN"), None);
        assert!(Level::Ok < Level::Warn && Level::Warn < Level::Error);
        assert_eq!(level_name(None), "unknown");
        assert_eq!(Level::Error.upper(), "ERROR");
        for m in Metric::ALL {
            assert_eq!(Metric::parse(m.name()), Some(*m));
        }
        let c = &checks("[[check]]\nmetric = \"cpu.pct\"\nwarn = 80\nerror = 95\n")[0];
        assert_eq!(c.threshold_for(Level::Ok).unwrap().value, 80.0);
        assert_eq!(c.threshold_for(Level::Warn).unwrap().value, 80.0);
        assert_eq!(c.threshold_for(Level::Error).unwrap().value, 95.0);
        assert!(
            err("[[check]]\nmetric = \"cpu.pct\"\nwarn = \"> 80\"\nerror = \"< 95\"\n")
                .contains("same direction")
        );
        assert!(
            err("[[check]]\nmetric = \"cpu.pct\"\nwarn = 80\nwarn_clear = \"< 70\"\n")
                .contains("same direction as warn")
        );
        assert!(
            err("[[check]]\nmetric = \"cpu.pct\"\nwarn = \"lots\"\n").contains("is not a number")
        );
        assert!(err("[[check]]\nmetric = \"cpu.pct\"\nwarn = [1]\n").contains("expected a number"));
        assert!(
            err("[[check]]\nmetric = \"service.restarts\"\nwarn = 1\nwindow = \"0s\"\n")
                .contains("must be more than 0s")
        );
        // Errors point at the field.
        assert!(
            err("[[check]]\nmetric = \"cpu.pct\"\nwarn = 90\nerror = 80\n")
                .starts_with("monitor.toml:4:9: ")
        );
    }

    fn job(name: &str, failed: Option<Level>, runtime: Level, skipped: Level) -> JobItem {
        let fact = |level: Level, text: &str| Fact {
            level,
            value: Some(1.0),
            threshold: None,
            text: format!("job {name} {text}"),
        };
        JobItem {
            name: name.into(),
            failed: failed.map(|l| fact(l, "failed (exit 1)")),
            runtime: Some(fact(runtime, "ran 21m 00s (max 15m)")),
            skipped: Some(fact(skipped, "not skipped")),
        }
    }

    #[test]
    fn builtin_job_checks() {
        let mut ev = Evaluator::new(&[], t(0).timestamp, Duration::ZERO, Duration::from_secs(30));
        let s = disk_sample(t(30), 10);
        let jobs = [
            job("ARCHIVE", Some(Level::Error), Level::Warn, Level::Ok),
            job("NEW", None, Level::Ok, Level::Ok),
        ];
        let e = ev.evaluate(&s, &[], None, &jobs, &[]);
        let got: Vec<(String, &str, Level)> = e
            .statuses
            .iter()
            .filter(|s| s.metric.scope() == Scope::Job)
            .map(|s| (s.item.clone(), s.metric.name(), s.level))
            .collect();
        assert_eq!(
            got,
            [
                ("ARCHIVE".into(), "job.failed", Level::Error),
                ("ARCHIVE".into(), "job.runtime", Level::Warn),
                ("NEW".into(), "job.runtime", Level::Ok),
                ("ARCHIVE".into(), "job.skipped", Level::Ok),
                ("NEW".into(), "job.skipped", Level::Ok),
            ]
        );
        let failed = e
            .statuses
            .iter()
            .find(|s| s.metric == Metric::JobFailed)
            .unwrap();
        assert_eq!(failed.message, "job ARCHIVE failed (exit 1)");
        assert_eq!(e.worst(), Level::Error);
    }

    #[test]
    fn job_checks_from_config() {
        let c = checks(
            "[[check]]\nmetric = \"job.failed\"\nmatch = \"FLAKY\"\nwarn = true\n\
             [[check]]\nmetric = \"job.skipped\"\nexclude = \"*\"\n",
        );
        assert_eq!(c[0].warn.unwrap().value, 0.5);
        assert!(c[0].error.is_none());
        assert_eq!(c[1].error.unwrap().value, 0.5);
        let mut ev = Evaluator::new(&c, t(0).timestamp, Duration::ZERO, Duration::from_secs(30));
        let jobs = [
            job("FLAKY", Some(Level::Error), Level::Ok, Level::Error),
            job("OTHER", Some(Level::Error), Level::Ok, Level::Error),
        ];
        let e = ev.evaluate(&disk_sample(t(30), 10), &[], None, &jobs, &[]);
        let level = |item: &str, m: Metric| {
            e.statuses
                .iter()
                .find(|s| s.item == item && s.metric == m)
                .map(|s| s.level)
        };
        // A warn-only check caps FLAKY at warn; OTHER keeps the built-in.
        assert_eq!(level("FLAKY", Metric::JobFailed), Some(Level::Warn));
        assert_eq!(level("OTHER", Metric::JobFailed), Some(Level::Error));
        // exclude = "*" takes every job out of job.skipped.
        assert_eq!(level("FLAKY", Metric::JobSkipped), None);
        assert_eq!(level("OTHER", Metric::JobSkipped), None);

        assert!(
            err("[[check]]\nmetric = \"job.runtime\"\nerror = 60\n")
                .contains("takes no thresholds")
        );
        assert!(
            err("[[check]]\nmetric = \"job.failed\"\nwarn = true\nerror = true\n")
                .contains("not both")
        );
        assert!(err("[[check]]\nmetric = \"job.failed\"\nerror = 1\n").contains("takes only true"));
        // A job.runtime check with no thresholds is fine (it sets match, name, ...).
        checks("[[check]]\nmetric = \"job.runtime\"\nmatch = \"A\"\nnotify_grace = \"5m\"\n");
    }
}
