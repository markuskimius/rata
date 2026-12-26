//! Build C and C++ programs against librata_rmp and run them: a C server
//! for the conformance topics, checked with the conformance suite; a C
//! client against it; and a C++ server and client using rata_rmp.hpp.
//! Needs a C and a C++ compiler (`CC`, `CXX`, or `cc` and `c++`).
#![cfg(unix)]

mod common;

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn build(source: &str, cpp: bool) -> PathBuf {
    let stem = Path::new(source).file_stem().unwrap().to_string_lossy();
    common::compile(&[source], cpp, &format!("rmp-test-{stem}"))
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
