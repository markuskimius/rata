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

/// A base port whose +65 to +70 are free, and that no other node of this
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
            && (65..=70).all(|o| TcpListener::bind(("127.0.0.1", base + o)).is_ok())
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
            let rmp = |s: &str| {
                format!(
                    "['{}', '--tag', '{tag}-{s}', '--rmp', '{s}']",
                    testsvc().display()
                )
            };
            // ALWAYS's on_state hook records each call in hooks.log.
            let hook = format!(
                "['{}', '--node-sink', '{}']",
                testsvc().display(),
                dir.path().join("hooks.log").display()
            );
            std::fs::write(
                cfg.join("service.toml"),
                format!(
                    "[[service]]\nname = \"RATA_MONITOR\"\nstart = ['{}']\nexplicit_stop = true\nport = \"+67\"\n\n\
                     [[service]]\nname = \"WEB\"\nstart = {}\nrun_in = [\"primary\"]\n\n\
                     [[service]]\nname = \"ALWAYS\"\nstart = {}\non_state = {}\n\n\
                     [[service]]\nname = \"PRICES\"\nstart = {}\nrun_in = [\"primary\"]\nport = \"+66\"\ncert = false\n\n\
                     [[service]]\nname = \"QUOTES\"\nstart = {}\nexplicit_stop = true\nport = \"+65\"\ncert = false\n",
                    mon.display(),
                    svc("web"),
                    svc("always"),
                    hook,
                    rmp("PRICES"),
                    rmp("QUOTES"),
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

    // rata mon on the tertiary: the overview of every node, in
    // cluster.toml's order, then a ruled section for it, the primary, and
    // the secondary.
    std::thread::sleep(Duration::from_millis(1500));
    let (_, out, _) = c.run(&["mon"]);
    let at = |s: &str| out.find(s).unwrap_or_else(|| panic!("no {s:?} in:\n{out}"));
    assert!(
        out.starts_with("Cluster TEST   epoch 1\n\nNODE  STATE      SINCE"),
        "{out}"
    );
    for row in [
        r"\nNY1 +PRIMARY +\S+ +\S+ +DEFAULT_PRIMARY +localhost\n",
        r"\nNY2 +SECONDARY +\S+ +\S+ +DEFAULT_SECONDARY +localhost\n",
        r"\nNJ1 +TERTIARY +\S+ +(OK|WARN|ERROR) +DEFAULT_TERTIARY +localhost +this node\n",
    ] {
        assert!(
            regex::Regex::new(row).unwrap().is_match(&out),
            "{row}\n{out}"
        );
    }
    assert!(
        at("\nNY1 ") < at("\nNY2 ") && at("\nNY2 ") < at("\nNJ1 "),
        "{out}"
    );
    assert!(
        at("━━ NJ1  TERTIARY ") < at("━━ NY1  PRIMARY ")
            && at("━━ NY1  PRIMARY ") < at("━━ NY2  SECONDARY "),
        "{out}"
    );
    let rules: Vec<&str> = out.lines().filter(|l| l.starts_with("━━ ")).collect();
    assert_eq!(rules.len(), 3, "{out}");
    assert!(rules[0].ends_with(" this node ━━"), "{out}");
    assert!(rules[1].ends_with(" rata mon --node NY1 ━━"), "{out}");
    assert!(
        rules
            .iter()
            .all(|r| r.chars().count() == rules[0].chars().count()),
        "the rules differ in width:\n{out}"
    );
    let (_, out, _) = c.run(&["mon", "--local"]);
    assert!(!out.contains("SECONDARY"), "{out}");
    assert!(!out.contains("━━") && !out.contains("NODE  STATE"), "{out}");
    // A node that holds a slot counts itself: the primary sees a primary.
    for n in [a, b] {
        let (_, out, _) = n.run(&["mon"]);
        assert!(!out.contains("No node is PRIMARY"), "{out}");
        assert_eq!(out.matches("━━ NY1  PRIMARY ").count(), 1, "{out}");
        assert_eq!(out.matches("━━ NY2  SECONDARY ").count(), 1, "{out}");
        let (_, out, _) = n.run(&["mon", "--json"]);
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["cluster"]["primary"]["node"], "NY1", "{out}");
        assert_eq!(v["cluster"]["secondary"]["node"], "NY2", "{out}");
        assert_eq!(
            v["cluster"]["primary"]["state"]["state"], "PRIMARY",
            "{out}"
        );
    }
    let (_, out, _) = c.run(&["mon", "--json"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["node"]["state"], "TERTIARY");
    assert_eq!(v["cluster"]["primary"]["node"], "NY1");
    // The monitor holds WEB too, once it has a sample: not an error.
    let deadline = Instant::now() + Duration::from_secs(20);
    let (out, v) = loop {
        let (_, out, _) = c.run(&["mon", "--json"]);
        let v: Value = serde_json::from_str(&out).unwrap();
        if !v["time"].is_null() || Instant::now() > deadline {
            break (out, v);
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    let web = v["services"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "WEB")
        .unwrap();
    assert_eq!(web["state"], "held", "{out}");
    let check = v["status"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["metric"] == "service.running" && c["item"] == "WEB")
        .unwrap_or_else(|| panic!("no service.running check of WEB in {out}"));
    assert_eq!(check["level"], "ok", "{out}");
    assert_eq!(check["message"], "WEB held", "{out}");

    // The cluster port serves exactly the topics Part V documents.
    let map: Value = serde_json::from_str(
        &std::fs::read_to_string(a.root().join("work/cfg/cluster.json")).unwrap(),
    )
    .unwrap();
    let port = map["nodes"]["NY1"]["port"].as_u64().unwrap();
    let out = Command::cargo_bin("rmp")
        .unwrap()
        .env("RATA", a.root())
        .args([
            "test",
            &format!("localhost:{port}"),
            "info",
            "--plain",
            "--json",
        ])
        .output()
        .unwrap();
    let info: Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut served: Vec<String> = info["topics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap().to_string())
        .collect();
    served.sort();
    let mut want: Vec<String> = ["status", "ping", "info"]
        .iter()
        .chain(rata::cluster::topics::PEER_TOPICS)
        .chain(rata::cluster::topics::CONTROL_TOPICS)
        .chain(rata::cluster::topics::READ_TOPICS)
        .map(|t| t.to_string())
        .collect();
    want.sort();
    assert_eq!(served, want);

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

/// The node's history, `work/monitor/node_*.csv`: (state, previous) per
/// row.
fn history(n: &Node) -> Vec<(String, String)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(n.root().join("work/monitor"))
        .map(|d| d.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default();
    files.retain(|p| {
        p.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("node_")
    });
    files.sort();
    files
        .iter()
        .flat_map(|p| {
            let text = std::fs::read_to_string(p).unwrap_or_default();
            text.lines()
                .skip(1)
                .map(|l| {
                    let f: Vec<&str> = l.split(',').collect();
                    (f[2].to_string(), f[3].to_string())
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The history once it has at least `want` rows: the node's state is
/// published a moment before its row is written.
fn history_of(n: &Node, want: usize) -> Vec<(String, String)> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let rows = history(n);
        if rows.len() >= want || Instant::now() > deadline {
            return rows;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The `on_state` hook's calls (ALWAYS's `testsvc --node-sink`), once
/// there are at least `want`: "STATE PREVIOUS" each.
fn hooks(n: &Node, want: usize) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let lines: Vec<String> = std::fs::read_to_string(n.root().join("hooks.log"))
            .unwrap_or_default()
            .lines()
            .map(|l| l.trim_end().to_string())
            .collect();
        if lines.len() >= want || Instant::now() > deadline {
            return lines;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Kill the node's monitor and services, as a crash does.
fn crash(n: &Node) {
    let table = rata::process::scan();
    for p in table.processes() {
        if p.cmdline.iter().any(|a| a.contains(&n.tag))
            || p.cmdline
                .first()
                .is_some_and(|c| c.starts_with(&n.root().display().to_string()))
        {
            let _ = rata::process::kill(p, &table);
        }
    }
}

#[test]
fn the_monitor_keeps_the_record_of_the_node_state() {
    let nodes = cluster(&[("NY1", "primary"), ("NY2", "secondary")]);
    let (a, b) = (&nodes[0], &nodes[1]);
    assert_eq!(b.run(&["start"]).0, 0);
    assert_eq!(a.run(&["start"]).0, 0);
    a.wait_state("PRIMARY");
    b.wait_state("SECONDARY");
    let before = b.node_json()["node"].clone();
    assert_eq!(before["previous"], "STARTING_SECONDARY", "{before}");
    let rows = history(b).len();
    let calls = hooks(b, 3).len();

    // Only the monitor restarts: the node keeps its state, since when,
    // and the state before.
    std::thread::sleep(Duration::from_millis(1100));
    let (code, _, err) = b.run(&["restart", "RATA_MONITOR"]);
    assert_eq!(code, 0, "{err}");
    let after = b.node_json()["node"].clone();
    for key in ["state", "since", "previous", "reason", "seq"] {
        assert_eq!(after[key], before[key], "{key}: {before}\n{after}");
    }

    // The failover that follows is two new states, not three: the
    // takeover it begins with is no new state.
    let (code, out, err) = b.run(&["failover"]);
    assert_eq!(code, 0, "{out}{err}\n{}", b.monitor_log());
    b.wait_state("PRIMARY");
    let new: Vec<(String, String)> = history_of(b, rows + 2).split_off(rows);
    assert_eq!(
        new,
        [
            ("STARTING_PRIMARY".into(), "SECONDARY".into()),
            ("PRIMARY".into(), "STARTING_PRIMARY".into()),
        ],
        "{}",
        b.monitor_log()
    );
    let mut got = hooks(b, calls + 2);
    assert_eq!(
        got.split_off(calls),
        ["STARTING_PRIMARY SECONDARY", "PRIMARY STARTING_PRIMARY"]
    );

    // The primary crashes. Its monitor, started again, finds it FAILED:
    // a new state, saved, in the history, and told to the hooks.
    assert_eq!(b.service_state("WEB"), "running");
    crash(b);
    let (code, _, err) = b.run(&["start", "RATA_MONITOR"]);
    assert_eq!(code, 0, "{err}");
    let doc = b.node_json()["node"].clone();
    assert_eq!(doc["state"], "FAILED", "{doc}");
    assert_eq!(doc["previous"], "PRIMARY", "{doc}");
    // Saved after it is published: wait for the history row, written last.
    let rows = history_of(b, rows + 3);
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(b.root().join("work/cluster/state.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(saved["state"], "FAILED", "{saved}");
    assert_eq!(
        rows.last().unwrap(),
        &("FAILED".to_string(), "PRIMARY".to_string())
    );
    assert_eq!(hooks(b, calls + 3).last().unwrap(), "FAILED PRIMARY");
    // A FAILED node holds its primary-only services. (rata status says
    // WEB crashed: it ended without a clean stop.)
    let (code, out, err) = b.run(&["start", "WEB"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("the node is FAILED"), "{out}");
    assert_ne!(b.service_state("WEB"), "running", "{out}");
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

/// The node a testsvc server says it is on.
fn node_of(c: &rata::rmp::shared::SharedClient) -> Result<String, String> {
    let r = c.request("node", &[], None).map_err(|e| e.to_string())?;
    r.content::<Option<String>>()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "no node".to_string())
}

#[test]
fn clients_follow_the_primary() {
    use rata::rmp::client::{Client, ClientOptions};
    use rata::rmp::node::Want;
    use rata::rmp::shared::SharedClient;

    let nodes = cluster(&[("NY1", "primary"), ("NY2", "secondary")]);
    let (a, b) = (&nodes[0], &nodes[1]);
    assert_eq!(b.run(&["start"]).0, 0);
    assert_eq!(a.run(&["start"]).0, 0);
    a.wait_state("PRIMARY");
    b.wait_state("SECONDARY");
    let rata_a = rata::env::Rata::from_path(a.root()).unwrap();
    let rata_b = rata::env::Rata::from_path(b.root()).unwrap();

    // PRICES moves with the role: by name, a client on NY2 finds it on
    // the primary, and follows it.
    let o = ClientOptions::for_service_in(&rata_b, "PRICES").unwrap();
    assert_eq!(o.want, Some(Want::Primary));
    assert_eq!(o.alternates.len(), 1, "{o:?}");
    let prices = SharedClient::connect(o).unwrap();
    assert!(prices.follows());
    assert_eq!(node_of(&prices).unwrap(), "NY1");
    assert_eq!(prices.node().unwrap().state, "PRIMARY");

    // QUOTES runs on every node: by name, the client wants this node's.
    let o = ClientOptions::for_service_in(&rata_b, "QUOTES").unwrap();
    assert_eq!(o.want, Some(Want::Local));
    let mut local = Client::connect(o.clone()).unwrap();
    assert_eq!(local.node().unwrap().state, "SECONDARY");
    let r = local.request::<()>("write", None).unwrap();
    assert_eq!(r.error[0].code, "not_primary", "{r:?}");
    local.close();
    // Wanting the primary there is refused (421).
    let mut o2 = o.clone();
    o2.want = Some(Want::Primary);
    let e = Client::connect(o2).err().unwrap();
    assert_eq!(e.code, "not_primary", "{e}");
    assert!(e.message.contains("NY2 is SECONDARY"), "{e}");

    // A client on NY1 that wants QUOTES on the primary, and knows where
    // the other copy is.
    let map: Value = serde_json::from_str(
        &std::fs::read_to_string(a.root().join("work/cfg/cluster.json")).unwrap(),
    )
    .unwrap();
    let q2 = map["nodes"]["NY2"]["services"]["QUOTES"].as_u64().unwrap() as u16;
    let mut o = ClientOptions::for_service_in(&rata_a, "QUOTES").unwrap();
    o.want = Some(Want::Primary);
    o.alternates = vec![("localhost".into(), q2)];
    o.reconnect_timeout = Some(Duration::from_secs(30));
    let quotes = SharedClient::connect(o).unwrap();
    assert_eq!(node_of(&quotes).unwrap(), "NY1");
    assert_eq!(
        quotes
            .request("write", &[], None)
            .unwrap()
            .content::<String>()
            .unwrap(),
        "written"
    );

    // A client in an install outside the cluster, with PRICES as a
    // remote service on both nodes' hosts, follows the primary too.
    let p1 = map["nodes"]["NY1"]["services"]["PRICES"].as_u64().unwrap();
    let p2 = map["nodes"]["NY2"]["services"]["PRICES"].as_u64().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(outside.path().join("work/cfg")).unwrap();
    std::fs::write(
        outside.path().join("work/cfg/service.toml"),
        format!(
            "[[service]]\nname = \"PRICES\"\nhost = [\"localhost:{p2}\", \"localhost:{p1}\"]\nport = {p2}\ncert = false\n"
        ),
    )
    .unwrap();
    let rata_out = rata::env::Rata::from_path(outside.path()).unwrap();
    let o = ClientOptions::for_service_in(&rata_out, "PRICES").unwrap();
    assert_eq!(o.want, Some(Want::Primary));
    assert!(o.reconnect_timeout.is_some());
    let far = SharedClient::connect(o).unwrap();
    assert_eq!(node_of(&far).unwrap(), "NY1");

    // Fail over: PRICES moves to NY2, NY1's QUOTES keeps running but
    // closes the clients that wanted the primary. Both clients end up on
    // NY2, with nothing but their requests in flight lost.
    let (code, out, err) = b.run(&["failover"]);
    assert_eq!(code, 0, "{out}{err}");
    b.wait_state("PRIMARY");
    a.wait_state("FAILED");
    assert_eq!(a.service_state("QUOTES"), "running");
    for (what, c) in [
        ("PRICES", &prices),
        ("QUOTES", &quotes),
        ("far PRICES", &far),
    ] {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            match node_of(c) {
                Ok(n) if n == "NY2" => break,
                other => assert!(
                    Instant::now() < deadline,
                    "{what} still answers {other:?}\n{}",
                    b.monitor_log()
                ),
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        assert!(!c.is_closed());
        assert!(c.node().unwrap().epoch >= 2, "{:?}", c.node());
    }
    assert_eq!(
        quotes
            .request("write", &[], None)
            .unwrap()
            .content::<String>()
            .unwrap(),
        "written"
    );
    prices.close();
    quotes.close();
    far.close();
}

#[test]
fn the_library_api() {
    use rata::cluster::node;

    let nodes = cluster(&[("NY1", "primary"), ("NY2", "secondary")]);
    let (a, b) = (&nodes[0], &nodes[1]);
    let rata_a = rata::env::Rata::from_path(a.root()).unwrap();
    let rata_b = rata::env::Rata::from_path(b.root()).unwrap();

    // Without a running monitor, the commands say so.
    let e = node::state(&rata_b).unwrap_err();
    assert_eq!(e.code(), "monitor_down", "{e}");

    // Start both nodes through the library.
    let doc = node::start(&rata_b, None, false).unwrap();
    assert_eq!(doc["state"], "SECONDARY", "{doc}");
    let doc = node::start(&rata_a, None, false).unwrap();
    assert_eq!(doc["state"], "PRIMARY", "{doc}");

    let st = node::state(&rata_b).unwrap();
    assert_eq!(st.state.to_string(), "SECONDARY");
    let all = node::document(&rata_b).unwrap();
    assert_eq!(all["nodes"].as_array().unwrap().len(), 2);
    let (host, port) = node::service_on(&rata_b, "ny1", "prices").unwrap();
    assert_eq!(host, "localhost");
    let map: Value = serde_json::from_str(
        &std::fs::read_to_string(a.root().join("work/cfg/cluster.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(u64::from(port), map["nodes"]["NY1"]["services"]["PRICES"]);
    assert_eq!(node::service_on(&rata_b, "NY9", "PRICES"), None);

    // Promote is only for a tertiary.
    let e = node::promote(&rata_b, false).unwrap_err();
    assert_eq!(e.code(), "not_tertiary", "{e}");

    // A watcher on NY2 sees the failover a failure report on NY1 causes.
    let seq = st.seq;
    let watcher = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(40);
        let mut after = seq;
        loop {
            let st = node::wait(&rata_b, after, Some("PRICES"), Duration::from_secs(5))
                .unwrap()
                .state;
            if st.state.to_string() == "PRIMARY" || Instant::now() >= deadline {
                return st;
            }
            after = st.seq;
        }
    });
    std::thread::sleep(Duration::from_millis(300));
    let done = node::report_failure(&rata_a, "PRICES", "the feed is gone").unwrap();
    assert_eq!(done["action"], "failover", "{done}");
    let st = watcher.join().unwrap();
    assert_eq!(st.state.to_string(), "PRIMARY", "{st:?}");
    a.wait_state("FAILED");
    assert!(
        node::state(&rata_a)
            .unwrap()
            .reason
            .contains("the feed is gone")
    );
}

/// The built `node` example (dev/examples/rust/node.rs), next to testsvc.
fn node_example() -> PathBuf {
    let file = format!("node{}", std::env::consts::EXE_SUFFIX);
    let dir = testsvc().parent().unwrap().to_path_buf();
    // Built once per run, so the test never runs an old one.
    static BUILT: OnceLock<()> = OnceLock::new();
    BUILT.get_or_init(|| {
        let ok = StdCommand::new(env!("CARGO"))
            .args(["build", "--example", "node"])
            .status()
            .unwrap()
            .success();
        assert!(ok, "could not build the node example");
    });
    dir.join(&file)
}

fn run_example(root: &Path, args: &[&str]) -> (i32, String, String) {
    let out = StdCommand::new(node_example())
        .env("RATA", root)
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn the_node_example() {
    // Without a cluster.
    let alone = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(alone.path().join("work/cfg")).unwrap();
    let (code, out, err) = run_example(alone.path(), &[]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(" is PRIMARY (epoch 0, settled)"), "{out}");
    let (_, out, _) = run_example(alone.path(), &["where", "PRICES"]);
    assert_eq!(out, "not in a cluster\n");
    let (code, _, err) = run_example(alone.path(), &["failover"]);
    assert_eq!(code, 1);
    assert!(err.contains("(not_in_cluster)"), "{err}");

    let nodes = cluster(&[("NY1", "primary"), ("NY2", "secondary")]);
    let (a, b) = (&nodes[0], &nodes[1]);
    assert_eq!(b.run(&["start"]).0, 0);
    assert_eq!(a.run(&["start"]).0, 0);
    a.wait_state("PRIMARY");

    // Once NY2's monitor has heard from NY1 (it polls every second).
    let deadline = Instant::now() + Duration::from_secs(20);
    let out = loop {
        let (code, out, err) = run_example(b.root(), &[]);
        assert_eq!(code, 0, "{err}");
        if out.contains("NY1 PRIMARY") || Instant::now() >= deadline {
            break out;
        }
        std::thread::sleep(Duration::from_millis(300));
    };
    assert!(out.starts_with("NY2 is SECONDARY (epoch "), "{out}");
    assert!(out.contains(", settled)\n"), "{out}");
    assert!(out.contains("  NY1 PRIMARY DEFAULT_PRIMARY\n"), "{out}");
    assert!(out.contains("  NY2 SECONDARY DEFAULT_SECONDARY\n"), "{out}");
    let (_, out, _) = run_example(b.root(), &["where", "PRICES"]);
    assert!(
        out.contains("NY1: localhost:") && out.contains("NY2: localhost:"),
        "{out}"
    );

    // A watcher sees the failover.
    let watcher = StdCommand::new(node_example())
        .env("RATA", b.root())
        .args(["watch", "PRICES", "3"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let (code, out, err) = run_example(b.root(), &["failover"]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(out, "the primary is NY2\n");
    let out = watcher.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.starts_with("NY2 is SECONDARY (role secondary): "),
        "{text}"
    );
    assert!(text.contains("NY2 is PRIMARY (role primary): "), "{text}");

    // NY1 is FAILED already; NY2 is the primary with no secondary.
    let (code, out, err) = run_example(a.root(), &["fail", "PRICES", "disk gone"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "reported: none\n");
    b.wait_state("PRIMARY");
    let (code, out, err) = run_example(b.root(), &["fail", "PRICES", "disk gone"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "reported: alert\n");
    assert_eq!(b.state(), "PRIMARY");
}

#[test]
fn check_warns_when_the_monitor_would_stop_with_the_node() {
    let nodes = cluster(&[("NY1", "primary"), ("NY2", "secondary")]);
    let a = &nodes[0];
    let (code, out, err) = a.run(&["check"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(!out.contains("must keep running"), "{out}");
    let cfg = a.root().join("core/cfg/service.toml");
    let text = std::fs::read_to_string(&cfg).unwrap();
    std::fs::write(
        &cfg,
        text.replacen("explicit_stop = true\nport = \"+67\"", "port = \"+67\"", 1),
    )
    .unwrap();
    assert_eq!(a.run(&["install"]).0, 0);
    let (_, out, err) = a.run(&["check"]);
    assert!(
        format!("{out}{err}")
            .contains("must keep running when the node stops: set explicit_stop = true"),
        "{out}{err}"
    );
}
