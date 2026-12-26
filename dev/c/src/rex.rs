//! REX, the rata expression language: evaluating an expression to JSON,
//! and rendering a TOML template, as `rata install` does. It wraps
//! `rata_rs::rex`.

use rata_rs::rex::{Env, Value};
use std::ffi::{c_char, c_int};
use std::path::PathBuf;

use crate::{Fail, bad_arg, fail, guard, owned, rata_error, text};

/// A REX environment: the built-in functions, and names the program sets
/// or defines. File access (`glob()`, a template's `include`) is off until
/// rata_rex_set_file_root turns it on. An environment may be used by one
/// thread at a time.
pub struct rata_rex {
    env: Env,
}

/// A REX limit, for rata_rex_set_limit. Reaching one is an ordinary
/// `rex.limit.*` error.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum rata_rex_limit {
    /// How deep function calls may nest (default 256).
    Depth = 0,
    /// How deep expressions may nest in the source, and JSON in
    /// rata_rex_set (default 256).
    Nesting = 1,
    /// How many evaluation steps one run may take (default 10,000,000).
    Steps = 2,
    /// The longest string, in bytes (default 16 MiB).
    StringBytes = 3,
    /// The most entries in an array or object (default 1,000,000).
    Entries = 4,
    /// The largest compiled regex, in bytes (default 1 MiB).
    RegexBytes = 5,
    /// How deep template `include`s may nest (default 16).
    IncludeDepth = 6,
}

impl From<rata_rs::rex::Error> for Fail {
    fn from(e: rata_rs::rex::Error) -> Fail {
        let mut f = fail(&e.code, e.message.clone());
        if let Some(hint) = &e.hint {
            f.message = format!("{}; hint: {hint}", e.message);
        }
        if let Some(loc) = &e.location {
            f.source = loc.source.clone();
            f.line = u32::try_from(loc.line).unwrap_or(u32::MAX);
            f.column = u32::try_from(loc.column).unwrap_or(u32::MAX);
        }
        f
    }
}

/// A new environment, with the built-in functions (and the system
/// functions `env`, `os`, `arch`, `hostname`, and `cpus`) and the default
/// limits. Release it with rata_rex_free.
#[unsafe(no_mangle)]
pub extern "C" fn rata_rex_new() -> *mut rata_rex {
    match std::panic::catch_unwind(Env::new) {
        Ok(env) => Box::into_raw(Box::new(rata_rex { env })),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Release an environment.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_rex_free(r: *mut rata_rex) {
    if !r.is_null() {
        drop(unsafe { Box::from_raw(r) });
    }
}

/// Turn file access on, with relative paths starting from `root` (an
/// absolute folder, such as a rata install's root, as `rata install`
/// uses), or off if `root` is NULL. Returns 0, or -1 if `root` isn't
/// absolute UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_rex_set_file_root(
    r: *mut rata_rex,
    root: *const c_char,
    err: *mut rata_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let r = r.as_mut().ok_or_else(|| bad_arg("environment"))?;
            if root.is_null() {
                r.env.set_file_root(None);
                return Ok(0);
            }
            let root = PathBuf::from(text(root).ok_or_else(|| bad_arg("root"))?);
            if !root.is_absolute() {
                return Err(fail(
                    "invalid_argument",
                    format!("the file root must be absolute: {}", root.display()),
                ));
            }
            r.env.set_file_root(Some(root));
            Ok(0)
        })
    }
}

/// Keep the system functions (`on` nonzero, the default) or remove them,
/// for expressions that must give the same value on every machine.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_rex_set_system_functions(r: *mut rata_rex, on: c_int) {
    if let Some(r) = unsafe { r.as_mut() } {
        r.env.set_system_functions(on != 0);
    }
}

/// Set limit `which` (a rata_rex_limit) to `value`. Returns 0, or -1 if
/// `which` isn't a limit or `value` is too large for it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_rex_set_limit(r: *mut rata_rex, which: c_int, value: u64) -> c_int {
    let Some(r) = (unsafe { r.as_mut() }) else {
        return -1;
    };
    let l = r.env.limits_mut();
    let u32v = u32::try_from(value).ok();
    let usizev = usize::try_from(value).ok();
    let ok = match which {
        0 => u32v.map(|v| l.depth = v),
        1 => u32v.map(|v| l.nesting = v),
        2 => {
            l.steps = value;
            Some(())
        }
        3 => usizev.map(|v| l.string_bytes = v),
        4 => usizev.map(|v| l.entries = v),
        5 => usizev.map(|v| l.regex_bytes = v),
        6 => u32v.map(|v| l.include_depth = v),
        _ => None,
    };
    if ok.is_some() { 0 } else { -1 }
}

/// Give `name` the value `value_json` (JSON text), as a program using REX
/// sets a name: expressions can read it. A dotted name isn't allowed.
/// Returns 0, or -1 on failure (`rex.value.json` if it isn't JSON).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_rex_set(
    r: *mut rata_rex,
    name: *const c_char,
    value_json: *const c_char,
    err: *mut rata_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let r = r.as_mut().ok_or_else(|| bad_arg("environment"))?;
            let name = text(name).ok_or_else(|| bad_arg("name"))?;
            let json = text(value_json).ok_or_else(|| bad_arg("value"))?;
            let v = Value::from_json(json, r.env.limits().nesting)?;
            r.env.set(name, v);
            Ok(0)
        })
    }
}

fn source_name(p: *const c_char, default: &str) -> Result<String, Fail> {
    if p.is_null() {
        Ok(default.to_string())
    } else {
        // SAFETY: the caller passes a NUL-terminated string.
        unsafe { text(p) }
            .map(str::to_string)
            .ok_or_else(|| bad_arg("the source name"))
    }
}

/// Evaluate the program `text` and keep the names it defines at its top
/// level (its `const`s), for later programs. `source_name` is what errors
/// show as the file ("defs" if NULL). Returns 0, or -1 on failure (a REX
/// error, with where it is).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_rex_define(
    r: *mut rata_rex,
    text: *const c_char,
    source_name: *const c_char,
    err: *mut rata_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let r = r.as_mut().ok_or_else(|| bad_arg("environment"))?;
            let t = crate::text(text).ok_or_else(|| bad_arg("text"))?;
            let name = self::source_name(source_name, "defs")?;
            r.env.define(t, &name)?;
            Ok(0)
        })
    }
}

/// Evaluate the program `text` (keeping nothing) and return its value as
/// compact JSON text. `source_name` is what errors show as the file
/// ("expr" if NULL). NULL on failure: a REX error, with its code (such as
/// `rex.type.operand`), message, and where it is; a function value, which
/// JSON can't hold, is `rex.value.json`. Release the result with
/// rata_string_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_rex_eval(
    r: *const rata_rex,
    text: *const c_char,
    source_name: *const c_char,
    err: *mut rata_error,
) -> *mut c_char {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let r = r.as_ref().ok_or_else(|| bad_arg("environment"))?;
            let t = crate::text(text).ok_or_else(|| bad_arg("text"))?;
            let name = self::source_name(source_name, "expr")?;
            let v = r.env.eval(t, &name)?;
            Ok(owned(&v.to_json()?))
        })
    }
}

/// Render the TOML template `text`, with its `{{ }}` substitutions and
/// `{% %}` blocks, and return the TOML. `source_name` is what errors show
/// as the file ("template" if NULL); a template's `include` paths start
/// from the file root. NULL on failure (a REX error); release the result
/// with rata_string_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rata_rex_render(
    r: *const rata_rex,
    text: *const c_char,
    source_name: *const c_char,
    err: *mut rata_error,
) -> *mut c_char {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let r = r.as_ref().ok_or_else(|| bad_arg("environment"))?;
            let t = crate::text(text).ok_or_else(|| bad_arg("text"))?;
            let name = self::source_name(source_name, "template")?;
            let src = rata_rs::rex::Source::new(name, t);
            let out = rata_rs::rex::template::render_toml(&r.env, &src)?;
            Ok(owned(&out))
        })
    }
}
