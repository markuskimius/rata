//! Scheduled jobs: `rata-cron`, the `RATA_CRON` service.
//!
//! RATA_CRON reads `$RATA/work/cfg/cron.toml` when it starts ([`config`])
//! and wakes at the start of every local minute. For each job whose
//! schedule matches ([`schedule`]), it starts a runner ([`launch`],
//! [`runner`]): a separate process that runs the job once, logs its output
//! to `$RATA/work/log/cron/<JOB>_YYYYMMDD_HHMMSS.n.log`, and records the
//! run in `$RATA/work/cron/run_YYYYMMDD.csv` ([`runs`]) and the job's state
//! file ([`crate::monitor::jobs`]).
//!
//! RATA_CRON never runs a job itself, so stopping or restarting it leaves
//! runs that are going untouched. `@reboot` jobs run when it starts and
//! `@shutdown` jobs when it is told to stop. Minutes that pass while it is
//! not running are never made up.

pub mod config;
pub mod control;
pub mod launch;
pub mod runner;
pub mod runs;
pub mod schedule;
#[cfg(feature = "rmp")]
mod serve;
// Without the CLI or RMP, only `status_json` is used.
#[cfg_attr(not(any(feature = "cli", feature = "rmp")), allow(dead_code))]
pub(crate) mod view;

use std::fs;
use std::io::Write;
use std::thread;
use std::time::{Duration, SystemTime};

pub use config::{CronConfig, Job};
pub use view::status_json;

use crate::datetime::RataTime;
use crate::env::Rata;
use crate::error::{Error, Result};
use crate::monitor::{self, jobs, signal};
use runner::Ready;
use schedule::Trigger;

/// How long RATA_CRON waits for a runner it starts to report back, for its
/// log.
const READY_WAIT: Duration = Duration::from_secs(5);

/// Hidden test setting: tick every this many seconds instead of every
/// minute, and run every timed entry that matches the current minute at
/// every tick.
pub const TEST_TICK_VAR: &str = "RATA_CRON_TEST_TICK";

/// Run the scheduler until a stop is requested. Messages go to stderr,
/// which is the service's log file when rata starts it.
pub fn run(rata: &Rata) -> Result<()> {
    let cfg = CronConfig::load(rata)?;
    for dir in [
        rata.cron_dir(),
        rata.cron_state_dir(),
        rata.cron_run_dir(),
        rata.cron_log_dir(),
    ] {
        fs::create_dir_all(&dir)
            .map_err(|e| Error::io(format!("cannot create {}", dir.display()), e))?;
    }
    signal::install();
    let test_tick = std::env::var(TEST_TICK_VAR)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|s| *s > 0)
        .map(Duration::from_secs);
    log(&format!(
        "rata-cron {} started: {} job{} from {}",
        env!("CARGO_PKG_VERSION"),
        cfg.jobs.len(),
        if cfg.jobs.len() == 1 { "" } else { "s" },
        rata.display_path(&cfg.path)
    ));
    tidy(rata, &cfg);
    #[cfg(feature = "rmp")]
    let mut rmp = serve::Status::start(rata, &cfg)?;
    #[cfg(feature = "rmp")]
    let mut tick = || {
        if let Some(r) = rmp.as_mut() {
            r.tick(rata, &cfg);
        }
    };
    #[cfg(not(feature = "rmp"))]
    let mut tick = || {};

    for job in &cfg.jobs {
        if let Some(e) = job.entry_for(Trigger::Reboot) {
            start(rata, job, e.text());
        }
    }

    let every = test_tick.unwrap_or(Duration::from_secs(60));
    let mut last: Option<(jiff::Timestamp, jiff::civil::DateTime)> = None;
    while wait_until(monitor::next_boundary(SystemTime::now(), every), &mut tick) {
        let now = jiff::ZonedDateTime::now();
        let local = schedule::minute_of(now.datetime());
        let due = if test_tick.is_some() {
            vec![local]
        } else {
            schedule::due_minutes(last, now.timestamp(), local)
        };
        let latest = match last {
            Some((_, l)) if l > local => l,
            _ => local,
        };
        last = Some((now.timestamp(), latest));
        for (job, trigger) in due_jobs(&cfg, &due) {
            start(rata, job, trigger);
        }
    }

    log("rata-cron stopping");
    for job in &cfg.jobs {
        if let Some(e) = job.entry_for(Trigger::Shutdown) {
            start(rata, job, e.text());
        }
    }
    signal::mark_done();
    Ok(())
}

/// The jobs to start for the local minutes `due`, with the entry that
/// fired each: a job starts at most once per tick, however many of its
/// entries (or of the minutes) match, and the first matching entry names
/// the trigger.
pub fn due_jobs<'a>(cfg: &'a CronConfig, due: &[jiff::civil::DateTime]) -> Vec<(&'a Job, &'a str)> {
    cfg.jobs
        .iter()
        .filter_map(|job| {
            job.schedule
                .iter()
                .find(|e| due.iter().any(|m| e.matches(*m)))
                .map(|e| (job, e.text()))
        })
        .collect()
}

/// Start a runner for `job` and log what it reports. A job whose `run_in`
/// leaves out the node's role is held: the run is skipped and logged,
/// which isn't an error.
fn start(rata: &Rata, job: &Job, trigger: &str) {
    let role = crate::cluster::current_role(rata);
    if !job.runs_in(role) {
        log(&format!(
            "{} held ({trigger}): runs in {}, and the node is {}",
            job.name,
            job.run_in
                .as_ref()
                .map(|r| r.iter().map(|x| x.as_str()).collect::<Vec<_>>().join(", "))
                .unwrap_or_default(),
            crate::cluster::saved_state(rata).map_or("STOPPED", |s| s.as_str())
        ));
        return;
    }
    match launch::launch(rata, &job.name, trigger, Some(READY_WAIT)) {
        Ok(Some(Ready::Started { run, pid })) => {
            log(&format!(
                "{} started ({trigger}): run {run}, pid {pid}",
                job.name
            ));
        }
        Ok(Some(Ready::Running { run, .. })) => log(&format!(
            "{} skipped ({trigger}): previous run {} still running",
            job.name,
            run.as_deref().unwrap_or("?")
        )),
        Ok(Some(Ready::Failed(why))) => {
            log(&format!("{} could not start ({trigger}): {why}", job.name));
        }
        Ok(None) => {}
        Err(e) => log(&format!("{} could not start ({trigger}): {e}", job.name)),
    }
}

/// Remove what is no longer needed: state files of jobs that are no longer
/// configured (unless they are running), ready files nobody read, and old
/// Windows runner copies.
fn tidy(rata: &Rata, cfg: &CronConfig) {
    for st in jobs::read_all(rata) {
        if !cfg.jobs.iter().any(|j| j.name == st.job) && st.running().is_none() {
            let _ = fs::remove_file(jobs::state_path(rata, &st.job));
        }
    }
    if let Ok(entries) = fs::read_dir(rata.cron_run_dir()) {
        let old = SystemTime::now() - Duration::from_secs(3600);
        for e in entries.filter_map(|e| e.ok()) {
            let is_ready = e.path().extension().is_some_and(|x| x == "ready");
            let stale = e
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t < old);
            if is_ready && stale {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    launch::remove_old_copies(rata);
}

/// Sleep until `t`, calling `tick` every 200 ms or so. Returns false if a
/// stop was requested first.
fn wait_until(t: SystemTime, tick: &mut dyn FnMut()) -> bool {
    loop {
        if signal::stop_requested() {
            return false;
        }
        tick();
        match t.duration_since(SystemTime::now()) {
            Ok(left) if !left.is_zero() => thread::sleep(left.min(Duration::from_millis(200))),
            _ => return !signal::stop_requested(),
        }
    }
}

fn log(msg: &str) {
    let _ = writeln!(std::io::stderr().lock(), "{} {msg}", RataTime::now());
}

/// Whether `svc` runs rata-cron: its start program's file name is
/// `rata-cron` (ignoring case and `.exe` on Windows).
pub fn is_cron(rata: &Rata, svc: &crate::config::Service) -> bool {
    monitor::runs_program(rata, svc, launch::PROGRAM)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn a_job_starts_once_per_tick() {
        let cfg = CronConfig::parse(
            "[[job]]\nname = \"A\"\ncommand = \"x\"\nschedule = [\"@reboot\", \"0 3 * * *\", \"*/30 * * * *\"]\n\
             [[job]]\nname = \"B\"\ncommand = \"x\"\nschedule = \"30 2 * * *\"\n\
             [[job]]\nname = \"C\"\ncommand = \"x\"\n",
            std::path::Path::new("cron.toml"),
        )
        .unwrap();
        let names = |due: &[jiff::civil::DateTime]| -> Vec<(String, String)> {
            due_jobs(&cfg, due)
                .into_iter()
                .map(|(j, t)| (j.name.clone(), t.to_string()))
                .collect()
        };
        let at = |h, m| date(2027, 3, 14).at(h, m, 0, 0);
        // Two entries match 03:00: one run, named by the first.
        assert_eq!(names(&[at(3, 0)]), [("A".into(), "0 3 * * *".into())]);
        assert!(names(&[at(3, 1)]).is_empty());
        // The minutes of a daylight-saving gap: each job once.
        let gap: Vec<_> = (0..=60)
            .map(|m| at(2, 0) + jiff::Span::new().minutes(m))
            .collect();
        assert_eq!(
            names(&gap),
            [
                ("A".into(), "0 3 * * *".into()),
                ("B".into(), "30 2 * * *".into())
            ]
        );
    }
}
