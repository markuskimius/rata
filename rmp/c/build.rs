//! Names the shared library by the interface version (src/abi.rs), so a
//! program linked to it records that name and finds it wherever it is
//! installed:
//!
//! - Linux: SONAME `librata_rmp.so.N`.
//! - macOS: install name `@rpath/librata_rmp.N.dylib`, compatibility
//!   version `N.0.0`, current version `N.MINOR.PATCH` (of this crate).
//!
//! The arguments apply only when linking the cdylib. package.sh installs
//! the library under these names.

#[path = "src/abi.rs"]
mod abi;

fn main() {
    println!("cargo:rerun-if-changed=src/abi.rs");
    let n = abi::RMP_ABI_VERSION;
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    match os.as_str() {
        "linux" | "android" | "freebsd" | "netbsd" | "openbsd" | "dragonfly" | "illumos"
        | "solaris" => {
            println!("cargo:rustc-cdylib-link-arg=-Wl,-soname,librata_rmp.so.{n}");
        }
        "macos" | "ios" => {
            let minor = std::env::var("CARGO_PKG_VERSION_MINOR").unwrap();
            let patch = std::env::var("CARGO_PKG_VERSION_PATCH").unwrap();
            println!("cargo:rustc-cdylib-link-arg=-Wl,-install_name,@rpath/librata_rmp.{n}.dylib");
            println!("cargo:rustc-cdylib-link-arg=-Wl,-compatibility_version,{n}.0.0");
            println!("cargo:rustc-cdylib-link-arg=-Wl,-current_version,{n}.{minor}.{patch}");
        }
        _ => {}
    }
}
