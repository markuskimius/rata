//! `$RATA/work/cron/run_YYYYMMDD.csv`: one row per run start, end, or skip.

use std::time::Duration;

use serde::Serialize;

use crate::datetime::RataTime;
use crate::env::Rata;
use crate::lock::Lock;
use crate::monitor::jobs::Outcome;
use crate::monitor::sample::{Fields, Row};
use crate::monitor::store;

/// What a row records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Event {
    /// A run started.
    Start,
    /// A run ended (or could not start, or was found lost).
    End,
    /// A run was skipped because the job was still running.
    Skip,
}

impl Event {
    /// `start`, `end`, or `skip`.
    pub fn as_str(self) -> &'static str {
        match self {
            Event::Start => "start",
            Event::End => "end",
            Event::Skip => "skip",
        }
    }

    fn parse(s: &str) -> Option<Event> {
        [Event::Start, Event::End, Event::Skip]
            .into_iter()
            .find(|e| e.as_str() == s)
    }
}

/// One row of `run_YYYYMMDD.csv`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunRow {
    /// When it happened.
    pub time: RataTime,
    /// The job's name.
    pub job: String,
    /// Start, end, or skip.
    pub event: Event,
    /// The run id (empty on skip rows).
    pub run: String,
    /// The schedule entry that fired, or `manual`.
    pub trigger: String,
    /// The job's PID.
    pub pid: Option<u32>,
    /// The exit code (end rows; empty for a lost run).
    pub exit_code: Option<i64>,
    /// The signal that ended the job (Unix).
    pub signal: Option<String>,
    /// Seconds from start to end.
    pub duration_s: Option<f64>,
    /// The `max_runtime` in force, in seconds.
    pub max_runtime_s: Option<u64>,
    /// How it ended (end rows).
    pub outcome: Option<Outcome>,
    /// Why it was skipped, could not start, was stopped, or was lost.
    pub message: String,
}

fn opt<T: ToString>(v: &Option<T>) -> String {
    v.as_ref().map(|v| v.to_string()).unwrap_or_default()
}

impl Row for RunRow {
    const CATEGORY: &'static str = "run";
    const HEADER: &'static [&'static str] = &[
        "time",
        "job",
        "event",
        "run",
        "trigger",
        "pid",
        "exit_code",
        "signal",
        "duration_s",
        "max_runtime_s",
        "outcome",
        "message",
    ];

    fn time(&self) -> RataTime {
        self.time
    }

    fn to_record(&self) -> Vec<String> {
        vec![
            self.time.to_string(),
            self.job.clone(),
            self.event.as_str().to_string(),
            self.run.clone(),
            self.trigger.clone(),
            opt(&self.pid),
            opt(&self.exit_code),
            opt(&self.signal),
            opt(&self.duration_s.map(|d| format!("{d:.3}"))),
            opt(&self.max_runtime_s),
            opt(&self.outcome.map(Outcome::as_str)),
            self.message.clone(),
        ]
    }

    fn from_fields(f: &Fields<'_>) -> Option<Self> {
        Some(RunRow {
            time: f.time()?,
            job: f.str("job")?,
            event: Event::parse(&f.str("event")?)?,
            run: f.str("run")?,
            trigger: f.str("trigger")?,
            pid: f.opt("pid"),
            exit_code: f.opt("exit_code"),
            signal: f.str("signal").filter(|s| !s.is_empty()),
            duration_s: f.opt("duration_s"),
            max_runtime_s: f.opt("max_runtime_s"),
            outcome: f.str("outcome").and_then(|s| Outcome::parse(&s)),
            message: f.str("message")?,
        })
    }
}

/// Append `row` to today's (the row's local date) run file. Rows from
/// runners running at the same time are kept whole by a short lock.
pub fn append(rata: &Rata, row: &RunRow) -> std::io::Result<()> {
    let _ = std::fs::create_dir_all(rata.cron_run_dir());
    // Without the lock, two first rows of a day could both write a header;
    // still write the row if the lock cannot be had.
    let _lock = Lock::acquire_named(rata, "cron/csv.lock", Duration::from_secs(5)).ok();
    let mut w = store::Writer::new(&rata.cron_dir())?;
    w.append(row.time.datetime().date(), std::slice::from_ref(row))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let rata = Rata::from_path(dir.path()).unwrap();
        let time: RataTime = "2026-11-28 08:14:21.771200455 -0500 ".parse().unwrap();
        let row = RunRow {
            time,
            job: "REPORT".into(),
            event: Event::End,
            run: "REPORT_20261128_080000.0".into(),
            trigger: "0 8,20 * * *".into(),
            pid: Some(48977),
            exit_code: Some(1),
            signal: None,
            duration_s: Some(861.7691),
            max_runtime_s: Some(600),
            outcome: Some(Outcome::Failed),
            message: String::new(),
        };
        append(&rata, &row).unwrap();
        let text = std::fs::read_to_string(rata.cron_dir().join("run_20261128.csv")).unwrap();
        assert_eq!(
            text,
            "time,job,event,run,trigger,pid,exit_code,signal,duration_s,max_runtime_s,outcome,message\n\
             2026-11-28 08:14:21.771200455 -0500 ,REPORT,end,REPORT_20261128_080000.0,\"0 8,20 * * *\",48977,1,,861.769,600,failed,\n"
        );
        let rows: Vec<RunRow> = store::rows_on(&rata.cron_dir(), &[time.datetime().date()]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].trigger, "0 8,20 * * *");
        assert_eq!(rows[0].outcome, Some(Outcome::Failed));
    }
}
