//! The library functions that give programs (and the C library in dev/c)
//! what the CLI's `--json` commands print and what `rata job start` does:
//! `service::status_json`, `monitor::status_json`, `cron::status_json`,
//! `cron::control::start` and `wait`, and `Error::code`. Against a scratch
//! install with the `testsvc` example as a service and as jobs.

use rata::cron::control::{self, StartOutcome};
use rata::{Config, Rata};
use std::path::{Path, PathBuf};

/// The `testsvc` example, built if needed.
fn testsvc() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_BIN_EXE_rata"))
        .parent()
        .unwrap()
        .to_path_buf();
    let path = dir
        .join("examples")
        .join(format!("testsvc{}", std::env::consts::EXE_SUFFIX));
    if !path.is_file() {
        let ok = std::process::Command::new(env!("CARGO"))
            .args(["build", "--example", "testsvc"])
            .status()
            .unwrap()
            .success();
        assert!(ok, "could not build testsvc");
    }
    path
}

fn toml_args(args: &[&str]) -> String {
    let quoted: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
    format!("[{}]", quoted.join(", "))
}

struct Scratch {
    dir: tempfile::TempDir,
    rata: Rata,
}

impl Scratch {
    fn new() -> Scratch {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("work/cfg")).unwrap();
        let rata = Rata::from_path(dir.path()).unwrap();
        Scratch { dir, rata }
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.root().join("work/cfg").join(file), text).unwrap();
    }

    fn config(&self) -> Config {
        Config::load(&self.rata).unwrap()
    }
}

#[test]
fn status_documents() {
    let s = Scratch::new();
    let tag = format!("library-{}", std::process::id());
    let svc = testsvc();
    let svc = svc.to_string_lossy();
    s.write(
        "service.toml",
        &format!(
            "[[service]]\nname = \"WEB\"\ndescription = \"Web\"\nstart = {}\n\n\
             [[service]]\nname = \"IDLE\"\nstart = {}\n",
            toml_args(&[&svc, "--tag", &tag]),
            toml_args(&[&svc, "--tag", &format!("{tag}-idle")]),
        ),
    );
    let config = s.config();
    let web = config.lookup("web").unwrap();
    let started = rata::service::start(&s.rata, &[web]).unwrap();
    assert!(started[0].ok(), "{started:?}");

    let all: Vec<_> = config.services.iter().collect();
    let doc = rata::service::status_json(&s.rata, &config, &all);
    assert_eq!(doc["version"], 1);
    assert_eq!(doc["services"][0]["name"], "WEB");
    assert_eq!(doc["services"][0]["state"], "running");
    assert_eq!(doc["services"][0]["description"], "Web");
    assert!(doc["services"][0]["processes"][0]["pid"].as_u64().unwrap() > 0);
    assert!(doc["services"][0].get("rmp_status").is_none()); // no port
    assert_eq!(doc["services"][1]["state"], "stopped");

    // No monitor: no samples, so the level is error.
    let mon = rata::monitor::status_json(&s.rata, &config, &[]).unwrap();
    assert_eq!(mon["version"], 1);
    assert_eq!(mon["level"], "error");
    assert_eq!(mon["monitor"], "not configured");
    let e = rata::monitor::status_json(&s.rata, &config, &["NOPE".into()]).unwrap_err();
    assert_eq!(e.code(), "unknown_service");

    let stopped = rata::service::stop(&s.rata, &[web], None, |_| {});
    assert!(stopped[0].ok(), "{stopped:?}");
}

#[test]
fn jobs_start_wait_and_documents() {
    let s = Scratch::new();
    s.write("service.toml", "");
    let svc = testsvc();
    let svc = svc.to_string_lossy();
    s.write(
        "cron.toml",
        &format!(
            "[[job]]\nname = \"FOUR\"\ncommand = {}\n",
            toml_args(&[&svc, "--exit-now", "4"])
        ),
    );
    let cfg = rata::cron::CronConfig::load(&s.rata).unwrap();
    let doc = rata::cron::status_json(&s.rata, &cfg, &[]).unwrap();
    assert_eq!(doc["version"], 1);
    assert_eq!(doc["summary"], "1 job, none running");
    assert_eq!(doc["jobs"][0]["name"], "FOUR");
    let e = rata::cron::status_json(&s.rata, &cfg, &["X".into()]).unwrap_err();
    assert_eq!(e.code(), "unknown_job");

    // This test program has no rata-cron next to it: it is found on PATH.
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_rata-cron"));
    let path = std::env::join_paths(std::iter::once(bin.parent().unwrap().to_path_buf()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap();
    // SAFETY: the only test in this file that reads PATH.
    unsafe { std::env::set_var("PATH", path) };
    let job = cfg.lookup("four").unwrap();
    let StartOutcome::Started { run, pid } = control::start(&s.rata, job) else {
        panic!("the job did not start");
    };
    assert!(pid > 0 && run.starts_with("FOUR_"), "{run}");
    let mut polls = 0;
    let end = control::wait(&s.rata, "FOUR", &run, || polls += 1).unwrap();
    assert!(polls >= 2);
    assert_eq!(end.exit_code, Some(4));
    assert_eq!(end.run, run);
    let doc = rata::cron::status_json(&s.rata, &cfg, &["four".into()]).unwrap();
    assert_eq!(doc["level"], "error");
    assert_eq!(doc["jobs"][0]["state"]["last_end"]["exit_code"], 4);
    assert_eq!(
        control::stop(&s.rata, job),
        control::StopOutcome::NotRunning
    );
}
