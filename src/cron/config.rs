//! The job configuration file, `$RATA/work/cfg/cron.toml`.
//!
//! ```toml
//! version = 1                              # optional; only 1 is accepted
//!
//! [[job]]
//! name         = "ARCHIVE"                 # required; same rules as service names
//! description  = "Compress and prune old files"   # optional
//! schedule     = ["15 3 * * *", "@reboot"] # optional; a string or a list
//! command      = "rata archive"            # required; string or array
//! max_runtime  = "30m"                     # optional
//! timeout      = "2h"                      # optional; stop the run after this long
//! stop_timeout = "10s"                     # optional; default 10s
//! ok_exit      = [0]                       # optional; default [0]
//! ```
//!
//! The file is optional: without it, there are no jobs.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use toml::Spanned;

use super::schedule::{Entry, Trigger};
use crate::cmdline::CommandLine;
use crate::config::{CommandSpec, line_col, validate_name};
use crate::env::Rata;
use crate::error::{Error, Result};
use crate::monitor::config::parse_duration;

/// The only cron config format version this release understands.
pub const CRON_CONFIG_VERSION: i64 = 1;

/// How long a stop waits for the job to exit before killing it, by default.
pub const DEFAULT_STOP_TIMEOUT: Duration = Duration::from_secs(10);

/// One configured job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// Identifier: ASCII letters, digits, and `_`; not starting with a digit.
    pub name: String,
    /// Short human-readable name.
    pub description: Option<String>,
    /// When it runs. Empty: only when started with `rata job start`.
    pub schedule: Vec<Entry>,
    /// The command.
    pub command: CommandSpec,
    /// A run longer than this is reported (`job.runtime`).
    pub max_runtime: Option<Duration>,
    /// A run longer than this is stopped.
    pub timeout: Option<Duration>,
    /// How long a stop waits before killing the job.
    pub stop_timeout: Duration,
    /// Exit codes that count as success.
    pub ok_exit: Vec<i64>,
    /// The roles the job runs in; `None`: every state.
    pub run_in: Option<Vec<crate::cluster::Role>>,
}

impl Job {
    /// Whether the job runs when the node holds `role` (`None`: stopped,
    /// failed, or negotiating).
    pub fn runs_in(&self, role: Option<crate::cluster::Role>) -> bool {
        match (&self.run_in, role) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(roles), Some(r)) => roles.contains(&r),
        }
    }

    /// The command, split and expanded.
    pub fn command_line(&self, rata: &Rata) -> CommandLine {
        CommandLine::from_spec(&self.command, rata.root_str())
            .expect("validated when the config was loaded")
    }

    /// The first entry of `trigger`'s kind, if the job has one.
    pub fn entry_for(&self, trigger: Trigger) -> Option<&Entry> {
        self.schedule.iter().find(|e| e.trigger() == trigger)
    }

    /// The schedule as one line: `15 3 * * *, @reboot`, or `manual`.
    pub fn schedule_text(&self) -> String {
        if self.schedule.is_empty() {
            "manual".into()
        } else {
            self.schedule
                .iter()
                .map(Entry::text)
                .collect::<Vec<_>>()
                .join(", ")
        }
    }

    /// The next time a timed entry runs after `now`, if any.
    pub fn next_run(&self, now: &jiff::ZonedDateTime) -> Option<jiff::ZonedDateTime> {
        self.schedule
            .iter()
            .filter_map(|e| e.next_after(now))
            .min_by_key(|z| z.timestamp())
    }
}

/// A loaded and validated `cron.toml` (or no jobs, without one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronConfig {
    /// Where the config was read from, or would be.
    pub path: PathBuf,
    /// Whether the file exists.
    pub exists: bool,
    /// Jobs, in file order.
    pub jobs: Vec<Job>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    version: Option<Spanned<i64>>,
    #[serde(default)]
    job: Vec<RawJob>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawJob {
    name: Spanned<String>,
    description: Option<Spanned<String>>,
    schedule: Option<Spanned<OneOrMany>>,
    command: Spanned<CommandSpec>,
    max_runtime: Option<Spanned<String>>,
    timeout: Option<Spanned<String>>,
    stop_timeout: Option<Spanned<String>>,
    ok_exit: Option<Spanned<Vec<i64>>>,
    run_in: Option<Spanned<Vec<String>>>,
}

impl CronConfig {
    /// Load `$RATA/work/cfg/cron.toml`, or no jobs if it is missing.
    pub fn load(rata: &Rata) -> Result<Self> {
        Self::load_from(&rata.cron_config_path())
    }

    /// Load a cron config from an explicit path, or no jobs if it is missing.
    pub fn load_from(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text, path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(CronConfig {
                path: path.to_path_buf(),
                exists: false,
                jobs: Vec::new(),
            }),
            Err(e) => Err(Error::ConfigRead {
                path: path.to_path_buf(),
                source: e,
            }),
        }
    }

    /// Parse and validate cron config text. `path` is used in messages.
    pub fn parse(text: &str, path: &Path) -> Result<Self> {
        let raw: Raw = toml::from_str(text).map_err(|e| Error::ConfigParse {
            path: path.to_path_buf(),
            message: e.to_string().trim_end().to_string(),
        })?;
        let invalid = |offset: usize, message: String| {
            let (line, column) = line_col(text, offset);
            Error::ConfigInvalid {
                path: path.to_path_buf(),
                line,
                column,
                message,
            }
        };
        if let Some(v) = &raw.version
            && *v.get_ref() != CRON_CONFIG_VERSION
        {
            return Err(invalid(
                v.span().start,
                format!(
                    "unsupported config version {} (expected {CRON_CONFIG_VERSION})",
                    v.get_ref()
                ),
            ));
        }
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut jobs = Vec::with_capacity(raw.job.len());
        for j in raw.job {
            let name = j.name.get_ref().clone();
            let at = j.name.span().start;
            if let Err(msg) = validate_name(&name) {
                return Err(invalid(at, msg.replace("service name", "job name")));
            }
            if let Some(first) = seen.get(&name) {
                return Err(invalid(
                    at,
                    format!("duplicate job name \"{name}\" (first defined on line {first})"),
                ));
            }
            seen.insert(name.clone(), line_col(text, at).0);
            let ctx = |msg: String| format!("job \"{name}\": {msg}");
            if let Some(d) = &j.description
                && d.get_ref().contains(['\n', '\r'])
            {
                return Err(invalid(
                    d.span().start,
                    ctx("description must be a single line".into()),
                ));
            }
            if let Err(msg) = CommandLine::from_spec(j.command.get_ref(), "/") {
                return Err(invalid(
                    j.command.span().start,
                    ctx(format!("command: {msg}")),
                ));
            }
            let (sched_at, entries) = match j.schedule {
                None => (at, Vec::new()),
                Some(s) => {
                    let pos = s.span().start;
                    match s.into_inner() {
                        OneOrMany::One(s) => (pos, vec![s]),
                        OneOrMany::Many(v) => (pos, v),
                    }
                }
            };
            let mut schedule = Vec::with_capacity(entries.len());
            for s in entries {
                let e = Entry::parse(&s)
                    .map_err(|m| invalid(sched_at, ctx(format!("schedule: {m}"))))?;
                if schedule.iter().any(|x: &Entry| x.text() == e.text()) {
                    return Err(invalid(
                        sched_at,
                        ctx(format!("schedule: '{}' is listed twice", e.text())),
                    ));
                }
                schedule.push(e);
            }
            let duration = |v: &Option<Spanned<String>>, field: &str| -> Result<Option<Duration>> {
                let Some(v) = v else { return Ok(None) };
                let d = parse_duration(v.get_ref())
                    .map_err(|m| invalid(v.span().start, ctx(format!("{field}: {m}"))))?;
                if d.is_zero() {
                    return Err(invalid(
                        v.span().start,
                        ctx(format!("{field}: must be more than 0s")),
                    ));
                }
                Ok(Some(d))
            };
            let max_runtime = duration(&j.max_runtime, "max_runtime")?;
            let timeout = duration(&j.timeout, "timeout")?;
            let stop_timeout = duration(&j.stop_timeout, "stop_timeout")?;
            if let Some(st) = stop_timeout
                && st > Duration::from_secs(crate::config::MAX_STOP_TIMEOUT)
            {
                return Err(invalid(
                    j.stop_timeout.as_ref().map_or(at, |v| v.span().start),
                    ctx(format!(
                        "stop_timeout: must be at most {}",
                        crate::monitor::format::short_duration(Duration::from_secs(
                            crate::config::MAX_STOP_TIMEOUT
                        ))
                    )),
                ));
            }
            let ok_exit = match j.ok_exit {
                None => vec![0],
                Some(v) => {
                    if v.get_ref().is_empty() {
                        return Err(invalid(
                            v.span().start,
                            ctx("ok_exit: needs at least one exit code".into()),
                        ));
                    }
                    v.into_inner()
                }
            };
            let run_in = match j.run_in {
                None => None,
                Some(v) => {
                    let start = v.span().start;
                    let mut roles = Vec::new();
                    for r in v.get_ref() {
                        let role = crate::cluster::Role::parse(r).ok_or_else(|| {
                            invalid(
                                start,
                                ctx(format!(
                                    "run_in takes \"primary\", \"secondary\", and \"tertiary\" (got \"{r}\")"
                                )),
                            )
                        })?;
                        if !roles.contains(&role) {
                            roles.push(role);
                        }
                    }
                    if roles.is_empty() {
                        return Err(invalid(
                            start,
                            ctx("run_in needs at least one role (leave it out to run in every state)".into()),
                        ));
                    }
                    Some(roles)
                }
            };
            jobs.push(Job {
                name,
                description: j.description.map(Spanned::into_inner),
                schedule,
                command: j.command.into_inner(),
                max_runtime,
                timeout,
                stop_timeout: stop_timeout.unwrap_or(DEFAULT_STOP_TIMEOUT),
                ok_exit,
                run_in,
            });
        }
        Ok(CronConfig {
            path: path.to_path_buf(),
            exists: true,
            jobs,
        })
    }

    /// Look up a job by name: an exact match, or else the only job whose
    /// name matches ignoring ASCII case.
    pub fn lookup(&self, name: &str) -> Result<&Job> {
        if let Some(j) = self.jobs.iter().find(|j| j.name == name) {
            return Ok(j);
        }
        let folded: Vec<&Job> = self
            .jobs
            .iter()
            .filter(|j| j.name.eq_ignore_ascii_case(name))
            .collect();
        match folded.as_slice() {
            [one] => Ok(one),
            [] => Err(Error::UnknownJob {
                name: name.to_string(),
                configured: self.jobs.iter().map(|j| j.name.clone()).collect(),
            }),
            many => Err(Error::AmbiguousJob {
                name: name.to_string(),
                matches: many.iter().map(|j| j.name.clone()).collect(),
            }),
        }
    }

    /// The jobs named in `names`, in config order; every job when `names`
    /// is empty. Unknown names are an error.
    pub fn select(&self, names: &[String]) -> Result<Vec<&Job>> {
        if names.is_empty() {
            return Ok(self.jobs.iter().collect());
        }
        let mut chosen = Vec::with_capacity(names.len());
        for n in names {
            chosen.push(self.lookup(n)?.name.as_str());
        }
        Ok(self
            .jobs
            .iter()
            .filter(|j| chosen.contains(&j.name.as_str()))
            .collect())
    }

    /// Settings that are valid but may not do what they seem to.
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        for j in &self.jobs {
            if let (Some(m), Some(t)) = (j.max_runtime, j.timeout)
                && t <= m
            {
                out.push(format!(
                    "job \"{}\": timeout ({}) is not longer than max_runtime ({}), so a run is stopped before it is reported as too long",
                    j.name,
                    crate::monitor::format::short_duration(t),
                    crate::monitor::format::short_duration(m)
                ));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<CronConfig> {
        CronConfig::parse(text, Path::new("cron.toml"))
    }

    fn err(text: &str) -> String {
        parse(text).unwrap_err().to_string()
    }

    #[test]
    fn full_job() {
        let c = parse(
            r#"
version = 1
[[job]]
name = "ARCHIVE"
description = "Compress"
schedule = ["15 3 * * *", "@reboot"]
command = "rata archive"
max_runtime = "30m"
timeout = "2h"
stop_timeout = "20s"
ok_exit = [0, 1]

[[job]]
name = "MANUAL"
command = ["sh", "-c", "true"]
"#,
        )
        .unwrap();
        let a = &c.jobs[0];
        assert_eq!(a.schedule.len(), 2);
        assert_eq!(a.schedule_text(), "15 3 * * *, @reboot");
        assert_eq!(a.max_runtime, Some(Duration::from_secs(1800)));
        assert_eq!(a.timeout, Some(Duration::from_secs(7200)));
        assert_eq!(a.stop_timeout, Duration::from_secs(20));
        assert_eq!(a.ok_exit, [0, 1]);
        assert_eq!(a.entry_for(Trigger::Reboot).unwrap().text(), "@reboot");
        let m = &c.jobs[1];
        assert!(m.schedule.is_empty());
        assert_eq!(m.schedule_text(), "manual");
        assert_eq!(m.stop_timeout, DEFAULT_STOP_TIMEOUT);
        assert_eq!(m.ok_exit, [0]);
        assert_eq!(c.lookup("archive").unwrap().name, "ARCHIVE");
        assert!(c.lookup("nope").is_err());
        // A single string works too.
        let c = parse("[[job]]\nname = \"A\"\nschedule = \"@daily\"\ncommand = \"x\"\n").unwrap();
        assert_eq!(c.jobs[0].schedule_text(), "@daily");
    }

    #[test]
    fn errors_have_positions() {
        assert!(
            err("[[job]]\nname = \"A\"\nschedule = \"61 * * * *\"\ncommand = \"x\"\n")
                .contains("cron.toml:3:12: job \"A\": schedule: minute field '61'")
        );
        assert!(err("[[job]]\nname = \"1A\"\ncommand = \"x\"\n").contains("invalid job name"));
        assert!(
            err("[[job]]\nname = \"A\"\ncommand = \"x\"\n[[job]]\nname = \"A\"\ncommand = \"y\"\n")
                .contains("duplicate job name \"A\" (first defined on line 2)")
        );
        assert!(
            err("[[job]]\nname = \"A\"\ncommand = \"x\"\nmax_runtime = \"5\"\n")
                .contains("max_runtime: '5' is not a duration")
        );
        assert!(
            err("[[job]]\nname = \"A\"\ncommand = \"x\"\ntimeout = \"0s\"\n")
                .contains("timeout: must be more than 0s")
        );
        assert!(
            err("[[job]]\nname = \"A\"\ncommand = \"\"\n").contains("command: command is empty")
        );
        assert!(err("[[job]]\nname = \"A\"\ncommand = \"x\"\nfoo = 1\n").contains("unknown field"));
        assert!(
            err("[[job]]\nname = \"A\"\ncommand = \"x\"\nschedule = [\"@daily\", \"@daily\"]\n")
                .contains("listed twice")
        );
        assert!(
            err("[[job]]\nname = \"A\"\ncommand = \"x\"\nok_exit = []\n")
                .contains("needs at least one")
        );
        assert!(err("version = 2\n").contains("unsupported config version 2"));
    }

    #[test]
    #[cfg(feature = "rex")]
    fn init_template_is_valid() {
        let dir = tempfile::tempdir().unwrap();
        let mut env = crate::rex::Env::new();
        env.set_file_root(Some(dir.path().to_path_buf()));
        let src = crate::rex::Source::new("core/cfg/cron.toml", crate::init::CRON_TEMPLATE);
        let text = crate::rex::template::render_toml(&env, &src).unwrap();
        let c = parse(&text).unwrap();
        assert_eq!(c.jobs.len(), 1);
        assert_eq!(c.jobs[0].name, "ARCHIVE");
        assert_eq!(c.jobs[0].schedule_text(), "15 3 * * *, @reboot");
    }

    #[test]
    fn missing_file_means_no_jobs() {
        let dir = tempfile::tempdir().unwrap();
        let c = CronConfig::load_from(&dir.path().join("cron.toml")).unwrap();
        assert!(!c.exists);
        assert!(c.jobs.is_empty());
    }

    #[test]
    fn warns_when_timeout_is_not_longer() {
        let c = parse(
            "[[job]]\nname = \"A\"\ncommand = \"x\"\nmax_runtime = \"1h\"\ntimeout = \"30m\"\n",
        )
        .unwrap();
        assert_eq!(c.warnings().len(), 1);
    }
}
