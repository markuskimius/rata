//! The install tree that each release archive holds, made by package.sh
//! as the release workflow makes it: its layout, the shared library's
//! name (SONAME or install name) and exports, and the quick starts built
//! against it with pkg-config (shared and static) and with CMake's
//! find_package (each target), then run.
//!
//! A variant whose tool (pkg-config, cmake, nm) isn't installed is
//! skipped, with a note on stderr, unless RMP_REQUIRE_TOOLS is set.
#![cfg(unix)]

#[path = "common/packaged.rs"]
mod packaged;

use packaged::{here, pkg_config, prefix, scratch, skip, text, tool};
use std::path::{Path, PathBuf};
use std::process::Command;

const ABI: u32 = rata::RATA_ABI_VERSION;
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn shared_name() -> String {
    if cfg!(target_os = "macos") {
        format!("librata.{ABI}.dylib")
    } else {
        format!("librata.so.{ABI}")
    }
}

fn shared_dev_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "librata.dylib"
    } else {
        "librata.so"
    }
}

/// The libraries a program (or library) needs, by the names it records.
fn needed(file: &Path) -> Vec<String> {
    if cfg!(target_os = "macos") {
        let out = tool("otool", &["-L"], |c| {
            c.arg(file);
        })
        .expect("otool");
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .skip(1)
            .filter_map(|l| l.split_whitespace().next().map(str::to_string))
            .collect()
    } else {
        dynamic_section(file)
            .lines()
            .filter(|l| l.contains("NEEDED"))
            .filter_map(|l| {
                l.split_whitespace()
                    .last()
                    .map(|s| s.trim_matches(['[', ']']).to_string())
            })
            .collect()
    }
}

/// The ELF dynamic section, from readelf or objdump.
fn dynamic_section(file: &Path) -> String {
    let out = tool("readelf", &["-d"], |c| {
        c.arg(file);
    })
    .or_else(|| {
        tool("objdump", &["-p"], |c| {
            c.arg(file);
        })
    })
    .expect("neither readelf nor objdump is installed");
    assert!(out.status.success(), "{}", text(&out));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Run a quick start (C or C++) and check its answer. The loader gets no
/// library path from the environment (cargo sets some for tests), so the
/// program must find the library by what it recorded at link time.
fn run_quickstart(prog: &Path) {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let out = Command::new(prog)
        .arg(port.to_string())
        .env_remove("LD_LIBRARY_PATH")
        .env_remove("DYLD_LIBRARY_PATH")
        .env_remove("DYLD_FALLBACK_LIBRARY_PATH")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}: {}", prog.display(), text(&out));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "ok \"hello, world\"\n",
        "{}",
        prog.display()
    );
}

/// Whether a program links librata dynamically, by its versioned name.
fn assert_links_shared(prog: &Path) {
    let want = if cfg!(target_os = "macos") {
        format!("@rpath/{}", shared_name())
    } else {
        shared_name()
    };
    let n = needed(prog);
    assert!(
        n.contains(&want),
        "{} needs {n:?}, not {want}",
        prog.display()
    );
}

fn assert_links_static(prog: &Path) {
    let n = needed(prog);
    assert!(
        !n.iter().any(|l| l.contains("librata")),
        "{} needs {n:?}",
        prog.display()
    );
}

fn quickstart(cpp: bool) -> PathBuf {
    let ext = if cpp { "cpp" } else { "c" };
    here().join(format!("../../rmp/examples/{ext}/quickstart.{ext}"))
}

fn compile(cpp: bool, flags: &[String], name: &str) -> PathBuf {
    let out = scratch().join(name);
    let compiler = if cpp {
        std::env::var("CXX").unwrap_or_else(|_| "c++".into())
    } else {
        std::env::var("CC").unwrap_or_else(|_| "cc".into())
    };
    let mut c = Command::new(&compiler);
    if cpp {
        c.arg("-std=c++17");
    }
    c.args(["-Wall", "-Wextra", "-Werror", "-pthread"])
        .arg(quickstart(cpp))
        .args(flags)
        .arg("-o")
        .arg(&out);
    let o = c.output().unwrap();
    assert!(o.status.success(), "{compiler} {flags:?}:\n{}", text(&o));
    out
}

#[test]
fn layout() {
    let p = prefix();
    for f in [
        "include/rata.h",
        "include/rata.hpp",
        "lib/librata.a",
        "lib/pkgconfig/rata.pc",
        "lib/pkgconfig/rata_static.pc",
        "lib/cmake/rata/rataConfig.cmake",
        "lib/cmake/rata/rataConfigVersion.cmake",
        "share/doc/rata-dev/README.md",
        "share/doc/rata-dev/LICENSE-MIT",
        "share/doc/rata-dev/LICENSE-APACHE",
    ] {
        assert!(p.join(f).is_file(), "no {f} in {}", p.display());
    }
    let lib = p.join("lib");
    assert!(lib.join(shared_name()).is_file());
    assert_eq!(
        std::fs::read_link(lib.join(shared_dev_name())).unwrap(),
        Path::new(&shared_name())
    );
    assert!(!p.join("link-flags.txt").exists());
}

/// The shared library names itself by the interface version, which is
/// what a program linked to it records and looks for: on macOS, an
/// @rpath install name.
#[test]
fn shared_library_name() {
    let lib = prefix().join("lib").join(shared_name());
    if cfg!(target_os = "macos") {
        let out = tool("otool", &["-D"], |c| {
            c.arg(&lib);
        })
        .expect("otool");
        let id = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            id.lines().last(),
            Some(format!("@rpath/{}", shared_name()).as_str()),
            "{id}"
        );
        let out = tool("otool", &["-L"], |c| {
            c.arg(&lib);
        })
        .expect("otool");
        let l = String::from_utf8_lossy(&out.stdout);
        let (minor, patch) = (
            env!("CARGO_PKG_VERSION_MINOR"),
            env!("CARGO_PKG_VERSION_PATCH"),
        );
        let want =
            format!("(compatibility version {ABI}.0.0, current version {ABI}.{minor}.{patch})");
        assert!(l.lines().nth(1).is_some_and(|s| s.contains(&want)), "{l}");
    } else {
        let d = dynamic_section(&lib);
        let soname = d
            .lines()
            .find(|l| l.contains("SONAME"))
            .unwrap_or_else(|| panic!("no SONAME:\n{d}"));
        assert!(soname.contains(&shared_name()), "{soname}");
    }
}

/// Only the interface's functions are exported (`rata_*` and RMP's
/// `rmp_*`), not Rust's or aws-lc's.
#[test]
fn exports_only_the_interface() {
    let lib = prefix().join("lib").join(shared_name());
    let args: &[&str] = if cfg!(target_os = "macos") {
        &["-gU"]
    } else {
        &["-D", "--defined-only"]
    };
    let Some(out) = tool("nm", args, |c| {
        c.arg(&lib);
    }) else {
        return skip("the exports check", "nm");
    };
    assert!(out.status.success(), "{}", text(&out));
    let symbols: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().last().map(str::to_string))
        .map(|s| {
            if cfg!(target_os = "macos") {
                s.strip_prefix('_').unwrap_or(&s).to_string()
            } else {
                s
            }
        })
        .collect();
    for f in [
        "rata_version",
        "rmp_client_connect",
        "rata_install_open",
        "rata_rex_eval",
    ] {
        assert!(symbols.iter().any(|s| s == f), "no {f} in {symbols:?}");
    }
    let other: Vec<&String> = symbols
        .iter()
        .filter(|s| {
            !s.starts_with("rmp_")
                && !s.starts_with("rata_")
                && !["_init", "_fini"].contains(&s.as_str())
        })
        .collect();
    assert!(
        other.is_empty(),
        "exported besides rata_* and rmp_*: {other:?}"
    );
}

#[test]
fn pkg_config_shared() {
    let Some(mut flags) = pkg_config(&["--cflags", "--libs", "rata"]) else {
        return skip("pkg-config (shared)", "pkg-config");
    };
    assert_eq!(pkg_config(&["--modversion", "rata"]).unwrap(), [VERSION]);
    flags.push(format!("-Wl,-rpath,{}", prefix().join("lib").display()));
    for cpp in [false, true] {
        let prog = compile(cpp, &flags, &format!("pc-shared-{cpp}"));
        assert_links_shared(&prog);
        run_quickstart(&prog);
    }
}

#[test]
fn pkg_config_static() {
    let Some(flags) = pkg_config(&["--cflags", "--libs", "rata_static"]) else {
        return skip("pkg-config (static)", "pkg-config");
    };
    for cpp in [false, true] {
        let prog = compile(cpp, &flags, &format!("pc-static-{cpp}"));
        assert_links_static(&prog);
        run_quickstart(&prog);
    }
    // rata with --static adds the same system libraries, for a prefix with
    // only the static library.
    let all = pkg_config(&["--static", "--libs", "rata"]).unwrap();
    let shared = pkg_config(&["--libs", "rata"]).unwrap();
    assert!(all.len() > shared.len(), "{all:?}");
    for f in &flags {
        if !f.ends_with("librata.a") && !f.starts_with("-I") {
            assert!(all.contains(f), "{f} not in {all:?}");
        }
    }
}

#[test]
fn cmake_find_package() {
    let dir = scratch().join("cmake");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let c = quickstart(false);
    let cpp = quickstart(true);
    std::fs::write(
        dir.join("CMakeLists.txt"),
        format!(
            r#"cmake_minimum_required(VERSION 3.16)
project(rata_package_test C CXX)
find_package(rata {VERSION} REQUIRED)
find_package(Threads REQUIRED)
add_executable(c_shared "{c}")
target_link_libraries(c_shared PRIVATE rata::rata)
add_executable(c_static "{c}")
target_link_libraries(c_static PRIVATE rata::static Threads::Threads)
add_executable(cpp_wrapper "{cpp}")
target_link_libraries(cpp_wrapper PRIVATE rata::cpp Threads::Threads)
"#,
            c = c.display(),
            cpp = cpp.display()
        ),
    )
    .unwrap();
    let build = dir.join("build");
    let Some(out) = tool("cmake", &[], |cmd| {
        cmd.arg("-S")
            .arg(&dir)
            .arg("-B")
            .arg(&build)
            .arg(format!("-DCMAKE_PREFIX_PATH={}", prefix().display()));
    }) else {
        return skip("CMake find_package", "cmake");
    };
    assert!(out.status.success(), "cmake configure: {}", text(&out));
    let out = tool("cmake", &["--build"], |cmd| {
        cmd.arg(&build);
    })
    .unwrap();
    assert!(out.status.success(), "cmake --build: {}", text(&out));
    for (prog, shared) in [
        ("c_shared", true),
        ("c_static", false),
        ("cpp_wrapper", true),
    ] {
        let prog = build.join(prog);
        if shared {
            assert_links_shared(&prog);
        } else {
            assert_links_static(&prog);
        }
        run_quickstart(&prog);
    }
}

/// Which versions find_package accepts: caret semantics (see the
/// template).
#[test]
fn cmake_version_file() {
    let template =
        std::fs::read_to_string(here().join("cmake/rataConfigVersion.cmake.in")).unwrap();
    let dir = scratch().join("cmake-version");
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("0.0.6", "0.0.6", true),
        ("0.0.6", "0.0.5", false),
        ("0.0.6", "0.0.7", false),
        ("0.0.6", "", true),
        ("0.2.3", "0.2.0", true),
        ("0.2.3", "0.2.3", true),
        ("0.2.3", "0.2.4", false),
        ("0.2.3", "0.1.0", false),
        ("0.2.3", "1.0.0", false),
        ("1.4.0", "1.2.0", true),
        ("1.4.0", "1.5.0", false),
        ("1.4.0", "2.0.0", false),
        ("1.4.0", "0.9.0", false),
    ];
    for (i, (have, want, ok)) in cases.iter().enumerate() {
        let file = dir.join(format!("v{i}.cmake"));
        std::fs::write(
            &file,
            template
                .replace("@VERSION@", have)
                .replace("@SIZEOF_VOID_P@", "8"),
        )
        .unwrap();
        let parts: Vec<&str> = want.split('.').collect();
        let mut script = String::new();
        if !want.is_empty() {
            script += &format!(
                "set(PACKAGE_FIND_VERSION {want})\nset(PACKAGE_FIND_VERSION_MAJOR {})\nset(PACKAGE_FIND_VERSION_MINOR {})\nset(PACKAGE_FIND_VERSION_PATCH {})\n",
                parts[0], parts[1], parts[2]
            );
        }
        script += &format!(
            "include(\"{}\")\nmessage(\"compatible=${{PACKAGE_VERSION_COMPATIBLE}}\")\n",
            file.display()
        );
        let run = dir.join(format!("run{i}.cmake"));
        std::fs::write(&run, script).unwrap();
        let Some(out) = tool("cmake", &["-P"], |c| {
            c.arg(&run);
        }) else {
            return skip("the CMake version file", "cmake");
        };
        let got = text(&out).contains(&format!(
            "compatible={}",
            if *ok { "TRUE" } else { "FALSE" }
        ));
        assert!(got, "{have} for {want:?}: {}", text(&out));
    }
}
