//! End-to-end tests: run the real `rata` binary against the `testsvc` example.
//!
//! Every test gets its own temporary `$RATA` and a unique `--tag`, so tests
//! running in parallel never match each other's processes.

use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use assert_cmd::Command;
use predicates::prelude::*;
use serde_json::Value;

/// Path to the built `testsvc` example, building it if needed.
fn testsvc() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        // Examples are uplifted to <target>/<profile>/examples. Test binaries
        // live somewhere below <target>/<profile>, and the exact folder differs
        // between Cargo versions, so search upward from the test binary.
        let file = format!("testsvc{}", std::env::consts::EXE_SUFFIX);
        let exe = std::env::current_exe().unwrap();
        let found = exe
            .ancestors()
            .skip(1)
            .map(|dir| dir.join("examples").join(&file))
            .find(|p| p.is_file());
        let path = found.unwrap_or_else(|| exe.parent().unwrap().join("examples").join(&file));
        if !path.exists() {
            let ok = StdCommand::new(env!("CARGO"))
                .args(["build", "--example", "testsvc"])
                .status()
                .unwrap()
                .success();
            assert!(ok, "could not build the testsvc example");
            return exe
                .ancestors()
                .skip(1)
                .map(|dir| dir.join("examples").join(&file))
                .find(|p| p.is_file())
                .expect("testsvc example not found after building it");
        }
        path
    })
}

struct Env {
    dir: tempfile::TempDir,
    tag: String,
}

impl Env {
    fn new(test: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("work").join("cfg")).unwrap();
        Env {
            dir,
            tag: format!("{test}-{}-{nanos}", std::process::id()),
        }
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    /// The tag for one service in this test.
    fn tag(&self, svc: &str) -> String {
        format!("{}-{svc}", self.tag)
    }

    /// A TOML array that runs testsvc tagged for `svc`, plus extra args.
    fn svc(&self, svc: &str, extra: &[&str]) -> String {
        let mut args = vec![
            testsvc().display().to_string(),
            "--tag".into(),
            self.tag(svc),
        ];
        args.extend(extra.iter().map(|s| s.to_string()));
        let quoted: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
        format!("[{}]", quoted.join(", "))
    }

    fn write_config(&self, body: &str) {
        std::fs::write(self.root().join("work/cfg/service.toml"), body).unwrap();
    }

    fn rata(&self, args: &[&str]) -> Command {
        let mut c = Command::cargo_bin("rata").unwrap();
        c.env("RATA", self.root())
            .env("RATA_LOCK_TIMEOUT", "5")
            // A hang (e.g. a service holding rata's stdout open) fails the
            // test instead of stalling CI.
            .timeout(Duration::from_secs(60))
            .args(args);
        c
    }

    fn status_json(&self) -> Value {
        let out = self.rata(&["status", "--json"]).output().unwrap();
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn pids(&self, name: &str) -> Vec<u64> {
        let v = self.status_json();
        let svc = v["services"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == name)
            .unwrap()
            .clone();
        svc["processes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["pid"].as_u64().unwrap())
            .collect()
    }

    /// The common two-service config.
    fn two_services(&self) {
        self.write_config(&format!(
            "[[service]]\nname = \"WEB\"\ndescription = \"Web Server\"\nstart = {}\n\n\
             [[service]]\nname = \"WORKER\"\nstart = {}\n",
            self.svc("web", &[]),
            self.svc("worker", &[])
        ));
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        // Stop services without a tag (such as RATA_MONITOR) that this
        // test left running.
        if self.root().join("work/cfg/service.toml").is_file() {
            let _ = StdCommand::new(env!("CARGO_BIN_EXE_rata"))
                .env("RATA", self.root())
                .args(["-q", "stop", "--all", "-t", "2"])
                .output();
        }
        // Kill anything else this test left running.
        let table = rata::process::scan();
        for p in table.processes() {
            if p.cmdline.iter().any(|a| a.starts_with(&self.tag)) {
                let _ = rata::process::kill(p, &table);
            }
        }
    }
}

#[test]
fn lifecycle() {
    let env = Env::new("lifecycle");
    env.two_services();

    env.rata(&["start"]).assert().code(0).stdout(
        predicate::str::contains("WEB     started")
            .and(predicate::str::contains("WORKER  started")),
    );
    env.rata(&["status"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("Web Server").and(predicate::str::contains("running")));

    let v = env.status_json();
    assert_eq!(v["version"], 1);
    for s in v["services"].as_array().unwrap() {
        assert_eq!(s["state"], "running", "{s}");
        let log = s["log"].as_str().unwrap();
        assert!(Path::new(log).exists());
    }

    env.rata(&["stop"])
        .assert()
        .code(0)
        .stdout(predicate::str::is_match(r"(?s)WORKER\s+stopped.*WEB\s+stopped").unwrap());
    env.rata(&["status"]).assert().code(2);
    env.rata(&["stop"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("not running"));
}

#[test]
fn crashed_and_held_services() {
    let env = Env::new("crashed");
    env.write_config(&format!(
        "[[service]]\nname = \"WEB\"\nstart = {}\n\
         [[service]]\nname = \"VIP\"\nstart = {}\nrun_in = [\"primary\"]\n",
        env.svc("web", &[]),
        env.svc("vip", &[])
    ));
    env.rata(&["start", "WEB"]).assert().code(0);
    assert!(env.root().join("work/run/service/WEB.json").is_file());
    // Killed from outside rata: crashed.
    let pid = env.pids("WEB")[0];
    let table = rata::process::scan();
    let p = table
        .processes()
        .iter()
        .find(|p| u64::from(p.pid) == pid)
        .unwrap()
        .clone();
    rata::process::kill(&p, &table).unwrap();
    for _ in 0..50 {
        if env.pids("WEB").is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let v = env.status_json();
    assert_eq!(v["services"][0]["state"], "crashed", "{v}");
    env.rata(&["status", "WEB"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains("crashed"));
    // A clean stop clears it.
    env.rata(&["stop", "WEB"]).assert().code(0);
    assert_eq!(env.status_json()["services"][0]["state"], "stopped");
    assert!(!env.root().join("work/run/service/WEB.json").exists());

    // VIP runs only as the primary: on a secondary it is held, not an error.
    std::fs::create_dir_all(env.root().join("work/cluster")).unwrap();
    std::fs::write(
        env.root().join("work/cluster/state.json"),
        r#"{"state": "SECONDARY"}"#,
    )
    .unwrap();
    env.rata(&["status", "VIP"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("held"));
}

/// The library's start, stop, and restart without names move the
/// standalone node as `rata start`, `stop`, and `restart` do, so a
/// program's start after `rata stop` doesn't leave run_in services held.
#[test]
fn the_library_moves_the_standalone_node() {
    use rata::config::{Action, Config};
    let env = Env::new("standalone");
    env.write_config(&format!(
        "[[service]]\nname = \"VIP\"\nstart = {}\nrun_in = [\"primary\"]\n",
        env.svc("vip", &[])
    ));
    let rata = rata::Rata::from_path(env.root()).unwrap();
    let config = Config::load(&rata).unwrap();
    let state = || rata::cluster::standalone_doc(&rata);
    let act = |action, names: &[String]| {
        let sel = config.select_for(action, names, false).unwrap();
        rata::service::act(&rata, action, &sel.services, names.is_empty(), None, |_| {}).unwrap()
    };

    env.rata(&["stop"]).assert().code(0);
    assert_eq!(state().state, rata::cluster::State::Stopped);

    let r = act(Action::Start, &[]);
    assert!(r.ok(), "{r:?}");
    assert!(
        matches!(
            r.started[0].outcome,
            rata::service::StartOutcome::Started { .. }
        ),
        "{r:?}"
    );
    let st = state();
    assert_eq!(
        (st.state, st.previous),
        (
            rata::cluster::State::Primary,
            Some(rata::cluster::State::StartingPrimary)
        )
    );
    assert!(
        st.reason.starts_with("started (rata start by"),
        "{}",
        st.reason
    );

    // Named, the node stays as it is.
    let seq = st.seq;
    assert!(act(Action::Stop, &["VIP".into()]).ok());
    assert_eq!(
        (state().state, state().seq),
        (rata::cluster::State::Primary, seq)
    );
    assert!(act(Action::Start, &["VIP".into()]).ok());

    // A restart moves it through both.
    assert!(act(Action::Restart, &[]).ok());
    let st = state();
    assert_eq!(st.state, rata::cluster::State::Primary);
    assert_eq!(st.seq, seq + 4, "{st:?}");
    assert!(
        st.reason.starts_with("started (rata restart by"),
        "{}",
        st.reason
    );

    act(Action::Stop, &[]);
    assert_eq!(state().state, rata::cluster::State::Stopped);
    assert!(state().reason.starts_with("stopped (rata stop by"));
}

#[test]
fn start_skips_running_services() {
    let env = Env::new("skip");
    env.two_services();
    env.rata(&["start", "WEB"]).assert().code(0);
    let pid = env.pids("WEB");
    env.rata(&["start"]).assert().code(0).stdout(
        predicate::str::contains("already running")
            .and(predicate::str::contains("WORKER  started")),
    );
    assert_eq!(env.pids("WEB"), pid);
}

#[test]
fn named_services_only() {
    let env = Env::new("named");
    env.two_services();
    env.rata(&["start", "WORKER"]).assert().code(0);
    env.rata(&["status", "WORKER"]).assert().code(0);
    env.rata(&["status", "WEB"]).assert().code(2);
    env.rata(&["status"]).assert().code(2);
}

#[test]
fn restart_replaces_process() {
    let env = Env::new("restart");
    env.two_services();
    env.rata(&["start"]).assert().code(0);
    let before = env.pids("WEB");
    env.rata(&["restart", "WEB"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("stopped").and(predicate::str::contains("started")));
    let after = env.pids("WEB");
    assert_eq!(after.len(), 1);
    assert_ne!(before, after);
}

#[test]
fn unknown_service_is_an_error() {
    let env = Env::new("unknown");
    env.two_services();
    env.rata(&["start", "nope"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains(
            "unknown service \"nope\" (configured: WEB, WORKER)",
        ));
    env.rata(&["status"]).assert().code(2);
}

#[test]
fn detects_and_stops_manual_start() {
    let env = Env::new("manual");
    env.two_services();
    let mut child = StdCommand::new(testsvc())
        .args(["--tag", &env.tag("web")])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(env.pids("WEB"), [child.id() as u64]);
    env.rata(&["start", "WEB"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("already running"));
    env.rata(&["stop", "WEB"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("stopped"));
    child.wait().unwrap();
    env.rata(&["status", "WEB"]).assert().code(2);
}

#[test]
fn extra_arguments_do_not_match() {
    let env = Env::new("exact");
    env.two_services();
    let mut child = StdCommand::new(testsvc())
        .args(["--tag", &env.tag("web"), "--exit-after", "30"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    env.rata(&["status", "-v", "WEB"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains("near miss"));
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn forced_stop() {
    let env = Env::new("forced");
    env.write_config(&format!(
        "[[service]]\nname = \"STUBBORN\"\nstart = {}\nstop_timeout = 1\n",
        env.svc("stubborn", &["--ignore-term"])
    ));
    env.rata(&["start"]).assert().code(0);
    env.rata(&["stop"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("stopped (forced)"));
    env.rata(&["status"]).assert().code(2);
}

#[test]
fn fast_failure() {
    let env = Env::new("fastfail");
    env.write_config(&format!(
        "[[service]]\nname = \"CRASHY\"\nstart = {}\n",
        env.svc("crashy", &["--exit-now", "3"])
    ));
    env.rata(&["start"]).assert().code(3).stderr(
        predicate::str::contains("FAILED")
            .and(predicate::str::contains("exited within 500ms (code 3)")),
    );
}

#[test]
fn missing_program() {
    let env = Env::new("missing");
    env.write_config("[[service]]\nname = \"GHOST\"\nstart = \"${RATA}/no-such-program\"\n");
    env.rata(&["start"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("program not found"));
}

#[test]
fn unmatched_psline() {
    let env = Env::new("unmatched");
    env.write_config(&format!(
        "[[service]]\nname = \"ODD\"\nstart = {}\npsline = \"something else\"\n",
        env.svc("odd", &[])
    ));
    env.rata(&["start"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("no process matches its psline"));
    env.rata(&["status"]).assert().code(2);
}

#[test]
fn log_file_gets_output() {
    let env = Env::new("logs");
    env.two_services();
    env.rata(&["start", "WEB"]).assert().code(0);
    let logs: Vec<_> = std::fs::read_dir(env.root().join("work/log"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(logs.len(), 1);
    let re = regex_lite(&logs[0]);
    assert!(re, "unexpected log name {}", logs[0]);
}

fn regex_lite(name: &str) -> bool {
    // WEB_YYYYMMDD_HHMMSS.n.log
    let Some(rest) = name.strip_prefix("WEB_") else {
        return false;
    };
    let b = rest.as_bytes();
    rest.len() >= 21
        && b[..8].iter().all(u8::is_ascii_digit)
        && b[8] == b'_'
        && b[9..15].iter().all(u8::is_ascii_digit)
        && rest[15..].starts_with('.')
        && rest.ends_with(".log")
}

#[test]
fn check_reports_matches() {
    let env = Env::new("check");
    env.two_services();
    env.rata(&["start", "WEB"]).assert().code(0);
    env.rata(&["check"]).assert().code(0).stdout(
        predicate::str::contains("OK (2 services)")
            .and(predicate::str::contains("matches    1 process"))
            .and(predicate::str::contains("none (not running)")),
    );
}

#[test]
fn invalid_config() {
    let env = Env::new("invalid");
    env.write_config("[[service]]\nname = \"1bad\"\nstart = \"x\"\n");
    env.rata(&["check"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains(
            "service.toml:2:8: invalid service name \"1bad\"",
        ));
    env.write_config("[[service]]\nname = \"OK\"\nstart = \"x\"\npslin = \"y\"\n");
    env.rata(&["start"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("unknown field `pslin`"));
}

#[test]
fn environment_errors() {
    let env = Env::new("envs");
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env_remove("RATA").arg("start");
    c.assert().code(3).stderr(predicate::str::contains(
        "the RATA environment variable is not set",
    ));

    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", "relative/dir").arg("status");
    c.assert()
        .code(3)
        .stderr(predicate::str::contains("must be an absolute path"));

    let missing = env.root().join("nope");
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", &missing).arg("status");
    c.assert()
        .code(3)
        .stderr(predicate::str::contains("does not exist"));

    env.rata(&["status"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("config file not found"));
}

#[test]
fn lock_contention() {
    let env = Env::new("lock");
    env.two_services();
    let rata_root = rata::Rata::from_path(env.root()).unwrap();
    let _held = rata::lock::Lock::acquire(&rata_root, std::time::Duration::from_secs(1)).unwrap();
    env.rata(&["start"])
        .env("RATA_LOCK_TIMEOUT", "1")
        .assert()
        .code(3)
        .stderr(predicate::str::contains("another rata command is running"));
    // status does not take the lock.
    env.rata(&["status"]).assert().code(2);
}

#[test]
fn help_and_usage() {
    let env = Env::new("help");
    for args in [&["help"][..], &["--help"], &["-h"]] {
        env.rata(args).assert().code(0).stdout(
            predicate::str::contains("Commands:").and(predicate::str::contains("Exit codes:")),
        );
    }
    env.rata(&["help", "stop"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains(
            "Usage: rata stop [OPTIONS] [NAME]...",
        ));
    env.rata(&["help", "nope"]).assert().code(3);
    env.rata(&[])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("no command given"));
    env.rata(&["--version"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains(env!("CARGO_PKG_VERSION")));
}

/// `rata help COMMAND SUBCOMMAND` prints what `--help` on that subcommand
/// does; an unknown word at any depth is a usage error.
#[test]
fn help_for_a_subcommand() {
    let env = Env::new("help-sub");
    for words in [
        &["job", "start"][..],
        &["job", "stop"],
        &["job", "restart"],
        &["job", "log"],
        &["job", "status"],
        &["cert", "new"],
    ] {
        let mut flag = words.to_vec();
        flag.push("--help");
        let want = env.rata(&flag).assert().code(0).get_output().stdout.clone();
        let mut args = vec!["help"];
        args.extend_from_slice(words);
        let usage = format!("Usage: rata {} ", words.join(" "));
        let got = env
            .rata(&args)
            .assert()
            .code(0)
            .stdout(predicate::str::contains(usage))
            .get_output()
            .stdout
            .clone();
        assert_eq!(
            String::from_utf8_lossy(&got),
            String::from_utf8_lossy(&want),
            "rata help {}",
            words.join(" ")
        );
    }
    env.rata(&["help", "job", "nope"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains(
            "unknown subcommand 'nope' of 'job'",
        ));
    env.rata(&["help", "start", "extra"]).assert().code(3);
    env.rata(&["help", "cert", "new", "more"]).assert().code(3);
    env.rata(&["help", "__ctrl-break"]).assert().code(3);
}

#[test]
fn names_ignore_case_on_the_command_line() {
    let env = Env::new("case");
    env.two_services();
    env.rata(&["start", "web"])
        .assert()
        .code(0)
        .stdout(predicate::str::is_match(r"^WEB\s+started").unwrap());
    env.rata(&["status", "Web"]).assert().code(0);
    env.rata(&["stop", "wEb"])
        .assert()
        .code(0)
        .stdout(predicate::str::is_match(r"^WEB\s+stopped").unwrap());
}

#[test]
fn explicit_start_and_stop() {
    let env = Env::new("explicit");
    env.write_config(&format!(
        "[[service]]\nname = \"MON\"\nstart = {}\nexplicit_stop = true\n\n\
         [[service]]\nname = \"BATCH\"\nstart = {}\nexplicit_start = true\n",
        env.svc("MON", &[]),
        env.svc("BATCH", &[])
    ));
    env.rata(&["start"])
        .assert()
        .code(0)
        .stdout(
            predicate::str::contains("MON    started").and(predicate::str::contains(
                "BATCH  skipped           explicit_start; start it with: rata start BATCH",
            )),
        );
    assert!(env.pids("BATCH").is_empty());

    // Bare stop and restart leave MON running.
    let mon = env.pids("MON");
    env.rata(&["stop"]).assert().code(0).stdout(
        predicate::str::contains("BATCH  not running").and(predicate::str::contains(
            "MON    skipped           explicit_stop; stop it with: rata stop MON",
        )),
    );
    env.rata(&["restart"]).assert().code(0).stdout(
        predicate::str::contains("MON    skipped").and(predicate::str::contains("BATCH  skipped")),
    );
    assert_eq!(env.pids("MON"), mon);

    // -q hides skipped lines.
    env.rata(&["-q", "stop"])
        .assert()
        .code(0)
        .stdout(predicate::str::is_empty());

    // Naming a service, or --all, includes it.
    env.rata(&["start", "batch"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("BATCH  started"));
    env.rata(&["stop", "--all"]).assert().code(0).stdout(
        predicate::str::contains("MON    stopped").and(predicate::str::contains("BATCH  stopped")),
    );
    env.rata(&["start", "--all"]).assert().code(0);
    assert_eq!(env.pids("BATCH").len(), 1);
    env.rata(&["stop", "--all", "MON"]).assert().code(3);
    env.rata(&["stop", "MON", "BATCH"]).assert().code(0);

    env.rata(&["check"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains(
            "explicit   stop (only when named or with --all)",
        ));
}

#[test]
fn init_sets_up_an_empty_directory() {
    let env = Env::new("init");
    let root = env.root().join("fresh");

    // DIR argument; RATA unset.
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env_remove("RATA").arg("init").arg(&root);
    c.assert().code(0).stdout(
        predicate::str::contains("Created")
            .and(predicate::str::contains("service.toml"))
            .and(predicate::str::contains("monitor.toml"))
            .and(predicate::str::contains("archive.toml"))
            .and(predicate::str::contains("Next steps:")),
    );
    let svc = std::fs::read_to_string(root.join("work/cfg/service.toml")).unwrap();
    assert!(svc.contains("name          = \"RATA_MONITOR\""));
    assert!(root.join("work/monitor").is_dir());
    // The sources are in core/cfg; work/cfg is rendered from them.
    assert!(root.join("core/cfg/service.toml").is_file());
    assert!(svc.contains("#@ generated from core/cfg/service.toml by rata install"));

    // The new install is valid.
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", &root).arg("check");
    c.assert()
        .code(0)
        .stdout(predicate::str::contains("RATA_MONITOR  rata Monitor"));

    // Not again: the directory is no longer empty.
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", &root).arg("init");
    c.assert()
        .code(3)
        .stderr(predicate::str::contains("is not empty (found core").and(
            predicate::str::contains("rata init only sets up a new, empty directory"),
        ));

    // $RATA is used without DIR; hidden files do not count.
    let hidden = env.root().join("hidden");
    std::fs::create_dir(&hidden).unwrap();
    std::fs::write(hidden.join(".DS_Store"), "").unwrap();
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", &hidden).arg("init");
    c.assert().code(0);
    assert!(hidden.join("work/cfg/monitor.toml").is_file());

    make_writable(&root);
    make_writable(&hidden);

    // No DIR and no RATA.
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env_remove("RATA").arg("init");
    c.assert()
        .code(3)
        .stderr(predicate::str::contains("rata init needs a directory"));

    // Relative DIR.
    let mut c = Command::cargo_bin("rata").unwrap();
    c.arg("init").arg("relative/dir");
    c.assert()
        .code(3)
        .stderr(predicate::str::contains("DIR must be an absolute path"));
}

/// Make every file under `dir` writable again, so the temporary
/// directory can be removed after `rata install` made work/cfg read-only.
fn make_writable(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.filter_map(|e| e.ok()) {
        let p = e.path();
        let mut perms = std::fs::metadata(&p).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        let _ = std::fs::set_permissions(&p, perms);
        if p.is_dir() {
            make_writable(&p);
        }
    }
}

#[test]
fn install_renders_sources_into_read_only_work_cfg() {
    let env = Env::new("install");
    let root = env.root().join("inst");
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env_remove("RATA").arg("init").arg(&root);
    c.assert().code(0);
    std::fs::write(
        root.join("core/cfg/service.toml"),
        "{% const workers = [\"W1\", \"W2\"] %}\n\
         {% for [i, name] in enumerate(workers) %}\n\
         [[service]]\nname = \"{{ name }}\"\nstart = \"worker --port {{ 8080 + i }}\"\n\
         {% end %}\n",
    )
    .unwrap();

    // --check renders and validates without changing anything.
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", &root).args(["install", "--check"]);
    c.assert()
        .code(0)
        .stdout(predicate::str::contains("All files are valid"));

    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", &root).arg("install");
    c.assert().code(0).stdout(
        predicate::str::contains("Installed 4 files")
            .and(predicate::str::contains("core/cfg/service.toml")),
    );
    let svc = std::fs::read_to_string(root.join("work/cfg/service.toml")).unwrap();
    assert!(svc.contains("start = \"worker --port 8081\""), "{svc}");
    assert!(svc.contains("#@ for [i, name] in enumerate(workers): pass 2 of 2"));
    assert!(std::fs::write(root.join("work/cfg/service.toml"), "").is_err());

    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", &root).arg("status");
    c.assert()
        .code(2)
        .stdout(predicate::str::contains("W2").and(predicate::str::contains("stopped")));

    // --print shows one rendered file.
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", &root)
        .args(["install", "--print", "service.toml"]);
    c.assert()
        .code(0)
        .stdout(predicate::str::contains("name = \"W1\""));

    // An error names the source line and changes nothing.
    std::fs::write(
        root.join("core/cfg/service.toml"),
        "[[service]]\nname = {{ \"W\" + 1 }}\nstart = \"x\"\n",
    )
    .unwrap();
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", &root).arg("install");
    c.assert().code(3).stderr(
        predicate::str::contains("error[rex.type.operand]: cannot add string and int")
            .and(predicate::str::contains("--> core/cfg/service.toml:2:"))
            .and(predicate::str::contains("work/cfg is unchanged")),
    );
    assert_eq!(
        std::fs::read_to_string(root.join("work/cfg/service.toml")).unwrap(),
        svc
    );

    // --print with an unknown file name.
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", &root)
        .args(["install", "--print", "nope.toml"]);
    c.assert()
        .code(3)
        .stderr(predicate::str::contains("no source for nope.toml"));
    make_writable(&root);
}

#[test]
fn packages_provide_services_and_jobs() {
    let env = Env::new("packages");
    let root = env.root().join("inst");
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env_remove("RATA").arg("init").arg(&root);
    c.assert().code(0);
    let inc = root.join("foo/include");
    std::fs::create_dir_all(&inc).unwrap();
    std::fs::write(
        inc.join("service.toml"),
        format!(
            "[[service]]\nname = \"FOO_SVC\"\nstart = {}\n",
            env.svc("foo", &[])
        ),
    )
    .unwrap();
    std::fs::write(
        inc.join("cron.toml"),
        format!(
            "[[job]]\nname = \"FOO_JOB\"\ndescription = \"from {{{{ rata.package }}}}\"\ncommand = {}\n",
            env.svc("job", &["--exit-now", "0"])
        ),
    )
    .unwrap();
    let rata = |args: &[&str]| {
        let mut c = Command::cargo_bin("rata").unwrap();
        c.env("RATA", &root)
            .env("RATA_LOCK_TIMEOUT", "5")
            .timeout(Duration::from_secs(60))
            .args(args);
        c
    };
    rata(&["install"]).assert().code(0).stdout(
        predicate::str::contains("    + foo/include/service.toml")
            .and(predicate::str::contains("    + foo/include/cron.toml")),
    );
    let cron = std::fs::read_to_string(root.join("work/cfg/cron.toml")).unwrap();
    assert!(cron.contains("description = \"from foo\""), "{cron}");
    assert!(
        cron.contains("#@ begin foo/include/cron.toml, included from core/cfg/cron.toml:"),
        "{cron}"
    );
    rata(&["status"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains("FOO_SVC"));
    rata(&["job", "start", "-w", "FOO_JOB"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains(
            "rata-cron: FOO_JOB exited 0 after ",
        ));

    // A key after the include is an error, even with no packages.
    let svc = root.join("core/cfg/service.toml");
    make_writable(&root);
    let text = std::fs::read_to_string(&svc).unwrap();
    std::fs::write(&svc, format!("{text}oops = 1\n")).unwrap();
    std::fs::remove_dir_all(root.join("foo")).unwrap();
    rata(&["install"]).assert().code(3).stderr(
        predicate::str::contains("error[rex.template.after_include]")
            .and(predicate::str::contains("work/cfg is unchanged")),
    );
    make_writable(&root);
}

#[test]
fn install_adopts_hand_written_config() {
    let env = Env::new("adopt");
    env.write_config("[[service]]\nname = \"HAND\"\nstart = \"x\"\n");

    // A 0.6 install: work/cfg was edited by hand and core/cfg is missing.
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", env.root()).arg("install");
    c.assert().code(3).stderr(
        predicate::str::contains("rata install did not write")
            .and(predicate::str::contains("rata install --adopt")),
    );

    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", env.root()).args(["install", "--adopt"]);
    c.assert().code(0).stdout(
        predicate::str::contains("Adopted core").and(predicate::str::contains("Installed 1 files")),
    );
    let src = std::fs::read_to_string(env.root().join("core/cfg/service.toml")).unwrap();
    assert!(src.contains("name = \"HAND\""));
    let svc = std::fs::read_to_string(env.root().join("work/cfg/service.toml")).unwrap();
    assert!(svc.starts_with(&src));
    assert!(svc.contains("#@ generated from core/cfg/service.toml"));

    // A config error in a rendered file names its source line.
    make_writable(env.root());
    std::fs::write(
        env.root().join("work/cfg/service.toml"),
        "[[service]]\nname = \"\"\nstart = \"x\"\n\
         #@ generated from core/cfg/service.toml by rata install 0.7.0 at now\n",
    )
    .unwrap();
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env("RATA", env.root()).arg("check");
    c.assert().code(3).stderr(predicate::str::contains(
        "= source: core/cfg/service.toml:2",
    ));
    make_writable(env.root());
}

#[test]
fn help_describes_install() {
    let mut c = Command::cargo_bin("rata").unwrap();
    c.args(["help", "install"]);
    c.assert().code(0).stdout(
        predicate::str::contains("--check")
            .and(predicate::str::contains("--adopt"))
            .and(predicate::str::contains("docs/rex/README.md"))
            .and(predicate::str::contains("<package>/include/cron.toml")),
    );
    let mut c = Command::cargo_bin("rata").unwrap();
    c.arg("help");
    c.assert().code(0).stdout(
        predicate::str::contains("install").and(predicate::str::contains("$RATA/core/cfg")),
    );
}

/// Path to the built `rata-monitor` binary.
fn rata_monitor() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_rata-monitor"))
}

/// Read `work/monitor/<category>_*.csv` as lines (header first).
fn monitor_lines(env: &Env, category: &str) -> Vec<String> {
    let dir = env.root().join("work/monitor");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|d| d.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default();
    files.retain(|p| {
        p.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(&format!("{category}_"))
    });
    files.sort();
    files
        .last()
        .map(|p| {
            std::fs::read_to_string(p)
                .unwrap()
                .lines()
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Wait until `work/monitor/service_*.csv` has at least `n` data rows.
fn wait_for_rows(env: &Env, n: usize) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while monitor_lines(env, "service").len() < n + 1 {
        assert!(
            std::time::Instant::now() < deadline,
            "rata-monitor wrote no samples; log: {:?}",
            std::fs::read_dir(env.root().join("work/log"))
                .unwrap()
                .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

impl Env {
    /// A config with RATA_MONITOR (5 second samples) and two test services.
    ///
    /// The monitor runs from a copy in `$RATA/bin`, so its command line is
    /// unique to this test.
    fn monitored(&self, system: bool) {
        let bin = self.root().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join(format!("rata-monitor{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(rata_monitor(), &exe).unwrap();
        self.write_config(&format!(
            "[[service]]\nname = \"RATA_MONITOR\"\nstart = ['{}']\nexplicit_stop = true\n\n\
             [[service]]\nname = \"WEB\"\nstart = {}\n\n\
             [[service]]\nname = \"IDLE\"\nstart = {}\nexplicit_start = true\n",
            exe.display(),
            self.svc("WEB", &[]),
            self.svc("IDLE", &[]),
        ));
        std::fs::write(
            self.root().join("work/cfg/monitor.toml"),
            format!("interval = 5\nsystem = {system}\n"),
        )
        .unwrap();
    }
}

#[test]
fn monitor_records_samples() {
    let env = Env::new("monitor");
    env.monitored(true);
    env.rata(&["check"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains(
            "monitor.toml OK (every 5s, host stats on)",
        ));
    env.rata(&["start"]).assert().code(0);
    wait_for_rows(&env, 3);

    let service = monitor_lines(&env, "service");
    assert_eq!(
        service[0],
        "time,service,state,pid,procs,cpu_pct,rss,disk_read,disk_written,uptime_s"
    );
    let rows: Vec<Vec<&str>> = service[1..]
        .iter()
        .map(|l| l.split(',').collect())
        .collect();
    let row = |name: &str| rows.iter().find(|r| r[1] == name).unwrap().clone();
    assert_eq!(row("RATA_MONITOR")[2], "running");
    assert_eq!(row("WEB")[2], "running");
    assert_eq!(row("WEB")[3], env.pids("WEB")[0].to_string());
    assert!(row("WEB")[6].parse::<u64>().unwrap() > 0, "rss");
    // The first sample covers less than an interval: no I/O amounts.
    assert_eq!(row("WEB")[7..9], ["", ""]);
    assert_eq!(row("IDLE")[2..], ["stopped", "", "", "", "", "", "", ""]);
    // Times are in the rata datetime format.
    let time: rata::datetime::RataTime = row("WEB")[0].parse().unwrap();
    let age = jiff::Timestamp::now().duration_since(time.timestamp);
    assert!(age.as_secs() < 30, "{age:?}");

    let net = monitor_lines(&env, "net");
    if !net.is_empty() {
        assert!(net[0].ends_with(",rx_errors,tx_errors,rx_dropped,tx_dropped"));
    }
    let system = monitor_lines(&env, "system");
    assert!(system[0].starts_with("time,cpu_pct,load1,load5,load15,cores,mem_total"));
    assert!(system.len() >= 2);

    // A graceful stop: the monitor logs that it is stopping.
    env.rata(&["stop", "RATA_MONITOR"]).assert().code(0).stdout(
        predicate::str::contains("RATA_MONITOR  stopped")
            .and(predicate::str::contains("forced").not()),
    );
    let log = std::fs::read_dir(env.root().join("work/log"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.to_string_lossy().contains("RATA_MONITOR_"))
        .unwrap();
    let log = std::fs::read_to_string(log).unwrap();
    assert!(log.contains("rata-monitor stopping"), "{log}");
    env.rata(&["stop"]).assert().code(0);
}

#[test]
fn monitor_without_host_stats() {
    let env = Env::new("monsvc");
    env.monitored(false);
    env.rata(&["start", "RATA_MONITOR"]).assert().code(0);
    wait_for_rows(&env, 3);
    for category in ["system", "disk", "net"] {
        assert!(monitor_lines(&env, category).is_empty(), "{category}");
    }
    env.rata(&["stop", "--all"]).assert().code(0);
}

#[test]
fn monitor_rejects_arguments_and_bad_config() {
    let env = Env::new("monargs");
    let mut c = Command::new(rata_monitor());
    c.env("RATA", env.root()).arg("--bogus");
    c.assert()
        .code(3)
        .stderr(predicate::str::contains("unexpected argument"));
    let mut c = Command::new(rata_monitor());
    c.arg("--version");
    c.assert()
        .code(0)
        .stdout(predicate::str::contains(env!("CARGO_PKG_VERSION")));
    std::fs::write(env.root().join("work/cfg/monitor.toml"), "interval = 1\n").unwrap();
    let mut c = Command::new(rata_monitor());
    c.env("RATA", env.root()).timeout(Duration::from_secs(10));
    c.assert().code(3).stderr(predicate::str::contains(
        "interval must be between 5 and 3600",
    ));
    env.write_config("");
    env.rata(&["check"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("monitor.toml:1:12"));
}

#[test]
fn mon_shows_latest_sample() {
    let env = Env::new("mon");
    env.monitored(true);
    env.rata(&["mon"]).assert().code(2).stdout(predicate::str::contains(
        "System: ERROR  no samples recorded yet; RATA_MONITOR is not running (start it with: rata start RATA_MONITOR)",
    ));
    env.rata(&["start"]).assert().code(0);
    wait_for_rows(&env, 3);

    // WEB runs one process. On Windows, a sample may also count a
    // short-lived console helper (conhost.exe) that Windows starts as the
    // service's child, so any positive count is accepted there.
    let web_procs = if cfg!(windows) { "[1-9][0-9]*" } else { "1" };
    let web_row = format!(r"\nWEB +running +\d+ +{web_procs} ");
    // IDLE (explicit_start) is not running, but no check covers it.
    env.rata(&["mon"]).assert().code(0).stdout(
        predicate::str::is_match(r"^\S+  PRIMARY +since \S+  this node · no cluster\n\nSystem: OK     \(1 check\)\n\nSampled \d{4}-\d\d-\d\d \d\d:\d\d:\d\d   \S+ ago, every ")
            .unwrap()
            .and(predicate::str::contains("\nHOST "))
            .and(predicate::str::contains("\nMEMORY "))
            .and(predicate::str::is_match(r"\nRATA_MONITOR +running +\d+").unwrap())
            .and(predicate::str::is_match(&web_row).unwrap())
            .and(predicate::str::is_match(r"\nIDLE +stopped +- ").unwrap()),
    );
    // Names: only those services, no host stats; any case.
    env.rata(&["mon", "web"]).assert().code(0).stdout(
        predicate::str::contains("WEB ")
            .and(predicate::str::contains("HOST").not())
            .and(predicate::str::contains("IDLE").not()),
    );
    env.rata(&["mon", "nope"]).assert().code(3);
    // Named, a stopped service is an error even with explicit_start.
    env.rata(&["mon", "IDLE"]).assert().code(2).stdout(predicate::str::contains(
        "System: ERROR  (1 error, 0 warnings; showing 1 of 3 services)\n  ERROR  IDLE not running",
    ));
    env.rata(&["-q", "mon", "WEB"])
        .assert()
        .code(0)
        .stdout(predicate::str::is_empty());

    let out = env.rata(&["mon", "--json"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["version"], 1);
    assert_eq!(v["status"]["level"], "ok");
    assert_eq!(v["status"]["checks"][0]["item"], "WEB");
    assert_eq!(v["status"]["checks"][0]["level"], "ok");
    assert_eq!(v["fresh"], true);
    assert_eq!(v["monitor"], "running");
    assert_eq!(v["interval_secs"], 5);
    assert!(v["host"]["mem_total"].as_u64().unwrap() > 0);
    let t: rata::datetime::RataTime = v["time"].as_str().unwrap().parse().unwrap();
    assert!(t.timestamp <= jiff::Timestamp::now());
    let svcs = v["services"].as_array().unwrap();
    assert_eq!(svcs.len(), 3);
    assert_eq!(svcs[1]["name"], "WEB");
    assert_eq!(svcs[1]["state"], "running");
    assert!(svcs[1]["rss"].as_u64().unwrap() > 0);
    assert_eq!(svcs[2]["state"], "stopped");
    assert!(svcs[2]["pid"].is_null());

    // --watch redraws until killed.
    let mut child = StdCommand::new(env!("CARGO_BIN_EXE_rata"))
        .env("RATA", env.root())
        .args(["mon", "--watch", "WEB"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(2500));
    child.kill().unwrap();
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.matches("\x1b[H").count() >= 2, "{text:?}");
    assert!(text.contains("WEB "), "{text:?}");
    env.rata(&["mon", "--watch", "--json"]).assert().code(3);
    env.rata(&["-q", "mon", "--watch"]).assert().code(3);

    // Once the monitor stops, its data is out of date.
    env.rata(&["stop", "RATA_MONITOR"]).assert().code(0);
    env.rata(&["mon", "WEB"]).assert().code(2).stdout(
        predicate::str::contains("System: ERROR  latest sample is ").and(predicate::str::contains(
            "RATA_MONITOR is not running (start it with: rata start RATA_MONITOR)",
        )),
    );
}

#[test]
fn checks_notify_and_heartbeat() {
    let env = Env::new("alerts");
    env.monitored(true);
    let sink = env.root().join("notified.txt");
    let beats = env.root().join("beats.txt");
    let toml_path = |p: &Path| p.display().to_string().replace('\\', "/");
    std::fs::write(
        env.root().join("work/cfg/monitor.toml"),
        format!(
            "interval = 5\nhost = \"testhost\"\n\n\
             [[check]]\nmetric = \"mem.avail_pct\"\nwarn = \"< 101\"\n\n\
             [[check]]\nmetric = \"service.running\"\nmatch = \"IDLE\"\nerror = false\n\n\
             [[notify]]\non = [\"warn\", \"error\"]\ninput = \"mail\"\ncommand = ['{}', '--sink', '{}']\n\n\
             [heartbeat]\nevery = \"1s\"\ncommand = ['{}', '--sink', '{}']\n",
            toml_path(testsvc()),
            toml_path(&sink),
            toml_path(testsvc()),
            toml_path(&beats),
        ),
    )
    .unwrap();
    env.rata(&["check"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains(
            "2 checks plus the built-in service.running and job checks, 1 notifier, heartbeat every 1s",
        ));
    env.rata(&["start"]).assert().code(0);
    wait_for_rows(&env, 3);
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !sink.exists() || !beats.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "nothing was notified; log: {:?}",
            std::fs::read_dir(env.root().join("work/log"))
                .unwrap()
                .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(Duration::from_millis(500));

    // Both changes of the first sample went to one run.
    let text = std::fs::read_to_string(&sink).unwrap();
    assert_eq!(text.matches("---\n").count(), 1, "{text}");
    assert!(text.contains("RATA_ALERT_COUNT=2\n"), "{text}");
    assert!(text.contains("RATA_ALERT_LEVEL=error\n"), "{text}");
    assert!(
        text.contains("\nSubject: ERROR testhost: IDLE not running, memory available "),
        "{text}"
    );
    assert!(
        text.contains("ERROR  IDLE not running   (was unknown, since "),
        "{text}"
    );
    let beats_text = std::fs::read_to_string(&beats).unwrap();
    assert!(beats_text.contains("RATA_STATUS=error\n"), "{beats_text}");

    env.rata(&["mon"]).assert().code(2).stdout(
        predicate::str::contains("System: ERROR  (1 error, 1 warning)\n  ERROR  IDLE not running")
            .and(
                predicate::str::is_match(
                    r"\n  WARN   memory available [\d.]+% \(under 101%\) +since \d\d:\d\d:\d\d\n",
                )
                .unwrap(),
            ),
    );
    env.rata(&["mon", "WEB"]).assert().code(0);
    let checks = monitor_lines(&env, "check");
    assert_eq!(
        checks[0],
        "time,check,metric,item,level,value,threshold,message"
    );
    let alerts = monitor_lines(&env, "alert");
    assert_eq!(
        alerts[0],
        "time,check,metric,item,from,to,value,threshold,message"
    );
    assert!(
        alerts
            .iter()
            .any(|l| l.contains(",service.running,IDLE,unknown,error,0,1,IDLE not running")),
        "{alerts:?}"
    );
    assert!(
        alerts
            .iter()
            .any(|l| l.contains(",service.running,WEB,unknown,ok,")),
        "{alerts:?}"
    );

    // --test-notify runs each notifier and the heartbeat once.
    env.rata(&["mon", "--test-notify"]).assert().code(0).stdout(
        predicate::str::contains("notify 1 (").and(predicate::str::contains("): ok\nheartbeat (")),
    );
    let text = std::fs::read_to_string(&sink).unwrap();
    assert!(
        text.contains("Subject: TEST testhost: rata notifier test"),
        "{text}"
    );
    assert!(text.contains("RATA_ALERT_TEST=1"), "{text}");
    env.rata(&["stop", "--all"]).assert().code(0);

    std::fs::write(
        env.root().join("work/cfg/monitor.toml"),
        "[[notify]]\ncommand = [\"/nonexistent/rata-test-notifier\"]\n",
    )
    .unwrap();
    env.rata(&["check"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains(
            "warning: notify 1: /nonexistent/rata-test-notifier not found",
        ));
    env.rata(&["mon", "--test-notify"])
        .assert()
        .code(3)
        .stdout(predicate::str::contains(
            "notify 1 (/nonexistent/rata-test-notifier): FAILED: cannot run",
        ));

    // A command that fails, or runs past its timeout, is reported.
    std::fs::write(
        env.root().join("work/cfg/monitor.toml"),
        format!(
            "[[notify]]\ncommand = ['{0}', '--exit-now', '4']\n\n\
             [[notify]]\ncommand = ['{0}', '--exit-after', '10']\ntimeout = \"1s\"\n\n\
             [heartbeat]\nevery = \"1m\"\ncommand = ['{0}', '--sink', '{1}']\n",
            toml_path(testsvc()),
            toml_path(&beats),
        ),
    )
    .unwrap();
    env.rata(&["mon", "--test-notify"]).assert().code(3).stdout(
        predicate::str::contains("notify 1 (")
            .and(predicate::str::contains(
                "): FAILED: exited with status 4\n",
            ))
            .and(predicate::str::contains("): FAILED: timed out after 1s\n"))
            .and(predicate::str::contains("): ok\n")),
    );
    assert!(
        std::fs::read_to_string(&beats)
            .unwrap()
            .ends_with("RATA_STATUS=ok\n\n")
    );
    env.rata(&["-q", "mon", "--test-notify"])
        .assert()
        .code(3)
        .stdout(predicate::str::is_empty());
    env.rata(&["mon", "--test-notify", "--json"])
        .assert()
        .code(3);

    // Nothing to test.
    std::fs::write(env.root().join("work/cfg/monitor.toml"), "").unwrap();
    env.rata(&["mon", "--test-notify"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("no [[notify]] or [heartbeat] in "));
}

/// Set a file's last-modified time to `days` days ago.
fn age_file(path: &Path, days: u64) {
    let t = SystemTime::now() - Duration::from_secs(days * 86_400);
    let f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    f.set_times(std::fs::FileTimes::new().set_modified(t))
        .unwrap();
}

#[test]
fn archive_compresses_and_deletes_but_not_live_logs() {
    let env = Env::new("archive");
    let log = env.root().join("work/log");

    // Without archive.toml, nothing is done.
    env.two_services();
    env.rata(&["archive"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains(
            "archive.toml not found; nothing to archive",
        ));

    std::fs::write(
        env.root().join("work/cfg/archive.toml"),
        rata::init::ARCHIVE_TEMPLATE,
    )
    .unwrap();
    env.rata(&["check"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains(
            "compress after 3d, delete after 90d",
        ));

    // The running service's log is old but still being written.
    env.rata(&["start", "WEB"]).assert().code(0);
    let v = env.status_json();
    let live = PathBuf::from(v["services"][0]["log"].as_str().unwrap());
    age_file(&live, 100);

    let old = log.join("WORKER_20260801_000000.0.log");
    let mid = log.join("WORKER_20261101_000000.0.log");
    std::fs::write(&old, "old").unwrap();
    std::fs::write(&mid, "mid").unwrap();
    age_file(&old, 100);
    age_file(&mid, 10);

    env.rata(&["archive", "--dry-run"]).assert().code(0).stdout(
        predicate::str::contains("would delete    work").and(predicate::str::contains(
            "dry run: 1 to compress, 1 to delete",
        )),
    );
    assert!(old.exists() && mid.exists());

    env.rata(&["archive"]).assert().code(0).stdout(
        predicate::str::contains("compressed  work")
            .and(predicate::str::contains("WORKER_20261101_000000.0.log.gz"))
            .and(predicate::str::contains("1 compressed, 1 deleted")),
    );
    assert!(!old.exists() && !mid.exists());
    assert!(log.join("WORKER_20261101_000000.0.log.gz").is_file());
    assert!(live.is_file());

    env.rata(&["-q", "archive"])
        .assert()
        .code(0)
        .stdout(predicate::str::is_empty());

    // A file that cannot be moved makes the run fail with exit 1.
    std::fs::write(
        env.root().join("work/cfg/archive.toml"),
        "[[rule]]\npath = \"work/log\"\nmatch = [\"WORKER_*.log\"]\nmove_after = \"1d\"\nmove_to = \"archive\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(env.root().join("archive")).unwrap();
    std::fs::write(
        env.root().join("archive/WORKER_20261101_000000.0.log.gz"),
        "other",
    )
    .unwrap();
    env.rata(&["archive"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("FAILED"));
    assert!(log.join("WORKER_20261101_000000.0.log.gz").is_file());
}

#[test]
fn archive_config_errors_lock_and_help() {
    let env = Env::new("archive-errors");
    env.two_services();
    let cfg = env.root().join("work/cfg/archive.toml");

    // An invalid archive.toml stops both check and archive with exit 2.
    std::fs::write(
        &cfg,
        "[[rule]]\npath = \"work/log\"\nmatch = [\"*.log\"]\nmove_after = \"30d\"\nmove_to = \"a\"\ndelete_after = \"90d\"\n",
    )
    .unwrap();
    for cmd in ["check", "archive"] {
        env.rata(&[cmd]).assert().code(3).stderr(
            predicate::str::contains("archive.toml:6:16").and(predicate::str::contains(
                "can't set both move_after and delete_after",
            )),
        );
    }
    std::fs::write(
        &cfg,
        "[[rule]]\npath = \"work/log\"\nmatch = [\"*.{log\"]\ndelete_after = \"3m\"\n",
    )
    .unwrap();
    env.rata(&["check"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("unclosed {"));

    // check lists the rules, with exclude patterns and spelled-out ages.
    std::fs::write(
        &cfg,
        "[[rule]]\npath = \"work/log\"\nmatch = [\"*.log\"]\nexclude = [\"RATA_*\"]\ncompress_after = \"1 week\"\nmove_after = \"6 months\"\nmove_to = \"${RATA}/archive/{yyyy}\"\n",
    )
    .unwrap();
    env.rata(&["check"]).assert().code(0).stdout(
        predicate::str::contains("archive.toml OK (1 rule)").and(predicate::str::contains(
            "*.log except RATA_*  compress after 1w, move after 6mo to ${RATA}/archive/{yyyy}",
        )),
    );

    // A second run while one holds the lock exits 2 at once; a dry run
    // does not need the lock.
    let rata = rata::Rata::from_path(env.root()).unwrap();
    let held = rata::archive::lock(&rata).unwrap();
    env.rata(&["archive"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("another rata archive is running"));
    env.rata(&["archive", "-n"]).assert().code(0);
    // Service commands use a different lock.
    env.rata(&["status"]).assert().code(2);
    drop(held);
    env.rata(&["archive"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("nothing to archive"));

    // Help.
    env.rata(&["help"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("archive  ").and(predicate::str::contains("Archiving:")));
    env.rata(&["help", "archive"]).assert().code(0).stdout(
        predicate::str::contains("--dry-run").and(predicate::str::contains("rata archive -q")),
    );
}

// ---------------------------------------------------------------- jobs

impl Env {
    /// Write `work/cfg/cron.toml`.
    fn write_cron(&self, body: &str) {
        std::fs::write(self.root().join("work/cfg/cron.toml"), body).unwrap();
    }

    /// The lines of today's `work/cron/run_*.csv` (header first).
    fn run_lines(&self) -> Vec<String> {
        let dir = self.root().join("work/cron");
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map(|d| d.map(|e| e.unwrap().path()).collect())
            .unwrap_or_default();
        files.retain(|p| p.file_name().unwrap().to_string_lossy().starts_with("run_"));
        files.sort();
        files
            .last()
            .map(|p| {
                std::fs::read_to_string(p)
                    .unwrap()
                    .lines()
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn job_json(&self) -> Value {
        let out = self.rata(&["job", "--json"]).output().unwrap();
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// Wait until `cond` holds, or fail with `what`.
    fn wait_until(&self, what: &str, secs: u64, mut cond: impl FnMut(&Env) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(secs);
        while !cond(self) {
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for {what}; logs: {:?}; runs: {:?}",
                logs(self),
                self.run_lines()
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// Every log file's text, services' and jobs'.
fn logs(env: &Env) -> Vec<String> {
    let mut out = Vec::new();
    for dir in ["work/log", "work/log/cron"] {
        if let Ok(d) = std::fs::read_dir(env.root().join(dir)) {
            for e in d {
                let p = e.unwrap().path();
                if p.is_file() {
                    out.push(std::fs::read_to_string(&p).unwrap_or_default());
                }
            }
        }
    }
    out
}

#[test]
fn jobs_run_by_hand() {
    let env = Env::new("jobs");
    env.two_services();
    env.write_cron(&format!(
        "[[job]]\nname = \"OK\"\ncommand = {}\n\n\
         [[job]]\nname = \"FAIL\"\ncommand = {}\n\n\
         [[job]]\nname = \"SLOW\"\ncommand = {}\nmax_runtime = \"1s\"\nstop_timeout = \"3s\"\n\n\
         [[job]]\nname = \"NOPE\"\ncommand = \"/nonexistent/rata-test-job\"\n",
        env.svc("OK", &["--exit-now", "0"]),
        env.svc("FAIL", &["--exit-now", "4"]),
        env.svc("SLOW", &["--exit-after", "60"]),
    ));
    env.rata(&["check"]).assert().code(0).stdout(
        predicate::str::contains("cron.toml OK (4 jobs)")
            .and(predicate::str::contains("SLOW  manual")),
    );
    // Before any run: nothing to report.
    env.rata(&["job"]).assert().code(0).stdout(
        predicate::str::contains("JOB   LEVEL  STATE")
            .and(predicate::str::contains("\nOK    -      idle ")),
    );

    // --wait shows the output and returns the job's exit code.
    env.rata(&["job", "start", "-w", "ok"])
        .assert()
        .code(0)
        .stdout(
            predicate::str::contains("OK   started")
                .and(predicate::str::contains("testsvc exiting with code 0"))
                .and(predicate::str::contains("rata-cron: OK exited 0 after ")),
        );
    env.rata(&["job", "start", "--wait", "FAIL"])
        .assert()
        .code(4)
        .stdout(predicate::str::contains("(failed)"));
    env.rata(&["job", "start", "-w", "OK", "FAIL"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("--wait takes exactly one job"));
    env.rata(&["job", "start", "NOPE"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains(
            "NOPE  FAILED            cannot run /nonexistent/rata-test-job",
        ));
    env.rata(&["job", "start", "MISSING"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("unknown job \"MISSING\""));

    // One run at a time.
    env.rata(&["job", "start", "SLOW"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("SLOW  started           pid "));
    env.rata(&["job", "start", "SLOW"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("SLOW  already running   pid "));
    std::thread::sleep(Duration::from_millis(1500));
    env.rata(&["job"]).assert().code(2).stdout(
        predicate::str::contains("  ERROR  job SLOW running ")
            .and(predicate::str::contains("(max 1s)"))
            .and(predicate::str::contains(
                "  ERROR  job FAIL failed (exit 4)",
            ))
            .and(predicate::str::contains(
                "  ERROR  job NOPE could not start (cannot run",
            )),
    );
    let v = env.job_json();
    let slow = v["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["name"] == "SLOW")
        .unwrap();
    assert_eq!(slow["running"], true);
    assert_eq!(slow["level"], "error");

    // Stopping a run counts as a failure, and its exit code is recorded.
    let stopped = env.rata(&["job", "stop", "SLOW"]).assert().code(0);
    #[cfg(unix)]
    stopped.stdout(predicate::str::contains(
        "SLOW  stopped           exit 143 (TERM)",
    ));
    #[cfg(not(unix))]
    stopped.stdout(predicate::str::contains("SLOW  stopped           exit "));
    env.rata(&["job", "stop", "SLOW"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("SLOW  not running"));
    env.rata(&["job", "status", "SLOW"])
        .assert()
        .code(2)
        .stdout(
            predicate::str::contains("  ERROR  job SLOW stopped by rata job stop (exit ")
                .and(predicate::str::contains("  WARN   job SLOW ran ")),
        );

    let runs = env.run_lines();
    assert_eq!(
        runs[0],
        "time,job,event,run,trigger,pid,exit_code,signal,duration_s,max_runtime_s,outcome,message"
    );
    let has = |needle: &str| runs.iter().any(|l| l.contains(needle));
    assert!(has(",OK,start,OK_"), "{runs:?}");
    assert!(has(",manual,"), "{runs:?}");
    assert!(has(",0,,"), "{runs:?}");
    assert!(
        runs.iter()
            .any(|l| l.contains(",FAIL,end,") && l.contains(",4,,") && l.ends_with(",failed,")),
        "{runs:?}"
    );
    assert!(
        runs.iter()
            .any(|l| l.contains(",NOPE,end,") && l.contains(",127,") && l.contains("cannot run")),
        "{runs:?}"
    );
    assert!(
        runs.iter()
            .any(|l| l.contains(",SLOW,end,") && l.contains(",1,stopped,stopped by rata job stop")),
        "{runs:?}"
    );

    // The log of the latest run.
    env.rata(&["job", "log", "OK"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("testsvc exiting with code 0"));
    env.rata(&["job", "log", "--path", "FAIL"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("FAIL_").and(predicate::str::contains(".log")));

    // Once compressed by rata archive, the log is still found and printed.
    let path = String::from_utf8(
        env.rata(&["job", "log", "--path", "OK"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let path = PathBuf::from(path.trim());
    let text = std::fs::read(&path).unwrap();
    let gz = std::fs::File::create(format!("{}.gz", path.display())).unwrap();
    let mut enc = flate2::write::GzEncoder::new(gz, flate2::Compression::default());
    std::io::Write::write_all(&mut enc, &text).unwrap();
    enc.finish().unwrap();
    std::fs::remove_file(&path).unwrap();
    env.rata(&["job", "log", "OK"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("testsvc exiting with code 0"));

    // ok_exit says which exit codes count as success.
    env.write_cron(&format!(
        "[[job]]\nname = \"ENV\"\ncommand = {}\nok_exit = [0, 4]\n",
        env.svc("ENV", &["--exit-now", "4"])
    ));
    env.rata(&["job", "start", "-w", "ENV"]).assert().code(4);
    env.rata(&["job"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("\nENV  OK     idle   ok    4 "));
    env.write_cron(&format!(
        "[[job]]\nname = \"ENV\"\ncommand = {}\n",
        env.svc("ENV", &["--exit-now", "0"])
    ));
    env.rata(&["job", "start", "-w", "ENV"]).assert().code(0);
    let state: Value = serde_json::from_str(
        &std::fs::read_to_string(env.root().join("work/cron/state/ENV.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(state["last_end"]["trigger"], "manual");
    assert_eq!(state["last_end"]["outcome"], "ok");
    assert_eq!(state["last_end"]["exit_code"], 0);

    // Config errors.
    env.write_cron("[[job]]\nname = \"X\"\ncommand = \"x\"\nschedule = \"61 * * * *\"\n");
    env.rata(&["job"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("schedule: minute field '61'"));
    env.rata(&["check"]).assert().code(3);
}

/// Path to the built `rata-cron` binary.
fn rata_cron() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_rata-cron"))
}

#[test]
fn cron_service_runs_schedules_and_the_monitor_reports_jobs() {
    let env = Env::new("cron");
    env.monitored(false);
    let bin = env.root().join("bin");
    let exe = bin.join(format!("rata-cron{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(rata_cron(), &exe).unwrap();
    let svc = std::fs::read_to_string(env.root().join("work/cfg/service.toml")).unwrap();
    env.write_config(&format!(
        "{svc}\n[[service]]\nname = \"RATA_CRON\"\nstart = ['{}']\nexplicit_stop = true\n",
        exe.display()
    ));
    env.write_cron(&format!(
        "[[job]]\nname = \"TICK\"\nschedule = [\"* * * * *\", \"@reboot\"]\ncommand = {}\n\n\
         [[job]]\nname = \"BYE\"\nschedule = \"@shutdown\"\ncommand = {}\n",
        // Longer than the monitor's 5s interval, so a sample sees the skip.
        env.svc("TICK", &["--exit-after", "12"]),
        env.svc("BYE", &["--exit-now", "0"]),
    ));
    // The hidden test tick makes every second a "minute".
    env.rata(&["start"])
        .env("RATA_CRON_TEST_TICK", "1")
        .assert()
        .code(0)
        .stdout(predicate::str::contains("RATA_CRON"));

    // @reboot started TICK; the next ticks found it running and skipped.
    env.wait_until("a skipped run", 20, |e| {
        e.run_lines()
            .iter()
            .any(|l| l.contains(",TICK,skip,,* * * * *,"))
    });
    let runs = env.run_lines();
    assert!(
        runs.iter()
            .any(|l| l.contains(",TICK,start,") && l.contains(",@reboot,")),
        "{runs:?}"
    );
    // The monitor reports the skip.
    env.wait_until("the monitor to report the skip", 30, |e| {
        monitor_lines(e, "check")
            .iter()
            .any(|l| l.contains(",job.skipped,TICK,error,"))
    });
    env.rata(&["mon"]).assert().code(2).stdout(
        predicate::str::contains("job TICK skipped (previous run still going)")
            .and(predicate::str::contains("\nJOB  ")),
    );
    let v: Value =
        serde_json::from_slice(&env.rata(&["mon", "--json"]).output().unwrap().stdout).unwrap();
    let names: Vec<&str> = v["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| j["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"TICK"), "{v}");
    assert!(
        v["status"]["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["metric"] == "job.skipped" && c["item"] == "TICK" && c["level"] == "error"),
        "{v}"
    );
    // A run that started after the skip clears it.
    env.wait_until("a later run to start", 30, |e| {
        e.run_lines()
            .iter()
            .any(|l| l.contains(",TICK,start,") && l.contains(",* * * * *,"))
    });

    // Stopping RATA_CRON runs @shutdown jobs and leaves running jobs alone.
    let before: Vec<String> = env.run_lines();
    let running_before = env.job_json()["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|j| j["name"] == "TICK" && j["running"] == true);
    env.rata(&["stop", "RATA_CRON"]).assert().code(0);
    env.wait_until("the @shutdown run", 20, |e| {
        e.run_lines()
            .iter()
            .any(|l| l.contains(",BYE,end,") && l.contains(",@shutdown,"))
    });
    if running_before {
        let still = env.job_json()["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["name"] == "TICK" && j["running"] == true);
        let ended_since = env
            .run_lines()
            .iter()
            .skip(before.len())
            .any(|l| l.contains(",TICK,end,"));
        assert!(still || ended_since, "TICK was stopped with RATA_CRON");
        assert!(
            !env.run_lines()
                .iter()
                .skip(before.len())
                .any(|l| l.contains(",TICK,end,") && l.contains(",stopped,")),
            "TICK was stopped with RATA_CRON"
        );
    }
    let cron_log = logs(&env)
        .into_iter()
        .find(|l| l.contains("rata-cron ") && l.contains(" started: 2 jobs"))
        .expect("RATA_CRON's log");
    assert!(
        cron_log.contains("TICK started (@reboot): run TICK_"),
        "{cron_log}"
    );
    assert!(cron_log.contains("rata-cron stopping"), "{cron_log}");
    env.rata(&["stop", "--all"]).assert().code(0);
}

#[test]
fn job_timeout_and_lost_runner() {
    let env = Env::new("jobstop");
    env.two_services();
    env.write_cron(&format!(
        "[[job]]\nname = \"TO\"\ncommand = {}\ntimeout = \"1s\"\nstop_timeout = \"2s\"\n\n\
         [[job]]\nname = \"ORPHAN\"\ncommand = {}\nstop_timeout = \"2s\"\n",
        env.svc("TO", &["--exit-after", "60"]),
        env.svc("ORPHAN", &["--exit-after", "60"]),
    ));
    // A run past its timeout is stopped, and counts as failed.
    let to = env.rata(&["job", "start", "-w", "TO"]).assert();
    #[cfg(unix)]
    let to = to.code(143);
    to.stdout(predicate::str::contains(
        "TO stopping (ran past its timeout of 1s)",
    ));
    let state: Value = serde_json::from_str(
        &std::fs::read_to_string(env.root().join("work/cron/state/TO.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(state["last_end"]["outcome"], "timeout");
    env.rata(&["job", "status", "TO"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains(
            "job TO stopped by its timeout (exit ",
        ));

    // A runner killed while its job runs: the job is still running, and
    // `rata job stop` stops it and records the run as lost. (On Windows a
    // forced kill takes the runner's descendants, so the job goes too.)
    #[cfg(unix)]
    lost_runner(&env);
}

#[cfg(unix)]
fn lost_runner(env: &Env) {
    env.rata(&["job", "start", "ORPHAN"]).assert().code(0);
    let state: Value = serde_json::from_str(
        &std::fs::read_to_string(env.root().join("work/cron/state/ORPHAN.json")).unwrap(),
    )
    .unwrap();
    let runner = state["run"]["runner_pid"].as_u64().unwrap() as u32;
    let table = rata::process::scan();
    let info = table
        .processes()
        .iter()
        .find(|p| p.pid == runner)
        .expect("the runner is running")
        .clone();
    rata::process::kill(&info, &table).unwrap();
    env.wait_until("the runner to die", 10, |_| {
        !rata::process::scan()
            .processes()
            .iter()
            .any(|p| p.pid == runner)
    });
    env.rata(&["job", "start", "ORPHAN"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("already running"));
    env.rata(&["job", "stop", "ORPHAN"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains(
            "ORPHAN  stopped           its runner ended before the job",
        ));
    env.rata(&["job", "status", "ORPHAN"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains(
            "job ORPHAN lost (its runner ended before the job)",
        ));
    assert!(
        env.run_lines()
            .iter()
            .any(|l| l.contains(",ORPHAN,end,") && l.contains(",lost,")),
        "{:?}",
        env.run_lines()
    );
}

// ---------------------------------------------------------------- RMP

/// A free TCP port on this machine.
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[test]
fn rmp_certs_secrets_and_requests() {
    let env = Env::new("rmp");
    let root = env.root().join("inst");
    let rata = |args: &[&str]| {
        let mut c = Command::cargo_bin("rata").unwrap();
        c.env("RATA", &root)
            .env("RATA_LOCK_TIMEOUT", "5")
            .timeout(Duration::from_secs(60))
            .args(args);
        c
    };
    let rmp = |args: &[&str]| {
        let mut c = Command::cargo_bin("rmp").unwrap();
        c.env("RATA", &root)
            .timeout(Duration::from_secs(60))
            .args(args);
        c
    };
    let mut c = Command::cargo_bin("rata").unwrap();
    c.env_remove("RATA").arg("init").arg(&root);
    c.assert().code(0);

    // rata init created this install's authority and server certificate.
    let ca_pem = root.join("work/public/ca.crt");
    assert!(ca_pem.is_file());
    rata(&["cert"]).assert().code(0).stdout(
        predicate::str::contains("CA           rata CA")
            .and(predicate::str::contains("server cert  ")),
    );
    rata(&["cert", "--pem"])
        .assert()
        .code(0)
        .stdout(predicate::str::starts_with("-----BEGIN CERTIFICATE-----"));
    rata(&["cert", "new"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("server cert  kept"));
    rata(&["cert", "new", "--host"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("renewed"));

    // A package with a secret and a copy of this install's CA, used by a
    // remote service entry that points back at this machine.
    let secret = root.join("ops/private/mon.secret");
    rata(&["secret", secret.to_str().unwrap()])
        .assert()
        .code(0)
        .stdout(predicate::str::starts_with("wrote "));
    rata(&["secret", secret.to_str().unwrap()])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("presented"))
        .stdout(predicate::str::contains("rmp1_").not());
    std::fs::create_dir_all(root.join("ops/public")).unwrap();
    std::fs::create_dir_all(root.join("ops/include")).unwrap();
    std::fs::copy(&ca_pem, root.join("ops/public/self.crt")).unwrap();
    let port = free_port();
    std::fs::write(
        root.join("ops/include/service.toml"),
        format!(
            "[[service]]\nname = \"SELF\"\nhost = \"localhost\"\nport = {port}\ncert = \"self.crt\"\nsecret = \"mon.secret\"\n"
        ),
    )
    .unwrap();
    std::fs::write(
        root.join("core/cfg/service.toml"),
        format!(
            "[[service]]\nname = \"TESTRMP\"\nstart = {}\nport = {port}\nsecret = \"*.secret\"\n\n\
             {{% include glob(\"*/include/service.toml\") %}}\n",
            env.svc("rmp", &["--rmp", "TESTRMP"])
        ),
    )
    .unwrap();
    rata(&["install"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("+ ops/include/service.toml"));
    assert!(root.join("work/private/mon.secret").is_file());
    assert!(root.join("work/public/self.crt").is_file());
    // rmp.json resolves each RMP service for the other languages' libraries.
    let rmp_json: Value =
        serde_json::from_slice(&std::fs::read(root.join("work/cfg/rmp.json")).unwrap()).unwrap();
    let selfsvc = &rmp_json["services"]["SELF"];
    assert_eq!(selfsvc["remote"], true);
    assert_eq!(selfsvc["connect"]["port"], port);
    assert_eq!(selfsvc["connect"]["tls"], "file");
    assert_eq!(selfsvc["connect"]["cert"], "self.crt");
    assert_eq!(selfsvc["connect"]["secret"], "mon.secret");
    let local = &rmp_json["services"]["TESTRMP"];
    assert_eq!(local["remote"], false);
    assert_eq!(local["serve"]["secrets"], serde_json::json!(["mon.secret"]));
    assert_eq!(
        local["serve"]["listen"],
        serde_json::json!([format!("127.0.0.1:{port}"), format!("[::1]:{port}")])
    );
    assert_eq!(local["connect"]["tls"], "default");
    assert!(
        !std::fs::read_to_string(root.join("work/cfg/rmp.json"))
            .unwrap()
            .contains("rmp1_")
    );
    // status -v shows where TESTRMP serves RMP, and the remote entry.
    rata(&["status", "-v"]).assert().code(2).stdout(
        predicate::str::contains("    rmp        port ")
            .and(predicate::str::contains(
                "on localhost; TLS; secret *.secret",
            ))
            .and(predicate::str::contains("REMOTE"))
            .and(predicate::str::contains(format!(
                "SELF    localhost:{port}"
            )))
            .and(predicate::str::contains(
                "TLS, trusting self.crt; secret mon.secret",
            )),
    );
    rata(&["status"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains("REMOTE").not());
    rata(&["start", "TESTRMP"]).assert().code(0);
    rata(&["start", "SELF"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("is a remote service"));

    // Wait for the server.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while rmp(&["test", "TESTRMP", "ping"])
        .output()
        .unwrap()
        .status
        .code()
        != Some(0)
    {
        assert!(
            std::time::Instant::now() < deadline,
            "TESTRMP never answered"
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    rmp(&["test", "TESTRMP", "echo", r#"{"a":1}"#])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("\"a\": 1"));
    rmp(&["test", "SELF", "echo", "[1,2]", "--json"])
        .assert()
        .code(0)
        .stdout("[1,2]\n");
    rmp(&["test", "SELF", "big"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("this request is big (big)"));
    rmp(&["test", "SELF", "big", "--ignore", "big"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("done"));
    rmp(&["test", "SELF", "nope"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("unknown_topic"));
    rmp(&["test", &format!("127.0.0.1:{port}"), "ping", "--plain"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("auth_required"));
    rmp(&["test", "SELF", "ping", "-v"])
        .assert()
        .code(0)
        .stderr(predicate::str::contains("TLS").and(predicate::str::contains("asked for; proved")));
    rata(&["stop", "TESTRMP"]).assert().code(0);

    // A remote service whose secret matches more than one file is an error,
    // and so is a secret others can read.
    std::fs::write(
        root.join("ops/include/service.toml"),
        format!("[[service]]\nname = \"SELF\"\nhost = \"localhost\"\nport = {port}\nsecret = \"*.secret\"\n"),
    )
    .unwrap();
    rata(&[
        "secret",
        root.join("ops/private/other.secret").to_str().unwrap(),
    ])
    .assert()
    .code(0);
    rata(&["install"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("secret matches 2 files"));
    std::fs::remove_file(root.join("ops/private/other.secret")).unwrap();
    rata(&["install"]).assert().code(0);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o644)).unwrap();
        rata(&["install"])
            .assert()
            .code(3)
            .stderr(predicate::str::contains("chmod 600 ops/private/mon.secret"));
    }
}

#[test]
fn monitor_serves_status_over_rmp() {
    let env = Env::new("monrmp");
    env.monitored(false);
    let port = free_port();
    let cfg_path = env.root().join("work/cfg/service.toml");
    let cfg = std::fs::read_to_string(&cfg_path).unwrap();
    env.write_config(&cfg.replacen(
        "explicit_stop = true\n",
        &format!("explicit_stop = true\nport = {port}\n"),
        1,
    ));
    env.rata(&["cert", "new"]).assert().code(0);
    env.rata(&["start"]).assert().code(0);
    wait_for_rows(&env, 1);
    let rmp = |args: &[&str]| {
        let mut c = Command::cargo_bin("rmp").unwrap();
        c.env("RATA", env.root())
            .timeout(Duration::from_secs(60))
            .args(args);
        c
    };

    let out = rmp(&["test", "RATA_MONITOR", "status", "--json"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let served: Value = serde_json::from_slice(&out.stdout).unwrap();
    let mon = env.rata(&["mon", "--json"]).output().unwrap();
    let local: Value = serde_json::from_slice(&mon.stdout).unwrap();
    // The same document as rata mon --json (times aside), which adds the
    // node's state (and, in a cluster, the other nodes).
    let keys = |v: &Value| {
        v.as_object()
            .unwrap()
            .keys()
            .filter(|k| *k != "node" && *k != "cluster")
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(&served), keys(&local));
    assert_eq!(served["version"], 1);
    assert_eq!(served["monitor"], "running");
    assert_eq!(served["fresh"], true);
    let names = |v: &Value| {
        v["services"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&served), names(&local));
    assert_eq!(served["time"], local["time"]);

    let out = rmp(&["test", "RATA_MONITOR", "info", "--json"])
        .output()
        .unwrap();
    let info: Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut topics: Vec<String> = info["topics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap().to_string())
        .collect();
    topics.sort();
    assert_eq!(
        topics,
        [
            "cluster_status",
            "info",
            "node_state",
            "node_wait",
            "ping",
            "status"
        ]
    );
    assert!(
        info["server"]
            .as_str()
            .unwrap()
            .starts_with("rata-monitor ")
    );
    env.rata(&["stop", "RATA_MONITOR"]).assert().code(0);

    // A port that is already taken stops the monitor, so the start fails.
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let taken = held.local_addr().unwrap().port();
    let cfg = std::fs::read_to_string(&cfg_path).unwrap();
    env.write_config(&cfg.replace(&format!("port = {port}\n"), &format!("port = {taken}\n")));
    env.rata(&["start", "RATA_MONITOR"]).assert().code(3);
    let log = std::fs::read_dir(env.root().join("work/log"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().contains("RATA_MONITOR_"))
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect::<String>();
    assert!(log.contains("cannot serve RMP"), "{log}");
    drop(held);
    env.rata(&["stop"]).assert().code(0);
}

#[test]
fn services_answer_status_and_the_monitor_asks() {
    let env = Env::new("svcstatus");
    env.monitored(false);
    let bin = env.root().join("bin");
    let cron = bin.join(format!("rata-cron{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(rata_cron(), &cron).unwrap();
    let (mon_port, cron_port, api_port, gone_port) =
        (free_port(), free_port(), free_port(), free_port());
    let svc = std::fs::read_to_string(env.root().join("work/cfg/service.toml")).unwrap();
    env.write_config(&format!(
        "{}\n[[service]]\nname = \"RATA_CRON\"\nstart = ['{}']\nexplicit_stop = true\nport = {cron_port}\n\n\
         [[service]]\nname = \"API\"\nstart = {}\nport = {api_port}\n\n\
         [[service]]\nname = \"GONE\"\nhost = \"127.0.0.1\"\nport = {gone_port}\n",
        svc.replacen(
            "explicit_stop = true\n",
            &format!("explicit_stop = true\nport = {mon_port}\n"),
            1
        ),
        cron.display(),
        env.svc("API", &["--rmp", "API"]),
    ));
    env.write_cron(&format!(
        "[[job]]\nname = \"NIGHTLY\"\nschedule = \"0 3 * * *\"\ncommand = {}\n",
        env.svc("NIGHTLY", &["--exit-now", "0"]),
    ));
    env.rata(&["cert", "new"]).assert().code(0);
    env.rata(&["start", "--all"]).assert().code(0);
    let rmp = |args: &[&str]| {
        let out = Command::cargo_bin("rmp")
            .unwrap()
            .env("RATA", env.root())
            .timeout(Duration::from_secs(60))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };

    // RATA_CRON serves what rata job --json shows.
    let mut served = rmp(&["test", "RATA_CRON", "status", "--json"]);
    for _ in 0..50 {
        if served != Value::Null {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
        served = rmp(&["test", "RATA_CRON", "status", "--json"]);
    }
    let local: Value =
        serde_json::from_slice(&env.rata(&["job", "--json"]).output().unwrap().stdout).unwrap();
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&served), keys(&local));
    assert_eq!(served["level"], "ok");
    assert_eq!(served["summary"], "1 job, none running");
    assert_eq!(served["jobs"][0]["name"], "NIGHTLY");
    assert_eq!(served["jobs"], local["jobs"]);

    // The monitor's status has the same head.
    wait_for_rows(&env, 1);
    let mon = rmp(&["test", "RATA_MONITOR", "status", "--json"]);
    assert!(mon["level"].is_string(), "{mon}");
    assert!(mon["summary"].is_string(), "{mon}");

    // A service whose status says error is reported, once it has run for
    // a while; RATA_CRON is left to the job checks.
    std::fs::write(env.root().join("work/API.status"), "error").unwrap();
    env.wait_until("the monitor to report API's status", 60, |e| {
        monitor_lines(e, "check")
            .iter()
            .any(|l| l.contains(",service.status,API,error,"))
    });
    env.rata(&["mon"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains("API error: testsvc says error"));
    assert!(
        !monitor_lines(&env, "check")
            .iter()
            .any(|l| l.contains(",service.status,RATA_CRON,"))
    );
    // rata status -v shows what each service reports.
    let out = env.rata(&["status", "-v"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let block = |name: &str| -> String {
        text.split("\n")
            .skip_while(|l| !l.starts_with(&format!("{name} ")))
            .take_while(|l| l.starts_with(&format!("{name} ")) || l.starts_with("    "))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(
        block("API").contains("    status     ERROR  testsvc says error"),
        "{text}"
    );
    assert!(
        block("RATA_CRON").contains("    status     OK     1 job, none running"),
        "{text}"
    );
    assert!(
        block("RATA_MONITOR").contains("    status     ERROR  "),
        "{text}"
    );
    assert!(!block("WEB").contains("    status "), "{text}");
    assert!(
        block("GONE").contains("    status     ERROR  does not answer on RMP"),
        "{text}"
    );
    // Without -v, nothing is asked.
    let plain = env.rata(&["status"]).output().unwrap();
    assert!(!String::from_utf8_lossy(&plain.stdout).contains("    status"));
    // JSON always has it for running local services with a port.
    let v: Value =
        serde_json::from_slice(&env.rata(&["status", "--json"]).output().unwrap().stdout).unwrap();
    let svc = |name: &str| {
        v["services"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == name)
            .cloned()
            .unwrap()
    };
    assert_eq!(
        svc("API")["rmp_status"],
        serde_json::json!({
            "result": "answered", "level": "error",
            "summary": "testsvc says error", "fields": {},
        })
    );
    assert_eq!(svc("RATA_CRON")["rmp_status"]["level"], "ok");
    assert_eq!(
        svc("RATA_CRON")["rmp_status"]["fields"]["jobs"][0]["name"],
        "NIGHTLY"
    );
    assert!(svc("WEB").get("rmp_status").is_none(), "{v}");
    // Remote services aren't in the JSON.
    assert!(
        v["services"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["name"] != "GONE")
    );

    let mon = rmp(&["test", "RATA_MONITOR", "status", "--json"]);
    assert_eq!(mon["level"], "error");
    assert!(
        mon["summary"]
            .as_str()
            .unwrap()
            .contains("API error: testsvc says error"),
        "{mon}"
    );

    // Back to ok.
    std::fs::write(env.root().join("work/API.status"), "ok").unwrap();
    env.wait_until("API's status to clear", 30, |e| {
        monitor_lines(e, "check")
            .iter()
            .rev()
            .find(|l| l.contains(",service.status,API,"))
            .is_some_and(|l| l.contains(",service.status,API,ok,"))
    });
    env.rata(&["stop", "--all"]).assert().code(0);
}

#[test]
fn rmp_conformance_over_the_network() {
    // Two free ports in a row for the conformance server. Another test can
    // take one before the server binds it, so a server that exits (it can't
    // bind) is retried on new ports, and its error is kept for the message.
    let mut tries = Vec::new();
    let (port, mut server) = loop {
        let port = loop {
            let p = free_port();
            if p < u16::MAX && std::net::TcpListener::bind(("127.0.0.1", p + 1)).is_ok() {
                break p;
            }
        };
        let mut server = StdCommand::new(env!("CARGO_BIN_EXE_rmp"))
            .args(["conformance-server", "--port", &port.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let started = loop {
            if std::net::TcpStream::connect(("127.0.0.1", port + 1)).is_ok() {
                break true;
            }
            if let Ok(Some(status)) = server.try_wait() {
                let mut err = String::new();
                let _ = std::io::Read::read_to_string(server.stderr.as_mut().unwrap(), &mut err);
                tries.push(format!("ports {port}-{}: exited {status}: {err}", port + 1));
                break false;
            }
            if std::time::Instant::now() > deadline {
                let _ = server.kill();
                tries.push(format!(
                    "ports {port}-{}: not listening after 20 s",
                    port + 1
                ));
                break false;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        if started {
            break (port, server);
        }
        assert!(
            tries.len() < 3,
            "the conformance server didn't start:\n{}",
            tries.join("\n")
        );
    };
    let open = format!("127.0.0.1:{port}");
    let secret = format!("127.0.0.1:{}", port + 1);
    let out = Command::cargo_bin("rmp")
        .unwrap()
        .args(["conformance", &open, "--secret-addr", &secret])
        .timeout(Duration::from_secs(120))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    // Without --secret-addr, the secret cases are skipped.
    let partial = Command::cargo_bin("rmp")
        .unwrap()
        .args(["conformance", &open, "--case", "challenge"])
        .output()
        .unwrap();
    let _ = server.kill();
    let _ = server.wait();
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.contains(" passed, 0 failed, 0 skipped"), "{text}");
    assert!(String::from_utf8_lossy(&partial.stdout).contains("skip  challenge_comes_first"));
}
