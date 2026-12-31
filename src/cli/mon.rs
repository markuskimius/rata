//! `rata mon`: show the newest sample recorded by the rata monitor.

use std::fmt::Write as _;
use std::io::{self, Write};
use std::time::Duration;

use crate::config::{Config, Service};
use crate::datetime::RataTime;
use crate::env::Rata;
use crate::error::Error;
use crate::monitor::MonitorConfig;
use crate::monitor::check::Level;
use crate::monitor::format::{bytes, duration};
use crate::monitor::jobs::JobState;
use crate::monitor::notify::{self, Message};
use crate::monitor::sample::{DiskRow, NetRow, ServiceRow, SystemRow};
use crate::monitor::view::{Item, View, build, to_json};

use super::{EXIT_ERROR, EXIT_FAILED, EXIT_OK, EXIT_WARN};

/// How often `--watch` redraws.
const WATCH_EVERY: Duration = Duration::from_secs(1);

/// Options for `rata mon`.
pub(super) struct Options {
    pub names: Vec<String>,
    pub json: bool,
    pub watch: bool,
    pub quiet: bool,
    pub test_notify: bool,
    /// Only this node, not the cluster's primary and secondary.
    pub local: bool,
    /// One node of the cluster, in full.
    pub node: Option<String>,
    /// The other nodes in full.
    pub full: bool,
}

fn exit_for(l: Level) -> u8 {
    match l {
        Level::Ok => EXIT_OK,
        Level::Warn => EXIT_WARN,
        Level::Error => EXIT_ERROR,
    }
}

impl View {
    fn exit_code(&self) -> u8 {
        exit_for(self.shown_level())
    }

    /// The `System:` line and the items that are not ok.
    fn status_block(&self) -> String {
        let mut s = String::new();
        let level = self.level();
        let count = |l: Level| self.items.iter().filter(|i| i.row.level == l).count();
        let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
        let showing = if self.filtered {
            format!(
                "; showing {} of {} services",
                self.services.len(),
                self.total_services
            )
        } else {
            String::new()
        };
        let detail = match self.warning() {
            Some(w) => w,
            None if level == Level::Ok => {
                format!("({}{showing})", plural(self.items.len(), "check"))
            }
            None => format!(
                "({}, {}{showing})",
                plural(count(Level::Error), "error"),
                plural(count(Level::Warn), "warning")
            ),
        };
        let _ = writeln!(s, "System: {:<5}  {detail}", level.upper());
        let as_of = match (&self.sample, self.fresh) {
            (Some(sample), false) => format!("   (as of {})", clock(sample.time)),
            _ => String::new(),
        };
        let mut bad: Vec<&Item> = self
            .items
            .iter()
            .filter(|i| i.shown && i.row.level != Level::Ok)
            .collect();
        bad.sort_by_key(|i| std::cmp::Reverse(i.row.level));
        let width = bad
            .iter()
            .map(|i| i.row.message.chars().count())
            .max()
            .unwrap_or(0);
        for i in bad {
            let since = match (&i.since, as_of.is_empty()) {
                (Some(t), true) => format!("   since {}", clock(*t)),
                _ => String::new(),
            };
            let line = format!(
                "  {:<5}  {:<width$}{since}{as_of}",
                i.row.level.upper(),
                i.row.message
            );
            let _ = writeln!(s, "{}", line.trim_end());
        }
        s
    }
}

/// Run `rata mon` and return its exit code.
pub(super) fn run(opts: &Options) -> Result<u8, Error> {
    let rata = Rata::from_env()?;
    if opts.watch && opts.quiet {
        eprintln!("error: --watch cannot be used with --quiet");
        return Ok(EXIT_FAILED);
    }
    if opts.test_notify {
        return test_notify(&rata, opts.quiet);
    }
    if !opts.watch {
        let config = Config::load(&rata)?;
        let services = config.select(&opts.names)?;
        let mcfg = MonitorConfig::load(&rata)?;
        let view = build(&rata, &config, &services, &mcfg, opts.names.is_empty());
        if opts.quiet {
            // Exit status only.
        } else if opts.json {
            let mut doc = to_json(&view);
            let cv = cluster_view(&rata, opts, view.level());
            if let (Some(d), Some(extra)) = (doc.as_object_mut(), cv.json.as_object()) {
                for (k, v) in extra {
                    d.insert(k.clone(), v.clone());
                }
            }
            let _ = writeln!(
                io::stdout().lock(),
                "{}",
                serde_json::to_string_pretty(&doc).expect("JSON is serializable")
            );
        } else {
            let cv = cluster_view(&rata, opts, view.level());
            let screen = cv.screen(&render(&view), false);
            let _ = io::stdout().lock().write_all(screen.as_bytes());
        }
        return Ok(view.exit_code());
    }

    enable_ansi();
    loop {
        // Re-read everything each time, so config changes show up too.
        let screen = match Config::load(&rata).and_then(|config| {
            let services = config.select(&opts.names)?;
            let mcfg = MonitorConfig::load(&rata)?;
            let view = build(&rata, &config, &services, &mcfg, opts.names.is_empty());
            let cv = cluster_view(&rata, opts, view.level());
            Ok(cv.screen(&render(&view), true))
        }) {
            Ok(s) => s,
            Err(e) => format!("error: {e}\n"),
        };
        let mut out = io::stdout().lock();
        // Home the cursor, draw, and clear what is left of the old screen.
        let screen = screen.replace('\n', "\x1b[K\n");
        if out
            .write_all(format!("\x1b[H{screen}\x1b[J").as_bytes())
            .and_then(|_| out.flush())
            .is_err()
        {
            return Ok(EXIT_OK);
        }
        drop(out);
        std::thread::sleep(WATCH_EVERY);
    }
}

/// A sample's time to the second, in its own time zone:
/// `2026-11-27 09:14:30` (`--json` has it in full).
fn stamp(t: RataTime) -> String {
    t.datetime().strftime("%Y-%m-%d %H:%M:%S").to_string()
}

/// `09:14:30` today, else `2026-11-27 09:14:30`.
fn clock(t: RataTime) -> String {
    let dt = t.datetime();
    let now = RataTime::now().datetime();
    if dt.date() == now.date() {
        dt.time().strftime("%H:%M:%S").to_string()
    } else {
        dt.strftime("%Y-%m-%d %H:%M:%S").to_string()
    }
}

/// `rata mon --test-notify`: run every notifier with a test message, and
/// the heartbeat once.
fn test_notify(rata: &Rata, quiet: bool) -> Result<u8, Error> {
    let mcfg = MonitorConfig::load(rata)?;
    let say = |s: String| {
        if !quiet {
            println!("{s}");
        }
    };
    if mcfg.notifiers.is_empty() && mcfg.heartbeat.is_none() {
        say(format!(
            "no [[notify]] or [heartbeat] in {}",
            rata.display_path(&mcfg.path)
        ));
        return Ok(EXIT_OK);
    }
    let msg = Message::test(&mcfg.host_name(), rata.root_str(), Level::Ok);
    let mut ok = true;
    for (i, n) in mcfg.notifiers.iter().enumerate() {
        let subject = msg.subject(&n.subject);
        let r = notify::run_command(
            &n.command,
            Some(&msg.input(n.input, &subject)),
            &msg.env(&subject),
            n.timeout,
            true,
        );
        ok &= r.is_ok();
        say(format!(
            "notify {} ({}): {}",
            i + 1,
            n.command[0],
            r.map_or_else(|e| format!("FAILED: {e}"), |()| "ok".into())
        ));
    }
    if let Some(hb) = &mcfg.heartbeat {
        let env = [("RATA_STATUS".to_string(), "ok".to_string())];
        let r = notify::run_command(&hb.command, None, &env, hb.timeout, true);
        ok &= r.is_ok();
        say(format!(
            "heartbeat ({}): {}",
            hb.command[0],
            r.map_or_else(|e| format!("FAILED: {e}"), |()| "ok".into())
        ));
    }
    Ok(if ok { EXIT_OK } else { EXIT_FAILED })
}

// ---------------------------------------------------------------- text

fn render(v: &View) -> String {
    let mut s = v.status_block();
    let Some(sample) = &v.sample else {
        return s;
    };
    let interval = v.interval.as_secs();
    let age = v.age.map(|a| duration(a.as_secs())).unwrap_or_default();
    let _ = writeln!(s);
    let _ = writeln!(
        s,
        "Sampled {}   {age} ago, every {interval}s",
        stamp(sample.time)
    );

    if v.host
        && let Some(sys) = &sample.system
    {
        host(&mut s, sys);
        if !sample.disks.is_empty() {
            disks(&mut s, &sample.disks, interval);
        }
        if !sample.net.is_empty() {
            net(&mut s, &sample.net, interval);
        }
    }
    if !v.services.is_empty() {
        services(&mut s, &v.services);
    }
    if !v.jobs.is_empty() {
        job_table(&mut s, &v.jobs);
    }
    s
}

fn job_table(s: &mut String, states: &[JobState]) {
    let mut t = Table::new(&[
        ("JOB", false),
        ("STATE", false),
        ("LAST", false),
        ("EXIT", true),
        ("TOOK", true),
        ("ENDED", false),
    ]);
    let now = jiff::Timestamp::now();
    let dash = || "-".to_string();
    for st in states {
        let end = st.last_end.as_ref();
        let state = match st.running() {
            Some(r) => format!("running {}", duration(r.elapsed(now) as u64)),
            None if st.lost().is_some() => "lost".into(),
            None => "idle".into(),
        };
        t.row(vec![
            st.job.clone(),
            state,
            end.and_then(|e| e.outcome)
                .map_or_else(dash, |o| o.as_str().to_string()),
            end.and_then(|e| e.exit_code)
                .map_or_else(dash, |c| c.to_string()),
            end.and_then(|e| e.duration_s)
                .map_or_else(dash, |d| duration(d as u64)),
            end.and_then(|e| e.ended).map_or_else(dash, clock),
        ]);
    }
    let _ = writeln!(s);
    s.push_str(&t.render());
}

fn host(s: &mut String, sys: &SystemRow) {
    let parts: Vec<String> = [
        sysinfo::System::host_name(),
        sysinfo::System::long_os_version(),
        Some(format!("up {}", duration(sys.uptime_s))),
    ]
    .into_iter()
    .flatten()
    .collect();
    let _ = writeln!(s);
    let _ = writeln!(s, "HOST     {}", parts.join("   "));
    let load = sys
        .load
        .map(|l| format!("   load {:.2} {:.2} {:.2}", l[0], l[1], l[2]))
        .unwrap_or_default();
    let _ = writeln!(
        s,
        "CPU      {:.1}%{load}   {} cores",
        sys.cpu_pct, sys.cores
    );
    let pct = if sys.mem_total > 0 {
        sys.mem_used as f64 * 100.0 / sys.mem_total as f64
    } else {
        0.0
    };
    let _ = writeln!(
        s,
        "MEMORY   {} of {} ({pct:.0}%)   swap {} of {}",
        bytes(sys.mem_used),
        bytes(sys.mem_total),
        bytes(sys.swap_used),
        bytes(sys.swap_total)
    );
}

fn disks(s: &mut String, rows: &[DiskRow], interval: u64) {
    let mut t = Table::new(&[
        ("DISK", false),
        ("SIZE", true),
        ("USED", true),
        ("FREE", true),
        ("USE%", true),
        ("READ/S", true),
        ("WRITE/S", true),
    ]);
    for d in rows {
        let pct = if d.total > 0 {
            format!("{:.0}%", d.used as f64 * 100.0 / d.total as f64)
        } else {
            "-".into()
        };
        t.row(vec![
            d.mount.clone(),
            bytes(d.total),
            bytes(d.used),
            bytes(d.avail),
            pct,
            rate(d.read, interval),
            rate(d.written, interval),
        ]);
    }
    let _ = writeln!(s);
    s.push_str(&t.render());
}

fn net(s: &mut String, rows: &[NetRow], interval: u64) {
    let mut t = Table::new(&[
        ("NETWORK", false),
        ("RX/S", true),
        ("TX/S", true),
        ("ERRORS", true),
        ("DROPPED", true),
    ]);
    for n in rows {
        let sum = |a: Option<u64>, b: Option<u64>| match (a, b) {
            (None, None) => "-".to_string(),
            (a, b) => (a.unwrap_or(0) + b.unwrap_or(0)).to_string(),
        };
        let errors = sum(n.rx_errors, n.tx_errors);
        let dropped = sum(n.rx_dropped, n.tx_dropped);
        t.row(vec![
            n.iface.clone(),
            rate(n.rx_bytes, interval),
            rate(n.tx_bytes, interval),
            errors,
            dropped,
        ]);
    }
    let _ = writeln!(s);
    s.push_str(&t.render());
}

fn services(s: &mut String, rows: &[(Service, Option<ServiceRow>)]) {
    let mut t = Table::new(&[
        ("SERVICE", false),
        ("STATE", false),
        ("PID", true),
        ("PROCS", true),
        ("CPU", true),
        ("RSS", true),
        ("UPTIME", true),
    ]);
    let dash = || "-".to_string();
    for (svc, row) in rows {
        let Some(r) = row else {
            t.row(vec![
                svc.name.clone(),
                "no data".into(),
                dash(),
                dash(),
                dash(),
                dash(),
                dash(),
            ]);
            continue;
        };
        t.row(vec![
            svc.name.clone(),
            r.state.as_str().into(),
            r.pid.map_or_else(dash, |p| p.to_string()),
            r.procs.map_or_else(dash, |p| p.to_string()),
            r.cpu_pct.map_or_else(dash, |c| format!("{c:.1}%")),
            r.rss.map_or_else(dash, bytes),
            r.uptime_s.map_or_else(dash, duration),
        ]);
    }
    let _ = writeln!(s);
    s.push_str(&t.render());
}

/// A text table with left- or right-aligned columns.
struct Table {
    head: Vec<(String, bool)>,
    rows: Vec<Vec<String>>,
}

impl Table {
    fn new(head: &[(&str, bool)]) -> Self {
        Table {
            head: head.iter().map(|(h, r)| (h.to_string(), *r)).collect(),
            rows: Vec::new(),
        }
    }

    fn row(&mut self, cells: Vec<String>) {
        self.rows.push(cells);
    }

    fn render(&self) -> String {
        let widths: Vec<usize> = (0..self.head.len())
            .map(|i| {
                self.rows
                    .iter()
                    .map(|r| r[i].chars().count())
                    .chain([self.head[i].0.len()])
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        let line = |cells: Vec<&str>| {
            let mut l = String::new();
            for (i, c) in cells.iter().enumerate() {
                let w = widths[i];
                if i > 0 {
                    l.push_str("  ");
                }
                if self.head[i].1 {
                    let _ = write!(l, "{c:>w$}");
                } else {
                    let _ = write!(l, "{c:<w$}");
                }
            }
            format!("{}\n", l.trim_end())
        };
        let mut out = line(self.head.iter().map(|(h, _)| h.as_str()).collect());
        for r in &self.rows {
            out.push_str(&line(r.iter().map(String::as_str).collect()));
        }
        out
    }
}

/// Bytes during an interval, as a per-second rate.
fn rate(n: Option<u64>, interval: u64) -> String {
    match n {
        Some(n) => bytes(n / interval.max(1)),
        None => "-".into(),
    }
}

// ---------------------------------------------------------------- terminal

/// Let `--watch`'s cursor movement work in the Windows console.
#[cfg(windows)]
fn enable_ansi() {
    use windows_sys::Win32::System::Console::{
        CONSOLE_MODE, ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle,
        STD_OUTPUT_HANDLE, SetConsoleMode,
    };
    // SAFETY: console mode calls on our own stdout handle.
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode: CONSOLE_MODE = 0;
        if GetConsoleMode(h, &mut mode) != 0 {
            SetConsoleMode(h, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
        }
    }
}

#[cfg(not(windows))]
fn enable_ansi() {}

// ---------------------------------------------------------------- cluster

/// The node's own state document: what the monitor saved last
/// (`work/cluster/state.json`), or a standalone install's.
fn local_doc(rata: &Rata) -> serde_json::Value {
    if crate::cluster::in_cluster(rata) {
        std::fs::read_to_string(crate::cluster::state_path(rata))
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .map(|v| v["doc"].clone())
            .filter(|d| !d.is_null())
            .unwrap_or(serde_json::Value::Null)
    } else {
        crate::cluster::standalone_doc(rata).to_json()
    }
}

fn since_text(t: &str) -> String {
    match t.parse::<RataTime>() {
        Ok(t) => clock(t),
        Err(_) => t.to_string(),
    }
}

/// `NY1  ny1.example.com  PRIMARY  since 09:30:02  DEFAULT_PRIMARY  this node`
fn header(
    name: &str,
    host: &str,
    state: &str,
    when: &str,
    default_role: &str,
    note: &str,
) -> String {
    let mut parts = vec![name.to_string()];
    if !host.is_empty() && host != name {
        parts.push(host.to_string());
    }
    parts.push(format!("{state:<10}"));
    if !when.is_empty() {
        parts.push(when.to_string());
    }
    if !default_role.is_empty() {
        parts.push(format!("DEFAULT_{}", default_role.to_ascii_uppercase()));
    }
    if !note.is_empty() {
        parts.push(note.to_string());
    }
    let mut s = parts.join("  ");
    s.push('\n');
    s
}

/// What `rata mon` shows around this node's own sample. Above it, `top`:
/// the cluster line and the overview of every node, or (standalone, or
/// with `--local`) this node's header line. In a cluster, `me` is this
/// node's rule and `others` the other nodes' sections.
struct ClusterView {
    top: String,
    me: Option<Rule>,
    others: Vec<(Rule, String)>,
    json: serde_json::Value,
}

/// A node section's ruled header: `━━ NY1  PRIMARY ━━━━━ this node ━━`.
struct Rule {
    left: String,
    right: String,
    level: Level,
}

/// The narrowest rule drawn.
const RULE_MIN: usize = 60;

impl Rule {
    /// The rule, `width` characters wide; in the node's level's colour
    /// with `color` (`--watch`).
    fn draw(&self, width: usize, color: bool) -> String {
        let left = format!("━━ {} ", self.left);
        let right = if self.right.is_empty() {
            String::new()
        } else {
            format!(" {} ━━", self.right)
        };
        let fill = width
            .saturating_sub(left.chars().count() + right.chars().count())
            .max(2);
        let line = format!("{left}{}{right}", "━".repeat(fill));
        if color {
            let code = match self.level {
                Level::Ok => "32",
                Level::Warn => "33",
                Level::Error => "31",
            };
            format!("\x1b[1;{code}m{line}\x1b[0m\n")
        } else {
            format!("{line}\n")
        }
    }
}

impl ClusterView {
    /// The whole screen around this node's `body`. Rules are as wide as
    /// the widest line, and at least [`RULE_MIN`].
    fn screen(&self, body: &str, color: bool) -> String {
        let Some(me) = &self.me else {
            return format!("{}{body}", self.top);
        };
        let width = self
            .top
            .lines()
            .chain(body.lines())
            .chain(self.others.iter().flat_map(|(_, b)| b.lines()))
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(0)
            .max(RULE_MIN);
        let mut s = self.top.clone();
        s.push_str(&me.draw(width, color));
        s.push_str(body);
        for (rule, b) in &self.others {
            s.push('\n');
            s.push_str(&rule.draw(width, color));
            s.push_str(b);
        }
        s
    }
}

/// `level` is this node's own, for the overview and its rule.
fn cluster_view(rata: &Rata, opts: &Options, level: Level) -> ClusterView {
    let mut doc = local_doc(rata);
    let in_cluster = crate::cluster::in_cluster(rata);
    let mut cv = ClusterView {
        top: String::new(),
        me: None,
        others: Vec::new(),
        json: serde_json::Value::Null,
    };
    if !in_cluster {
        if !doc.is_null() {
            let since = doc["since"].as_str().map(since_text).unwrap_or_default();
            cv.top.push_str(&header(
                doc["node"].as_str().unwrap_or(""),
                "",
                doc["state"].as_str().unwrap_or("PRIMARY"),
                &if since.is_empty() {
                    String::new()
                } else {
                    format!("since {since}")
                },
                "",
                "this node · no cluster",
            ));
            cv.top.push('\n');
        }
        cv.json = serde_json::json!({ "node": doc });
        return cv;
    }
    let Ok(Some(cc)) = crate::cluster::ClusterConfig::load(rata) else {
        cv.json = serde_json::json!({ "node": doc });
        return cv;
    };
    if opts.local {
        let me = doc["node"].as_str().unwrap_or("").to_string();
        let this = cc.node(&me);
        let _ = writeln!(cv.top, "Cluster {}   epoch {}", cc.name, doc["epoch"]);
        let _ = writeln!(cv.top);
        cv.top.push_str(&header(
            &me,
            this.map_or("", |n| n.host.as_str()),
            doc["state"].as_str().unwrap_or("UNKNOWN"),
            &doc["since"]
                .as_str()
                .map(|t| format!("since {}", since_text(t)))
                .unwrap_or_default(),
            this.map_or("", |n| n.default_role.as_str()),
            &start_note(&doc),
        ));
        cv.json = serde_json::json!({ "node": doc });
        return cv;
    }
    // What this node's monitor knows now: its state with what it last
    // heard from every peer, and the primary's and secondary's status.
    let ask = |topic: &str| {
        super::node::ask(
            rata,
            &cc,
            topic,
            &serde_json::Value::Null,
            &[],
            Duration::from_millis(300),
        )
    };
    if let Ok(a) = ask("node_state")
        && !a.content.is_null()
    {
        doc = a.content;
    }
    cv.json = serde_json::json!({ "node": doc });
    let me = doc["node"].as_str().unwrap_or("").to_string();
    let mut notes: Vec<String> = Vec::new();
    let roles = match ask("cluster_status") {
        Ok(a) => {
            cv.json["cluster"] = a.content.clone();
            if a.content["primary"].is_null() {
                notes.push("No node is PRIMARY.".into());
            }
            a.content
        }
        Err(e) => {
            notes.push(format!("Other nodes: {e}"));
            serde_json::Value::Null
        }
    };
    let wanted: Vec<(String, serde_json::Value)> = match &opts.node {
        Some(n) if n.eq_ignore_ascii_case(&me) => Vec::new(),
        Some(n) => match fetch_status(rata, &cc, n) {
            Ok(v) => vec![(n.clone(), v)],
            Err(e) => {
                notes.push(format!("{n}: {e}"));
                Vec::new()
            }
        },
        None => ["primary", "secondary"]
            .iter()
            .map(|r| &roles[*r])
            .filter(|e| !e.is_null() && e["node"].as_str() != Some(me.as_str()))
            .map(|e| (e["node"].as_str().unwrap_or("").to_string(), e.clone()))
            .collect(),
    };

    let _ = writeln!(cv.top, "Cluster {}   epoch {}", cc.name, doc["epoch"]);
    let _ = writeln!(cv.top);
    cv.top.push_str(&overview(rata, &cc, &doc, &roles, level));
    for n in &notes {
        let _ = writeln!(cv.top);
        let _ = writeln!(cv.top, "{n}");
    }
    let _ = writeln!(cv.top);
    cv.me = Some(Rule {
        left: format!("{me}  {}", doc["state"].as_str().unwrap_or("UNKNOWN")),
        right: start_note(&doc),
        level,
    });
    let full = opts.full || opts.node.is_some();
    cv.others = wanted
        .iter()
        .map(|(name, e)| remote_section(name, e, full))
        .collect();
    cv
}

/// One row per node, in `cluster.toml`'s order: its state, since when,
/// its system level (this node's own, and the primary's and secondary's
/// as their monitors last reported), its default role, host, and a note.
fn overview(
    rata: &Rata,
    cc: &crate::cluster::ClusterConfig,
    doc: &serde_json::Value,
    roles: &serde_json::Value,
    level: Level,
) -> String {
    let mut t = Table::new(&[
        ("NODE", false),
        ("STATE", false),
        ("SINCE", false),
        ("SYSTEM", false),
        ("DEFAULT", false),
        ("HOST", false),
        ("NOTE", false),
    ]);
    let dash = || "-".to_string();
    for r in crate::cluster::node::rows(rata, cc, doc) {
        let name = r["node"].as_str().unwrap_or("");
        let this = r["this_node"].as_bool() == Some(true);
        // The primary's or secondary's entry, if this is one of them.
        let held = ["primary", "secondary"]
            .iter()
            .map(|k| &roles[*k])
            .find(|e| e["node"].as_str() == Some(name))
            .filter(|e| e["reachable"].as_bool() == Some(true));
        let since = if this {
            doc["since"].as_str()
        } else {
            held.and_then(|e| e["state"]["since"].as_str())
        };
        let system = if this {
            level.upper().to_string()
        } else {
            held.and_then(|e| e["status"]["level"].as_str())
                .map_or_else(dash, str::to_ascii_uppercase)
        };
        let note = if this {
            start_note(doc)
        } else if r["reachable"].as_bool() == Some(true) {
            String::new()
        } else {
            match r["last_answer"].as_str() {
                Some(t) => format!("unreachable; last answer {}", since_text(t)),
                None => "unreachable".into(),
            }
        };
        t.row(vec![
            name.to_string(),
            r["state"].as_str().unwrap_or("UNKNOWN").to_string(),
            since.map_or_else(dash, since_text),
            system,
            format!(
                "DEFAULT_{}",
                r["default_role"]
                    .as_str()
                    .unwrap_or("")
                    .to_ascii_uppercase()
            ),
            r["host"].as_str().unwrap_or("").to_string(),
            note,
        ]);
    }
    t.render()
}

/// `started --tertiary` when a role option started this run.
fn start_note(doc: &serde_json::Value) -> String {
    let mut note = "this node".to_string();
    if let Some(r) = doc["start_role"].as_str() {
        note.push_str(&format!(" · started --{r}"));
    }
    note
}

/// A node's `status` straight from its cluster port (`--node NAME`).
fn fetch_status(
    rata: &Rata,
    cc: &crate::cluster::ClusterConfig,
    name: &str,
) -> Result<serde_json::Value, String> {
    let node = cc
        .node(name)
        .ok_or_else(|| format!("no node {name} in cluster.toml"))?;
    let (private, public) = crate::rmp::keys::paths(rata);
    let mut o = crate::rmp::client::ClientOptions::new(&node.host, cc.cluster_port_of(node));
    o.tls = crate::rmp::setup::client_tls_for(node.cert.as_ref(), &public)?;
    o.secret = crate::rmp::setup::client_secret(cc.secret.as_ref(), &private)?;
    o.connect_timeout = Duration::from_secs(3);
    o.request_timeout = Duration::from_secs(5);
    let mut c = crate::rmp::client::Client::connect(o).map_err(|e| e.to_string())?;
    let st = c
        .request::<()>("node_state", None)
        .map_err(|e| e.to_string())?
        .content::<serde_json::Value>()
        .unwrap_or_default();
    let status = c
        .request::<()>("status", None)
        .map_err(|e| e.to_string())?
        .content::<serde_json::Value>()
        .unwrap_or_default();
    c.close();
    Ok(serde_json::json!({
        "node": name, "reachable": true,
        "as_of": RataTime::now().to_string(),
        "state": st, "status": status,
    }))
}

/// Another node's section, from its cached `status` document: its rule
/// and what goes under it, laid out as this node's own.
fn remote_section(name: &str, e: &serde_json::Value, full: bool) -> (Rule, String) {
    let reachable = e["reachable"].as_bool().unwrap_or(false);
    let st = &e["state"];
    let status = &e["status"];
    let state = st["state"].as_str().unwrap_or("UNKNOWN");
    let as_of = e["as_of"].as_str().map(since_text).unwrap_or_default();
    let right = if !reachable {
        if as_of.is_empty() {
            "unreachable".to_string()
        } else {
            format!("last known · unreachable since {as_of}")
        }
    } else if !full {
        format!("rata mon --node {name}")
    } else {
        String::new()
    };
    let level = if reachable {
        status["level"]
            .as_str()
            .and_then(Level::parse)
            .unwrap_or(Level::Error)
    } else {
        Level::Error
    };
    let rule = Rule {
        left: format!("{name}  {state}"),
        right,
        level,
    };
    let mut s = String::new();
    if status.is_null() {
        let _ = writeln!(s, "System: ERROR  no answer from {name}; no data yet");
        return (rule, s);
    }
    let checks = status["status"]["checks"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if reachable {
        let _ = writeln!(
            s,
            "System: {:<5}  {}",
            level.upper(),
            remote_detail(status, &checks)
        );
    } else {
        let _ = writeln!(s, "System: ERROR  no answer from {name} since {as_of}");
    }
    for c in checks
        .iter()
        .filter(|c| c["shown"].as_bool() != Some(false) && c["level"] != "ok")
    {
        let l = c["level"].as_str().unwrap_or("").to_ascii_uppercase();
        let tail = if reachable {
            c["since"]
                .as_str()
                .map(|t| format!("   since {}", since_text(t)))
                .unwrap_or_default()
        } else {
            format!("   (as of {as_of})")
        };
        let _ = writeln!(s, "  {l:<5}  {}{tail}", c["message"].as_str().unwrap_or(""));
    }
    if let Some(t) = status["time"].as_str() {
        let age = status["age_secs"]
            .as_u64()
            .map(duration)
            .unwrap_or_default();
        let note = if reachable {
            ""
        } else {
            "   (last data received)"
        };
        let _ = writeln!(s);
        let _ = writeln!(
            s,
            "Sampled {}   {age} ago, every {}s{note}",
            t.parse::<RataTime>().map_or_else(|_| t.to_string(), stamp),
            status["interval_secs"]
        );
    }
    if full && let Some(h) = status["host"].as_object() {
        let _ = writeln!(s);
        let _ = writeln!(
            s,
            "HOST     {}   {}",
            h.get("name").and_then(|v| v.as_str()).unwrap_or(""),
            h.get("os").and_then(|v| v.as_str()).unwrap_or("")
        );
        let _ = writeln!(
            s,
            "CPU      {:.1}%   {} cores",
            h.get("cpu_pct").and_then(|v| v.as_f64()).unwrap_or(0.0),
            h.get("cores").and_then(|v| v.as_u64()).unwrap_or(0)
        );
        let total = h.get("mem_total").and_then(|v| v.as_u64()).unwrap_or(0);
        let used = h.get("mem_used").and_then(|v| v.as_u64()).unwrap_or(0);
        let _ = writeln!(s, "MEMORY   {} of {}", bytes(used), bytes(total));
    }
    let mut t = Table::new(&[
        ("SERVICE", false),
        ("STATE", false),
        ("PID", true),
        ("PROCS", true),
        ("CPU", true),
        ("RSS", true),
        ("UPTIME", true),
    ]);
    let dash = || "-".to_string();
    for svc in status["services"].as_array().cloned().unwrap_or_default() {
        t.row(vec![
            svc["name"].as_str().unwrap_or("").to_string(),
            svc["state"].as_str().unwrap_or("no data").to_string(),
            svc["pid"].as_u64().map_or_else(dash, |p| p.to_string()),
            svc["procs"].as_u64().map_or_else(dash, |p| p.to_string()),
            svc["cpu_pct"]
                .as_f64()
                .map_or_else(dash, |c| format!("{c:.1}%")),
            svc["rss"].as_u64().map_or_else(dash, bytes),
            svc["uptime_secs"].as_u64().map_or_else(dash, duration),
        ]);
    }
    let _ = writeln!(s);
    s.push_str(&t.render());
    if full {
        let jobs = status["jobs"].as_array().cloned().unwrap_or_default();
        if !jobs.is_empty() {
            let _ = writeln!(s);
            let _ = writeln!(s, "JOB");
            for j in jobs {
                let _ = writeln!(
                    s,
                    "{}  {}",
                    j["name"].as_str().unwrap_or(""),
                    if j["running"].as_bool() == Some(true) {
                        "running"
                    } else {
                        "idle"
                    }
                );
            }
        }
    }
    (rule, s)
}

/// The `System:` line's detail for another node, worded as this node's:
/// why its data is out of date, or how many checks, errors, and warnings.
fn remote_detail(status: &serde_json::Value, checks: &[serde_json::Value]) -> String {
    if let Some(r) = status["status"]["reason"].as_str() {
        return r.to_string();
    }
    let count = |l: &str| checks.iter().filter(|c| c["level"] == l).count();
    let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    if status["level"] == "ok" {
        format!("({})", plural(checks.len(), "check"))
    } else {
        format!(
            "({}, {})",
            plural(count("error"), "error"),
            plural(count("warn"), "warning")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(rate(Some(30 * 2048), 30), "2.0 KiB");
        assert_eq!(rate(None, 30), "-");
    }

    #[test]
    fn rules() {
        let r = Rule {
            left: "NY1  PRIMARY".into(),
            right: "this node".into(),
            level: Level::Warn,
        };
        let line = r.draw(40, false);
        assert_eq!(line, "━━ NY1  PRIMARY ━━━━━━━━━━━ this node ━━\n");
        assert_eq!(line.trim_end().chars().count(), 40);
        assert_eq!(
            r.draw(40, true),
            format!("\x1b[1;33m{}\x1b[0m\n", line.trim_end())
        );
        // Too narrow: never less than two of fill.
        assert_eq!(r.draw(5, false), "━━ NY1  PRIMARY ━━ this node ━━\n");
        let bare = Rule {
            left: "NY2  SECONDARY".into(),
            right: String::new(),
            level: Level::Ok,
        };
        assert_eq!(bare.draw(20, false), "━━ NY2  SECONDARY ━━\n");
    }

    #[test]
    fn the_screen_rules_are_as_wide_as_its_widest_line() {
        let rule = |left: &str| Rule {
            left: left.into(),
            right: String::new(),
            level: Level::Ok,
        };
        let wide = "x".repeat(70);
        let cv = ClusterView {
            top: "Cluster TEST   epoch 1\n\n".into(),
            me: Some(rule("A  PRIMARY")),
            others: vec![(rule("B  SECONDARY"), format!("{wide}\n"))],
            json: serde_json::Value::Null,
        };
        let screen = cv.screen("System: OK     (1 check)\n", false);
        let widths: Vec<usize> = screen
            .lines()
            .filter(|l| l.starts_with("━━"))
            .map(|l| l.chars().count())
            .collect();
        assert_eq!(widths, [70, 70], "{screen}");
        assert!(screen.contains("(1 check)\n\n━━ B  SECONDARY"), "{screen}");

        let cv = ClusterView {
            others: Vec::new(),
            ..cv
        };
        let screen = cv.screen("short\n", false);
        let rule = screen.lines().find(|l| l.starts_with("━━")).unwrap();
        assert_eq!(rule.chars().count(), RULE_MIN);

        // Standalone, or --local: no rules.
        let cv = ClusterView { me: None, ..cv };
        assert_eq!(
            cv.screen("body\n", false),
            "Cluster TEST   epoch 1\n\nbody\n"
        );
    }

    #[test]
    fn other_nodes_sections() {
        let e = serde_json::json!({
            "node": "NY2", "reachable": true, "as_of": "2026-12-28 14:30:01.000000000 -0500 ",
            "state": {"state": "SECONDARY"},
            "status": {
                "level": "warn", "time": "2026-12-28 14:30:00.123456789 -0500 ",
                "age_secs": 15, "interval_secs": 30,
                "status": {"reason": null, "checks": [
                    {"level": "ok", "message": "WEB running", "shown": true},
                    {"level": "warn", "message": "/data disk 83% full (over 80%)",
                     "since": "2026-12-28 09:02:00.000000000 -0500 ", "shown": true},
                ]},
                "services": [{"name": "WEB", "state": "held"}],
            },
        });
        let (rule, body) = remote_section("NY2", &e, false);
        assert_eq!(
            (rule.left.as_str(), rule.right.as_str(), rule.level),
            ("NY2  SECONDARY", "rata mon --node NY2", Level::Warn)
        );
        let lines: Vec<&str> = body.lines().collect();
        assert_eq!(lines[0], "System: WARN   (0 errors, 1 warning)");
        assert!(lines[1].starts_with("  WARN   /data disk 83% full (over 80%)   since "));
        assert_eq!(lines[2], "");
        assert_eq!(lines[3], "Sampled 2026-12-28 14:30:00   15s ago, every 30s");
        assert_eq!(lines[4], "");
        assert!(lines[5].starts_with("SERVICE"), "{body}");
        assert!(lines[6].starts_with("WEB      held"), "{body}");
        assert!(!body.contains("rata mon --node"), "{body}");

        // An ok node counts its checks, as this node's line does.
        let mut ok = e.clone();
        ok["status"]["level"] = "ok".into();
        ok["status"]["status"]["checks"][1]["level"] = "ok".into();
        let (rule, body) = remote_section("NY2", &ok, true);
        assert_eq!((rule.right.as_str(), rule.level), ("", Level::Ok));
        assert!(
            body.starts_with("System: OK     (2 checks)\n\nSampled "),
            "{body}"
        );

        // Out of reach: its last data, marked.
        let mut gone = e.clone();
        gone["reachable"] = false.into();
        let (rule, body) = remote_section("NY2", &gone, false);
        assert!(rule.right.starts_with("last known · unreachable since "));
        assert_eq!(rule.level, Level::Error);
        assert!(
            body.starts_with("System: ERROR  no answer from NY2 since "),
            "{body}"
        );
        assert!(body.contains("(as of "), "{body}");
        assert!(body.contains("   (last data received)\n"), "{body}");

        // Never heard from.
        let none =
            serde_json::json!({"node": "NY2", "reachable": false, "state": null, "status": null});
        let (rule, body) = remote_section("NY2", &none, false);
        assert_eq!(
            (rule.left.as_str(), rule.right.as_str()),
            ("NY2  UNKNOWN", "unreachable")
        );
        assert_eq!(body, "System: ERROR  no answer from NY2; no data yet\n");
    }

    #[test]
    fn table_alignment() {
        let mut t = Table::new(&[("NAME", false), ("SIZE", true)]);
        t.row(vec!["/".into(), "494 GiB".into()]);
        t.row(vec!["/Volumes/Data".into(), "1.8 TiB".into()]);
        assert_eq!(
            t.render(),
            "NAME              SIZE\n/              494 GiB\n/Volumes/Data  1.8 TiB\n"
        );
    }
}
