//! Starting runners.
//!
//! A runner is started through a short-lived launcher process (the hidden
//! `__launch` command), which starts the runner and exits right away. So
//! the runner is never a child of RATA_CRON: its job's CPU and memory are
//! not counted as RATA_CRON's, and stopping RATA_CRON (which on Windows
//! force-stops its descendants) never reaches it. The runner is also in its
//! own session (Unix) or process group (Windows).
//!
//! Whoever starts a runner can wait for it to report back through a small
//! "ready" file in `$RATA/work/run/cron`.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::runner::{self, Ready};
use crate::env::Rata;
use crate::process;

/// The name of rata-cron's program.
pub const PROGRAM: &str = "rata-cron";

/// How long a launcher may take to start the runner.
const LAUNCH_WAIT: Duration = Duration::from_secs(10);

/// The rata-cron program that runs runners.
///
/// That is this program when it is rata-cron (or a copy of it), or else
/// `rata-cron` next to it (for `rata job`), or else `rata-cron` on `PATH`
/// (for other programs using the library, such as one in C). On Windows, runners run from a
/// copy with the version in its name, `$RATA\work\run\bin\rata-cron-<version>.exe`,
/// because a runner can outlive RATA_CRON and would otherwise keep the
/// file RATA_CRON is started from open, so it could not be replaced after
/// an upgrade.
pub fn runner_exe(rata: &Rata) -> io::Result<PathBuf> {
    let me = std::env::current_exe()?;
    let is_cron = me
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.to_ascii_lowercase().starts_with(PROGRAM));
    let exe = if is_cron {
        me
    } else {
        let file = format!("{PROGRAM}{}", std::env::consts::EXE_SUFFIX);
        let sibling = me.with_file_name(&file);
        if sibling.is_file() {
            sibling
        } else if let Some(found) = on_path(&file) {
            found
        } else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} not found, and no {file} on PATH", sibling.display()),
            ));
        }
    };
    #[cfg(windows)]
    {
        Ok(versioned_copy(rata, &exe).unwrap_or(exe))
    }
    #[cfg(not(windows))]
    {
        let _ = rata;
        Ok(exe)
    }
}

/// The first `file` in a folder of `PATH`.
fn on_path(file: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(file))
        .find(|p| p.is_file())
}

/// The name of the Windows runner copy for this version.
#[cfg(windows)]
fn versioned_name() -> String {
    format!("{PROGRAM}-{}.exe", env!("CARGO_PKG_VERSION"))
}

#[cfg(windows)]
fn versioned_copy(rata: &Rata, exe: &std::path::Path) -> Option<PathBuf> {
    let dir = rata.run_dir().join("bin");
    let name = versioned_name();
    if exe
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(&name))
    {
        return Some(exe.to_path_buf());
    }
    let copy = dir.join(&name);
    let same = match (std::fs::metadata(exe), std::fs::metadata(&copy)) {
        (Ok(a), Ok(b)) => a.len() == b.len(),
        _ => false,
    };
    if !same {
        std::fs::create_dir_all(&dir).ok()?;
        let tmp = dir.join(format!("{name}.{}.tmp", std::process::id()));
        if std::fs::copy(exe, &tmp).is_err() || std::fs::rename(&tmp, &copy).is_err() {
            let _ = std::fs::remove_file(&tmp);
            // Another process may have made the copy meanwhile.
            return copy.is_file().then_some(copy);
        }
    }
    Some(copy)
}

/// Remove Windows runner copies left by other versions. A copy still in use
/// cannot be removed, and is left for next time.
pub fn remove_old_copies(rata: &Rata) {
    #[cfg(windows)]
    {
        let Ok(entries) = std::fs::read_dir(rata.run_dir().join("bin")) else {
            return;
        };
        let current = versioned_name();
        for e in entries.filter_map(|e| e.ok()) {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with(&format!("{PROGRAM}-"))
                && name.ends_with(".exe")
                && name != current.to_ascii_lowercase()
            {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    #[cfg(not(windows))]
    let _ = rata;
}

/// Start a runner for `job` with `trigger`. With `wait`, wait up to that
/// long for it to report back; without, return as soon as it is started.
pub fn launch(
    rata: &Rata,
    job: &str,
    trigger: &str,
    wait: Option<Duration>,
) -> Result<Option<Ready>, String> {
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let exe = runner_exe(rata).map_err(|e| format!("cannot find {PROGRAM}: {e}"))?;
    let dir = rata.cron_run_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let ready = wait.map(|_| {
        dir.join(format!(
            "{job}.{}.{}.ready",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ))
    });
    let mut args: Vec<OsString> = vec![
        "__launch".into(),
        "__run".into(),
        job.into(),
        "--trigger".into(),
        trigger.into(),
    ];
    if let Some(r) = &ready {
        args.push("--ready".into());
        args.push(r.clone().into_os_string());
    }
    let mut launcher = process::spawn_background(&exe, &args, rata)
        .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    let deadline = Instant::now() + LAUNCH_WAIT;
    loop {
        match launcher.try_wait() {
            Ok(Some(st)) if st.success() => break,
            Ok(Some(st)) => return Err(format!("{PROGRAM} could not start a runner ({st})")),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                let _ = launcher.kill();
                let _ = launcher.wait();
                return Err(format!("{PROGRAM} did not start a runner in time"));
            }
            Err(e) => return Err(format!("cannot wait for {PROGRAM}: {e}")),
        }
    }
    let (Some(path), Some(wait)) = (ready, wait) else {
        return Ok(None);
    };
    let deadline = Instant::now() + wait;
    loop {
        if let Some(r) = runner::take_ready(&path) {
            return Ok(Some(r));
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "the runner for {job} did not report back within {}s",
                wait.as_secs()
            ));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Body of the hidden `__launch <args>...` command: start this program with
/// `args` in the background, and exit.
pub fn launcher_main(rata: &Rata, args: &[OsString]) -> u8 {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(_) => return 3,
    };
    match process::spawn_background(&exe, args, rata) {
        Ok(_) => 0,
        Err(_) => 3,
    }
}
