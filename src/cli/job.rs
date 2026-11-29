//! `rata job`: list, start, stop, and restart scheduled jobs.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use crate::cron::control::{self, StopOutcome};
use crate::cron::launch;
use crate::cron::runner::{MANUAL, Ready};
use crate::cron::{CronConfig, Job};
use crate::datetime::RataTime;
use crate::env::Rata;
use crate::error::Error;
use crate::monitor::check::Level;
use crate::monitor::format::duration;
use crate::monitor::jobs::{self, Fact, JobItem, JobState, Phase, RunState};

use super::{EXIT_ERROR, EXIT_FAILED, EXIT_OK, EXIT_WARN};

/// How long `rata job start` waits for the runner to report back.
const START_WAIT: Duration = Duration::from_secs(10);

/// What `rata job` was asked to do.
pub(super) enum Action {
    Status {
        names: Vec<String>,
        json: bool,
    },
    Start {
        names: Vec<String>,
        wait: bool,
    },
    Stop {
        names: Vec<String>,
    },
    Restart {
        names: Vec<String>,
    },
    Log {
        name: String,
        follow: bool,
        path: bool,
    },
}

macro_rules! out {
    ($quiet:expr, $($arg:tt)*) => {
        if !$quiet {
            let _ = writeln!(io::stdout().lock(), $($arg)*);
        }
    };
}

macro_rules! err {
    ($($arg:tt)*) => {
        let _ = writeln!(io::stderr().lock(), $($arg)*);
    };
}

/// Run `rata job` and return its exit code.
pub(super) fn run(action: Action, quiet: bool) -> Result<u8, Error> {
    let rata = Rata::from_env()?;
    let cfg = CronConfig::load(&rata)?;
    match action {
        Action::Status { names, json } => status(&rata, &cfg, &names, json, quiet),
        Action::Start { names, wait } => {
            let jobs = cfg.select(&names)?;
            if wait && jobs.len() != 1 {
                err!("error: --wait takes exactly one job");
                return Ok(EXIT_FAILED);
            }
            let w = width(&jobs);
            let mut ok = true;
            for job in &jobs {
                match start(&rata, job, w, quiet) {
                    Some(run) if wait => return Ok(follow_run(&rata, job, &run, quiet)),
                    Some(_) => {}
                    None => ok = false,
                }
            }
            Ok(if ok { EXIT_OK } else { EXIT_FAILED })
        }
        Action::Stop { names } => {
            let jobs = cfg.select(&names)?;
            let w = width(&jobs);
            // Stop every job, even after one fails.
            let results: Vec<bool> = jobs.iter().map(|j| stop(&rata, j, w, quiet)).collect();
            let ok = results.iter().all(|r| *r);
            Ok(if ok { EXIT_OK } else { EXIT_FAILED })
        }
        Action::Restart { names } => {
            let jobs = cfg.select(&names)?;
            let w = width(&jobs);
            let mut ok = true;
            for job in &jobs {
                if stop(&rata, job, w, quiet) {
                    ok &= start(&rata, job, w, quiet).is_some();
                } else {
                    ok = false;
                }
            }
            Ok(if ok { EXIT_OK } else { EXIT_FAILED })
        }
        Action::Log { name, follow, path } => {
            let job = cfg.lookup(&name)?;
            log(&rata, job, follow, path, quiet)
        }
    }
}

fn width(jobs: &[&Job]) -> usize {
    jobs.iter().map(|j| j.name.len()).max().unwrap_or(0).max(3)
}

fn line(w: usize, name: &str, state: &str, rest: &str) -> String {
    format!("{name:<w$}  {state:<16}  {rest}")
        .trim_end()
        .to_string()
}

fn log_path(rata: &Rata, run: &str) -> PathBuf {
    rata.cron_log_dir().join(format!("{run}.log"))
}

/// Start one job. Returns the run id when it started.
fn start(rata: &Rata, job: &Job, w: usize, quiet: bool) -> Option<String> {
    match launch::launch(rata, &job.name, MANUAL, Some(START_WAIT)) {
        Ok(Some(Ready::Started { run, pid })) => {
            out!(
                quiet,
                "{}",
                line(
                    w,
                    &job.name,
                    "started",
                    &format!(
                        "pid {pid}  log {}",
                        rata.display_path(&log_path(rata, &run))
                    )
                )
            );
            Some(run)
        }
        Ok(Some(Ready::Running { pid, .. })) => {
            err!(
                "{}",
                line(
                    w,
                    &job.name,
                    "already running",
                    &pid.map(|p| format!("pid {p}")).unwrap_or_default()
                )
            );
            None
        }
        Ok(Some(Ready::Failed(why))) => {
            err!("{}", line(w, &job.name, "FAILED", &why));
            None
        }
        Ok(None) => None,
        Err(e) => {
            err!("{}", line(w, &job.name, "FAILED", &e));
            None
        }
    }
}

/// Stop one job. Returns false if it could not be stopped.
fn stop(rata: &Rata, job: &Job, w: usize, quiet: bool) -> bool {
    match control::stop(rata, job) {
        StopOutcome::NotRunning => {
            out!(quiet, "{}", line(w, &job.name, "not running", ""));
            true
        }
        StopOutcome::Stopped { run } => {
            let rest = match (run.exit_code, &run.signal) {
                (Some(c), Some(s)) => format!("exit {c} ({s})"),
                (Some(c), None) => format!("exit {c}"),
                (None, _) => run.message.clone().unwrap_or_default(),
            };
            out!(quiet, "{}", line(w, &job.name, "stopped", &rest));
            true
        }
        StopOutcome::Failed(why) => {
            err!("{}", line(w, &job.name, "FAILED", &why));
            false
        }
    }
}

/// `rata job start -w`: show the run's log until it ends, then return its
/// exit code.
fn follow_run(rata: &Rata, job: &Job, run: &str, quiet: bool) -> u8 {
    let path = log_path(rata, run);
    let mut pos = 0u64;
    loop {
        pos = copy_new(&path, pos, quiet);
        let end = jobs::read(rata, &job.name)
            .and_then(|s| s.last_end)
            .filter(|e| e.run == run);
        let gone = jobs::read(rata, &job.name)
            .and_then(|s| s.run)
            .is_none_or(|r| r.run != run || !r.alive());
        if let Some(end) = end {
            copy_new(&path, pos, quiet);
            return end.exit_code.map_or(EXIT_FAILED, |c| {
                u8::try_from(c & 0xff).unwrap_or(EXIT_FAILED)
            });
        }
        if gone {
            copy_new(&path, pos, quiet);
            err!(
                "error: {}: the run ended without recording its exit code",
                job.name
            );
            return EXIT_FAILED;
        }
        thread::sleep(Duration::from_millis(200));
    }
}

/// Print what was added to `path` after byte `pos`; return the new end.
fn copy_new(path: &std::path::Path, pos: u64, quiet: bool) -> u64 {
    let Ok(mut f) = File::open(path) else {
        return pos;
    };
    if f.seek(SeekFrom::Start(pos)).is_err() {
        return pos;
    }
    let mut buf = Vec::new();
    let n = f.read_to_end(&mut buf).unwrap_or(0) as u64;
    if !quiet && n > 0 {
        let mut out = io::stdout().lock();
        let _ = out.write_all(&buf);
        let _ = out.flush();
    }
    pos + n
}

/// `rata job log`.
fn log(rata: &Rata, job: &Job, follow: bool, path_only: bool, quiet: bool) -> Result<u8, Error> {
    let state = jobs::read(rata, &job.name);
    let run = state.as_ref().and_then(|s| s.run.as_ref());
    let path = match run {
        Some(r) => {
            let plain = log_path(rata, &r.run);
            let gz = rata.cron_log_dir().join(format!("{}.log.gz", r.run));
            if !plain.exists() && gz.exists() {
                gz
            } else {
                plain
            }
        }
        None => match crate::logfile::latest(&rata.cron_log_dir(), &job.name) {
            Some(p) => p,
            None => {
                err!("error: {}: no runs recorded yet", job.name);
                return Ok(EXIT_FAILED);
            }
        },
    };
    if path_only {
        out!(quiet, "{}", path.display());
        return Ok(EXIT_OK);
    }
    if path.extension().is_some_and(|x| x == "gz") {
        let f = File::open(&path)
            .map_err(|e| Error::io(format!("cannot open {}", path.display()), e))?;
        let mut text = Vec::new();
        flate2::read::GzDecoder::new(f)
            .read_to_end(&mut text)
            .map_err(|e| Error::io(format!("cannot read {}", path.display()), e))?;
        if !quiet {
            let _ = io::stdout().lock().write_all(&text);
        }
        return Ok(EXIT_OK);
    }
    let still_running = run.is_some_and(|r| r.state == Phase::Running && r.alive());
    if follow
        && still_running
        && let Some(r) = run
    {
        follow_run(rata, job, &r.run, quiet);
        return Ok(EXIT_OK);
    }
    copy_new(&path, 0, quiet);
    Ok(EXIT_OK)
}

// ---------------------------------------------------------------- status

/// One job as `rata job status` shows it.
struct Row<'a> {
    job: &'a Job,
    state: Option<JobState>,
    item: Option<JobItem>,
    running: Option<RunState>,
    next: Option<jiff::ZonedDateTime>,
}

impl Row<'_> {
    fn facts(&self) -> Vec<(&'static str, &Fact)> {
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

    fn level(&self) -> Option<Level> {
        self.facts().iter().map(|(_, f)| f.level).max()
    }
}

fn status(
    rata: &Rata,
    cfg: &CronConfig,
    names: &[String],
    as_json: bool,
    quiet: bool,
) -> Result<u8, Error> {
    let selected = cfg.select(names)?;
    let now = jiff::ZonedDateTime::now();
    let rows: Vec<Row> = selected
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
                next: job.next_run(&now),
            }
        })
        .collect();
    let worst = rows
        .iter()
        .filter_map(Row::level)
        .max()
        .unwrap_or(Level::Ok);
    if quiet {
        // Exit status only.
    } else if as_json {
        let doc = to_json(&rows, worst, now.timestamp());
        let _ = writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&doc).expect("JSON is serializable")
        );
    } else if !cfg.exists || cfg.jobs.is_empty() {
        let _ = writeln!(
            io::stdout().lock(),
            "no jobs configured in {}",
            rata.display_path(&cfg.path)
        );
    } else {
        let _ = io::stdout()
            .lock()
            .write_all(render(&rows, now.timestamp()).as_bytes());
    }
    Ok(match worst {
        Level::Ok => EXIT_OK,
        Level::Warn => EXIT_WARN,
        Level::Error => EXIT_ERROR,
    })
}

fn render(rows: &[Row], now: jiff::Timestamp) -> String {
    let head = [
        "JOB", "LEVEL", "STATE", "LAST", "EXIT", "TOOK", "ENDED", "NEXT", "SCHEDULE",
    ];
    let mut cells: Vec<Vec<String>> = Vec::new();
    for r in rows {
        let dash = || "-".to_string();
        let end = r.state.as_ref().and_then(|s| s.last_end.as_ref());
        let state = match &r.running {
            Some(run) => format!("running {}", duration(run.elapsed(now) as u64)),
            None => "idle".into(),
        };
        let exit = end.and_then(|e| {
            e.exit_code.map(|c| match &e.signal {
                Some(s) => format!("{c} ({s})"),
                None => c.to_string(),
            })
        });
        cells.push(vec![
            r.job.name.clone(),
            r.level().map_or_else(dash, |l| l.upper().to_string()),
            state,
            end.and_then(|e| e.outcome)
                .map_or_else(dash, |o| o.as_str().to_string()),
            exit.unwrap_or_else(dash),
            end.and_then(|e| e.duration_s)
                .map_or_else(dash, |d| duration(d as u64)),
            end.and_then(|e| e.ended).map_or_else(dash, clock),
            r.next
                .as_ref()
                .map_or_else(dash, |z| clock(RataTime::from_timestamp(z.timestamp()))),
            r.job.schedule_text(),
        ]);
    }
    let widths: Vec<usize> = (0..head.len())
        .map(|i| {
            cells
                .iter()
                .map(|c| c[i].chars().count())
                .chain([head[i].len()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let fmt_line = |cols: Vec<&str>| {
        let mut l = String::new();
        for (i, c) in cols.iter().enumerate() {
            if i > 0 {
                l.push_str("  ");
            }
            let _ = write!(l, "{c:<w$}", w = widths[i]);
        }
        format!("{}\n", l.trim_end())
    };
    let mut s = fmt_line(head.to_vec());
    for c in &cells {
        s.push_str(&fmt_line(c.iter().map(String::as_str).collect()));
    }
    let mut bad: Vec<&Fact> = rows
        .iter()
        .flat_map(|r| r.facts().into_iter().map(|(_, f)| f))
        .filter(|f| f.level != Level::Ok)
        .collect();
    bad.sort_by_key(|f| std::cmp::Reverse(f.level));
    if !bad.is_empty() {
        s.push('\n');
        for f in bad {
            let _ = writeln!(s, "  {:<5}  {}", f.level.upper(), f.text);
        }
    }
    s
}

/// `09:14:30` today, else `2026-11-27 09:14`.
fn clock(t: RataTime) -> String {
    let dt = t.datetime();
    let now = RataTime::now().datetime();
    if dt.date() == now.date() {
        dt.time().strftime("%H:%M:%S").to_string()
    } else {
        dt.strftime("%Y-%m-%d %H:%M").to_string()
    }
}

fn to_json(rows: &[Row], worst: Level, now: jiff::Timestamp) -> Value {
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
    json!({ "version": 1, "level": worst, "jobs": jobs })
}
