//! Stopping a job's run by hand (`rata job stop`).

use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use super::config::Job;
use super::runner;
use super::runs::{self, Event, RunRow};
use crate::datetime::RataTime;
use crate::env::Rata;
use crate::monitor::jobs::{self, Outcome, Phase, RunState};
use crate::process::{self, Graceful};

/// Extra time `stop` allows, beyond the job's `stop_timeout`, for the
/// runner to notice the request, kill the job, and record its end.
const STOP_SLACK: Duration = Duration::from_secs(10);

/// What happened when stopping a job.
#[derive(Debug, Clone, PartialEq)]
pub enum StopOutcome {
    /// No run was going.
    NotRunning,
    /// The run was stopped; its end is recorded.
    Stopped {
        /// The run that was stopped.
        run: Box<RunState>,
    },
    /// The run could not be stopped.
    Failed(String),
}

/// Stop `job`'s run, if one is going, and wait until its end is recorded.
///
/// The runner is asked to stop through a stop file, and stops the job the
/// way `rata stop` stops a service. If the runner is gone but the job is
/// still alive, the job is stopped directly and its run recorded as lost.
pub fn stop(rata: &Rata, job: &Job) -> StopOutcome {
    let Some(st) = jobs::read(rata, &job.name) else {
        return StopOutcome::NotRunning;
    };
    let Some(current) = st.run.filter(|r| r.state == Phase::Running && r.alive()) else {
        return StopOutcome::NotRunning;
    };
    let runner_alive = current
        .runner_started
        .is_some_and(|t| process::alive(current.runner_pid, t));
    if !runner_alive {
        return stop_orphan(rata, job, &current);
    }
    let stop_file = runner::stop_path(rata, &job.name);
    if let Err(e) = fs::write(&stop_file, "") {
        return StopOutcome::Failed(format!("cannot write {}: {e}", stop_file.display()));
    }
    let deadline = Instant::now() + job.stop_timeout + STOP_SLACK;
    loop {
        // The runner holds the lock until it has recorded the end.
        if let Ok(Some(lock)) = runner::try_lock(rata, &job.name) {
            drop(lock);
            break;
        }
        if Instant::now() >= deadline {
            return StopOutcome::Failed(format!(
                "still running {}s after the stop request",
                (job.stop_timeout + STOP_SLACK).as_secs()
            ));
        }
        thread::sleep(Duration::from_millis(100));
    }
    match jobs::read(rata, &job.name).and_then(|s| s.last_end) {
        Some(end) if end.run == current.run => StopOutcome::Stopped { run: Box::new(end) },
        _ => StopOutcome::Failed("the run ended, but its end was not recorded".into()),
    }
}

/// Stop a job whose runner is gone, by its PID, and record the run as lost.
fn stop_orphan(rata: &Rata, job: &Job, current: &RunState) -> StopOutcome {
    let Ok(Some(_lock)) = runner::try_lock(rata, &job.name) else {
        return StopOutcome::Failed("another runner took over the job".into());
    };
    let (Some(pid), Some(started)) = (current.pid, current.pid_started) else {
        return StopOutcome::NotRunning;
    };
    let table = process::scan();
    if let Some(info) = table.processes().iter().find(|p| p.pid == pid).cloned() {
        let graceful = matches!(process::terminate(&info, &table), Ok(Graceful::Sent));
        if !(graceful && wait_gone(pid, started, job.stop_timeout)) {
            let _ = process::kill(&info, &process::scan());
            if !wait_gone(pid, started, Duration::from_secs(5)) {
                return StopOutcome::Failed(format!("pid {pid} survived a forced stop"));
            }
        }
    }
    let now = RataTime::now();
    let ended = runner::update_state(rata, &job.name, |st| {
        let r = st.run.as_mut()?;
        if r.run != current.run {
            return None;
        }
        r.state = Phase::Ended;
        r.ended = Some(now);
        r.outcome = Some(Outcome::Lost);
        r.message = Some("its runner ended before the job; stopped by rata job stop".into());
        st.last_end = Some(r.clone());
        Some(r.clone())
    });
    let Some(r) = ended else {
        return StopOutcome::Failed("the job's state changed while stopping it".into());
    };
    let _ = runs::append(
        rata,
        &RunRow {
            time: now,
            job: job.name.clone(),
            event: Event::End,
            run: r.run.clone(),
            trigger: r.trigger.clone(),
            pid: r.pid,
            exit_code: None,
            signal: None,
            duration_s: None,
            max_runtime_s: r.max_runtime_s,
            outcome: Some(Outcome::Lost),
            message: r.message.clone().unwrap_or_default(),
        },
    );
    StopOutcome::Stopped { run: Box::new(r) }
}

fn wait_gone(pid: u32, started: u64, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if !process::alive(pid, started) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
}
