//! A real cluster: two (or three) rata installs on this machine, each with
//! its own base port, running their monitors and testsvc services.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use assert_cmd::Command;
use serde_json::Value;

fn testsvc() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let file = format!("testsvc{}", std::env::consts::EXE_SUFFIX);
        let exe = std::env::current_exe().unwrap();
        let find = || {
            exe.ancestors()
                .skip(1)
                .map(|dir| dir.join("examples").join(&file))
                .find(|p| p.is_file())
        };
        if let Some(p) = find() {
            return p;
        }
        let ok = StdCommand::new(env!("CARGO"))
            .args(["build", "--example", "testsvc"])
            .status()
            .unwrap()
            .success();
        assert!(ok, "could not build the testsvc example");
        find().expect("testsvc example not found after building it")
    })
}

/// A base port whose +67 to +70 are free, and that no other node of this
/// run has.
fn free_base() -> u16 {
    static TAKEN: std::sync::Mutex<Vec<u16>> = std::sync::Mutex::new(Vec::new());
    let mut taken = TAKEN.lock().unwrap();
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .subsec_nanos() as u64
        ^ u64::from(std::process::id());
    let mut x = seed | 1;
    loop {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let base = 20_000 + (x % 400) as u16 * 100;
        if !taken.contains(&base)
            && (67..=70).all(|o| TcpListener::bind(("127.0.0.1", base + o)).is_ok())
        {
            taken.push(base);
            return base;
        }
    }
}

struct Node {
    dir: tempfile::TempDir,
    name: String,
    tag: String,
}

impl Node {
    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn rata(&self, args: &[&str]) -> Command {
        let mut c = Command::cargo_bin("rata").unwrap();
        c.env("RATA", self.root())
            .env("RATA_LOCK_TIMEOUT", "20")
            .timeout(Duration::from_secs(90))
            .args(args);
        c
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let out = self.rata(args).output().unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    fn node_json(&self) -> Value {
        let (code, out, err) = self.run(&["node", "--json"]);
        assert_eq!(code, 0, "{err}");
        serde_json::from_str(&out).unwrap()
    }

    fn state(&self) -> String {
        self.node_json()["node"]["state"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn service_state(&self, name: &str) -> String {
        let (_, out, _) = self.run(&["status", "--json"]);
        let v: Value = serde_json::from_str(&out).unwrap();
        v["services"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == name)
            .unwrap()["state"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn wait_state(&self, want: &str) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let st = self.state();
            if st == want {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{} is {st}, not {want}; log:\n{}",
                self.name,
                self.monitor_log()
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn monitor_log(&self) -> String {
        let mut logs: Vec<PathBuf> = std::fs::read_dir(self.root().join("work/log"))
            .map(|d| d.map(|e| e.unwrap().path()).collect())
            .unwrap_or_default();
        logs.retain(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("RATA_MONITOR")
        });
        logs.sort();
        logs.iter()
            .map(|p| std::fs::read_to_string(p).unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.rata(&["stop", "--all"]).output();
        let table = rata::process::scan();
        for p in table.processes() {
            if p.cmdline.iter().any(|a| a.contains(&self.tag))
                || p.cmdline
                    .first()
                    .is_some_and(|c| c.starts_with(&self.root().display().to_string()))
            {
                let _ = rata::process::kill(p, &table);
            }
        }
    }
}

/// Nodes named and with default roles as given, on this machine.
fn cluster(nodes: &[(&str, &str)]) -> Vec<Node> {
    let bases: Vec<u16> = nodes.iter().map(|_| free_base()).collect();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let mut list = String::new();
    for ((name, role), base) in nodes.iter().zip(&bases) {
        list.push_str(&format!(
            "\n[[node]]\nname = \"{name}\"\nhost = \"localhost\"\nbase_port = {base}\n\
             default_role = \"{role}\"\ncert = false\n"
        ));
    }
    nodes
        .iter()
        .map(|(name, _)| {
            let dir = tempfile::tempdir().unwrap();
            let tag = format!("cluster-{name}-{}-{nanos}", std::process::id());
            let cfg = dir.path().join("core/cfg");
            std::fs::create_dir_all(&cfg).unwrap();
            let bin = dir.path().join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            let mon = bin.join(format!("rata-monitor{}", std::env::consts::EXE_SUFFIX));
            std::fs::copy(env!("CARGO_BIN_EXE_rata-monitor"), &mon).unwrap();
            std::fs::write(
                cfg.join("cluster.toml"),
                format!(
                    "this_node = \"{name}\"\nname = \"TEST\"\nprestart_timeout = \"6s\"\n\
                     transition_timeout = \"5s\"\npeer_interval = \"1s\"\n{list}"
                ),
            )
            .unwrap();
            let svc = |s: &str| {
                format!(
                    "['{}', '--tag', '{tag}-{s}']",
                    testsvc().display()
                )
            };
            std::fs::write(
                cfg.join("service.toml"),
                format!(
                    "[[service]]\nname = \"RATA_MONITOR\"\nstart = ['{}']\nexplicit_stop = true\nport = \"+67\"\n\n\
                     [[service]]\nname = \"WEB\"\nstart = {}\nrun_in = [\"primary\"]\n\n\
                     [[service]]\nname = \"ALWAYS\"\nstart = {}\n",
                    mon.display(),
                    svc("web"),
                    svc("always")
                ),
            )
            .unwrap();
            std::fs::write(cfg.join("monitor.toml"), "interval = 5\nsystem = false\n").unwrap();
            let node = Node {
                dir,
                name: name.to_string(),
                tag,
            };
            let (code, _, err) = node.run(&["install"]);
            assert_eq!(code, 0, "rata install: {err}");
            node
        })
        .collect()
}

#[test]
fn start_failover_and_promote() {
    let nodes = cluster(&[
        ("NY1", "primary"),
        ("NY2", "secondary"),
        ("NJ1", "tertiary"),
    ]);
    let (a, b, c) = (&nodes[0], &nodes[1], &nodes[2]);

    // The default secondary starts first: with the default primary down,
    // it becomes the secondary (never the primary on silence).
    let (code, out, err) = b.run(&["start"]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(b.state(), "SECONDARY", "{}", b.monitor_log());
    let (code, out, err) = a.run(&["start"]);
    assert_eq!(code, 0, "{out}{err}\n{}", a.monitor_log());
    assert!(out.contains("NY1 is PRIMARY"), "{out}");
    let (code, _, err) = c.run(&["start"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(c.state(), "TERTIARY");

    // WEB runs only on the primary.
    assert_eq!(a.service_state("WEB"), "running");
    assert_eq!(b.service_state("WEB"), "held");
    assert_eq!(b.service_state("ALWAYS"), "running");
    let v = a.node_json();
    let rows = v["nodes"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(v["node"]["epoch"], 1);

    // rata mon on the tertiary shows it, then the primary and the
    // secondary.
    std::thread::sleep(Duration::from_millis(1500));
    let (_, out, _) = c.run(&["mon"]);
    let at = |s: &str| out.find(s).unwrap_or_else(|| panic!("no {s:?} in:\n{out}"));
    assert!(out.starts_with("Cluster TEST   epoch 1"), "{out}");
    assert!(
        at("NJ1  localhost  TERTIARY") < at("NY1  localhost  PRIMARY"),
        "{out}"
    );
    assert!(
        at("NY1  localhost  PRIMARY") < at("NY2  localhost  SECONDARY"),
        "{out}"
    );
    assert!(
        out.contains("DEFAULT_TERTIARY") && out.contains("this node"),
        "{out}"
    );
    let (_, out, _) = c.run(&["mon", "--local"]);
    assert!(!out.contains("SECONDARY"), "{out}");
    let (_, out, _) = c.run(&["mon", "--json"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["node"]["state"], "TERTIARY");
    assert_eq!(v["cluster"]["primary"]["node"], "NY1");

    // Promotion is refused while there is a secondary.
    let (code, _, err) = c.run(&["promote"]);
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("role_taken"), "{err}");

    // A failover run on the secondary.
    let (code, out, err) = b.run(&["failover", "--reason", "testing"]);
    assert_eq!(
        code,
        0,
        "{out}{err}\n{}\n{}",
        a.monitor_log(),
        b.monitor_log()
    );
    assert!(out.contains("failed over to NY2"), "{out}");
    b.wait_state("PRIMARY");
    a.wait_state("FAILED");
    assert_eq!(b.service_state("WEB"), "running");
    assert_eq!(a.service_state("WEB"), "held");
    assert_eq!(a.service_state("ALWAYS"), "stopped");
    let doc = a.node_json()["node"].clone();
    assert_eq!(doc["handoff"]["to"], "NY2");
    assert!(doc["reason"].as_str().unwrap().contains("testing"), "{doc}");

    // Now the tertiary can be promoted.
    let (code, out, err) = c.run(&["promote"]);
    assert_eq!(code, 0, "{out}{err}");
    c.wait_state("SECONDARY");

    // The history.
    let hist = std::fs::read_dir(a.root().join("work/monitor"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("node_")
        })
        .expect("a history file");
    let text = std::fs::read_to_string(hist).unwrap();
    assert!(text.contains(",FAILED,"), "{text}");
}

#[test]
fn stopping_the_primary_leaves_no_primary() {
    let nodes = cluster(&[("NY1", "primary"), ("NY2", "secondary")]);
    let (a, b) = (&nodes[0], &nodes[1]);
    assert_eq!(b.run(&["start"]).0, 0);
    assert_eq!(a.run(&["start"]).0, 0);
    a.wait_state("PRIMARY");
    let (code, out, err) = a.run(&["stop"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.contains("no primary"), "{err}");
    assert!(err.contains("rata failover"), "{err}");
    assert_eq!(a.state(), "STOPPED");
    assert_eq!(b.state(), "SECONDARY");
    // The stopped primary still answers, so no --force is needed.
    let (code, out, err) = b.run(&["failover"]);
    assert_eq!(
        code,
        0,
        "{out}{err}\nNY2:\n{}\nNY1:\n{}",
        b.monitor_log(),
        a.monitor_log()
    );
    b.wait_state("PRIMARY");
    // And the old primary comes back as the secondary.
    assert_eq!(a.run(&["start"]).0, 0);
    a.wait_state("SECONDARY");
}

#[test]
fn a_strict_start_fails_when_the_slot_is_taken() {
    let nodes = cluster(&[("NY1", "primary"), ("NY2", "secondary")]);
    let (a, b) = (&nodes[0], &nodes[1]);
    assert_eq!(a.run(&["start", "--force"]).0, 0);
    a.wait_state("PRIMARY");
    let (code, _, err) = b.run(&["start", "--primary"]);
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("role_taken"), "{err}");
    assert_eq!(b.state(), "FAILED");
}

#[test]
fn a_service_reporting_failure_fails_the_primary_over() {
    let nodes = cluster(&[("NY1", "primary"), ("NY2", "secondary")]);
    let (a, b) = (&nodes[0], &nodes[1]);
    assert_eq!(b.run(&["start"]).0, 0);
    assert_eq!(a.run(&["start"]).0, 0);
    a.wait_state("PRIMARY");
    let map: Value = serde_json::from_str(
        &std::fs::read_to_string(a.root().join("work/cfg/cluster.json")).unwrap(),
    )
    .unwrap();
    let port = map["nodes"]["NY1"]["port"].as_u64().unwrap();
    let mut rmp = Command::cargo_bin("rmp").unwrap();
    let out = rmp
        .env("RATA", a.root())
        .args([
            "test",
            &format!("localhost:{port}"),
            "node_fail",
            r#"{"service": "WEB", "reason": "journal corrupt"}"#,
            "--plain",
            "--json",
        ])
        .output()
        .unwrap();
    let reply = String::from_utf8_lossy(&out.stdout);
    assert!(reply.contains("failover"), "{reply}");
    b.wait_state("PRIMARY");
    a.wait_state("FAILED");
    let reason = a.node_json()["node"]["reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(reason.contains("journal corrupt"), "{reason}");
}
