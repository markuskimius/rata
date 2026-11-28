//! Notifiers and the heartbeat.
//!
//! A `[[notify]]` runs a command when check levels change, as its `on`
//! list says, once a change has lasted its `notify_grace`. Every change
//! that is due in one sample goes to one run. The command gets the batch on
//! stdin (JSON, text, or a mail message) and in `RATA_ALERT_*` environment
//! variables. Commands run directly, never through a shell, off the
//! sampling loop, and their output goes to the monitor's log.
//!
//! The `[heartbeat]` runs a command on its own timer, with `RATA_STATUS`
//! set to the system status, so a service outside the machine notices when
//! the pings stop.

use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use serde::Deserialize;
use serde_json::json;
use toml::Spanned;

use super::check::{Change, Evaluation, Invalid, Level, duration_field, level_name};
use crate::datetime::RataTime;
use crate::error::Result;

/// The default `timeout` of a notifier.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// The longest subject the automatic summary aims for.
pub const SUBJECT_WIDTH: usize = 78;

/// The default subject template.
pub const DEFAULT_SUBJECT: &str = "{level} {host}: {summary}";

const PLACEHOLDERS: [&str; 5] = ["level", "status", "host", "summary", "count"];

/// Which changes run a notifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnRule {
    /// Entering this level from any other (including `unknown`).
    Into(Level),
    /// Exactly this change; `None` is `unknown`.
    Change(Option<Level>, Level),
}

impl OnRule {
    fn parse(s: &str) -> std::result::Result<OnRule, String> {
        let level = |t: &str| {
            Level::parse(t.trim()).ok_or_else(|| {
                format!(
                    "'{}' is not a level (expected ok, warn, or error)",
                    t.trim()
                )
            })
        };
        match s.split_once("->") {
            None => Ok(OnRule::Into(level(s)?)),
            Some((from, to)) => {
                let from = match from.trim() {
                    "unknown" => None,
                    f => Some(level(f)?),
                };
                let to = level(to)?;
                if from == Some(to) {
                    return Err(format!("'{s}' is not a change"));
                }
                Ok(OnRule::Change(from, to))
            }
        }
    }

    fn matches(&self, from: Option<Level>, to: Level) -> bool {
        match *self {
            OnRule::Into(l) => l == to,
            OnRule::Change(f, t) => f == from && t == to,
        }
    }
}

/// What a notifier's command gets on stdin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// A JSON document.
    Json,
    /// Readable lines.
    Text,
    /// `text` with mail headers first, for `sendmail <address>`.
    Mail,
}

/// One `[[notify]]`, validated.
#[derive(Debug, Clone, PartialEq)]
pub struct Notifier {
    /// Which changes run it.
    pub on: Vec<OnRule>,
    /// How long a change must last before it runs.
    pub notify_grace: Duration,
    /// The program and its arguments.
    pub command: Vec<String>,
    /// What goes to stdin.
    pub input: Input,
    /// How long the command may run before it is killed.
    pub timeout: Duration,
    /// The subject template.
    pub subject: String,
}

impl Notifier {
    fn wants(&self, from: Option<Level>, to: Level) -> bool {
        // A healthy start is always silent.
        !(from.is_none() && to == Level::Ok) && self.on.iter().any(|r| r.matches(from, to))
    }
}

/// The `[heartbeat]`, validated.
#[derive(Debug, Clone, PartialEq)]
pub struct Heartbeat {
    /// Time between runs.
    pub every: Duration,
    /// The program and its arguments.
    pub command: Vec<String>,
    /// How long the command may run before it is killed.
    pub timeout: Duration,
}

/// A `[[notify]]` as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawNotifier {
    command: Spanned<Vec<String>>,
    on: Option<Spanned<Vec<String>>>,
    notify_grace: Option<Spanned<String>>,
    input: Option<Spanned<String>>,
    timeout: Option<Spanned<String>>,
    subject: Option<Spanned<String>>,
}

fn command_field(v: &Spanned<Vec<String>>, invalid: Invalid) -> Result<Vec<String>> {
    if v.get_ref().first().is_none_or(|p| p.is_empty()) {
        return Err(invalid(
            v.span().start,
            "command: needs a program, as a list such as [\"/usr/sbin/sendmail\", \"ops@example.com\"]"
                .into(),
        ));
    }
    Ok(v.get_ref().clone())
}

fn timeout_field(
    v: &Option<Spanned<String>>,
    default: Duration,
    invalid: Invalid,
) -> Result<Duration> {
    match v {
        None => Ok(default),
        Some(v) => {
            let d = duration_field(v, "timeout", invalid)?;
            if d.is_zero() {
                return Err(invalid(
                    v.span().start,
                    "timeout: must be more than 0s".into(),
                ));
            }
            Ok(d)
        }
    }
}

impl RawNotifier {
    pub(super) fn validate(self, invalid: Invalid) -> Result<Notifier> {
        let command = command_field(&self.command, invalid)?;
        let on = match &self.on {
            None => vec![
                OnRule::Into(Level::Warn),
                OnRule::Into(Level::Error),
                OnRule::Into(Level::Ok),
            ],
            Some(v) => {
                if v.get_ref().is_empty() {
                    return Err(invalid(
                        v.span().start,
                        "on: needs at least one change".into(),
                    ));
                }
                v.get_ref()
                    .iter()
                    .map(|s| {
                        OnRule::parse(s).map_err(|e| invalid(v.span().start, format!("on: {e}")))
                    })
                    .collect::<Result<Vec<_>>>()?
            }
        };
        let notify_grace = match &self.notify_grace {
            Some(v) => duration_field(v, "notify_grace", invalid)?,
            None => Duration::ZERO,
        };
        let input = match &self.input {
            None => Input::Json,
            Some(v) => match v.get_ref().as_str() {
                "json" => Input::Json,
                "text" => Input::Text,
                "mail" => Input::Mail,
                other => {
                    return Err(invalid(
                        v.span().start,
                        format!("input: '{other}' is not json, text, or mail"),
                    ));
                }
            },
        };
        let timeout = timeout_field(&self.timeout, DEFAULT_TIMEOUT, invalid)?;
        let subject = match &self.subject {
            None => DEFAULT_SUBJECT.to_string(),
            Some(v) => {
                check_template(v.get_ref())
                    .map_err(|e| invalid(v.span().start, format!("subject: {e}")))?;
                v.get_ref().clone()
            }
        };
        Ok(Notifier {
            on,
            notify_grace,
            command,
            input,
            timeout,
            subject,
        })
    }
}

/// A `[heartbeat]` as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawHeartbeat {
    every: Spanned<String>,
    command: Spanned<Vec<String>>,
    timeout: Option<Spanned<String>>,
}

impl RawHeartbeat {
    pub(super) fn validate(self, invalid: Invalid) -> Result<Heartbeat> {
        let every = duration_field(&self.every, "every", invalid)?;
        if every < Duration::from_secs(1) {
            return Err(invalid(
                self.every.span().start,
                "every: must be 1s or more".into(),
            ));
        }
        let command = command_field(&self.command, invalid)?;
        let timeout = timeout_field(&self.timeout, every.min(DEFAULT_TIMEOUT), invalid)?;
        Ok(Heartbeat {
            every,
            command,
            timeout,
        })
    }
}

fn check_template(t: &str) -> std::result::Result<(), String> {
    let mut rest = t;
    while let Some(i) = rest.find('{') {
        let after = &rest[i + 1..];
        let Some(j) = after.find('}') else {
            return Err("a { has no matching }".into());
        };
        let name = &after[..j];
        if !PLACEHOLDERS.contains(&name) {
            return Err(format!(
                "unknown placeholder {{{name}}} (expected {})",
                PLACEHOLDERS.map(|p| format!("{{{p}}}")).join(", ")
            ));
        }
        rest = &after[j + 1..];
    }
    Ok(())
}

fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (k, v) in values {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

/// A change in a batch, with when the level changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Due {
    /// The level the notifier last acted on, and the new one.
    pub change: Change,
    /// When the item first left the old level.
    pub since: RataTime,
}

/// One notifier run's content.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// The host name (or `host` from `monitor.toml`).
    pub host: String,
    /// `$RATA`.
    pub rata: String,
    /// The sample time.
    pub time: RataTime,
    /// The system status now.
    pub status: Level,
    /// Whether this is `rata mon --test-notify`.
    pub test: bool,
    /// The changes, worst first.
    pub changes: Vec<Due>,
}

impl Message {
    /// A message for `changes`, sorted worst first, then in config order.
    pub fn new(
        host: &str,
        rata: &str,
        time: RataTime,
        status: Level,
        mut changes: Vec<Due>,
    ) -> Self {
        changes.sort_by_key(|d| {
            (
                std::cmp::Reverse(d.change.status.level),
                d.change.status.check,
            )
        });
        Message {
            host: host.into(),
            rata: rata.into(),
            time,
            status,
            test: false,
            changes,
        }
    }

    /// The message `rata mon --test-notify` sends.
    pub fn test(host: &str, rata: &str, status: Level) -> Self {
        Message {
            host: host.into(),
            rata: rata.into(),
            time: RataTime::now(),
            status,
            test: true,
            changes: Vec::new(),
        }
    }

    /// The worst new level, or `TEST`.
    pub fn level_word(&self) -> &'static str {
        if self.test {
            return "TEST";
        }
        self.changes
            .iter()
            .map(|d| d.change.status.level)
            .max()
            .unwrap_or(Level::Ok)
            .upper()
    }

    /// Whether every change is a problem found by the first sample after a
    /// start.
    fn at_start(&self) -> bool {
        !self.changes.is_empty()
            && self
                .changes
                .iter()
                .all(|d| d.change.from.is_none() && d.change.status.level != Level::Ok)
    }

    fn part(&self, d: &Due, alone: bool, at_start: bool) -> String {
        let s = &d.change.status;
        if s.level == Level::Ok {
            format!("{}, recovered", s.short)
        } else if at_start {
            s.short.clone()
        } else if d.change.from.is_none() {
            format!("{} (at monitor start)", s.short)
        } else if alone {
            s.message.clone()
        } else {
            s.short.clone()
        }
    }

    /// The automatic summary, fitted to `width` characters.
    pub fn summary(&self, width: usize) -> String {
        if self.test {
            return "rata notifier test".into();
        }
        let worst = self
            .changes
            .iter()
            .map(|d| d.change.status.level)
            .max()
            .unwrap_or(Level::Ok);
        let at_start = self.at_start();
        let still = if self.status > worst {
            format!(" (system still {})", self.status.upper())
        } else if at_start {
            " (at monitor start)".to_string()
        } else {
            String::new()
        };
        let alone = self.changes.len() == 1;
        let parts: Vec<String> = self
            .changes
            .iter()
            .map(|d| self.part(d, alone, at_start))
            .collect();
        let budget = width.saturating_sub(still.chars().count()).max(20);
        let mut out = String::new();
        for (i, p) in parts.iter().enumerate() {
            let more = parts.len() - i - 1;
            let tail = if more > 0 {
                format!(", +{more} more")
            } else {
                String::new()
            };
            let candidate = if out.is_empty() {
                p.clone()
            } else {
                format!("{out}, {p}")
            };
            if i > 0 && candidate.chars().count() + tail.chars().count() > budget {
                out.push_str(&format!(", +{} more", parts.len() - i));
                break;
            }
            out = candidate;
        }
        out + &still
    }

    /// The subject, from `template`.
    pub fn subject(&self, template: &str) -> String {
        let level = self.level_word();
        let status = self.status.upper();
        let count = self.changes.len().to_string();
        let base = [
            ("level", level),
            ("status", status),
            ("host", self.host.as_str()),
            ("count", count.as_str()),
        ];
        let empty = fill(template, &[base.as_slice(), &[("summary", "")]].concat());
        let summary = self.summary(SUBJECT_WIDTH.saturating_sub(empty.chars().count()));
        fill(
            template,
            &[base.as_slice(), &[("summary", summary.as_str())]].concat(),
        )
    }

    /// The JSON document.
    pub fn json(&self) -> String {
        let changes: Vec<serde_json::Value> = self
            .changes
            .iter()
            .map(|d| {
                let s = &d.change.status;
                json!({
                    "check": s.label,
                    "metric": s.metric.name(),
                    "item": s.item,
                    "from": level_name(d.change.from),
                    "to": s.level,
                    "value": s.value,
                    "threshold": s.threshold.map(|t| t.value),
                    "message": s.message,
                    "since": d.since,
                })
            })
            .collect();
        let doc = json!({
            "host": self.host,
            "rata": self.rata,
            "time": self.time,
            "status": self.status,
            "test": self.test,
            "changes": changes,
        });
        serde_json::to_string_pretty(&doc).expect("JSON is serializable") + "\n"
    }

    /// The readable body.
    pub fn text(&self, subject: &str) -> String {
        let mut s = format!("{subject}\n\n");
        if self.test {
            s.push_str("This is a test notification from rata mon --test-notify.\n");
        }
        for d in &self.changes {
            let st = &d.change.status;
            s.push_str(&format!(
                "{:<5}  {}   (was {}, since {})\n",
                st.level.upper(),
                st.message,
                level_name(d.change.from),
                d.since
            ));
        }
        s.push_str(&format!(
            "\nSystem status: {}\nHost: {}\nRATA: {}\nTime: {}\n",
            self.status.upper(),
            self.host,
            self.rata,
            self.time
        ));
        s
    }

    /// What `input` sends on stdin.
    pub fn input(&self, input: Input, subject: &str) -> String {
        match input {
            Input::Json => self.json(),
            Input::Text => self.text(subject),
            Input::Mail => format!(
                "Subject: {subject}\nMIME-Version: 1.0\nContent-Type: text/plain; charset=utf-8\n\n{}",
                self.text(subject)
            ),
        }
    }

    /// The `RATA_ALERT_*` environment variables.
    pub fn env(&self, subject: &str) -> Vec<(String, String)> {
        [
            ("RATA_ALERT_STATUS", self.status.as_str().to_string()),
            ("RATA_ALERT_LEVEL", self.level_word().to_ascii_lowercase()),
            ("RATA_ALERT_COUNT", self.changes.len().to_string()),
            ("RATA_ALERT_SUBJECT", subject.to_string()),
            ("RATA_ALERT_HOST", self.host.clone()),
            (
                "RATA_ALERT_TEST",
                if self.test { "1" } else { "0" }.to_string(),
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
    }
}

#[derive(Debug, Default)]
struct Remembered {
    level: Option<Level>,
    away_since: Option<Timestamp>,
}

/// One notifier's memory of the levels it last acted on.
#[derive(Debug, Default)]
pub struct Tracker {
    items: HashMap<(usize, String), Remembered>,
}

impl Tracker {
    /// The changes that are due for `n` after `eval`, at `now`. `graces`
    /// gives each check's `notify_grace` override, by check index.
    pub fn due(
        &mut self,
        n: &Notifier,
        eval: &Evaluation,
        graces: &[Option<Duration>],
        now: RataTime,
    ) -> Vec<Due> {
        let mut out = Vec::new();
        for s in &eval.statuses {
            let r = self.items.entry((s.check, s.item.clone())).or_default();
            if r.level == Some(s.level) {
                r.away_since = None;
                continue;
            }
            let grace = graces
                .get(s.check)
                .copied()
                .flatten()
                .unwrap_or(n.notify_grace);
            let since = *r.away_since.get_or_insert(now.timestamp);
            if now.timestamp.duration_since(since).as_secs_f64() < grace.as_secs_f64() {
                continue;
            }
            let from = r.level.replace(s.level);
            r.away_since = None;
            if n.wants(from, s.level) {
                out.push(Due {
                    change: Change {
                        from,
                        status: s.clone(),
                    },
                    since: RataTime::from_timestamp(since),
                });
            }
        }
        out
    }
}

/// How a command run ended.
pub fn run_command(
    command: &[String],
    stdin: Option<&str>,
    env: &[(String, String)],
    timeout: Duration,
    capture: bool,
) -> std::result::Result<(), String> {
    let mut cmd = Command::new(&command[0]);
    cmd.args(&command[1..])
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    if capture {
        cmd.stdout(Stdio::null()).stderr(Stdio::piped());
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("cannot run {}: {e}", command[0]))?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let text = text.to_string();
        // Write from a thread, so a command that does not read stdin
        // cannot block us.
        thread::spawn(move || {
            let _ = pipe.write_all(text.as_bytes());
        });
    }
    let stderr = child.stderr.take().map(|mut e| {
        thread::spawn(move || {
            let mut s = String::new();
            let _ = std::io::Read::read_to_string(&mut e, &mut s);
            s
        })
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "timed out after {}",
                    super::format::short_duration(timeout)
                ));
            }
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(format!("cannot wait for {}: {e}", command[0])),
        }
    };
    let err = stderr
        .and_then(|h| h.join().ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        let why = match status.code() {
            Some(c) => format!("exited with status {c}"),
            None => "was killed by a signal".to_string(),
        };
        Err(if err.is_empty() {
            why
        } else {
            format!("{why}: {err}")
        })
    }
}

struct Job {
    stdin: String,
    env: Vec<(String, String)>,
    count: usize,
}

/// Runs each notifier's batches in order, off the sampling loop.
pub struct Dispatcher {
    notifiers: Vec<(Notifier, Tracker, Sender<Job>)>,
    graces: Vec<Option<Duration>>,
    host: String,
    rata: String,
}

impl Dispatcher {
    /// Start a worker for each notifier. `graces` gives each check's
    /// `notify_grace` override, by check index; `log` writes a line to the
    /// monitor's log.
    pub fn new(
        notifiers: &[Notifier],
        graces: Vec<Option<Duration>>,
        host: String,
        rata: String,
        log: fn(&str),
    ) -> Self {
        let notifiers = notifiers
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let (tx, rx) = mpsc::channel::<Job>();
                let worker = n.clone();
                thread::spawn(move || {
                    for job in rx {
                        let what = format!(
                            "notify {} ({}): {} change{}",
                            i + 1,
                            worker.command[0],
                            job.count,
                            if job.count == 1 { "" } else { "s" }
                        );
                        match run_command(
                            &worker.command,
                            Some(&job.stdin),
                            &job.env,
                            worker.timeout,
                            false,
                        ) {
                            Ok(()) => log(&format!("{what} sent")),
                            Err(e) => log(&format!("{what} failed: {e}")),
                        }
                    }
                });
                (n.clone(), Tracker::default(), tx)
            })
            .collect();
        Dispatcher {
            notifiers,
            graces,
            host,
            rata,
        }
    }

    /// Queue a run for every notifier that has changes due after `eval`.
    pub fn notify(&mut self, eval: &Evaluation, status: Level, now: RataTime) {
        for (n, tracker, tx) in &mut self.notifiers {
            let due = tracker.due(n, eval, &self.graces, now);
            if due.is_empty() {
                continue;
            }
            let count = due.len();
            let msg = Message::new(&self.host, &self.rata, now, status, due);
            let subject = msg.subject(&n.subject);
            let _ = tx.send(Job {
                stdin: msg.input(n.input, &subject),
                env: msg.env(&subject),
                count,
            });
        }
    }
}

/// The system status the heartbeat reports, shared with the sampling loop.
#[derive(Debug, Clone, Default)]
pub struct SharedStatus(Arc<AtomicU8>);

const NO_STATUS: u8 = 0;

impl SharedStatus {
    /// Set the status.
    pub fn set(&self, l: Level) {
        self.0.store(l as u8 + 1, Ordering::Relaxed);
    }

    /// The status, once the first sample has set it.
    pub fn get(&self) -> Option<Level> {
        match self.0.load(Ordering::Relaxed) {
            NO_STATUS => None,
            n => Level::ALL.get(n as usize - 1).copied(),
        }
    }
}

/// Run the heartbeat until `stop()` is true: first right after the first
/// sample, then every `every`. A run that is still going when the next is
/// due makes that one skip. Failures are logged when they start and stop.
pub fn heartbeat(hb: Heartbeat, status: SharedStatus, stop: fn() -> bool, log: fn(&str)) {
    thread::spawn(move || {
        let mut failing = false;
        let mut next: Option<Instant> = None;
        loop {
            if stop() {
                return;
            }
            let ready = match (status.get(), next) {
                (None, _) => false,
                (Some(_), None) => true,
                (Some(_), Some(t)) => Instant::now() >= t,
            };
            if !ready {
                thread::sleep(Duration::from_millis(100));
                continue;
            }
            let started = Instant::now();
            let level = status.get().unwrap_or(Level::Ok);
            let env = vec![("RATA_STATUS".to_string(), level.as_str().to_string())];
            match run_command(&hb.command, None, &env, hb.timeout, true) {
                Ok(()) if failing => {
                    failing = false;
                    log("heartbeat working again");
                }
                Ok(()) => {}
                Err(e) if !failing => {
                    failing = true;
                    log(&format!("heartbeat ({}) failed: {e}", hb.command[0]));
                }
                Err(_) => {}
            }
            // Skip any runs that came due while this one was going.
            let mut t = next.unwrap_or(started) + hb.every;
            while t <= Instant::now() {
                t += hb.every;
            }
            next = Some(t);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::MonitorConfig;
    use crate::monitor::check::{Evaluator, ItemStatus, Metric, Threshold};

    fn cfg(text: &str) -> MonitorConfig {
        MonitorConfig::parse(text, std::path::Path::new("monitor.toml")).unwrap()
    }

    fn t(secs: i64) -> RataTime {
        RataTime::from_timestamp(Timestamp::from_second(1_790_000_000 + secs).unwrap())
    }

    fn status(check: usize, item: &str, level: Level) -> ItemStatus {
        let (metric, short) = match item {
            "WEB" | "DB" => (Metric::ServiceRunning, format!("{item} not running")),
            _ => (Metric::DiskUsedPct, format!("{item} disk 96% full")),
        };
        let short = if level == Level::Ok && metric == Metric::DiskUsedPct {
            format!("{item} disk 74% full")
        } else if level == Level::Ok {
            format!("{item} running")
        } else {
            short
        };
        let message = if metric == Metric::DiskUsedPct && level != Level::Ok {
            format!("{short} (over 95%)")
        } else {
            short.clone()
        };
        ItemStatus {
            check,
            label: metric.name().into(),
            metric,
            item: item.into(),
            level,
            value: Some(96.0),
            threshold: Some(Threshold {
                above: true,
                value: 95.0,
            }),
            short,
            message,
        }
    }

    fn eval(statuses: Vec<ItemStatus>) -> Evaluation {
        Evaluation {
            statuses,
            changes: Vec::new(),
        }
    }

    fn due_names(d: &[Due]) -> Vec<String> {
        d.iter()
            .map(|d| {
                format!(
                    "{} {}->{}",
                    d.change.status.item,
                    level_name(d.change.from),
                    d.change.status.level
                )
            })
            .collect()
    }

    #[test]
    fn config() {
        let c = cfg(
            "[[notify]]\ncommand = [\"sendmail\", \"a@b\"]\non = [\"error\", \"unknown->warn\"]\ninput = \"mail\"\nnotify_grace = \"2m\"\nsubject = \"[prod] {level} {summary}\"\n\
             [heartbeat]\nevery = \"30s\"\ncommand = [\"curl\", \"https://x\"]\n",
        );
        let n = &c.notifiers[0];
        assert_eq!(
            n.on,
            [
                OnRule::Into(Level::Error),
                OnRule::Change(None, Level::Warn)
            ]
        );
        assert_eq!(n.input, Input::Mail);
        assert_eq!(n.notify_grace, Duration::from_secs(120));
        assert_eq!(n.timeout, DEFAULT_TIMEOUT);
        let hb = c.heartbeat.unwrap();
        assert_eq!(hb.every, Duration::from_secs(30));
        assert_eq!(hb.timeout, Duration::from_secs(30));
        let d = cfg("[[notify]]\ncommand = [\"x\"]\n");
        assert_eq!(d.notifiers[0].on.len(), 3);
        assert_eq!(d.notifiers[0].subject, DEFAULT_SUBJECT);

        let err = |t: &str| {
            MonitorConfig::parse(t, std::path::Path::new("monitor.toml"))
                .unwrap_err()
                .to_string()
        };
        assert!(err("[[notify]]\ncommand = []\n").contains("command: needs a program"));
        assert!(
            err("[[notify]]\ncommand = [\"x\"]\non = [\"bad\"]\n").contains("'bad' is not a level")
        );
        assert!(
            err("[[notify]]\ncommand = [\"x\"]\non = [\"ok->ok\"]\n").contains("is not a change")
        );
        assert!(
            err("[[notify]]\ncommand = [\"x\"]\ninput = \"xml\"\n")
                .contains("not json, text, or mail")
        );
        assert!(
            err("[[notify]]\ncommand = [\"x\"]\nsubject = \"{lvl}\"\n")
                .contains("unknown placeholder {lvl}")
        );
        assert!(
            err("[heartbeat]\nevery = \"0s\"\ncommand = [\"x\"]\n")
                .contains("every: must be 1s or more")
        );
    }

    #[test]
    fn on_rules_and_grace() {
        let n = &cfg("[[notify]]\ncommand = [\"x\"]\non = [\"error\"]\nnotify_grace = \"60s\"\n")
            .notifiers[0];
        let mut tr = Tracker::default();
        // A healthy start is silent; the remembered level becomes ok.
        assert!(
            tr.due(n, &eval(vec![status(0, "/data", Level::Ok)]), &[None], t(0))
                .is_empty()
        );
        assert!(
            tr.due(
                n,
                &eval(vec![status(0, "/data", Level::Ok)]),
                &[None],
                t(60)
            )
            .is_empty()
        );
        // A change that reverts within the grace is never notified.
        assert!(
            tr.due(
                n,
                &eval(vec![status(0, "/data", Level::Error)]),
                &[None],
                t(90)
            )
            .is_empty()
        );
        assert!(
            tr.due(
                n,
                &eval(vec![status(0, "/data", Level::Ok)]),
                &[None],
                t(120)
            )
            .is_empty()
        );
        // One that lasts is, once.
        assert!(
            tr.due(
                n,
                &eval(vec![status(0, "/data", Level::Warn)]),
                &[None],
                t(150)
            )
            .is_empty()
        );
        let d = tr.due(
            n,
            &eval(vec![status(0, "/data", Level::Error)]),
            &[None],
            t(210),
        );
        assert_eq!(due_names(&d), ["/data ok->error"]);
        assert_eq!(d[0].since, t(150));
        assert!(
            tr.due(
                n,
                &eval(vec![status(0, "/data", Level::Error)]),
                &[None],
                t(240)
            )
            .is_empty()
        );
        // A per-check override wins; changes on filters out still count.
        let graces = [Some(Duration::ZERO)];
        assert!(
            tr.due(
                n,
                &eval(vec![status(0, "/data", Level::Warn)]),
                &graces,
                t(270)
            )
            .is_empty()
        );
        let d = tr.due(
            n,
            &eval(vec![status(0, "/data", Level::Error)]),
            &graces,
            t(300),
        );
        assert_eq!(due_names(&d), ["/data warn->error"]);
    }

    #[test]
    fn start_changes_and_pairs() {
        let n = &cfg("[[notify]]\ncommand = [\"x\"]\non = [\"ok->error\", \"warn->error\"]\n")
            .notifiers[0];
        let mut tr = Tracker::default();
        assert!(
            tr.due(
                n,
                &eval(vec![status(0, "/data", Level::Error)]),
                &[None],
                t(0)
            )
            .is_empty()
        );
        let n = &cfg("[[notify]]\ncommand = [\"x\"]\non = [\"error\"]\n").notifiers[0];
        let mut tr = Tracker::default();
        let d = tr.due(
            n,
            &eval(vec![status(0, "/data", Level::Error)]),
            &[None],
            t(0),
        );
        assert_eq!(due_names(&d), ["/data unknown->error"]);
    }

    fn msg(changes: Vec<(Option<Level>, ItemStatus)>, status: Level) -> Message {
        Message::new(
            "web1",
            "/srv/rata",
            t(0),
            status,
            changes
                .into_iter()
                .map(|(from, s)| Due {
                    change: Change { from, status: s },
                    since: t(0),
                })
                .collect(),
        )
    }

    #[test]
    fn subjects() {
        let s = |m: Message| m.subject(DEFAULT_SUBJECT);
        assert_eq!(
            s(msg(
                vec![(Some(Level::Warn), status(0, "/data", Level::Error))],
                Level::Error
            )),
            "ERROR web1: /data disk 96% full (over 95%)"
        );
        assert_eq!(
            s(msg(
                vec![
                    (Some(Level::Ok), status(1, "/data", Level::Error)),
                    (Some(Level::Ok), status(0, "WEB", Level::Error)),
                ],
                Level::Error
            )),
            "ERROR web1: WEB not running, /data disk 96% full"
        );
        assert_eq!(
            s(msg(
                vec![(Some(Level::Error), status(0, "/data", Level::Ok))],
                Level::Ok
            )),
            "OK web1: /data disk 74% full, recovered"
        );
        assert_eq!(
            s(msg(
                vec![(Some(Level::Error), status(0, "/data", Level::Ok))],
                Level::Error
            )),
            "OK web1: /data disk 74% full, recovered (system still ERROR)"
        );
        assert_eq!(
            s(msg(
                vec![(None, status(0, "/data", Level::Error))],
                Level::Error
            )),
            "ERROR web1: /data disk 96% full (at monitor start)"
        );
        let many: Vec<_> = (0..10)
            .map(|i| {
                (
                    Some(Level::Ok),
                    status(i, &format!("/mnt/disk{i}"), Level::Error),
                )
            })
            .collect();
        let long = s(msg(many, Level::Error));
        assert!(long.chars().count() <= SUBJECT_WIDTH, "{long}");
        assert!(
            long.starts_with("ERROR web1: /mnt/disk0 disk 96% full, "),
            "{long}"
        );
        assert!(long.ends_with(" more"), "{long}");
        assert_eq!(
            Message::test("web1", "/r", Level::Ok).subject("[prod] {level} {host}: {summary}"),
            "[prod] TEST web1: rata notifier test"
        );
    }

    #[test]
    fn inputs() {
        let m = msg(
            vec![(Some(Level::Warn), status(0, "/data", Level::Error))],
            Level::Error,
        );
        let subject = m.subject(DEFAULT_SUBJECT);
        let v: serde_json::Value = serde_json::from_str(&m.json()).unwrap();
        assert_eq!(v["status"], "error");
        assert_eq!(v["changes"][0]["from"], "warn");
        assert_eq!(v["changes"][0]["to"], "error");
        assert_eq!(v["changes"][0]["item"], "/data");
        let mail = m.input(Input::Mail, &subject);
        assert!(mail.starts_with("Subject: ERROR web1: /data disk 96% full (over 95%)\n"));
        assert!(mail.contains("\n\nERROR web1:"));
        assert!(mail.contains("ERROR  /data disk 96% full (over 95%)   (was warn, since "));
        let env = m.env(&subject);
        assert!(env.contains(&("RATA_ALERT_LEVEL".into(), "error".into())));
        assert!(env.contains(&("RATA_ALERT_COUNT".into(), "1".into())));
    }

    #[test]
    fn shared_status() {
        let s = SharedStatus::default();
        assert_eq!(s.get(), None);
        s.set(Level::Warn);
        assert_eq!(s.get(), Some(Level::Warn));
        // The built-in evaluator type is usable with notifiers.
        let _ = Evaluator::new(&[], t(0).timestamp, Duration::ZERO, Duration::from_secs(30));
    }
}
