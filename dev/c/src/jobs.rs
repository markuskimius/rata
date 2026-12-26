//! The monitor's and the scheduler's documents (what `rata mon --json`
//! and `rata job --json` print), and starting and stopping jobs, as `rata
//! job start` and `rata job stop` do.

use rata_rs::cron::CronConfig;
use rata_rs::cron::control::{self, StartOutcome, StopOutcome};
use std::ffi::{c_char, c_int};

use crate::install::{names, rata_install};
use crate::{bad_arg, fail, guard, owned, rata_error, rata_level, text};

/// The document `rata mon --json` prints (and RATA_MONITOR serves on its
/// RMP `status` topic), as JSON text: the system's level and summary, the
/// checks, the newest sample, the services, and the jobs. With names
/// (`n_names` of them), only those services, as `rata mon NAME...`. It
/// reads `monitor.toml` and the monitor's files each time. NULL on
/// failure; release the result with rata_string_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_mon_document(
    i: *const rata_install,
    names: *const *const c_char,
    n_names: usize,
    err: *mut rata_error,
) -> *mut c_char {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let names = self::names(names, n_names)?;
            let doc = rata_rs::monitor::status_json(&i.rata, &i.config, &names)?;
            Ok(owned(&doc.to_string()))
        })
    }
}

fn level_of(doc: &serde_json::Value) -> rata_level {
    match doc["level"].as_str() {
        Some("ok") => rata_level::Ok,
        Some("warn") => rata_level::Warn,
        _ => rata_level::Error,
    }
}

/// The system level `rata mon` shows, into `level`: the worst of the
/// monitor's checks, or RATA_LEVEL_ERROR when its data is missing or out
/// of date. Returns 0, or -1 on failure.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_mon_level(
    i: *const rata_install,
    level: *mut rata_level,
    err: *mut rata_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let out = level.as_mut().ok_or_else(|| bad_arg("level"))?;
            let doc = rata_rs::monitor::status_json(&i.rata, &i.config, &[])?;
            *out = level_of(&doc);
            Ok(0)
        })
    }
}

/// The document `rata job --json` prints (and RATA_CRON serves on its RMP
/// `status` topic), as JSON text: the jobs' level and summary, and each
/// job with its schedule, next run, state, and checks. With names
/// (`n_names` of them, matched as rata_job_start matches a name), only
/// those jobs. It reads `cron.toml` each time. NULL on failure (such as
/// `unknown_job`); release the result with rata_string_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_job_document(
    i: *const rata_install,
    names: *const *const c_char,
    n_names: usize,
    err: *mut rata_error,
) -> *mut c_char {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let names = self::names(names, n_names)?;
            let cfg = CronConfig::load(&i.rata)?;
            let doc = rata_rs::cron::status_json(&i.rata, &cfg, &names)?;
            Ok(owned(&doc.to_string()))
        })
    }
}

/// Start a run of the job `name` (an exact match, or the only job whose
/// name matches ignoring ASCII case), as `rata job start` does: through a
/// runner, the `rata-cron` program, which must be next to this program or
/// on `PATH`. With `wait` nonzero, wait until the run ends and put its
/// exit code (128 + n for a signal) in `exit_code`, if not NULL. Returns
/// 0, or -1 on failure: `unknown_job`, `ambiguous_job`, `job_running` (a
/// run is already going), `job_failed` (it could not be started), or
/// `job_lost` (with `wait`: it ended without recording its exit code).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_job_start(
    i: *const rata_install,
    name: *const c_char,
    wait: c_int,
    exit_code: *mut i64,
    err: *mut rata_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let name = text(name).ok_or_else(|| bad_arg("name"))?;
            let cfg = CronConfig::load(&i.rata)?;
            let job = cfg.lookup(name)?;
            let run = match control::start(&i.rata, job) {
                StartOutcome::Started { run, .. } => run,
                StartOutcome::AlreadyRunning { pid } => {
                    let pid = pid.map(|p| format!(" (pid {p})")).unwrap_or_default();
                    return Err(fail(
                        "job_running",
                        format!("{} is already running{pid}", job.name),
                    ));
                }
                StartOutcome::Failed(why) => {
                    return Err(fail("job_failed", format!("{}: {why}", job.name)));
                }
            };
            if wait != 0 {
                let end = control::wait(&i.rata, &job.name, &run, || {})
                    .map_err(|why| fail("job_lost", why))?;
                if let (Some(out), Some(code)) = (exit_code.as_mut(), end.exit_code) {
                    *out = code;
                }
                if end.exit_code.is_none() {
                    let why = end.message.unwrap_or_else(|| "no exit code".into());
                    return Err(fail("job_lost", format!("{}: {why}", job.name)));
                }
            }
            Ok(0)
        })
    }
}

/// Stop the job `name`'s run, if one is going, as `rata job stop` does,
/// and wait until its end is recorded. Returns 1 if it stopped a run, 0
/// if none was going, or -1 on failure (`unknown_job`, `ambiguous_job`,
/// or `job_stop_failed`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_job_stop(
    i: *const rata_install,
    name: *const c_char,
    err: *mut rata_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let i = i.as_ref().ok_or_else(|| bad_arg("install"))?;
            let name = text(name).ok_or_else(|| bad_arg("name"))?;
            let cfg = CronConfig::load(&i.rata)?;
            let job = cfg.lookup(name)?;
            crate::install::ctrl_break_helper();
            match control::stop(&i.rata, job) {
                StopOutcome::NotRunning => Ok(0),
                StopOutcome::Stopped { .. } => Ok(1),
                StopOutcome::Failed(why) => {
                    Err(fail("job_stop_failed", format!("{}: {why}", job.name)))
                }
            }
        })
    }
}
