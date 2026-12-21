//! include/rata_rmp.h must match what cbindgen generates from src/lib.rs.
//! To update it: RATA_RMP_WRITE_HEADER=1 cargo test --test header

use std::path::Path;

#[test]
fn header_is_current() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let config = cbindgen::Config::from_file(Path::new(dir).join("cbindgen.toml")).unwrap();
    let mut out = Vec::new();
    cbindgen::Builder::new()
        .with_crate(dir)
        .with_config(config)
        .generate()
        .unwrap()
        .write(&mut out);
    let path = Path::new(dir).join("include/rata_rmp.h");
    if std::env::var_os("RATA_RMP_WRITE_HEADER").is_some() {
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
            "include/rata_rmp.h is out of date ({first}); update it with: RATA_RMP_WRITE_HEADER=1 cargo test --test header"
        );
    }
}
