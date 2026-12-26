//! Scratch rata installs for the tests, and the programs from the
//! repository root they need: `rata`, `rmp`, `rata-cron` (the runner of
//! jobs), `rata-monitor`, and the `testsvc` example (a fake service). Each
//! is `<NAME>_BIN` if set (such as `RATA_BIN`), or else built at the root
//! (`cargo build --bin rata --bin rmp --bin rata-cron --bin rata-monitor
//! --example testsvc`).
//! (`#[path = "common/scratch.rs"] mod scratch;`)
#![allow(dead_code)] // each test uses some

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The repository root.
pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The root's `target/debug`.
pub fn root_debug() -> PathBuf {
    static BUILT: std::sync::Once = std::sync::Once::new();
    BUILT.call_once(|| {
        let ok = Command::new(env!("CARGO"))
            .args([
                "build",
                "--bin",
                "rata",
                "--bin",
                "rmp",
                "--bin",
                "rata-cron",
                "--bin",
                "rata-monitor",
                "--example",
                "testsvc",
                "--manifest-path",
            ])
            .arg(repo().join("Cargo.toml"))
            .status()
            .unwrap()
            .success();
        assert!(ok, "cannot build rata's programs at the repository root");
    });
    let target =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| repo().join("target"), PathBuf::from);
    target.join("debug")
}

/// A program from the root: `rata`, `rmp`, `rata-cron`, `rata-monitor`, or
/// `testsvc`.
pub fn binary(name: &str) -> PathBuf {
    let var = format!("{}_BIN", name.to_uppercase().replace('-', "_"));
    if let Some(p) = std::env::var_os(var) {
        return p.into();
    }
    let dir = root_debug();
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    if name == "testsvc" {
        dir.join("examples").join(file)
    } else {
        dir.join(file)
    }
}

/// `PATH` with the folder of `rata-cron` first, so a program using the
/// library finds the runner for jobs.
pub fn path_with_cron() -> std::ffi::OsString {
    let cron = binary("rata-cron");
    let old = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(
        std::iter::once(cron.parent().unwrap().to_path_buf()).chain(std::env::split_paths(&old)),
    )
    .unwrap()
}

pub fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// A TOML array of the arguments, each in single quotes.
pub fn toml_args(args: &[&str]) -> String {
    let quoted: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
    format!("[{}]", quoted.join(", "))
}

/// A scratch install: `work/cfg` written directly, as rata's own tests do
/// (no `rata init`, so no RATA_MONITOR or RATA_CRON matching a real one).
/// Dropping it stops the services named in `started` (by name only) and
/// removes it.
pub struct Scratch {
    pub root: PathBuf,
    /// A tag that makes this install's command lines unique.
    pub tag: String,
    pub started: Vec<String>,
}

impl Scratch {
    pub fn new(name: &str) -> Scratch {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let tag = format!("{name}-{}-{nanos}", std::process::id());
        let root = std::env::temp_dir().join(format!("rata-dev-c-{tag}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("work").join("cfg")).unwrap();
        Scratch {
            root,
            tag,
            started: Vec::new(),
        }
    }

    pub fn write(&self, file: &str, text: &str) {
        fs::write(self.root.join("work").join("cfg").join(file), text).unwrap();
    }

    /// A TOML array that runs testsvc, tagged for this install and `svc`,
    /// with `extra` arguments.
    pub fn svc(&self, svc: &str, extra: &[&str]) -> String {
        let exe = binary("testsvc");
        let exe = exe.to_string_lossy();
        let tag = format!("{}-{svc}", self.tag);
        let mut args = vec![&*exe, "--tag", &tag];
        args.extend(extra);
        toml_args(&args)
    }

    /// Copy `rata-monitor` into `$RATA/bin`, so its command line is this
    /// install's own, and return its path.
    pub fn monitor_copy(&self) -> PathBuf {
        let bin = self.root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let exe = bin.join(format!("rata-monitor{}", std::env::consts::EXE_SUFFIX));
        fs::copy(binary("rata-monitor"), &exe).unwrap();
        exe
    }

    /// Run a program with `RATA` set to this install and `rata-cron` on
    /// `PATH`.
    pub fn run(&self, prog: &Path, args: &[&str]) -> Output {
        Command::new(prog)
            .args(args)
            .env("RATA", &self.root)
            .env("PATH", path_with_cron())
            .env("RATA_LOCK_TIMEOUT", "10")
            .output()
            .unwrap()
    }

    /// Every log, services' and jobs', for failure messages.
    pub fn logs(&self) -> String {
        let mut all = String::new();
        for dir in ["work/log", "work/log/cron"] {
            if let Ok(d) = fs::read_dir(self.root.join(dir)) {
                for e in d.flatten() {
                    if e.path().is_file() {
                        all += &format!("== {}\n", e.path().display());
                        all += &fs::read_to_string(e.path()).unwrap_or_default();
                    }
                }
            }
        }
        all
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if !self.started.is_empty() {
            let mut args = vec!["stop".to_string()];
            args.extend(self.started.iter().cloned());
            let _ = Command::new(binary("rata"))
                .args(&args)
                .env("RATA", &self.root)
                .output();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}
