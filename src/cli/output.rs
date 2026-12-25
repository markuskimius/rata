//! Formatting of CLI results.
//!
//! Normal results go to stdout (suppressed by `--quiet`); failures and their
//! explanations go to stderr. Write errors (such as a closed pipe) are ignored.

use std::io::{self, Write};

use crate::config::{Action, Config, Selection, Service, Skipped};
use crate::env::Rata;
use crate::process::ProcessInfo;
use crate::service::{
    CheckReport, ForceReason, StartOutcome, StartReport, State, StatusReport, StopFailure,
    StopFailureKind, StopOutcome, StopReport,
};

/// Width of the state column in start/stop output ("stopped (forced)").
const STATE_WIDTH: usize = 16;

/// How many near misses to list per service.
const MAX_NEAR_MISSES: usize = 10;

pub(super) struct Printer<'a> {
    rata: &'a Rata,
    quiet: bool,
    name_width: usize,
}

macro_rules! out {
    ($self:ident, $($arg:tt)*) => {
        if !$self.quiet {
            let _ = writeln!(io::stdout().lock(), $($arg)*);
        }
    };
}

macro_rules! err {
    ($($arg:tt)*) => {
        let _ = writeln!(io::stderr().lock(), $($arg)*);
    };
}

impl<'a> Printer<'a> {
    pub(super) fn new(rata: &'a Rata, services: &[&Service], quiet: bool) -> Self {
        let name_width = services
            .iter()
            .map(|s| s.name.len())
            .max()
            .unwrap_or(0)
            .max(4);
        Printer {
            rata,
            quiet,
            name_width,
        }
    }

    /// A printer sized for every service in `sel`, including skipped ones.
    pub(super) fn for_selection(rata: &'a Rata, sel: &Selection<'_>, quiet: bool) -> Self {
        let all: Vec<&Service> = sel
            .services
            .iter()
            .copied()
            .chain(sel.skipped.iter().map(|s| s.service))
            .collect();
        Self::new(rata, &all, quiet)
    }

    /// One line per service a bare command skipped.
    pub(super) fn skipped(&self, action: Action, skipped: &[Skipped<'_>]) {
        for s in skipped {
            let verb = action.name();
            out!(
                self,
                "{}",
                self.line(
                    &s.service.name,
                    "skipped",
                    &format!(
                        "{}; {verb} it with: rata {verb} {}",
                        s.reason.field(),
                        s.service.name
                    )
                )
            );
        }
    }

    pub(super) fn note(&self, msg: &str) {
        out!(self, "{msg}");
    }

    fn line(&self, name: &str, state: &str, rest: &str) -> String {
        let w = self.name_width;
        format!("{name:<w$}  {state:<STATE_WIDTH$}  {rest}")
            .trim_end()
            .to_string()
    }

    fn path(&self, p: &std::path::Path) -> String {
        self.rata.display_path(p)
    }

    pub(super) fn start(&self, r: &StartReport) {
        match &r.outcome {
            StartOutcome::Started { pids, log } => {
                out!(
                    self,
                    "{}",
                    self.line(
                        &r.name,
                        "started",
                        &format!("pid {}  log {}", pids_str(pids), self.path(log))
                    )
                );
            }
            StartOutcome::AlreadyRunning { pids } => {
                out!(
                    self,
                    "{}",
                    self.line(
                        &r.name,
                        "already running",
                        &format!("pid {}", pids_str(pids))
                    )
                );
            }
            StartOutcome::Unmatched { pid, field, log } => {
                err!(
                    "{}",
                    self.line(
                        &r.name,
                        "FAILED",
                        &format!("started pid {pid}, but no process matches its {field}; rata cannot detect or stop it")
                    )
                );
                err!(
                    "error: {}: set psline to the process's actual command line (see 'rata check'); log {}",
                    r.name,
                    self.path(log)
                );
            }
            StartOutcome::Failed { reason, log } => {
                let see = match log {
                    Some(l) => format!(", see {}", self.path(l)),
                    _ => String::new(),
                };
                err!(
                    "{}",
                    self.line(&r.name, "FAILED", &format!("{reason}{see}"))
                );
            }
        }
    }

    pub(super) fn stop(&self, r: &StopReport) {
        match &r.outcome {
            StopOutcome::NotRunning => out!(self, "{}", self.line(&r.name, "not running", "")),
            StopOutcome::Stopped { pids, forced: None } => {
                out!(
                    self,
                    "{}",
                    self.line(&r.name, "stopped", &format!("pid {}", pids_str(pids)))
                );
            }
            StopOutcome::Stopped {
                pids,
                forced: Some(why),
            } => {
                let note = match why {
                    ForceReason::Timeout(t) => {
                        format!("did not exit within {}s; killed", t.as_secs())
                    }
                    ForceReason::NoGraceful(why) => {
                        format!("no graceful stop possible ({why}); killed")
                    }
                };
                out!(
                    self,
                    "{}",
                    self.line(
                        &r.name,
                        "stopped (forced)",
                        &format!("pid {}  {note}", pids_str(pids))
                    )
                );
            }
            StopOutcome::Failed { stopped, failures } => {
                let failed: Vec<u32> = failures.iter().map(|f| f.pid).collect();
                let short = failures.first().map(short_failure).unwrap_or_default();
                err!(
                    "{}",
                    self.line(
                        &r.name,
                        "FAILED",
                        &format!("pid {}  {short}", pids_str(&failed))
                    )
                );
                if stopped.is_empty() {
                    for f in failures {
                        err!(
                            "error: {} (pid {}): {}",
                            r.name,
                            f.pid,
                            long_failure(&f.kind)
                        );
                    }
                } else {
                    let total = stopped.len() + failures.len();
                    for f in failures {
                        err!(
                            "error: {}: stopped {} of {total} matching processes; pid {} could not be stopped ({})",
                            r.name,
                            stopped.len(),
                            f.pid,
                            short_failure(f)
                        );
                    }
                }
            }
        }
    }

    pub(super) fn status(
        &self,
        reports: &[StatusReport],
        verbose: bool,
        rmp: &std::collections::BTreeMap<String, String>,
        statuses: &std::collections::BTreeMap<String, crate::rmp::status::Answer>,
    ) {
        let w = self.name_width;
        let pid_w = reports
            .iter()
            .map(|r| pids_cell(&r.processes).len())
            .max()
            .unwrap_or(0)
            .max(3);
        out!(
            self,
            "{}",
            format!(
                "{:<w$}  {:<7}  {:<pid_w$}  DESCRIPTION",
                "NAME", "STATE", "PID"
            )
            .trim_end()
        );
        for r in reports {
            let state = match r.state {
                State::Running => "running",
                State::Stopped => "stopped",
            };
            let line = format!(
                "{:<w$}  {:<7}  {:<pid_w$}  {}",
                r.name,
                state,
                pids_cell(&r.processes),
                r.description.as_deref().unwrap_or("")
            );
            out!(self, "{}", line.trim_end());
            if verbose {
                out!(self, "    match      {}", r.psline.join(" "));
                for p in &r.processes {
                    out!(self, "    pid {:<6} {}", p.pid, p.display_cmdline());
                }
                if let Some(log) = &r.log {
                    out!(self, "    log        {}", self.path(log));
                }
                if let Some(e) = rmp.get(&r.name) {
                    out!(self, "    rmp        {e}");
                }
                if let Some(a) = statuses.get(&r.name) {
                    out!(self, "    status     {}", super::status_line(a));
                }
                self.near_misses("    ", &r.near_misses);
            }
        }
    }

    /// Remote services (entries without `start`), for `rata status -v`.
    pub(super) fn remotes(
        &self,
        config: &Config,
        statuses: &std::collections::BTreeMap<String, crate::rmp::status::Answer>,
    ) {
        if config.remotes.is_empty() {
            return;
        }
        let w = config
            .remotes
            .iter()
            .map(|r| r.name.len())
            .max()
            .unwrap_or(0)
            .max("REMOTE".len());
        let addrs: Vec<String> = config
            .remotes
            .iter()
            .map(|r| {
                if r.host.contains(':') {
                    format!("[{}]:{}", r.host, r.port)
                } else {
                    format!("{}:{}", r.host, r.port)
                }
            })
            .collect();
        let aw = addrs.iter().map(String::len).max().unwrap_or(0).max(7);
        out!(self, "");
        out!(self, "{:<w$}  {:<aw$}  DESCRIPTION", "REMOTE", "ADDRESS");
        for (r, a) in config.remotes.iter().zip(&addrs) {
            let line = format!(
                "{:<w$}  {:<aw$}  {}",
                r.name,
                a,
                r.description.as_deref().unwrap_or("")
            );
            out!(self, "{}", line.trim_end());
            let eff = config.rmp_for(&r.rmp);
            out!(
                self,
                "    rmp        {}; {}",
                super::rmp_tls(&eff.cert),
                super::rmp_secret(&eff.secret)
            );
            if let Some(a) = statuses.get(&r.name) {
                out!(self, "    status     {}", super::status_line(a));
            }
        }
    }

    pub(super) fn status_json(
        &self,
        reports: &[StatusReport],
        statuses: &std::collections::BTreeMap<String, crate::rmp::status::Answer>,
    ) {
        let services: Vec<serde_json::Value> = reports
            .iter()
            .map(|r| {
                let mut v = serde_json::to_value(r).expect("status is serializable");
                if let (Some(a), Some(m)) = (statuses.get(&r.name), v.as_object_mut()) {
                    m.insert("rmp_status".into(), super::status_json(a));
                }
                v
            })
            .collect();
        let doc = serde_json::json!({ "version": 1, "services": services });
        let _ = writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&doc).expect("status is serializable")
        );
    }

    pub(super) fn check(&self, config: &Config, reports: &[CheckReport]) {
        let n = reports.len();
        out!(
            self,
            "config  {} OK ({n} service{})",
            self.path(&config.path),
            if n == 1 { "" } else { "s" }
        );
        for r in reports {
            out!(self, "");
            match &r.description {
                Some(d) => out!(self, "{}  {d}", r.name),
                None => out!(self, "{}", r.name),
            }
            out!(self, "  start      {:?}", r.start);
            match &r.psline {
                Some(ps) => out!(self, "  psline     {ps:?}"),
                None => out!(self, "  psline     (same as start)"),
            }
            let explicit: Vec<&str> = [(r.explicit_start, "start"), (r.explicit_stop, "stop")]
                .into_iter()
                .filter_map(|(on, what)| on.then_some(what))
                .collect();
            if !explicit.is_empty() {
                out!(
                    self,
                    "  explicit   {} (only when named or with --all)",
                    explicit.join(", ")
                );
            }
            match r.matches.len() {
                0 => out!(self, "  matches    none (not running)"),
                n => out!(
                    self,
                    "  matches    {n} process{}: pid {}",
                    if n == 1 { "" } else { "es" },
                    r.matches
                        .iter()
                        .map(|p| p.pid.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            }
            self.near_misses("  ", &r.near_misses);
            for w in &r.warnings {
                out!(self, "  warning    {w}");
            }
        }
    }

    pub(super) fn check_monitor(&self, m: &crate::monitor::MonitorConfig) {
        let what = format!(
            "every {}s, host stats {}",
            m.interval.as_secs(),
            if m.system { "on" } else { "off" }
        );
        out!(self, "");
        if m.exists {
            out!(self, "monitor {} OK ({what})", self.path(&m.path));
        } else {
            out!(
                self,
                "monitor {} not found; defaults ({what})",
                self.path(&m.path)
            );
        }
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        let (c, n) = (m.checks.len(), m.notifiers.len());
        out!(
            self,
            "  {c} check{} plus the built-in service.running and job checks, {n} notifier{}, heartbeat {}",
            plural(c),
            plural(n),
            m.heartbeat.as_ref().map_or("off".to_string(), |h| format!(
                "every {}",
                crate::monitor::format::short_duration(h.every)
            ))
        );
        for w in m.warnings() {
            out!(self, "  warning: {w}");
        }
    }

    pub(super) fn check_archive(&self, a: &crate::archive::ArchiveConfig) {
        out!(self, "");
        if !a.exists {
            out!(
                self,
                "archive {} not found; rata archive does nothing",
                self.path(&a.path)
            );
            return;
        }
        let n = a.rules.len();
        out!(
            self,
            "archive {} OK ({n} rule{})",
            self.path(&a.path),
            if n == 1 { "" } else { "s" }
        );
        let w = a.rules.iter().map(|r| r.path_text.len()).max().unwrap_or(0);
        for r in &a.rules {
            let missing = if r.dir.is_dir() {
                ""
            } else {
                "  (directory does not exist)"
            };
            out!(
                self,
                "  {:<w$}  {}  {}{missing}",
                r.path_text,
                r.describe_patterns(),
                r.describe()
            );
        }
    }

    pub(super) fn check_cron(&self, c: &crate::cron::CronConfig) {
        out!(self, "");
        if !c.exists {
            out!(self, "cron {} not found; no jobs", self.path(&c.path));
            return;
        }
        let n = c.jobs.len();
        out!(
            self,
            "cron {} OK ({n} job{})",
            self.path(&c.path),
            if n == 1 { "" } else { "s" }
        );
        let now = jiff::ZonedDateTime::now();
        let w = c.jobs.iter().map(|j| j.name.len()).max().unwrap_or(0);
        for j in &c.jobs {
            let next = j
                .next_run(&now)
                .map(|z| {
                    format!(
                        "  next {}",
                        crate::datetime::RataTime::from_timestamp(z.timestamp())
                            .datetime()
                            .strftime("%Y-%m-%d %H:%M")
                    )
                })
                .unwrap_or_default();
            out!(self, "  {:<w$}  {}{next}", j.name, j.schedule_text());
            out!(
                self,
                "  {:<w$}  command  {}",
                "",
                j.command_line(self.rata).joined()
            );
        }
        for w in c.warnings() {
            out!(self, "  warning: {w}");
        }
    }

    /// One action of `rata archive`: a line per step done (or planned), and
    /// the error, if any, on stderr.
    pub(super) fn archive_entry(&self, e: &crate::archive::Entry, dry_run: bool) {
        use crate::archive::Action;
        let (compress, mv, delete) = if dry_run {
            ("would compress", "would move", "would delete")
        } else {
            ("compressed", "moved", "deleted")
        };
        let w = if dry_run { 14 } else { 10 };
        let src = self.path(&e.path);
        if let Some(gz) = &e.compressed {
            out!(self, "{compress:<w$}  {src} -> {}", self.file_name(gz));
        }
        if let Some(to) = &e.moved_to {
            let from = e
                .compressed
                .as_deref()
                .map_or(src.clone(), |p| self.path(p));
            out!(self, "{mv:<w$}  {from} -> {}", self.path(to));
        }
        if e.action == Action::Delete && e.ok() {
            out!(self, "{delete:<w$}  {src}");
        }
        if let Some(msg) = &e.error {
            err!("{:<w$}  {src}: {msg}", "FAILED");
        }
    }

    /// The totals of `rata archive`, and problems that are not about one file.
    pub(super) fn archive_summary(&self, r: &crate::archive::ArchiveReport, dry_run: bool) {
        for d in &r.missing_dirs {
            out!(self, "skipped {}: directory does not exist", self.path(d));
        }
        for p in &r.problems {
            err!("error: {p}");
        }
        let count =
            |f: &dyn Fn(&crate::archive::Entry) -> bool| r.entries.iter().filter(|e| f(e)).count();
        let compressed = count(&|e| e.compressed.is_some());
        let moved = count(&|e| e.moved_to.is_some());
        let deleted = count(&|e| e.action == crate::archive::Action::Delete && e.ok());
        let failed = count(&|e| !e.ok());
        let mut parts = Vec::new();
        let (c, m, d) = if dry_run {
            ("to compress", "to move", "to delete")
        } else {
            ("compressed", "moved", "deleted")
        };
        for (n, what) in [
            (compressed, c),
            (moved, m),
            (deleted, d),
            (failed, "failed"),
        ] {
            if n > 0 {
                parts.push(format!("{n} {what}"));
            }
        }
        let total = if parts.is_empty() {
            "nothing to archive".to_string()
        } else {
            parts.join(", ")
        };
        if dry_run {
            out!(self, "dry run: {total}; nothing was changed");
        } else {
            out!(self, "{total}");
        }
    }

    fn file_name(&self, p: &std::path::Path) -> String {
        p.file_name()
            .map_or_else(|| self.path(p), |n| n.to_string_lossy().into_owned())
    }

    fn near_misses(&self, indent: &str, misses: &[ProcessInfo]) {
        for p in misses.iter().take(MAX_NEAR_MISSES) {
            out!(
                self,
                "{indent}near miss  pid {} {}",
                p.pid,
                p.display_cmdline()
            );
        }
        if misses.len() > MAX_NEAR_MISSES {
            out!(
                self,
                "{indent}near miss  ... and {} more",
                misses.len() - MAX_NEAR_MISSES
            );
        }
    }
}

/// What `rata init` created, and what to do next.
pub(super) fn init(r: &crate::init::InitReport, quiet: bool) {
    if quiet {
        return;
    }
    let mut o = io::stdout().lock();
    let root = r.root.display();
    let verb = if r.created_root { "Created" } else { "Set up" };
    let _ = writeln!(o, "{verb} {root}");
    let sep = std::path::MAIN_SEPARATOR;
    for p in &r.created {
        let rel = p.strip_prefix(&r.root).unwrap_or(p).display();
        let slash = if p.is_dir() {
            sep.to_string()
        } else {
            String::new()
        };
        let _ = writeln!(o, "  {rel}{slash}");
    }
    let _ = writeln!(
        o,
        "  work{sep}cfg{sep}  (rendered from core{sep}cfg by rata install)"
    );
    let _ = writeln!(o, "\nNext steps:");
    let set =
        std::env::var_os(crate::env::RATA_VAR).is_some_and(|v| std::path::Path::new(&v) == r.root);
    if !set {
        if cfg!(windows) {
            let _ = writeln!(o, "  $env:RATA = \"{root}\"");
        } else {
            let quoted = shell_words::quote(&r.root.to_string_lossy()).into_owned();
            let _ = writeln!(o, "  export RATA={quoted}");
        }
    }
    let _ = writeln!(o, "  rata check");
    let _ = writeln!(o, "  rata start");
}

/// Text as it is, to stdout.
pub(super) fn raw(text: &str) {
    let _ = io::stdout().lock().write_all(text.as_bytes());
}

/// Files `rata install --adopt` moved into `core/cfg`.
pub(super) fn adopted(rata: &Rata, moved: &[std::path::PathBuf], quiet: bool) {
    if quiet {
        return;
    }
    let mut o = io::stdout().lock();
    for p in moved {
        let _ = writeln!(o, "Adopted {}", rata.display_path(p));
    }
}

/// The result of `rata install`.
pub(super) fn install(r: &crate::install::Report, check: bool, quiet: bool) {
    for w in &r.warnings {
        let _ = writeln!(io::stderr(), "warning: {w}");
    }
    if !r.ok() {
        let mut e = io::stderr().lock();
        for f in &r.errors {
            let _ = writeln!(e, "{}\n", f.message);
        }
        let files = r
            .errors
            .iter()
            .filter(|f| f.source != "work/private")
            .count();
        if files > 0 {
            let _ = writeln!(
                e,
                "error: {files} of {} files failed; work/cfg is unchanged",
                r.files.len()
            );
        } else {
            let _ = writeln!(
                e,
                "error: work/cfg, work/private, and work/public are unchanged"
            );
        }
        return;
    }
    if quiet {
        return;
    }
    let mut o = io::stdout().lock();
    let width = r.files.iter().map(|(s, _)| s.len()).max().unwrap_or(0);
    let verb = if check { "Checked" } else { "Installed" };
    let _ = writeln!(o, "{verb} {} files:", r.files.len());
    for (s, t) in &r.files {
        let _ = writeln!(o, "  {s:<width$}  ->  {t}");
        if let Some((_, inc)) = r.included.iter().find(|(src, _)| src == s) {
            for f in inc {
                let _ = writeln!(o, "    + {f}");
            }
        }
    }
    for g in &r.removed {
        let _ = writeln!(o, "  removed {g}");
    }
    for n in &r.notes {
        let _ = writeln!(o, "{n}");
    }
    if check {
        let _ = writeln!(o, "All files are valid; nothing was changed.");
    }
}

/// `4121`, `4121,4122,4123`, or `4121 +3` for longer lists.
fn pids_str(pids: &[u32]) -> String {
    if pids.len() > 3 {
        format!("{} +{}", pids[0], pids.len() - 1)
    } else {
        pids.iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(",")
    }
}

fn pids_cell(procs: &[ProcessInfo]) -> String {
    if procs.is_empty() {
        "-".into()
    } else {
        pids_str(&procs.iter().map(|p| p.pid).collect::<Vec<_>>())
    }
}

fn short_failure(f: &StopFailure) -> String {
    match &f.kind {
        StopFailureKind::PermissionDenied { .. } => "permission denied".into(),
        StopFailureKind::StillRunning { waited } => {
            format!("still running {}s after kill", waited.as_secs())
        }
        StopFailureKind::Other(msg) => msg.clone(),
    }
}

fn long_failure(kind: &StopFailureKind) -> String {
    match kind {
        StopFailureKind::PermissionDenied { signal } => {
            if cfg!(windows) {
                "access denied. The process may be running as Administrator; try again from an elevated PowerShell.".into()
            } else {
                format!(
                    "permission denied sending {signal}. The process may be protected or running under different credentials."
                )
            }
        }
        StopFailureKind::StillRunning { waited } => format!(
            "still running {}s after {}. The process may be stuck in an uninterruptible system call.",
            waited.as_secs(),
            crate::process::FORCE_SIGNAL
        ),
        StopFailureKind::Other(msg) => msg.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_lists() {
        assert_eq!(pids_str(&[1]), "1");
        assert_eq!(pids_str(&[1, 2, 3]), "1,2,3");
        assert_eq!(pids_str(&[1, 2, 3, 4]), "1 +3");
    }
}
