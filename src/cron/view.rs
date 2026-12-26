//! What `rata job` shows: each job with its state file, levels, and next
//! run. `rata job` renders it; [`to_json`] is both `rata job --json` and
//! the document RATA_CRON serves on its RMP `status` topic.

use serde_json::{Value, json};

use super::Job;
use crate::datetime::RataTime;
use crate::env::Rata;
use crate::monitor::check::Level;
use crate::monitor::format;
use crate::monitor::jobs::{self, Fact, JobItem, JobState, Phase, RunState};

/// The `rata job --json` document, which RATA_CRON also serves on its RMP
/// `status` topic: the jobs' level and summary, and each job with its
/// schedule, next run, state file, and levels. `names` limits it to those
/// jobs (matched as [`CronConfig::select`](super::CronConfig::select)
/// does); empty, it covers every job in `cfg`.
pub fn status_json(rata: &Rata, cfg: &super::CronConfig, names: &[String]) -> crate::Result<Value> {
    let selected = cfg.select(names)?;
    let now = jiff::ZonedDateTime::now();
    let rows = rows(rata, &selected, &now);
    Ok(to_json(&rows, now.timestamp()))
}

/// One job as `rata job status` shows it.
pub(crate) struct Row<'a> {
    pub(crate) job: &'a Job,
    pub(crate) state: Option<JobState>,
    pub(crate) item: Option<JobItem>,
    /// The latest run, while it is going.
    pub(crate) running: Option<RunState>,
    pub(crate) next: Option<jiff::ZonedDateTime>,
}

impl Row<'_> {
    /// The job's levels, by metric.
    pub(crate) fn facts(&self) -> Vec<(&'static str, &Fact)> {
        let Some(i) = &self.item else {
            return Vec::new();
        };
        [
            ("job.failed", &i.failed),
            ("job.runtime", &i.runtime),
            ("job.skipped", &i.skipped),
        ]
        .into_iter()
        .filter_map(|(m, f)| f.as_ref().map(|f| (m, f)))
        .collect()
    }

    /// The worst of its levels, if it has any.
    pub(crate) fn level(&self) -> Option<Level> {
        self.facts().iter().map(|(_, f)| f.level).max()
    }
}

/// Read each job's state file and judge it at `now`.
pub(crate) fn rows<'a>(
    rata: &Rata,
    selected: &[&'a Job],
    now: &jiff::ZonedDateTime,
) -> Vec<Row<'a>> {
    selected
        .iter()
        .map(|job| {
            let state = jobs::read(rata, &job.name);
            let alive = state
                .as_ref()
                .and_then(|s| s.run.as_ref())
                .is_some_and(|r| r.state == Phase::Running && r.alive());
            let item = state
                .as_ref()
                .map(|s| jobs::item(s, now.timestamp(), alive));
            let running = state.as_ref().and_then(|s| s.run.clone()).filter(|_| alive);
            Row {
                job,
                state,
                item,
                running,
                next: job.next_run(now),
            }
        })
        .collect()
}

/// The worst level of `rows`, `ok` without any.
pub(crate) fn worst(rows: &[Row]) -> Level {
    rows.iter()
        .filter_map(Row::level)
        .max()
        .unwrap_or(Level::Ok)
}

/// The one-line summary: the problems, worst first, or how many jobs there
/// are and how many are running.
pub(crate) fn summary(rows: &[Row]) -> String {
    let problems: Vec<(Level, &str)> = rows
        .iter()
        .flat_map(|r| {
            r.facts()
                .into_iter()
                .map(|(_, f)| (f.level, f.text.as_str()))
        })
        .collect();
    let n = rows.len();
    let running = rows.iter().filter(|r| r.running.is_some()).count();
    let ok = match (n, running) {
        (0, _) => "no jobs".to_string(),
        (_, 0) => format!("{n} job{}, none running", if n == 1 { "" } else { "s" }),
        _ => format!(
            "{n} job{}, {running} running",
            if n == 1 { "" } else { "s" }
        ),
    };
    format::summary(&problems, &ok)
}

/// The JSON document.
pub(crate) fn to_json(rows: &[Row], now: jiff::Timestamp) -> Value {
    let jobs: Vec<Value> = rows
        .iter()
        .map(|r| {
            let checks: Vec<Value> = r
                .facts()
                .iter()
                .map(|(m, f)| {
                    json!({
                        "metric": m, "level": f.level, "value": f.value,
                        "threshold": f.threshold, "message": f.text,
                    })
                })
                .collect();
            json!({
                "name": r.job.name,
                "description": r.job.description,
                "schedule": r.job.schedule.iter().map(|e| e.text()).collect::<Vec<_>>(),
                "command": r.job.command,
                "max_runtime_secs": r.job.max_runtime.map(|d| d.as_secs()),
                "timeout_secs": r.job.timeout.map(|d| d.as_secs()),
                "next": r.next.as_ref().map(|z| RataTime::from_timestamp(z.timestamp())),
                "running": r.running.is_some(),
                "running_secs": r.running.as_ref().map(|run| run.elapsed(now).floor()),
                "level": r.level(),
                "checks": checks,
                "state": r.state,
            })
        })
        .collect();
    json!({
        "version": 1,
        "level": worst(rows),
        "summary": summary(rows),
        "jobs": jobs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cron::CronConfig;

    fn fact(level: Level, text: &str) -> Option<Fact> {
        Some(Fact {
            level,
            value: None,
            threshold: None,
            text: text.into(),
        })
    }

    #[test]
    fn summaries_and_levels() {
        let cfg = CronConfig::parse(
            "[[job]]\nname = \"A\"\ncommand = \"x\"\nschedule = \"0 3 * * *\"\n\
             [[job]]\nname = \"B\"\ncommand = \"x\"\n",
            std::path::Path::new("cron.toml"),
        )
        .unwrap();
        let row = |i: usize| Row {
            job: &cfg.jobs[i],
            state: None,
            item: None,
            running: None,
            next: None,
        };
        assert_eq!(summary(&[]), "no jobs");
        assert_eq!(worst(&[]), Level::Ok);
        let rows = [row(0), row(1)];
        assert_eq!(summary(&rows), "2 jobs, none running");
        assert_eq!(summary(&rows[..1]), "1 job, none running");

        let mut bad = row(1);
        bad.item = Some(JobItem {
            name: "B".into(),
            failed: fact(Level::Error, "job B failed (exit 1)"),
            runtime: fact(Level::Warn, "job B ran 20m 00s (max 15m)"),
            skipped: fact(Level::Ok, "job B not skipped"),
        });
        let rows = [row(0), bad];
        assert_eq!(worst(&rows), Level::Error);
        assert_eq!(rows[1].level(), Some(Level::Error));
        assert_eq!(rows[0].level(), None);
        assert_eq!(
            summary(&rows),
            "job B failed (exit 1), job B ran 20m 00s (max 15m)"
        );
        let doc = to_json(&rows, jiff::Timestamp::now());
        assert_eq!(doc["level"], "error");
        assert_eq!(doc["summary"], summary(&rows));
        assert_eq!(doc["jobs"][1]["checks"].as_array().unwrap().len(), 3);
    }
}
