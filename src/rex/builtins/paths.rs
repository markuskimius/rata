//! Paths. These work on the text of a path, with the rules of the
//! operating system rex runs on, and never touch the disk.

use std::path::{Component, Path, PathBuf};

use super::super::error::{Error, Result, code};
use super::super::eval::Interp;
use super::super::value::Value;
use super::arg_str;

fn text(p: &Path) -> Value {
    Value::str(p.to_string_lossy())
}

pub fn join(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let mut out = PathBuf::from(&**arg_str(a, 0)?);
    for i in 1..a.len() {
        let part = arg_str(a, i)?;
        let p = Path::new(&**part);
        let rooted = p.is_absolute()
            || p.has_root()
            || matches!(p.components().next(), Some(Component::Prefix(_)));
        if rooted {
            return Err(Error::new(
                code::VALUE_PATH,
                format!("path_join: part {} (\"{part}\") is absolute", i + 1),
            )
            .hint("only the first part may be absolute"));
        }
        out.push(p);
    }
    Ok(text(&out))
}

pub fn dir(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    Ok(match Path::new(&**s).parent() {
        Some(p) => text(p),
        None => Value::Null,
    })
}

pub fn base(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    Ok(match Path::new(&**s).file_name() {
        Some(p) => Value::str(p.to_string_lossy()),
        None => Value::str(""),
    })
}

pub fn stem(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    Ok(match Path::new(&**s).file_stem() {
        Some(p) => Value::str(p.to_string_lossy()),
        None => Value::str(""),
    })
}

pub fn ext(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    Ok(match Path::new(&**s).extension() {
        Some(p) => Value::str(p.to_string_lossy()),
        None => Value::str(""),
    })
}

pub fn is_absolute(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    Ok(Value::Bool(Path::new(&**s).is_absolute()))
}

pub fn native(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    if cfg!(windows) {
        Ok(Value::from(s.replace('/', "\\")))
    } else {
        Ok(Value::Str(s.clone()))
    }
}
