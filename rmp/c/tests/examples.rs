//! The examples in rmp/examples/c and rmp/examples/cpp, which
//! docs/develop/languages/c.md and docs/develop/languages/cpp.md show: each quick start, each set of
//! in-process tests, and the PRICES service run by rata in a scratch
//! install, with its client run against it.
//!
//! The last needs the rata and rmp binaries: `RATA_BIN` and `RMP_BIN`, or
//! else this builds them at the repository root (`cargo build --bin rata
//! --bin rmp`).
#![cfg(unix)]

mod common;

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

/// The rata and rmp binaries.
fn binary(name: &str) -> PathBuf {
    if let Some(p) = std::env::var_os(format!("{}_BIN", name.to_uppercase())) {
        return p.into();
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    static BUILT: std::sync::Once = std::sync::Once::new();
    BUILT.call_once(|| {
        let ok = Command::new(env!("CARGO"))
            .args(["build", "--bin", "rata", "--bin", "rmp", "--manifest-path"])
            .arg(repo.join("Cargo.toml"))
            .status()
            .unwrap()
            .success();
        assert!(ok, "cannot build rata and rmp");
    });
    let target =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| repo.join("target"), PathBuf::from);
    target.join("debug").join(name)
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

/// PRICES as a rata service, as "Running under rata" in the guides
/// describes, with the client run against it.
fn under_rata(lang: &Lang) {
    let server = lang.build(&["prices", "prices_server"], "prices_server");
    let client = lang.build(&["prices_client"], "prices_client");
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
