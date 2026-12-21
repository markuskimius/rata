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
    let current =
        String::from_utf8_lossy(&std::fs::read(&path).unwrap_or_default()).replace("\r\n", "\n");
    assert!(
        current == String::from_utf8_lossy(&out),
        "include/rata_rmp.h is out of date; update it with: RATA_RMP_WRITE_HEADER=1 cargo test --test header"
    );
}
