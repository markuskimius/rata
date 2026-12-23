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
            let doc = to_json(&view);
            let _ = writeln!(
                io::stdout().lock(),
                "{}",
                serde_json::to_string_pretty(&doc).expect("JSON is serializable")
            );
        } else {
            let _ = io::stdout().lock().write_all(render(&view).as_bytes());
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
            Ok(render(&view))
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
    let _ = writeln!(s, "Sampled {}   {age} ago, every {interval}s", sample.time);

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(rate(Some(30 * 2048), 30), "2.0 KiB");
        assert_eq!(rate(None, 30), "-");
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
