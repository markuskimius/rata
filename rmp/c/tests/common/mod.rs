//! Building C and C++ programs against librata_rmp, for the tests.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The folder with librata_rmp (`target/<profile>`), building it first:
/// `cargo test` builds only the Rust library for its tests.
pub fn lib_dir() -> PathBuf {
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
    let dir = exe
        .ancestors()
        .find(|d| d.join(&name).is_file())
        .expect("librata_rmp not built")
        .to_path_buf();
    // A program linked to the library looks for it by its SONAME or
    // install name (build.rs), which cargo's output doesn't have.
    let abi = rata_rmp::RMP_ABI_VERSION;
    let versioned = if cfg!(target_os = "macos") {
        format!("librata_rmp.{abi}.dylib")
    } else {
        format!("librata_rmp.so.{abi}")
    };
    match std::os::unix::fs::symlink(&name, dir.join(versioned)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => panic!("cannot link the versioned library name: {e}"),
    }
    dir
}

/// Compile `sources` (relative to rmp/c) into one program named `name`,
/// with every warning an error, linked to the shared librata_rmp.
pub fn compile(sources: &[&str], cpp: bool, name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let lib = lib_dir();
    let out = lib.join(name);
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
    c.args(["-Wall", "-Wextra", "-Werror", "-pthread"]);
    for s in sources {
        c.arg(dir.join(s));
    }
    c.arg("-I")
        .arg(dir.join("include"))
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
        "{compiler} {}:\n{}",
        sources.join(" "),
        String::from_utf8_lossy(&o.stderr)
    );
    out
}
