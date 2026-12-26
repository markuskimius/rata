//! The install prefix that package.sh makes, as each release archive holds
//! it, and the tools that build against it, for the tests that need them
//! (`#[path = "common/packaged.rs"] mod packaged;`).
#![allow(dead_code)] // each test uses some

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

/// dev/c.
pub fn here() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// A scratch folder for this test binary's work.
pub fn scratch() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    exe.parent()
        .unwrap()
        .parent()
        .unwrap()
        .join(format!("rata-package-test-{}", env!("CARGO_CRATE_NAME")))
}

/// The install prefix, made once by package.sh.
pub fn prefix() -> &'static Path {
    static PREFIX: OnceLock<PathBuf> = OnceLock::new();
    PREFIX.get_or_init(|| {
        let prefix = scratch().join("prefix");
        let out = Command::new("sh")
            .arg(here().join("package.sh"))
            .arg("--debug")
            .arg(&prefix)
            .output()
            .unwrap();
        assert!(out.status.success(), "package.sh failed:\n{}", text(&out));
        prefix
    })
}

pub fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// Run a tool, or None if it isn't installed.
pub fn tool(name: &str, args: &[&str], f: impl FnOnce(&mut Command)) -> Option<Output> {
    let mut c = Command::new(name);
    c.args(args);
    f(&mut c);
    match c.output() {
        Ok(o) => Some(o),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => panic!("cannot run {name}: {e}"),
    }
}

/// Skip a variant whose tool is missing; with RMP_REQUIRE_TOOLS set (as
/// CI should), fail instead.
pub fn skip(what: &str, tool: &str) {
    if std::env::var_os("RMP_REQUIRE_TOOLS").is_some() {
        panic!("{what}: {tool} is not installed, and RMP_REQUIRE_TOOLS is set");
    }
    eprintln!("SKIPPED {what}: {tool} is not installed");
}

/// pkg-config's answer for the prefix, split into words, or None if
/// pkg-config isn't installed.
pub fn pkg_config(args: &[&str]) -> Option<Vec<String>> {
    let dir = prefix().join("lib/pkgconfig");
    let out = tool("pkg-config", args, |c| {
        c.env("PKG_CONFIG_PATH", &dir);
    })?;
    assert!(out.status.success(), "pkg-config {args:?}: {}", text(&out));
    Some(
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_string)
            .collect(),
    )
}
