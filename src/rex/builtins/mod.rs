//! Built-in functions.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::error::{Error, Result, code};
use super::eval::Interp;
use super::value::{Object, Value};

mod collections;
pub(crate) mod files;
mod math;
mod paths;
mod regexes;
mod strings;
mod system;
mod types;

/// The implementation of a built-in.
pub type BuiltinFn = fn(&mut Interp, &[Value]) -> Result<Value>;

/// A built-in function.
pub struct Builtin {
    /// Its name.
    pub name: &'static str,
    /// The fewest arguments it takes.
    pub min: usize,
    /// The most arguments it takes (`usize::MAX` for any number).
    pub max: usize,
    /// Whether it is a system function (depends on the machine).
    pub system: bool,
    /// The implementation.
    pub f: BuiltinFn,
}

const fn b(name: &'static str, min: usize, max: usize, f: BuiltinFn) -> Builtin {
    Builtin {
        name,
        min,
        max,
        system: false,
        f,
    }
}

const fn sys(name: &'static str, min: usize, max: usize, f: BuiltinFn) -> Builtin {
    Builtin {
        name,
        min,
        max,
        system: true,
        f,
    }
}

const ANY: usize = usize::MAX;

/// Every built-in.
pub static BUILTINS: &[Builtin] = &[
    // Types and conversion.
    b("type", 1, 1, types::type_),
    b("str", 1, 2, types::str_),
    b("int", 1, 2, types::int),
    b("float", 1, 1, types::float),
    b("bool", 1, 1, types::bool_),
    b("truthy", 1, 1, types::truthy),
    b("fixed", 2, 2, types::fixed),
    b("to_json", 1, 1, types::to_json),
    b("from_json", 1, 1, types::from_json),
    b("is_nan", 1, 1, types::is_nan),
    b("is_inf", 1, 1, types::is_inf),
    // Math.
    b("abs", 1, 1, math::abs),
    b("sign", 1, 1, math::sign),
    b("min", 2, ANY, math::min),
    b("max", 2, ANY, math::max),
    b("clamp", 3, 3, math::clamp),
    b("floor", 1, 1, math::floor),
    b("ceil", 1, 1, math::ceil),
    b("round", 1, 2, math::round),
    b("trunc", 1, 1, math::trunc),
    b("sqrt", 1, 1, math::sqrt),
    b("exp", 1, 1, math::exp),
    b("ln", 1, 1, math::ln),
    b("log2", 1, 1, math::log2),
    b("log10", 1, 1, math::log10),
    // Strings.
    b("upper", 1, 1, strings::upper),
    b("lower", 1, 1, strings::lower),
    b("trim", 1, 1, strings::trim),
    b("trim_start", 1, 1, strings::trim_start),
    b("trim_end", 1, 1, strings::trim_end),
    b("starts_with", 2, 2, strings::starts_with),
    b("ends_with", 2, 2, strings::ends_with),
    b("strip_prefix", 2, 2, strings::strip_prefix),
    b("strip_suffix", 2, 2, strings::strip_suffix),
    b("replace", 3, 3, strings::replace),
    b("split", 2, 2, strings::split),
    b("join", 2, 2, strings::join),
    b("chars", 1, 1, strings::chars),
    b("repeat", 2, 2, strings::repeat),
    b("pad_left", 2, 3, strings::pad_left),
    b("pad_right", 2, 3, strings::pad_right),
    // Strings and collections.
    b("len", 1, 1, collections::len),
    b("contains", 2, 2, collections::contains),
    b("index_of", 2, 2, collections::index_of),
    b("slice", 2, 3, collections::slice),
    // Arrays.
    b("map", 2, 2, collections::map),
    b("filter", 2, 2, collections::filter),
    b("reduce", 3, 3, collections::reduce),
    b("find", 2, 2, collections::find),
    b("any", 2, 2, collections::any),
    b("all", 2, 2, collections::all),
    b("sort", 1, 1, collections::sort),
    b("sort_by", 2, 2, collections::sort_by),
    b("reverse", 1, 1, collections::reverse),
    b("unique", 1, 1, collections::unique),
    b("flatten", 1, 1, collections::flatten),
    b("zip", 2, 2, collections::zip),
    b("enumerate", 1, 1, collections::enumerate),
    b("range", 2, 3, collections::range),
    b("sum", 1, 1, collections::sum),
    // Objects.
    b("keys", 1, 1, collections::keys),
    b("values", 1, 1, collections::values),
    b("entries", 1, 1, collections::entries),
    b("from_entries", 1, 1, collections::from_entries),
    b("has", 2, 2, collections::has),
    b("merge", 1, ANY, collections::merge),
    b("merge_deep", 1, ANY, collections::merge_deep),
    b("pick", 2, 2, collections::pick),
    b("omit", 2, 2, collections::omit),
    b("map_values", 2, 2, collections::map_values),
    // Paths.
    b("path_join", 1, ANY, paths::join),
    b("path_dir", 1, 1, paths::dir),
    b("path_base", 1, 1, paths::base),
    b("path_stem", 1, 1, paths::stem),
    b("path_ext", 1, 1, paths::ext),
    b("path_is_absolute", 1, 1, paths::is_absolute),
    b("path_native", 1, 1, paths::native),
    // Files.
    b("glob", 1, 1, files::glob),
    // Regex.
    b("re_test", 2, 2, regexes::test),
    b("re_match", 2, 2, regexes::match_),
    b("re_match_all", 2, 2, regexes::match_all),
    b("re_replace", 3, 3, regexes::replace),
    b("re_split", 2, 2, regexes::split),
    // System.
    sys("env", 1, 2, system::env),
    sys("os", 0, 0, system::os),
    sys("arch", 0, 0, system::arch),
    sys("hostname", 0, 0, system::hostname),
    sys("cpus", 0, 0, system::cpus),
    // Errors.
    b("error", 1, 1, system::error),
    b("assert", 1, 2, system::assert),
];

/// The built-ins by name.
pub fn by_name() -> &'static HashMap<&'static str, &'static Builtin> {
    static MAP: OnceLock<HashMap<&'static str, &'static Builtin>> = OnceLock::new();
    MAP.get_or_init(|| BUILTINS.iter().map(|b| (b.name, b)).collect())
}

// Argument helpers. `i` is 0-based; messages count from 1.

fn wrong(i: usize, want: &str, got: &Value) -> Error {
    Error::new(
        code::TYPE_ARGUMENTS,
        format!("argument {} must be {want}, not {}", i + 1, got.type_name()),
    )
}

pub(crate) fn arg_str(args: &[Value], i: usize) -> Result<&Arc<str>> {
    match &args[i] {
        Value::Str(s) => Ok(s),
        v => Err(wrong(i, "a string", v)),
    }
}

pub(crate) fn arg_int(args: &[Value], i: usize) -> Result<i64> {
    match &args[i] {
        Value::Int(n) => Ok(*n),
        v => Err(wrong(i, "an int", v)),
    }
}

pub(crate) fn arg_num(args: &[Value], i: usize) -> Result<f64> {
    match &args[i] {
        Value::Int(n) => Ok(*n as f64),
        Value::Float(f) => Ok(*f),
        v => Err(wrong(i, "a number", v)),
    }
}

pub(crate) fn arg_array(args: &[Value], i: usize) -> Result<&Arc<Vec<Value>>> {
    match &args[i] {
        Value::Array(a) => Ok(a),
        v => Err(wrong(i, "an array", v)),
    }
}

pub(crate) fn arg_object(args: &[Value], i: usize) -> Result<&Arc<Object>> {
    match &args[i] {
        Value::Object(o) => Ok(o),
        v => Err(wrong(i, "an object", v)),
    }
}

pub(crate) fn arg_func(args: &[Value], i: usize) -> Result<&Value> {
    match &args[i] {
        v @ Value::Func(_) => Ok(v),
        v => Err(wrong(i, "a function", v)),
    }
}

pub(crate) fn bad_value(msg: impl Into<String>) -> Error {
    Error::new(code::VALUE_ARGUMENT, msg)
}

/// A callback's result that must be a bool.
pub(crate) fn want_bool(v: Value) -> Result<bool> {
    match v {
        Value::Bool(b) => Ok(b),
        v => Err(Error::new(
            code::TYPE_CONDITION,
            format!(
                "the function must return true or false, not {}",
                v.type_name()
            ),
        )),
    }
}
