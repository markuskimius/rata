//! Build C and C++ programs against librata_rmp and run them: a C server
//! for the conformance topics, checked with the conformance suite; a C
//! client against it; and a C++ server and client using rata_rmp.hpp.
//! Needs a C and a C++ compiler (`CC`, `CXX`, or `cc` and `c++`).
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The folder with librata_rmp (`target/<profile>`), building it first:
/// `cargo test` builds only the Rust library for its tests.
fn lib_dir() -> PathBuf {
    static BUILT: std::sync::Once = std::sync::Once::new();
    BUILT.call_once(|| {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let ok = Command::new(env!("CARGO"))
            .args(["build", "--lib", "--manifest-path"])
            .arg(&manifest)
            .status()
            .unwrap()
            .success();
        assert!(ok, "cannot build librata_rmp");
    });
    let name = format!(
        "librata_rmp.{}",
        if cfg!(target_os = "macos") {
            "dylib"
        } else {
            "so"
        }
    );
    let exe = std::env::current_exe().unwrap();
    exe.ancestors()
        .find(|d| d.join(&name).is_file())
        .expect("librata_rmp not built")
        .to_path_buf()
}

fn build(source: &str, cpp: bool) -> PathBuf {
    let dir = env!("CARGO_MANIFEST_DIR");
    let lib = lib_dir();
    let out = lib.join(format!(
        "rmp-test-{}",
        Path::new(source).file_stem().unwrap().to_string_lossy()
    ));
    let compiler = if cpp {
        std::env::var("CXX").unwrap_or_else(|_| "c++".into())
    } else {
        std::env::var("CC").unwrap_or_else(|_| "cc".into())
    };
    let mut c = Command::new(&compiler);
    if cpp {
        c.arg("-std=c++17");
    } else {
        c.arg("-std=c99").arg("-D_POSIX_C_SOURCE=200809L");
    }
    c.args(["-Wall", "-Wextra", "-Werror"])
        .arg(Path::new(dir).join(source))
        .arg("-I")
        .arg(Path::new(dir).join("include"))
        .arg("-L")
        .arg(&lib)
        .arg("-lrata_rmp")
        .arg(format!("-Wl,-rpath,{}", lib.display()))
        .arg("-o")
        .arg(&out);
    let o = c
        .output()
        .unwrap_or_else(|e| panic!("cannot run {compiler}: {e}"));
    assert!(
        o.status.success(),
        "{compiler} {source}:\n{}",
        String::from_utf8_lossy(&o.stderr)
    );
    out
}

#[test]
fn c_server_passes_conformance_and_c_client_works() {
    let server = build("tests/c/conformance_server.c", false);
    let client = build("tests/c/client.c", false);
    let mut child = Command::new(&server)
        .args(["0", "0"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let ports: Vec<u16> = line
        .split_whitespace()
        .skip(1)
        .map(|p| p.parse().unwrap())
        .collect();
    assert_eq!(ports.len(), 2, "{line}");
    let addr = |p: u16| std::net::SocketAddr::from(([127, 0, 0, 1], p));

    let target = rata::rmp::conformance::Target {
        open: addr(ports[0]),
        secret: Some(addr(ports[1])),
    };
    let failed: Vec<String> = rata::rmp::conformance::run(target, None)
        .into_iter()
        .filter_map(|o| match o.result {
            Some(Ok(())) => None,
            Some(Err(e)) => Some(format!("{}: {e}", o.name)),
            None => Some(format!("{}: skipped", o.name)),
        })
        .collect();

    let out = Command::new(&client)
        .args([ports[0].to_string(), ports[1].to_string()])
        .output()
        .unwrap();
    drop(child.stdin.take());
    let _ = child.wait();
    assert!(
        failed.is_empty(),
        "the C server failed:\n{}",
        failed.join("\n")
    );
    assert!(
        out.status.success(),
        "the C client failed:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn cpp_wrapper_works() {
    let prog = build("tests/cpp/server_client.cpp", true);
    let out = Command::new(&prog).output().unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
