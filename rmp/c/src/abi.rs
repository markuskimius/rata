//! The interface's version, in a file of its own because build.rs uses it
//! too: it names the shared library (`librata_rmp.so.N` on Linux,
//! `librata_rmp.N.dylib` on macOS), so the two can't drift apart.

/// The version of this interface. A program can compare it with
/// `rmp_abi_version()` to check that the library it loaded matches the
/// header it was built with. It goes up when a change breaks programs
/// built against an older header, and names the shared library.
pub const RMP_ABI_VERSION: u32 = 1;
