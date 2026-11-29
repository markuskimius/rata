//! The runner: the process that looks after one run of one job.
//!
//! It is `rata-cron` started with the hidden `__run <JOB> --trigger <T>`
//! command (see [`super::launch`]). It takes the job's lock, opens the
//! run's log, starts the command, waits for it to end (stopping it on a
//! stop request or its `timeout`), records the exit code and duration, and
//! exits, which releases the lock.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

use super::config::{CronConfig, Job};
use super::runs::{self, Event, RunRow};
use crate::datetime::RataTime;
use crate::env::Rata;
use crate::lock::Lock;
use crate::logfile;
use crate::monitor::jobs::{self, JobState, Outcome, Phase, RunState};
use crate::process::{self, Graceful};

/// The trigger of a run started with `rata job start`.
pub const MANUAL: &str = "manual";

/// How long a stop waits for the job to exit after killing it.
const KILL_WAIT: Duration = Duration::from_secs(5);

/// How often the runner checks for the job's exit and for a stop request.
const POLL: Duration = Duration::from_millis(100);

/// What a runner reports back to whoever started it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ready {
    /// The job started.
    Started {
        /// The run id.
        run: String,
        /// The job's PID.
        pid: u32,
    },
    /// The job was already running, so this run was skipped (or, for a
    /// manual start, refused).
    Running {
        /// The run that is going, if known.
        run: Option<String>,
        /// Its PID, if known.
        pid: Option<u32>,
    },
    /// The job could not be started.
    Failed(String),
}

impl Ready {
    fn encode(&self) -> String {
        match self {
            Ready::Started { run, pid } => format!("started {run} {pid}"),
            Ready::Running { run, pid } => format!(
                "running {} {}",
                run.as_deref().unwrap_or("-"),
                pid.map_or("-".to_string(), |p| p.to_string())
            ),
            Ready::Failed(m) => format!("failed {m}"),
        }
    }

    fn decode(s: &str) -> Option<Ready> {
        let s = s.trim_end_matches(['\n', '\r']);
        let (kind, rest) = s.split_once(' ').unwrap_or((s, ""));
        match kind {
            "started" => {
                let (run, pid) = rest.split_once(' ')?;
                Some(Ready::Started {
                    run: run.to_string(),
                    pid: pid.parse().ok()?,
                })
            }
            "running" => {
                let (run, pid) = rest.split_once(' ').unwrap_or(("-", "-"));
                Some(Ready::Running {
                    run: (run != "-").then(|| run.to_string()),
                    pid: pid.parse().ok(),
                })
            }
            "failed" => Some(Ready::Failed(rest.to_string())),
            _ => None,
        }
    }
}

/// Write `ready` to `path`, through a temporary file so a reader never sees
/// half of it.
fn write_ready(path: &Path, ready: &Ready) {
    let tmp = path.with_extension("tmp");
    if fs::write(&tmp, ready.encode() + "\n").is_ok() && fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

/// Read and remove a ready file, if the runner has written it.
pub fn take_ready(path: &Path) -> Option<Ready> {
    let text = fs::read_to_string(path).ok()?;
    let r = Ready::decode(&text)?;
    let _ = fs::remove_file(path);
    Some(r)
}

/// The path of `job`'s run lock.
pub fn lock_path(rata: &Rata, job: &str) -> PathBuf {
    rata.cron_run_dir().join(format!("{job}.lock"))
}

/// The path of `job`'s stop request.
pub fn stop_path(rata: &Rata, job: &str) -> PathBuf {
    rata.cron_run_dir().join(format!("{job}.stop"))
}

/// Try to take `job`'s run lock without waiting. `Ok(None)`: a run holds it.
pub fn try_lock(rata: &Rata, job: &str) -> io::Result<Option<File>> {
    fs::create_dir_all(rata.cron_run_dir())?;
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path(rata, job))?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// Read, change, and write `job`'s state file under its state lock.
pub fn update_state<T>(rata: &Rata, job: &str, f: impl FnOnce(&mut JobState) -> T) -> T {
    let _ = fs::create_dir_all(rata.cron_run_dir());
    let _lock = Lock::acquire_named(
        rata,
        &format!("cron/{job}.state.lock"),
        Duration::from_secs(10),
    )
    .ok();
    let mut st = jobs::read(rata, job).unwrap_or_else(|| JobState::new(job));
    let out = f(&mut st);
    if let Err(e) = jobs::write(rata, &st) {
        log(&format!("{job}: cannot write its state file: {e}"));
    }
    out
}

/// Whether `trigger` is a timed schedule entry (not `@reboot`,
/// `@shutdown`, or `manual`).
pub fn is_timed(trigger: &str) -> bool {
    !(trigger == MANUAL || trigger.starts_with('@') && is_event(trigger))
}

fn is_event(trigger: &str) -> bool {
    trigger.eq_ignore_ascii_case("@reboot") || trigger.eq_ignore_ascii_case("@shutdown")
}

/// Write one line to stderr (the runner's is closed; this is for the
/// scheduler and tests), with the time.
fn log(msg: &str) {
    let _ = writeln!(io::stderr().lock(), "{} {msg}", RataTime::now());
}

/// Run `job_name` once. Returns the runner's exit code: 0 when it did its
/// part (the job's own exit code is recorded, not returned), 3 when the job
/// is unknown or its files cannot be written.
pub fn main(rata: &Rata, job_name: &str, trigger: &str, ready: Option<&Path>) -> u8 {
    keep_running_on_signals();
    let say = |r: Ready| {
        if let Some(p) = ready {
            write_ready(p, &r);
        }
    };
    let job = match CronConfig::load(rata).and_then(|c| c.lookup(job_name).cloned()) {
        Ok(j) => j,
        Err(e) => {
            say(Ready::Failed(e.to_string()));
            return 3;
        }
    };
    for dir in [rata.cron_run_dir(), rata.cron_log_dir(), rata.cron_dir()] {
        if let Err(e) = fs::create_dir_all(&dir) {
            say(Ready::Failed(format!(
                "cannot create {}: {e}",
                dir.display()
            )));
            return 3;
        }
    }
    let lock = match try_lock(rata, &job.name) {
        Ok(Some(f)) => f,
        Ok(None) => {
            let current = jobs::read(rata, &job.name).and_then(|s| s.run);
            skip(rata, &job, trigger, current.as_ref());
            say(Ready::Running {
                run: current.as_ref().map(|r| r.run.clone()),
                pid: current.and_then(|r| r.pid),
            });
            return 0;
        }
        Err(e) => {
            say(Ready::Failed(format!("cannot take the job's lock: {e}")));
            return 3;
        }
    };
    // The lock is ours, so no runner is alive. A run still recorded as
    // running lost its runner: if its job is still going, skip; if not,
    // record it as lost.
    let orphan = update_state(rata, &job.name, |st| {
        let r = st.run.as_mut().filter(|r| r.state == Phase::Running)?;
        if r.job_alive() {
            return Some(r.clone());
        }
        let now = RataTime::now();
        r.state = Phase::Ended;
        r.ended = Some(now);
        r.outcome = Some(Outcome::Lost);
        r.message = Some("its runner ended before the job".into());
        let _ = runs::append(rata, &end_row(&job.name, r, now));
        st.last_end = st.run.clone();
        None
    });
    if let Some(r) = orphan {
        skip(rata, &job, trigger, Some(&r));
        say(Ready::Running {
            run: Some(r.run.clone()),
            pid: r.pid,
        });
        return 0;
    }
    let _ = fs::remove_file(stop_path(rata, &job.name));
    let code = run_job(rata, &job, trigger, &say);
    drop(lock);
    code
}

/// Record a skipped run: a CSV row, and for a timed entry, the state's
/// `skipped` time. A manual start records nothing.
fn skip(rata: &Rata, job: &Job, trigger: &str, current: Option<&RunState>) {
    if trigger == MANUAL {
        return;
    }
    let now = RataTime::now();
    let message = match current {
        Some(r) => match r.pid {
            Some(pid) => format!("previous run {} still running (pid {pid})", r.run),
            None => format!("previous run {} still running", r.run),
        },
        None => "previous run still running".into(),
    };
    let _ = runs::append(
        rata,
        &RunRow {
            time: now,
            job: job.name.clone(),
            event: Event::Skip,
            run: String::new(),
            trigger: trigger.to_string(),
            pid: None,
            exit_code: None,
            signal: None,
            duration_s: None,
            max_runtime_s: None,
            outcome: None,
            message,
        },
    );
    if is_timed(trigger) {
        update_state(rata, &job.name, |st| st.skipped = Some(now));
    }
}

fn end_row(job: &str, r: &RunState, time: RataTime) -> RunRow {
    RunRow {
        time,
        job: job.to_string(),
        event: Event::End,
        run: r.run.clone(),
        trigger: r.trigger.clone(),
        pid: r.pid,
        exit_code: r.exit_code,
        signal: r.signal.clone(),
        duration_s: r.duration_s,
        max_runtime_s: r.max_runtime_s,
        outcome: r.outcome,
        message: r.message.clone().unwrap_or_default(),
    }
}

fn run_job(rata: &Rata, job: &Job, trigger: &str, say: &dyn Fn(Ready)) -> u8 {
    let (log_path, log_file) = match logfile::create(&rata.cron_log_dir(), &job.name) {
        Ok(x) => x,
        Err(e) => {
            say(Ready::Failed(format!(
                "cannot create a log file in {}: {e}",
                rata.display_path(&rata.cron_log_dir())
            )));
            return 3;
        }
    };
    let run_id = log_path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_suffix(".log"))
        .unwrap_or_default()
        .to_string();
    let mut log_out = log_file.try_clone().ok();
    let note = |f: &mut Option<File>, msg: &str| {
        if let Some(f) = f.as_mut() {
            let _ = writeln!(f, "{} rata-cron: {msg}", RataTime::now());
        }
    };
    let cmd = job.command_line(rata);
    let me = std::process::id();
    let runner_started = process::start_times(&[me]).get(&me).copied();
    let max_runtime_s = job.max_runtime.map(|d| d.as_secs());
    let started = RataTime::now();
    let mut state = RunState {
        run: run_id.clone(),
        trigger: trigger.to_string(),
        state: Phase::Running,
        started,
        runner_pid: me,
        runner_started,
        pid: None,
        pid_started: None,
        max_runtime_s,
        ended: None,
        exit_code: None,
        signal: None,
        duration_s: None,
        outcome: None,
        message: None,
    };
    note(
        &mut log_out,
        &format!("{} starting ({trigger}): {}", job.name, cmd.joined()),
    );
    let env = [
        ("RATA_JOB", job.name.as_str()),
        ("RATA_JOB_RUN", run_id.as_str()),
        ("RATA_JOB_TRIGGER", trigger),
    ];
    let clock = Instant::now();
    let mut child = match process::spawn_detached_with_env(&cmd, rata, log_file, &env) {
        Ok(c) => c,
        Err(e) => {
            let reason = format!("cannot run {}: {}", cmd.program(), describe_io(&e));
            note(&mut log_out, &format!("{}: {reason}", job.name));
            let now = RataTime::now();
            state.state = Phase::Ended;
            state.ended = Some(now);
            state.exit_code = Some(127);
            state.duration_s = Some(clock.elapsed().as_secs_f64());
            state.outcome = Some(Outcome::Failed);
            state.message = Some(reason.clone());
            update_state(rata, &job.name, |st| {
                st.run = Some(state.clone());
                st.last_end = Some(state.clone());
            });
            let _ = runs::append(rata, &end_row(&job.name, &state, now));
            say(Ready::Failed(reason));
            return 0;
        }
    };
    let pid = child.id();
    state.pid = Some(pid);
    state.pid_started = process::start_times(&[pid]).get(&pid).copied();
    update_state(rata, &job.name, |st| st.run = Some(state.clone()));
    let _ = runs::append(
        rata,
        &RunRow {
            time: started,
            job: job.name.clone(),
            event: Event::Start,
            run: run_id.clone(),
            trigger: trigger.to_string(),
            pid: Some(pid),
            exit_code: None,
            signal: None,
            duration_s: None,
            max_runtime_s,
            outcome: None,
            message: String::new(),
        },
    );
    say(Ready::Started {
        run: run_id.clone(),
        pid,
    });

    let stop_file = stop_path(rata, &job.name);
    let mut stopped: Option<Outcome> = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Ok(st),
            Ok(None) => {}
            Err(e) => break Err(e),
        }
        if stopped.is_none() {
            if stop_file.exists() {
                stopped = Some(Outcome::Stopped);
                note(
                    &mut log_out,
                    &format!("{} stopping (rata job stop)", job.name),
                );
                stop_child(&mut child, job.stop_timeout);
            } else if job.timeout.is_some_and(|t| clock.elapsed() >= t) {
                stopped = Some(Outcome::Timeout);
                note(
                    &mut log_out,
                    &format!(
                        "{} stopping (ran past its timeout of {})",
                        job.name,
                        crate::monitor::format::short_duration(job.timeout.unwrap_or_default())
                    ),
                );
                stop_child(&mut child, job.stop_timeout);
            }
        }
        thread::sleep(POLL);
    };
    let duration = clock.elapsed().as_secs_f64();
    let now = RataTime::now();
    let (exit_code, signal) = match &status {
        Ok(st) => {
            let (c, s) = exit_info(*st);
            (Some(c), s)
        }
        Err(_) => (None, None),
    };
    let outcome = match (stopped, exit_code) {
        (Some(o), _) => o,
        (None, Some(c)) if job.ok_exit.contains(&c) => Outcome::Ok,
        (None, Some(_)) => Outcome::Failed,
        (None, None) => Outcome::Lost,
    };
    state.state = Phase::Ended;
    state.ended = Some(now);
    state.exit_code = exit_code;
    state.signal = signal.clone();
    state.duration_s = Some(duration);
    state.outcome = Some(outcome);
    state.message = match (outcome, &status) {
        (Outcome::Stopped, _) => Some("stopped by rata job stop".into()),
        (Outcome::Timeout, _) => Some(format!(
            "stopped after its timeout of {}",
            crate::monitor::format::short_duration(job.timeout.unwrap_or_default())
        )),
        (_, Err(e)) => Some(format!("cannot wait for the job: {e}")),
        _ => None,
    };
    let code_text = match (exit_code, &signal) {
        (Some(c), Some(s)) => format!("exited {c} ({s})"),
        (Some(c), None) => format!("exited {c}"),
        (None, _) => "ended".into(),
    };
    note(
        &mut log_out,
        &format!(
            "{} {code_text} after {duration:.3}s ({})",
            job.name,
            outcome.as_str()
        ),
    );
    update_state(rata, &job.name, |st| {
        st.run = Some(state.clone());
        st.last_end = Some(state.clone());
    });
    let _ = runs::append(rata, &end_row(&job.name, &state, now));
    let _ = fs::remove_file(&stop_file);
    0
}

/// Stop the job the way `rata stop` stops a service: a graceful signal,
/// then after `timeout`, a forced kill of its tree.
fn stop_child(child: &mut Child, timeout: Duration) {
    let pid = child.id();
    let table = process::scan();
    let Some(info) = table.processes().iter().find(|p| p.pid == pid).cloned() else {
        return;
    };
    if matches!(process::terminate(&info, &table), Ok(Graceful::Sent)) && wait_child(child, timeout)
    {
        return;
    }
    let table = process::scan();
    let _ = process::kill(&info, &table);
    wait_child(child, KILL_WAIT);
}

/// Wait up to `timeout` for `child` to exit. True if it did.
fn wait_child(child: &mut Child, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// The exit code to record, and the signal's name on Unix: a job killed by
/// a signal gets 128 + its number, as a shell reports it.
pub fn exit_info(status: ExitStatus) -> (i64, Option<String>) {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return (128 + i64::from(sig), Some(signal_name(sig)));
        }
    }
    match status.code() {
        // Windows exit codes are unsigned 32-bit numbers.
        #[cfg(windows)]
        Some(c) => (i64::from(c as u32), None),
        #[cfg(not(windows))]
        Some(c) => (i64::from(c), None),
        None => (-1, None),
    }
}

#[cfg(unix)]
fn signal_name(sig: i32) -> String {
    let names = [
        (libc::SIGHUP, "HUP"),
        (libc::SIGINT, "INT"),
        (libc::SIGQUIT, "QUIT"),
        (libc::SIGILL, "ILL"),
        (libc::SIGTRAP, "TRAP"),
        (libc::SIGABRT, "ABRT"),
        (libc::SIGBUS, "BUS"),
        (libc::SIGFPE, "FPE"),
        (libc::SIGKILL, "KILL"),
        (libc::SIGUSR1, "USR1"),
        (libc::SIGSEGV, "SEGV"),
        (libc::SIGUSR2, "USR2"),
        (libc::SIGPIPE, "PIPE"),
        (libc::SIGALRM, "ALRM"),
        (libc::SIGTERM, "TERM"),
        (libc::SIGXCPU, "XCPU"),
        (libc::SIGXFSZ, "XFSZ"),
    ];
    names
        .iter()
        .find(|(n, _)| *n == sig)
        .map_or_else(|| sig.to_string(), |(_, name)| (*name).to_string())
}

fn describe_io(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound => "program not found".into(),
        io::ErrorKind::PermissionDenied => "permission denied".into(),
        _ => e.to_string(),
    }
}

/// Keep the runner alive through the signals that end most processes, so
/// it can record how its job ended. Handlers (not "ignore") are installed,
/// because an ignored signal stays ignored in the job it starts.
#[cfg(unix)]
fn keep_running_on_signals() {
    extern "C" fn handler(_sig: libc::c_int) {}
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler does nothing, which is async-signal-safe.
        unsafe {
            libc::signal(sig, handler as *const () as libc::sighandler_t);
        }
    }
}

#[cfg(windows)]
fn keep_running_on_signals() {
    unsafe extern "system" fn handler(_ctrl: u32) -> windows_sys::core::BOOL {
        1
    }
    // SAFETY: registering a handler that only returns.
    unsafe {
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(handler), 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_round_trip() {
        for r in [
            Ready::Started {
                run: "A_20261128_031500.0".into(),
                pid: 12,
            },
            Ready::Running {
                run: Some("A_20261128_031500.0".into()),
                pid: Some(5),
            },
            Ready::Running {
                run: None,
                pid: None,
            },
            Ready::Failed("cannot run x: program not found".into()),
        ] {
            assert_eq!(Ready::decode(&r.encode()), Some(r));
        }
    }

    #[test]
    fn timed_triggers() {
        assert!(is_timed("15 3 * * *"));
        assert!(is_timed("@daily"));
        assert!(!is_timed("@reboot"));
        assert!(!is_timed("@shutdown"));
        assert!(!is_timed(MANUAL));
    }

    #[cfg(unix)]
    #[test]
    fn signal_exit_codes() {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            exit_info(ExitStatus::from_raw(15)),
            (143, Some("TERM".into()))
        );
        assert_eq!(exit_info(ExitStatus::from_raw(1 << 8)), (1, None));
    }
}
