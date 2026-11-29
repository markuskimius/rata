//! Job state files, `$RATA/work/cron/state/<JOB>.json`, and the levels the
//! monitor gives jobs.
//!
//! rata-cron's runners write one file per job: its latest run, its latest
//! run that ended, and the last time a timed run was skipped. The monitor
//! and `rata job` read them; neither reads `cron.toml` or works out
//! schedules. Each job gets three facts, one per metric:
//!
//! | Metric | Level |
//! |---|---|
//! | `job.failed` | `error` when the latest ended run's outcome is not `ok` (clears on the next `ok` run) |
//! | `job.runtime` | `error` while a run is past its `max_runtime`; `warn` once a run that went past it has ended (clears when the job next starts) |
//! | `job.skipped` | `error` when a timed run was skipped because the last one was still going (clears when the job next starts) |

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::check::Level;
use super::format;
use crate::datetime::RataTime;
use crate::env::Rata;

/// Whether a run is going.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// The runner started it, and has not recorded its end.
    Running,
    /// Its end was recorded.
    Ended,
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// The exit code is in `ok_exit`.
    Ok,
    /// Any other exit code, including 127 (could not start).
    Failed,
    /// Stopped by `rata job stop`.
    Stopped,
    /// Stopped because it ran past `timeout`.
    Timeout,
    /// The runner ended before the job did, so how it ended is unknown.
    Lost,
}

impl Outcome {
    /// `ok`, `failed`, `stopped`, `timeout`, or `lost`.
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Failed => "failed",
            Outcome::Stopped => "stopped",
            Outcome::Timeout => "timeout",
            Outcome::Lost => "lost",
        }
    }

    /// Parse `ok`, `failed`, `stopped`, `timeout`, or `lost`.
    pub fn parse(s: &str) -> Option<Outcome> {
        [
            Outcome::Ok,
            Outcome::Failed,
            Outcome::Stopped,
            Outcome::Timeout,
            Outcome::Lost,
        ]
        .into_iter()
        .find(|o| o.as_str() == s)
    }
}

/// One run, as recorded in a state file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunState {
    /// The run id: the log file's name without `.log`.
    pub run: String,
    /// The schedule entry that fired, or `manual`.
    pub trigger: String,
    /// Running or ended.
    pub state: Phase,
    /// When it started.
    pub started: RataTime,
    /// The runner's PID.
    pub runner_pid: u32,
    /// When the runner started, in seconds since the Unix epoch.
    pub runner_started: Option<u64>,
    /// The job's PID (none if it could not be started).
    pub pid: Option<u32>,
    /// When the job's process started, in seconds since the Unix epoch.
    pub pid_started: Option<u64>,
    /// The `max_runtime` in force when it started, in seconds.
    pub max_runtime_s: Option<u64>,
    /// When it ended.
    pub ended: Option<RataTime>,
    /// Its exit code (128 + n for a signal on Unix).
    pub exit_code: Option<i64>,
    /// The signal that ended it (Unix).
    pub signal: Option<String>,
    /// Seconds from start to end.
    pub duration_s: Option<f64>,
    /// How it ended.
    pub outcome: Option<Outcome>,
    /// Why it could not start, or was stopped or lost.
    pub message: Option<String>,
}

impl RunState {
    /// Whether the runner or the job is still alive.
    pub fn alive(&self) -> bool {
        let runner = self
            .runner_started
            .is_some_and(|t| crate::process::alive(self.runner_pid, t));
        runner || self.job_alive()
    }

    /// Whether the job's process is still alive.
    pub fn job_alive(&self) -> bool {
        matches!((self.pid, self.pid_started), (Some(p), Some(t)) if crate::process::alive(p, t))
    }

    /// Seconds from its start to `now`.
    pub fn elapsed(&self, now: Timestamp) -> f64 {
        now.duration_since(self.started.timestamp)
            .as_secs_f64()
            .max(0.0)
    }
}

/// A job's state file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobState {
    /// The job's name.
    pub job: String,
    /// Its latest run.
    pub run: Option<RunState>,
    /// Its latest run that ended (the same as `run` once that ends).
    pub last_end: Option<RunState>,
    /// The last time a timed run was skipped because a run was going.
    pub skipped: Option<RataTime>,
}

impl JobState {
    /// An empty state for `job`.
    pub fn new(job: &str) -> Self {
        JobState {
            job: job.to_string(),
            run: None,
            last_end: None,
            skipped: None,
        }
    }

    /// The latest run, if it is still going (its runner or job is alive).
    pub fn running(&self) -> Option<&RunState> {
        self.run
            .as_ref()
            .filter(|r| r.state == Phase::Running && r.alive())
    }

    /// The latest run, if it is recorded as running but neither its runner
    /// nor its job is alive: it was lost.
    pub fn lost(&self) -> Option<&RunState> {
        self.run
            .as_ref()
            .filter(|r| r.state == Phase::Running && !r.alive())
    }

    /// Whether a timed run was skipped after the latest run started.
    pub fn skipped_since_start(&self) -> bool {
        match (&self.skipped, &self.run) {
            (Some(s), Some(r)) => s.timestamp > r.started.timestamp,
            (Some(_), None) => true,
            _ => false,
        }
    }
}

/// The path of `job`'s state file.
pub fn state_path(rata: &Rata, job: &str) -> PathBuf {
    rata.cron_state_dir().join(format!("{job}.json"))
}

/// Read `job`'s state file, if it exists and is valid.
pub fn read(rata: &Rata, job: &str) -> Option<JobState> {
    read_file(&state_path(rata, job))
}

fn read_file(path: &Path) -> Option<JobState> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Every valid state file, sorted by job name.
pub fn read_all(rata: &Rata) -> Vec<JobState> {
    let Ok(entries) = fs::read_dir(rata.cron_state_dir()) else {
        return Vec::new();
    };
    let mut out: Vec<JobState> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| read_file(&e.path()))
        .collect();
    out.sort_by(|a, b| a.job.cmp(&b.job));
    out
}

/// Write `state` to its file: to a temporary file first, then renamed over
/// the old one, so a reader never sees half a file.
pub fn write(rata: &Rata, state: &JobState) -> io::Result<()> {
    let dir = rata.cron_state_dir();
    fs::create_dir_all(&dir)?;
    let path = state_path(rata, &state.job);
    let tmp = dir.join(format!(".{}.{}.tmp", state.job, std::process::id()));
    let text = serde_json::to_string_pretty(state).map_err(io::Error::other)?;
    fs::write(&tmp, text + "\n")?;
    // On Windows a rename can fail for a moment while another process has
    // the file open; try a few times.
    let mut last = None;
    for _ in 0..20 {
        match fs::rename(&tmp, &path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(last.expect("at least one attempt"))
}

/// One job's level for one metric.
#[derive(Debug, Clone, PartialEq)]
pub struct Fact {
    /// The level.
    pub level: Level,
    /// The value recorded in `check_*.csv`: the exit code, seconds, or 1/0.
    pub value: Option<f64>,
    /// The threshold that goes with it (`max_runtime`, in seconds).
    pub threshold: Option<f64>,
    /// What it is, for people: `job SYNC running 32m 05s (max 15m)`.
    pub text: String,
}

/// A job as the monitor judges it.
#[derive(Debug, Clone, PartialEq)]
pub struct JobItem {
    /// The job's name.
    pub name: String,
    /// `job.failed`, once a run has ended (or was lost).
    pub failed: Option<Fact>,
    /// `job.runtime`, once a run has started.
    pub runtime: Option<Fact>,
    /// `job.skipped`.
    pub skipped: Option<Fact>,
}

/// Judge every job that has a state file.
pub fn items(rata: &Rata, now: Timestamp) -> Vec<JobItem> {
    read_all(rata)
        .iter()
        .map(|s| {
            let alive = s.run.as_ref().is_some_and(RunState::alive);
            item(s, now, alive)
        })
        .collect()
}

/// Judge one job. `alive` says whether its latest run's runner or job
/// process is alive (only used while the run is recorded as running).
pub fn item(s: &JobState, now: Timestamp, alive: bool) -> JobItem {
    let name = &s.job;
    let running = s
        .run
        .as_ref()
        .filter(|r| r.state == Phase::Running && alive);
    let lost = s
        .run
        .as_ref()
        .filter(|r| r.state == Phase::Running && !alive);
    let failed = match (lost, &s.last_end) {
        (Some(_), _) => Some(Fact {
            level: Level::Error,
            value: None,
            threshold: None,
            text: format!("job {name} lost (its runner ended before the job)"),
        }),
        (None, Some(end)) => Some(end_fact(name, end)),
        (None, None) => None,
    };
    let runtime = s.run.as_ref().map(|r| {
        let max = r.max_runtime_s;
        let threshold = max.map(|m| m as f64);
        let max_text = |m: u64| {
            format!(
                " (max {})",
                format::short_duration(std::time::Duration::from_secs(m))
            )
        };
        if running.is_some() {
            let secs = r.elapsed(now);
            let over = max.is_some_and(|m| secs > m as f64);
            Fact {
                level: if over { Level::Error } else { Level::Ok },
                value: Some(secs.floor()),
                threshold,
                text: format!(
                    "job {name} running {}{}",
                    format::duration(secs as u64),
                    max.filter(|_| over).map(max_text).unwrap_or_default()
                ),
            }
        } else if let Some(d) = r.duration_s {
            let over = max.is_some_and(|m| d > m as f64);
            Fact {
                level: if over { Level::Warn } else { Level::Ok },
                value: Some(d),
                threshold,
                text: format!(
                    "job {name} ran {}{}",
                    format::duration(d as u64),
                    max.filter(|_| over).map(max_text).unwrap_or_default()
                ),
            }
        } else {
            Fact {
                level: Level::Ok,
                value: None,
                threshold,
                text: format!("job {name} lost"),
            }
        }
    });
    let skipped = Some(if s.skipped_since_start() {
        Fact {
            level: Level::Error,
            value: Some(1.0),
            threshold: None,
            text: format!("job {name} skipped (previous run still going)"),
        }
    } else {
        Fact {
            level: Level::Ok,
            value: Some(0.0),
            threshold: None,
            text: format!("job {name} not skipped"),
        }
    });
    JobItem {
        name: name.clone(),
        failed,
        runtime,
        skipped,
    }
}

fn end_fact(name: &str, end: &RunState) -> Fact {
    let code = match (end.exit_code, &end.signal) {
        (Some(c), Some(sig)) => format!("exit {c}, {sig}"),
        (Some(c), None) => format!("exit {c}"),
        (None, _) => "no exit code".into(),
    };
    let (level, text) = match end.outcome.unwrap_or(Outcome::Failed) {
        Outcome::Ok => (Level::Ok, format!("job {name} ok ({code})")),
        Outcome::Failed if end.pid.is_none() => (
            Level::Error,
            format!(
                "job {name} could not start ({})",
                end.message.as_deref().unwrap_or(&code)
            ),
        ),
        Outcome::Failed => (Level::Error, format!("job {name} failed ({code})")),
        Outcome::Stopped => (
            Level::Error,
            format!("job {name} stopped by rata job stop ({code})"),
        ),
        Outcome::Timeout => (
            Level::Error,
            format!("job {name} stopped by its timeout ({code})"),
        ),
        Outcome::Lost => (
            Level::Error,
            format!("job {name} lost (its runner ended before the job)"),
        ),
    };
    Fact {
        level,
        value: end.exit_code.map(|c| c as f64),
        threshold: None,
        text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(secs: i64) -> RataTime {
        RataTime::from_timestamp(Timestamp::from_second(1_790_000_000 + secs).unwrap())
    }

    fn run(started: i64, max: Option<u64>) -> RunState {
        RunState {
            run: "SYNC_20261128_084500.0".into(),
            trigger: "*/15 * * * *".into(),
            state: Phase::Running,
            started: t(started),
            runner_pid: 1,
            runner_started: Some(1),
            pid: Some(2),
            pid_started: Some(2),
            max_runtime_s: max,
            ended: None,
            exit_code: None,
            signal: None,
            duration_s: None,
            outcome: None,
            message: None,
        }
    }

    fn ended(mut r: RunState, secs: f64, code: i64, outcome: Outcome) -> RunState {
        r.state = Phase::Ended;
        r.duration_s = Some(secs);
        r.exit_code = Some(code);
        r.outcome = Some(outcome);
        r
    }

    fn levels(i: &JobItem) -> [Option<Level>; 3] {
        [
            i.failed.as_ref().map(|f| f.level),
            i.runtime.as_ref().map(|f| f.level),
            i.skipped.as_ref().map(|f| f.level),
        ]
    }

    #[test]
    fn runtime_error_while_running_warn_after() {
        let mut s = JobState::new("SYNC");
        s.run = Some(run(0, Some(900)));
        // Running, within max: nothing failed yet.
        let i = item(&s, t(600).timestamp, true);
        assert_eq!(levels(&i), [None, Some(Level::Ok), Some(Level::Ok)]);
        // Running past max: error.
        let i = item(&s, t(1000).timestamp, true);
        assert_eq!(i.runtime.as_ref().unwrap().level, Level::Error);
        assert_eq!(
            i.runtime.as_ref().unwrap().text,
            "job SYNC running 16m 40s (max 15m)"
        );
        // Ended past max: warn, and its exit code counts.
        let e = ended(run(0, Some(900)), 1260.0, 0, Outcome::Ok);
        s.run = Some(e.clone());
        s.last_end = Some(e);
        let i = item(&s, t(5000).timestamp, false);
        assert_eq!(
            levels(&i),
            [Some(Level::Ok), Some(Level::Warn), Some(Level::Ok)]
        );
        assert_eq!(i.runtime.unwrap().text, "job SYNC ran 21m 00s (max 15m)");
        // The next start clears the warning but keeps the last result.
        s.run = Some(run(6000, Some(900)));
        let i = item(&s, t(6010).timestamp, true);
        assert_eq!(
            levels(&i),
            [Some(Level::Ok), Some(Level::Ok), Some(Level::Ok)]
        );
    }

    #[test]
    fn failed_stays_until_an_ok_run() {
        let mut s = JobState::new("REPORT");
        let e = ended(run(0, None), 10.0, 1, Outcome::Failed);
        s.run = Some(e.clone());
        s.last_end = Some(e);
        let i = item(&s, t(20).timestamp, false);
        assert_eq!(i.failed.as_ref().unwrap().level, Level::Error);
        assert_eq!(i.failed.unwrap().text, "job REPORT failed (exit 1)");
        // A new run is going: still error.
        s.run = Some(run(100, None));
        assert_eq!(
            item(&s, t(110).timestamp, true).failed.unwrap().level,
            Level::Error
        );
        // Stopped and lost runs are errors too.
        let mut st = ended(run(0, None), 5.0, 143, Outcome::Stopped);
        st.signal = Some("TERM".into());
        s.last_end = Some(st);
        assert_eq!(
            item(&s, t(110).timestamp, true).failed.unwrap().text,
            "job REPORT stopped by rata job stop (exit 143, TERM)"
        );
        let i = item(&s, t(110).timestamp, false);
        assert_eq!(
            i.failed.unwrap().text,
            "job REPORT lost (its runner ended before the job)"
        );
    }

    #[test]
    fn skipped_until_the_next_start() {
        let mut s = JobState::new("SYNC");
        s.run = Some(run(0, None));
        s.skipped = Some(t(900));
        assert_eq!(
            item(&s, t(901).timestamp, true).skipped.unwrap().level,
            Level::Error
        );
        s.run = Some(run(1000, None));
        assert_eq!(
            item(&s, t(1001).timestamp, true).skipped.unwrap().level,
            Level::Ok
        );
    }

    #[test]
    fn state_files_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let rata = Rata::from_path(dir.path()).unwrap();
        let mut s = JobState::new("A");
        s.run = Some(run(0, Some(60)));
        s.skipped = Some(t(5));
        write(&rata, &s).unwrap();
        write(&rata, &JobState::new("B")).unwrap();
        fs::write(rata.cron_state_dir().join("junk.json"), "{").unwrap();
        assert_eq!(read(&rata, "A").unwrap(), s);
        let all = read_all(&rata);
        assert_eq!(
            all.iter().map(|s| s.job.as_str()).collect::<Vec<_>>(),
            ["A", "B"]
        );
    }
}
