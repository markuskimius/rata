//! include/rata.h must match what cbindgen generates from src/lib.rs,
//! with the version macros of Cargo.toml's version (scripts/set-version.sh
//! updates them). To update it: RATA_WRITE_HEADER=1 cargo test --test header

use std::path::Path;

#[test]
fn header_is_current() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let mut config = cbindgen::Config::from_file(Path::new(dir).join("cbindgen.toml")).unwrap();
    config.after_includes = Some(version_macros());
    let mut out = Vec::new();
    cbindgen::Builder::new()
        .with_crate(dir)
        .with_config(config)
        .generate()
        .unwrap()
        .write(&mut out);
    let path = Path::new(dir).join("include/rata.h");
    if std::env::var_os("RATA_WRITE_HEADER").is_some() {
        std::fs::write(&path, &out).unwrap();
    }
    // Git may check the file out with CRLF line endings (Windows).
    let lf = |b: &[u8]| String::from_utf8_lossy(b).replace("\r\n", "\n");
    let current = lf(&std::fs::read(&path).unwrap_or_default());
    let generated = lf(&out);
    if current != generated {
        let first = current
            .lines()
            .zip(generated.lines())
            .enumerate()
            .find(|(_, (a, b))| a != b)
            .map(|(i, (a, b))| format!("line {}:\n  file:      {a}\n  generated: {b}", i + 1))
            .unwrap_or_else(|| {
                format!(
                    "{} lines in the file, {} generated",
                    current.lines().count(),
                    generated.lines().count()
                )
            });
        panic!(
            "include/rata.h is out of date ({first}); update it with: RATA_WRITE_HEADER=1 cargo test --test header"
        );
    }
}

/// The header's version macros, from Cargo.toml.
fn version_macros() -> String {
    format!(
        "\n/* The version of librata this header comes from; rata_version() is\n * the library's. */\n\
         #define RATA_VERSION_MAJOR {}\n\
         #define RATA_VERSION_MINOR {}\n\
         #define RATA_VERSION_PATCH {}\n\
         #define RATA_VERSION_STRING \"{}\"",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
        env!("CARGO_PKG_VERSION"),
    )
}

#[test]
fn version_matches_cargo() {
    let v = unsafe { std::ffi::CStr::from_ptr(rata::rata_version()) };
    assert_eq!(v.to_str().unwrap(), env!("CARGO_PKG_VERSION"));
    let header =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("include/rata.h"))
            .unwrap();
    for (name, value) in [
        ("MAJOR", env!("CARGO_PKG_VERSION_MAJOR").to_string()),
        ("MINOR", env!("CARGO_PKG_VERSION_MINOR").to_string()),
        ("PATCH", env!("CARGO_PKG_VERSION_PATCH").to_string()),
        ("STRING", format!("\"{}\"", env!("CARGO_PKG_VERSION"))),
    ] {
        let line = format!("#define RATA_VERSION_{name} {value}");
        assert!(
            header.contains(&line),
            "include/rata.h has no {line:?}; run scripts/set-version.sh or RATA_WRITE_HEADER=1 cargo test --test header"
        );
    }
}

#[test]
fn names() {
    let name = |p: *const std::ffi::c_char| {
        (!p.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(p) }.to_str().unwrap())
    };
    assert_eq!(name(rata::rmp_status_name(0)), Some("ok"));
    assert_eq!(name(rata::rmp_status_name(1)), Some("warn"));
    assert_eq!(name(rata::rmp_status_name(2)), Some("error"));
    assert_eq!(name(rata::rmp_status_name(3)), None);
    assert_eq!(name(rata::rmp_level_name(0)), None);
    assert_eq!(name(rata::rmp_level_name(1)), Some("warn"));
    assert_eq!(name(rata::rmp_level_name(2)), Some("error"));
    assert_eq!(name(rata::rata_level_name(0)), Some("ok"));
    assert_eq!(name(rata::rata_level_name(2)), Some("error"));
    assert_eq!(name(rata::rata_level_name(-1)), None);
    assert_eq!(rata::rata_abi_version(), rata::RATA_ABI_VERSION);
}
