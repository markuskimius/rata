//! The Rust examples in rmp/examples/rust, which docs/develop/rust/rmp.md and
//! getting-started.md show: their own tests (in `prices.rs`), the quick
//! start, the PRICES service run by rata in a scratch install, with the
//! client run against it, and the first program, `monitor-status`.

#[path = "../rmp/examples/rust/prices.rs"]
mod prices;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use rata::rmp::client::{Client, ClientOptions};
use rata::rmp::setup::{self, Trust};

const EXAMPLES: [&str; 4] = [
    "rmp-quickstart",
    "prices-server",
    "prices-client",
    "monitor-status",
];

/// The built example `name`, building the examples if needed.
fn example(name: &str) -> PathBuf {
    static BUILT: OnceLock<()> = OnceLock::new();
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    // Examples are uplifted to <target>/<profile>/examples; search upward
    // from the test binary, as tests/cli.rs does.
    let find = || {
        let exe = std::env::current_exe().unwrap();
        exe.ancestors()
            .skip(1)
            .map(|dir| dir.join("examples").join(&file))
            .find(|p| p.is_file())
    };
    if let Some(p) = find() {
        return p;
    }
    BUILT.get_or_init(|| {
        let mut cmd = Command::new(env!("CARGO"));
        cmd.arg("build");
        for e in EXAMPLES {
            cmd.args(["--example", e]);
        }
        assert!(
            cmd.status().unwrap().success(),
            "could not build the examples"
        );
    });
    find().unwrap_or_else(|| panic!("example {name} not found after building it"))
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn quickstart() {
    let port = free_port();
    let out = Command::new(example("rmp-quickstart"))
        .arg(port.to_string())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "ok hello, world\n");
}

/// A scratch rata install running PRICES, stopped (by name) and removed
/// when dropped, even when a test fails.
struct Install {
    dir: tempfile::TempDir,
    port: u16,
    started: bool,
}

impl Install {
    fn root(&self) -> PathBuf {
        self.dir.path().join("rata")
    }

    fn command(&self, program: &Path) -> Command {
        let mut cmd = Command::new(program);
        cmd.env("RATA", self.root());
        cmd
    }

    /// Run `rata` with `args`; it must succeed.
    fn rata(&self, args: &[&str]) -> String {
        let out = self
            .command(Path::new(env!("CARGO_BIN_EXE_rata")))
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "rata {args:?}: {}", text(&out));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn rmp_test(&self, args: &[&str]) -> Output {
        self.command(Path::new(env!("CARGO_BIN_EXE_rmp")))
            .arg("test")
            .args(args)
            .output()
            .unwrap()
    }

    /// "Running under rata" from docs/develop/rust/rmp.md, with a free port.
    fn start() -> Install {
        Install::start_with("")
    }

    /// [`Install::start`], with `extra` added to `service.toml`.
    fn start_with(extra: &str) -> Install {
        let mut inst = Install {
            dir: tempfile::tempdir().unwrap(),
            port: free_port(),
            started: false,
        };
        let root = inst.root();
        inst.rata(&["init", root.to_str().unwrap()]);
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let file = format!("prices-server{}", std::env::consts::EXE_SUFFIX);
        std::fs::copy(example("prices-server"), bin.join(&file)).unwrap();
        let secret = root.join("core").join("private").join("prices.secret");
        inst.rata(&["secret", secret.to_str().unwrap()]);
        let cfg = root.join("core").join("cfg").join("service.toml");
        let mut toml = std::fs::read_to_string(&cfg).unwrap();
        toml.push_str(&format!(
            "\n[[service]]\nname   = \"PRICES\"\nstart  = \"${{RATA}}/bin/{file}\"\n\
             port   = {}\nsecret = \"prices.secret\"\n{extra}",
            inst.port
        ));
        std::fs::write(&cfg, toml).unwrap();
        inst.rata(&["install"]);
        inst.started = true;
        inst.rata(&["start", "PRICES"]);
        inst.wait_ready();
        inst
    }

    /// PRICES's log so far.
    fn log(&self) -> String {
        let mut logs = String::new();
        for e in std::fs::read_dir(self.root().join("work").join("log")).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if name.starts_with("PRICES_") {
                logs += &std::fs::read_to_string(&p).unwrap_or_default();
            }
        }
        logs
    }

    /// `rata stop PRICES`.
    fn stop(&mut self) {
        self.rata(&["stop", "PRICES"]);
        self.started = false;
    }

    fn wait_ready(&self) {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let out = self.rmp_test(&["PRICES", "ping"]);
            if out.status.success() {
                return;
            }
            if Instant::now() > deadline {
                panic!(
                    "PRICES never answered: {}\nlog:\n{}",
                    text(&out),
                    self.log()
                );
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// Run the client example with `args`; it must succeed.
    fn client(&self, args: &[&str]) -> String {
        let out = self
            .command(&example("prices-client"))
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "prices-client {args:?}: {}",
            text(&out)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        if self.started {
            // Only PRICES, by name: never a bare `rata stop` on a scratch
            // install.
            let _ = self
                .command(Path::new(env!("CARGO_BIN_EXE_rata")))
                .args(["stop", "PRICES"])
                .output();
        }
    }
}

#[test]
fn prices_under_rata() {
    let mut inst = Install::start();

    // By name; the warning isn't confirmed, so AAPL stays.
    let out = inst.client(&[]);
    for want in [
        "AAPL: 187.5\n",
        "XYZ: error: no price for XYZ (unknown_symbol)\n",
        "AAPL: warn: AAPL moves 33%, from 187.5 to 250 (big_move)\n",
        "AAPL 187.5, MSFT 410.25, NVDA 129\n",
        "\"count\":3",
        "\"average\":242.25",
        "status: ok 3 prices, changed ",
    ] {
        assert!(out.contains(want), "{want:?} not in:\n{out}");
    }
    assert!(!out.contains("set to"), "{out}");

    // Confirmed, then directly with the options written out.
    let out = inst.client(&["--yes"]);
    assert!(out.contains("AAPL: set to 250\n"), "{out}");
    let port = inst.port.to_string();
    let out = inst.client(&["--direct", &port, "--yes"]);
    assert!(out.contains("AAPL: 250\n"), "{out}"); // set by the run before
    assert!(out.contains("AAPL: set to 250\n"), "{out}"); // no move, no warning
    assert!(!out.contains("big_move"), "{out}");

    // rmp test and rata status -v.
    let out = inst.rmp_test(&["PRICES", "price", "\"NVDA\""]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("129"), "{}", text(&out));
    let out = inst.rata(&["status", "-v", "PRICES"]);
    let line = out
        .lines()
        .find(|l| l.starts_with("    status     "))
        .unwrap_or_else(|| panic!("no status line in:\n{out}"));
    let rest = line["    status     ".len()..]
        .trim_start_matches("OK")
        .trim_start();
    assert!(
        line.contains("OK") && rest.starts_with("3 prices, changed"),
        "{out}"
    );

    // A wrong secret is refused.
    let public = inst.root().join("work").join("public");
    let mut opts = ClientOptions::new("localhost", inst.port);
    opts.tls = Some(setup::client_tls(Trust::Default(&public)).unwrap());
    opts.secret = Some(format!("rmp1_{}", "A".repeat(43)));
    let err = match Client::connect(opts) {
        Ok(mut c) => c.request::<()>("ping", None).unwrap_err(),
        Err(e) => e,
    };
    assert_eq!(err.code, "auth_invalid", "{err}");

    // `rata stop` is caught (signal::wait_for_stop), so the server stops
    // politely, and the program ends after it.
    inst.stop();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !inst.log().contains("PRICES stopped") {
        assert!(
            Instant::now() < deadline,
            "no clean stop; log:\n{}",
            inst.log()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The first program, docs/develop/rust/getting-started.md: PRICES's status
/// by name, the install's services, and an unknown name.
#[test]
fn monitor_status() {
    let inst = Install::start_with(
        "\n[[service]]\nname = \"FEED\"\nhost = \"feed.example.com\"\nport = 7790\n",
    );
    let run = |args: &[&str]| {
        inst.command(&example("monitor-status"))
            .args(args)
            .output()
            .unwrap()
    };

    // By name, matched as rata commands match names.
    for name in ["PRICES", "prices"] {
        let out = run(&[name]);
        assert!(out.status.success(), "{}", text(&out));
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.starts_with(&format!("{name}: ok  3 prices, changed "))
                && stdout.ends_with(" ago\n"),
            "{stdout}"
        );
    }

    // The services, from the config. Whether RATA_MONITOR and RATA_CRON
    // run isn't checked: their bare command lines match the machine's own.
    let out = run(&["--services"]);
    assert!(out.status.success(), "{}", text(&out));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 4, "{stdout}");
    assert!(
        lines[0].starts_with("RATA_MONITOR: ") && lines[0].ends_with(", port 7767"),
        "{stdout}"
    );
    assert!(
        lines[1].starts_with("RATA_CRON: ") && lines[1].ends_with(", port 7768"),
        "{stdout}"
    );
    assert_eq!(
        lines[2],
        format!("PRICES: running, port {}", inst.port),
        "{stdout}"
    );
    assert_eq!(lines[3], "FEED: remote, feed.example.com:7790", "{stdout}");

    // A name the install doesn't have.
    let out = run(&["NOPE"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.starts_with("NOPE: unknown service \"NOPE\""),
        "{stderr}"
    );
}
