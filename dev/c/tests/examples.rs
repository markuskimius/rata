//! The examples in dev/examples/c and dev/examples/cpp, which the C and
//! C++ chapters of docs/develop show: each quick start, each set of
//! in-process tests, and the PRICES service run by rata in a scratch
//! install, with its client run against it, and monitor_status (the
//! getting-started chapters' first program) asking it for its status.
//! Then the programs of the chapters on the install and its services, the
//! monitor and jobs, the node in a cluster, and REX (services, jobs, node,
//! rex), and the test programs
//! tests/c/library.c and tests/cpp/library.cpp, in a scratch install with
//! services, a monitor, and jobs.
//! monitor_status is built as the chapters build it, against the prefix
//! package.sh makes: with its Makefile (pkg-config) and its CMakeLists.txt.
//!
//! The tests need rata's programs: `RATA_BIN`, `RMP_BIN`, and the like,
//! or else this builds them at the repository root (see
//! common/scratch.rs). A build of monitor_status whose tool (make,
//! pkg-config, cmake) isn't installed is skipped, unless RMP_REQUIRE_TOOLS
//! is set.
#![cfg(unix)]

mod common;
#[path = "common/packaged.rs"]
mod packaged;
#[path = "common/scratch.rs"]
mod scratch;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

/// A language's examples: folder, source extension, header.
struct Lang {
    cpp: bool,
    dir: &'static str,
    ext: &'static str,
}

const C: Lang = Lang {
    cpp: false,
    dir: "../examples/c",
    ext: "c",
};
const CPP: Lang = Lang {
    cpp: true,
    dir: "../examples/cpp",
    ext: "cpp",
};

impl Lang {
    fn build(&self, files: &[&str], name: &str) -> PathBuf {
        let sources: Vec<String> = files
            .iter()
            .map(|f| format!("{}/{f}.{}", self.dir, self.ext))
            .collect();
        let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
        common::compile(&sources, self.cpp, &format!("example-{}-{name}", self.ext))
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn quickstart(lang: &Lang) {
    let prog = lang.build(&["quickstart"], "quickstart");
    let out = Command::new(prog)
        .arg(free_port().to_string())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "ok \"hello, world\"\n"
    );
}

fn in_process_tests(lang: &Lang) {
    let prog = lang.build(&["prices", "test_prices"], "test_prices");
    let out = Command::new(prog).output().unwrap();
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        text(&out).contains(" tests, 0 failed checks"),
        "{}",
        text(&out)
    );
}

#[test]
fn c_quickstart() {
    quickstart(&C);
}

#[test]
fn cpp_quickstart() {
    quickstart(&CPP);
}

#[test]
fn c_in_process_tests() {
    in_process_tests(&C);
}

#[test]
fn cpp_in_process_tests() {
    in_process_tests(&CPP);
}

#[test]
fn c_under_rata() {
    under_rata(&C);
}

#[test]
fn cpp_under_rata() {
    under_rata(&CPP);
}

/// A program from the repository root (scratch::binary).
fn binary(name: &str) -> PathBuf {
    scratch::binary(name)
}

/// A scratch rata install running PRICES. Dropping it stops PRICES (by
/// name only: never a bare `rata stop` here) and removes the install.
struct Install {
    tmp: PathBuf,
    root: PathBuf,
    port: u16,
    started: bool,
}

impl Install {
    fn cmd(&self, prog: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> Output {
        Command::new(prog)
            .args(args)
            .env("RATA", &self.root)
            .output()
            .unwrap()
    }

    fn rata(&self, args: &[&str]) -> String {
        let out = self.cmd(binary("rata"), args);
        assert!(
            out.status.success(),
            "rata {}: {}",
            args.join(" "),
            text(&out)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn log(&self) -> String {
        let mut all = String::new();
        if let Ok(dir) = fs::read_dir(self.root.join("work/log")) {
            for e in dir.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("PRICES_") {
                    all += &fs::read_to_string(e.path()).unwrap_or_default();
                }
            }
        }
        all
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        if self.started {
            let _ = self.cmd(binary("rata"), &["stop", "PRICES"]);
        }
        make_writable(&self.tmp); // `rata install` makes work/cfg read-only
        let _ = fs::remove_dir_all(&self.tmp);
    }
}

fn make_writable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_dir() {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
        for e in fs::read_dir(path).into_iter().flatten().flatten() {
            make_writable(&e.path());
        }
    }
}

/// A command that finds librata only by what the program recorded
/// when it was linked (its rpath), not by a library path in the
/// environment (cargo sets some for tests).
fn no_library_path(prog: &Path) -> Command {
    let mut c = Command::new(prog);
    c.env_remove("LD_LIBRARY_PATH")
        .env_remove("DYLD_LIBRARY_PATH")
        .env_remove("DYLD_FALLBACK_LIBRARY_PATH");
    c
}

/// Compiler and linker flags from the environment, which would change
/// the builds: the tests set their own.
const BUILD_ENV: &[&str] = &[
    "CFLAGS",
    "CXXFLAGS",
    "CPPFLAGS",
    "LDFLAGS",
    "LDLIBS",
    "MAKEFLAGS",
];

/// monitor_status, built as the getting-started chapter builds it,
/// against the packaged prefix: with the folder's Makefile in a project
/// folder of its own (the shared library, then the static one), and with
/// its CMakeLists.txt. Only the builds whose tools are installed.
fn build_monitor_status(lang: &Lang) -> Vec<PathBuf> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join(lang.dir);
    let source = format!("monitor_status.{}", lang.ext);
    let base = packaged::scratch().join(format!("monitor_status-{}", lang.ext));
    let _ = fs::remove_dir_all(&base);
    let warnings = "-Wall -Wextra -Werror";
    let mut progs = Vec::new();

    if packaged::tool("pkg-config", &["--version"], |_| {}).is_none() {
        packaged::skip("monitor_status with make", "pkg-config");
    } else {
        let pc = packaged::prefix().join("lib/pkgconfig");
        for package in ["rata", "rata_static"] {
            let dir = base.join(format!("make-{package}"));
            fs::create_dir_all(&dir).unwrap();
            for f in [source.as_str(), "Makefile"] {
                fs::copy(src.join(f), dir.join(f)).unwrap();
            }
            let arg = format!("RATA_PKG={package}");
            let Some(out) = packaged::tool("make", &[&arg], |c| {
                for v in BUILD_ENV {
                    c.env_remove(v);
                }
                c.current_dir(&dir)
                    .env("PKG_CONFIG_PATH", &pc)
                    .env(if lang.cpp { "CXXFLAGS" } else { "CFLAGS" }, warnings);
            }) else {
                packaged::skip("monitor_status with make", "make");
                break;
            };
            assert!(out.status.success(), "make {arg}: {}", text(&out));
            progs.push(dir.join("monitor_status"));
        }
    }

    let build = base.join("cmake");
    let flags = format!(
        "-DCMAKE_{}_FLAGS={warnings}",
        if lang.cpp { "CXX" } else { "C" }
    );
    let configure = packaged::tool("cmake", &[&flags], |c| {
        for v in BUILD_ENV {
            c.env_remove(v);
        }
        c.arg("-S").arg(&src).arg("-B").arg(&build).arg(format!(
            "-DCMAKE_PREFIX_PATH={}",
            packaged::prefix().display()
        ));
    });
    match configure {
        None => packaged::skip("monitor_status with CMake", "cmake"),
        Some(out) => {
            assert!(out.status.success(), "cmake configure: {}", text(&out));
            let out = packaged::tool("cmake", &["--build"], |c| {
                c.arg(&build);
            })
            .unwrap();
            assert!(out.status.success(), "cmake --build: {}", text(&out));
            // For clangd and other editors.
            assert!(build.join("compile_commands.json").is_file());
            progs.push(build.join("monitor_status"));
        }
    }
    progs
}

/// monitor_status, each build, asking PRICES for its status.
fn check_monitor_status(rata: &Install, progs: &[PathBuf]) {
    let version = env!("CARGO_PKG_VERSION");
    for prog in progs {
        let run = |args: &[&str]| {
            no_library_path(prog)
                .args(args)
                .env("RATA", &rata.root)
                .output()
                .unwrap()
        };
        let out = run(&["--version"]);
        assert!(out.status.success(), "{}: {}", prog.display(), text(&out));
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            format!("built with {version}, running {version}\n")
        );

        let out = run(&["PRICES"]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{}: {}",
            prog.display(),
            text(&out)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.starts_with("PRICES: ok  3 prices, changed ") && stdout.ends_with("s ago\n"),
            "{}: {stdout}",
            prog.display()
        );

        let out = run(&["NO_SUCH_SERVICE"]);
        assert_eq!(
            out.status.code(),
            Some(1),
            "{}: {}",
            prog.display(),
            text(&out)
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.starts_with("NO_SUCH_SERVICE: unknown service")
                && stderr.contains("(invalid_argument)"),
            "{}: {stderr}",
            prog.display()
        );
    }
}

/// PRICES as a rata service, as "Running under rata" in the guides
/// describes, with the client and monitor_status run against it.
fn under_rata(lang: &Lang) {
    let server = lang.build(&["prices", "prices_server"], "prices_server");
    let client = lang.build(&["prices_client"], "prices_client");
    let monitor_status = build_monitor_status(lang);
    let tmp =
        std::env::temp_dir().join(format!("rmp-examples-{}-{}", lang.ext, std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let mut rata = Install {
        root: tmp.join("rata"),
        tmp,
        port: free_port(),
        started: false,
    };
    let root = rata.root.to_string_lossy().into_owned();
    rata.rata(&["init", &root]);
    fs::create_dir_all(rata.root.join("bin")).unwrap();
    fs::copy(&server, rata.root.join("bin/prices_server")).unwrap();
    rata.rata(&["secret", &format!("{root}/core/private/prices.secret")]);
    let cfg = rata.root.join("core/cfg/service.toml");
    let mut toml = fs::read_to_string(&cfg).unwrap();
    toml += &format!(
        "\n[[service]]\nname   = \"PRICES\"\nstart  = \"${{RATA}}/bin/prices_server\"\nport   = {}\nsecret = \"prices.secret\"\n",
        rata.port
    );
    fs::write(&cfg, toml).unwrap();
    rata.rata(&["install"]);
    rata.started = true;
    rata.rata(&["start", "PRICES"]);

    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let out = rata.cmd(binary("rmp"), &["test", "PRICES", "ping"]);
        if out.status.success() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "PRICES never answered: {}\nlog:\n{}",
            text(&out),
            rata.log()
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    check_monitor_status(&rata, &monitor_status);

    let run = |args: &[&str]| {
        let out = rata.cmd(&client, args);
        assert!(
            out.status.success(),
            "prices_client {args:?}: {}\nrata status -v PRICES:\n{}\nlog:\n{}",
            text(&out),
            text(&rata.cmd(binary("rata"), &["status", "-v", "PRICES"])),
            rata.log()
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let out = run(&[]);
    for want in [
        "PRICES isn't in a cluster\n",
        "AAPL: 187.5\n",
        "XYZ: error: no price for XYZ (unknown_symbol)\n",
        "AAPL: warn: AAPL moves 33%, from 187.5 to 250 (big_move)\n",
        "AAPL 187.5, MSFT 410.25, NVDA 129\n",
        "report: {\"count\":3,\"average\":242.25}\n",
        "status: ok 3 prices, changed ",
    ] {
        assert!(out.contains(want), "no {want:?} in:\n{out}");
    }
    assert!(!out.contains("set to"), "{out}"); // not confirmed

    let out = run(&["--yes"]);
    assert!(out.contains("AAPL: set to 250\n"), "{out}");
    let port = rata.port.to_string();
    let out = run(&["--direct", &port, "--yes"]);
    assert!(out.contains("AAPL: 250\n"), "{out}"); // set by the run before
    assert!(out.contains("AAPL: set to 250\n"), "{out}"); // no move, so no warning
    assert!(!out.contains("big_move"), "{out}");

    let out = rata.cmd(binary("rmp"), &["test", "PRICES", "price", "\"NVDA\""]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("129"), "{}", text(&out));
    // The program, set on options from rmp_server_options_for_service.
    let out = rata.cmd(binary("rmp"), &["test", "PRICES", "info"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("prices-example 1.0"), "{}", text(&out));
    let out = rata.rata(&["status", "-v", "PRICES"]);
    assert!(
        out.lines()
            .any(|l| l.starts_with("    status     OK") && l.contains("3 prices, changed")),
        "{out}"
    );

    // A wrong secret is refused.
    let wrong = rata.tmp.join("wrong.secret");
    rata.rata(&["secret", &wrong.to_string_lossy()]);
    let out = rata.cmd(
        binary("rmp"),
        &[
            "test",
            "PRICES",
            "ping",
            "--secret",
            &wrong.to_string_lossy(),
        ],
    );
    assert!(!out.status.success());
    assert!(text(&out).contains("auth_invalid"), "{}", text(&out));

    // `rata stop` sends SIGTERM, and the server stops cleanly.
    rata.rata(&["stop", "PRICES"]);
    rata.started = false;
    let log = rata.log();
    assert!(log.contains("PRICES serving on port"), "log:\n{log}");
    assert!(log.contains("PRICES stopped"), "log:\n{log}");
}

// ---------------------------------------------------------------- the library

#[test]
fn c_library_examples() {
    library_examples(&C);
}

#[test]
fn cpp_library_examples() {
    library_examples(&CPP);
}

/// A scratch install for the library's examples: WEB, IDLE (only started
/// by name), RATA_MONITOR (a copy of rata-monitor in `$RATA/bin`, sampling
/// every 5 seconds), a remote service FAR, and jobs OK, FAIL (exit 3), and
/// SLOW.
fn library_install(lang: &Lang) -> scratch::Scratch {
    let mut sc = scratch::Scratch::new(&format!("library-{}", lang.ext));
    let monitor = sc.monitor_copy();
    sc.write(
        "service.toml",
        &format!(
            "[[service]]\nname = \"RATA_MONITOR\"\ndescription = \"rata Monitor\"\nstart = {}\nexplicit_stop = true\n\n\
             [[service]]\nname = \"WEB\"\ndescription = \"Web server\"\nstart = {}\n\n\
             [[service]]\nname = \"IDLE\"\nstart = {}\nexplicit_start = true\n\n\
             [[service]]\nname = \"FAR\"\nhost = \"far.example.com\"\nport = 7767\n",
            scratch::toml_args(&[&monitor.to_string_lossy()]),
            sc.svc("WEB", &[]),
            sc.svc("IDLE", &[]),
        ),
    );
    sc.write("monitor.toml", "interval = 5\nsystem = false\n");
    sc.write(
        "cron.toml",
        &format!(
            "[[job]]\nname = \"OK\"\ncommand = {}\n\n\
             [[job]]\nname = \"FAIL\"\ncommand = {}\n\n\
             [[job]]\nname = \"SLOW\"\ncommand = {}\nstop_timeout = \"3s\"\n",
            sc.svc("OK", &["--exit-now", "0"]),
            sc.svc("FAIL", &["--exit-now", "3"]),
            sc.svc("SLOW", &["--exit-after", "60"]),
        ),
    );
    sc.started = vec!["WEB".into(), "IDLE".into(), "RATA_MONITOR".into()];
    sc
}

fn library_examples(lang: &Lang) {
    let services = lang.build(&["services"], "services");
    let jobs = lang.build(&["jobs"], "jobs");
    let rex = lang.build(&["rex"], "rex");
    let node = lang.build(&["node"], "node");
    let library = common::compile(
        &[&format!("tests/{}/library.{}", lang.ext, lang.ext)],
        lang.cpp,
        &format!("library-{}", lang.ext),
    );
    let sc = library_install(lang);
    let run = |prog: &Path, args: &[&str], code: i32| -> String {
        let out = sc.run(prog, args);
        assert_eq!(
            out.status.code(),
            Some(code),
            "{} {args:?}: {}\nlogs:\n{}",
            prog.display(),
            text(&out),
            sc.logs()
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    // Ignoring how wide the columns are.
    let squeeze = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");

    // The install and its services.
    let out = squeeze(&run(&services, &[], 0));
    let root = sc.root.to_string_lossy();
    for want in [
        format!("install {root} "),
        "RATA_MONITOR rata Monitor ".into(),
        "WEB Web server IDLE [started only by name]".into(),
        "FAR [remote, far.example.com:7767]".into(),
        "RATA_MONITOR stopped WEB stopped IDLE stopped".into(),
    ] {
        assert!(out.contains(&want), "no {want:?} in {out}");
    }
    let out = run(&services, &["start", "web"], 0);
    assert!(out.starts_with("start WEB: started, pid "), "{out}");
    run(&services, &["start", "RATA_MONITOR"], 0);
    let out = squeeze(&run(&services, &[], 0));
    assert!(out.contains("WEB running pid "), "{out}");
    let out = sc.run(&services, &["stop", "NOPE"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out).contains("(unknown_service)"), "{}", text(&out));
    let out = run(&services, &["restart", "WEB"], 0);
    assert!(
        out.starts_with("stop WEB: stopped, pid ") && out.contains("\nstart WEB: started, pid "),
        "{out}"
    );

    // The monitor and jobs: wait for the monitor's first sample.
    let deadline = Instant::now() + Duration::from_secs(40);
    let out = loop {
        let out = run(&jobs, &[], 0);
        if out.starts_with("system: ok") {
            break out;
        }
        assert!(
            Instant::now() < deadline,
            "the monitor reported no ok: {out}\n{}",
            sc.logs()
        );
        std::thread::sleep(Duration::from_millis(500));
    };
    assert!(out.contains(" ok\nsampled: "), "{out}");
    assert!(
        out.ends_with("s ago)\njobs: ok  3 jobs, none running\n"),
        "{out}"
    );
    assert_eq!(run(&jobs, &["run", "ok"], 0), "ok exited 0\n");
    assert_eq!(run(&jobs, &["run", "FAIL"], 3), "FAIL exited 3\n");
    let out = run(&jobs, &[], 0);
    assert!(
        out.contains("jobs: error  job FAIL failed (exit 3)"),
        "{out}"
    );
    assert_eq!(run(&jobs, &["stop", "SLOW"], 0), "SLOW: not running\n");
    let out = sc.run(&jobs, &["run", "NOPE"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out).contains("unknown_job"), "{}", text(&out));

    // REX.
    assert_eq!(
        run(&rex, &[], 0),
        "{\"name\":\"web-eu\",\"port\":8081}\n[[service]]\nname = \"WEB_EU\"\nport = 8081\n\
         bad:1:1: cannot add int and string; hint: convert with str() (rex.type.operand)\n"
    );
    assert_eq!(run(&rex, &["[base, upper(region)]"], 0), "[8080,\"EU\"]\n");
    assert_eq!(
        run(&rex, &["1 +"], 1),
        "expr:1:4: expected an expression, found the end (rex.syntax.token)\n"
    );

    // The node: standalone, as tests/cluster.rs runs Rust's node example
    // without a cluster.
    let out = run(&node, &[], 0);
    assert!(
        out.ends_with(" is PRIMARY (epoch 0, settled)\n") && out.lines().count() == 1,
        "{out}"
    );
    assert_eq!(run(&node, &["where", "PRICES"], 0), "not in a cluster\n");
    for args in [
        &["failover"][..],
        &["failover", "--force"],
        &["fail", "PRICES", "disk gone"],
    ] {
        let out = sc.run(&node, args);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {}", text(&out));
        assert!(
            String::from_utf8_lossy(&out.stderr).ends_with(" (not_in_cluster)\n"),
            "{args:?}: {}",
            text(&out)
        );
    }
    // As `rata start` leaves it: PRIMARY, seq 2.
    let state = sc.root.join("work/cluster");
    fs::create_dir_all(&state).unwrap();
    fs::write(
        state.join("state.json"),
        "{\"state\": \"PRIMARY\", \"previous\": \"STARTING_PRIMARY\", \"seq\": 2, \
         \"reason\": \"started (rata start by me)\", \"since\": \"\"}\n",
    )
    .unwrap();
    let out = run(&node, &["watch", "PRICES", "1"], 0);
    assert!(
        out.ends_with(" is PRIMARY (role primary): started (rata start by me)\n")
            && out.lines().count() == 1,
        "{out}"
    );
    let out = sc.run(&node, &["what"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(text(&out).starts_with("usage: node "), "{}", text(&out));

    // Everything else, checked by the test program.
    run(&library, &[], 0);
}
