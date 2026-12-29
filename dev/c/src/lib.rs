//! librata: the C interface to rata.
//!
//! It wraps the `rata` crate, so C and C++ programs get the same code as
//! rata's own commands: a rata install and its services (`rata_install`,
//! `rata_status`, `rata_start`, ...), the monitor's and the scheduler's
//! documents and jobs (`rata_mon_*`, `rata_job_*`), the node in a cluster
//! (`rata_node_*`), REX (`rata_rex_*`), the
//! rata datetime format (`rata_datetime_*`), and RMP, the rata messaging
//! protocol (`rmp_*`). `include/rata.h` is generated from this crate by
//! cbindgen (a test checks that it is current); `include/rata.hpp` is a
//! C++ wrapper over it.
//!
//! Conventions:
//!
//! - Objects are opaque pointers, created by a `*_new`, `*_open`,
//!   `*_connect`, or a function that returns a result, and released by
//!   the matching `*_free` or `*_close`. Passing NULL to a free function
//!   does nothing.
//! - Functions that can fail take a `rata_error *` (RMP's functions call
//!   it `rmp_error *`; it is the same type), which may be NULL, and return
//!   -1 or NULL on failure, after filling it in.
//! - Strings are UTF-8 and NUL-terminated. Strings returned by an object
//!   stay valid until it is freed. A `char *` a function returns as the
//!   caller's (documents, REX results) is released with
//!   `rata_string_free`.
//! - Documents and RMP content are JSON text, so programs use whatever
//!   JSON library they like.
//! - Handlers may be called from several threads at once: they, and their
//!   `user_data`, must be thread-safe.
//! - No Rust panic crosses into C: a panic becomes an error with code
//!   `internal`.

#![allow(non_camel_case_types)]
#![allow(clippy::missing_safety_doc)]

use std::ffi::{CStr, CString, c_char, c_int};
use std::panic::{AssertUnwindSafe, catch_unwind};

mod abi;
pub use abi::RATA_ABI_VERSION;

pub mod datetime;
pub mod install;
pub mod jobs;
pub mod node;
pub mod rex;
pub mod rmp;

pub use datetime::*;
pub use install::*;
pub use jobs::*;
pub use node::*;
pub use rex::*;
pub use rmp::*;

/// The version of the interface this library provides.
#[unsafe(no_mangle)]
pub extern "C" fn rata_abi_version() -> u32 {
    RATA_ABI_VERSION
}

/// The library's version, such as "X.Y.Z": the release it comes from. The
/// header's RATA_VERSION_STRING is the version it comes from.
#[unsafe(no_mangle)]
pub extern "C" fn rata_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}

/// An error: a code a program can test, a message for people, and, when
/// the error is in a file or a text (a REX error, an invalid config),
/// where: the source's name, a line, and a column. The strings are
/// NUL-terminated and cut to fit.
///
/// Codes: RMP's (docs/reference/rmp-errors.md, such as `connect_failed`),
/// REX's (`rex.<category>.<kind>`, docs/reference/rex-errors.md), rata's
/// own (such as `unknown_service`, `config_invalid`, `lock_busy`), and
/// `invalid_argument` and `internal`.
#[repr(C)]
pub struct rata_error {
    /// The code.
    pub code: [c_char; 64],
    /// The message.
    pub message: [c_char; 512],
    /// The name of the source the error is in (a file path, or the name
    /// given with the text), or "" if none.
    pub source: [c_char; 256],
    /// The line (1-based), or 0 if none.
    pub line: u32,
    /// The column (1-based, in characters), or 0 if none.
    pub column: u32,
}

/// RMP's name for `rata_error`.
pub type rmp_error = rata_error;

/// A level: how rata (or a service) judges health.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum rata_level {
    /// All is well.
    Ok = 0,
    /// Something needs attention.
    Warn = 1,
    /// Something is wrong.
    Error = 2,
}

/// The name of a level: "ok", "warn", or "error"; NULL if `level` isn't
/// one.
#[unsafe(no_mangle)]
pub extern "C" fn rata_level_name(level: c_int) -> *const c_char {
    match level {
        0 => c"ok".as_ptr(),
        1 => c"warn".as_ptr(),
        2 => c"error".as_ptr(),
        _ => std::ptr::null(),
    }
}

/// Release a string the library returned as the caller's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}

// ---------------------------------------------------------------- helpers

pub(crate) fn copy_into(dst: &mut [c_char], s: &str) {
    let max = dst.len() - 1;
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    for (d, b) in dst.iter_mut().zip(s.as_bytes()[..end].iter()) {
        *d = *b as c_char;
    }
    dst[end] = 0;
}

/// Why a call failed.
#[derive(Debug)]
pub(crate) struct Fail {
    pub(crate) code: String,
    pub(crate) message: String,
    pub(crate) source: String,
    pub(crate) line: u32,
    pub(crate) column: u32,
}

pub(crate) fn fail(code: &str, message: impl Into<String>) -> Fail {
    Fail {
        code: code.to_string(),
        message: message.into(),
        source: String::new(),
        line: 0,
        column: 0,
    }
}

pub(crate) fn bad_arg(what: &str) -> Fail {
    fail("invalid_argument", format!("{what} is NULL or not UTF-8"))
}

impl From<rata_rs::Error> for Fail {
    fn from(e: rata_rs::Error) -> Fail {
        let mut f = fail(e.code(), e.to_string());
        if let Some((line, column)) = e.line_column() {
            f.line = u32::try_from(line).unwrap_or(u32::MAX);
            f.column = u32::try_from(column).unwrap_or(u32::MAX);
        }
        if let rata_rs::Error::ConfigInvalid { path, .. } = &e {
            f.source = path.display().to_string();
        }
        f
    }
}

unsafe fn set_err(err: *mut rata_error, f: &Fail) {
    if let Some(e) = unsafe { err.as_mut() } {
        copy_into(&mut e.code, &f.code);
        copy_into(&mut e.message, &f.message);
        copy_into(&mut e.source, &f.source);
        e.line = f.line;
        e.column = f.column;
    }
}

/// Run `f`, turning errors and panics into `err` and `default`.
pub(crate) unsafe fn guard<T>(
    err: *mut rata_error,
    default: T,
    f: impl FnOnce() -> Result<T, Fail>,
) -> T {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(v)) => v,
        Ok(Err(fl)) => {
            unsafe { set_err(err, &fl) };
            default
        }
        Err(_) => {
            unsafe {
                set_err(
                    err,
                    &fail("internal", "an internal error occurred in librata"),
                )
            };
            default
        }
    }
}

pub(crate) unsafe fn text<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(p) }.to_str().ok()
    }
}

pub(crate) fn cstring(s: &str) -> CString {
    CString::new(s.replace('\0', "")).expect("NUL removed")
}

/// A string for the caller, released with rata_string_free.
pub(crate) fn owned(s: &str) -> *mut c_char {
    cstring(s).into_raw()
}

pub(crate) fn opt_ptr(s: &Option<CString>) -> *const c_char {
    s.as_ref().map_or(std::ptr::null(), |c| c.as_ptr())
}

/// `n` strings at `p`; `list` and `item` name them in errors ("ignore
/// list", "an ignore code").
pub(crate) unsafe fn string_list(
    p: *const *const c_char,
    n: usize,
    list: &str,
    item: &str,
) -> Result<Vec<String>, Fail> {
    if n == 0 {
        return Ok(Vec::new());
    }
    if p.is_null() {
        return Err(bad_arg(&format!("the {list}")));
    }
    (0..n)
        .map(|i| {
            unsafe { text(*p.add(i)) }
                .map(str::to_string)
                .ok_or_else(|| bad_arg(item))
        })
        .collect()
}
