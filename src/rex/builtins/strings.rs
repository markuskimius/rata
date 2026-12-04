//! Strings.

use super::super::error::Result;
use super::super::eval::Interp;
use super::super::value::Value;
use super::{arg_array, arg_int, arg_str, bad_value};

fn map_str(a: &[Value], f: impl Fn(&str) -> String) -> Result<Value> {
    Ok(Value::from(f(arg_str(a, 0)?)))
}

pub fn upper(_: &mut Interp, a: &[Value]) -> Result<Value> {
    map_str(a, str::to_uppercase)
}

pub fn lower(_: &mut Interp, a: &[Value]) -> Result<Value> {
    map_str(a, str::to_lowercase)
}

pub fn trim(_: &mut Interp, a: &[Value]) -> Result<Value> {
    map_str(a, |s| s.trim().to_string())
}

pub fn trim_start(_: &mut Interp, a: &[Value]) -> Result<Value> {
    map_str(a, |s| s.trim_start().to_string())
}

pub fn trim_end(_: &mut Interp, a: &[Value]) -> Result<Value> {
    map_str(a, |s| s.trim_end().to_string())
}

pub fn starts_with(_: &mut Interp, a: &[Value]) -> Result<Value> {
    Ok(Value::Bool(arg_str(a, 0)?.starts_with(&**arg_str(a, 1)?)))
}

pub fn ends_with(_: &mut Interp, a: &[Value]) -> Result<Value> {
    Ok(Value::Bool(arg_str(a, 0)?.ends_with(&**arg_str(a, 1)?)))
}

pub fn strip_prefix(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    let p = arg_str(a, 1)?;
    Ok(match s.strip_prefix(&**p) {
        Some(r) => Value::str(r),
        None => Value::Str(s.clone()),
    })
}

pub fn strip_suffix(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    let p = arg_str(a, 1)?;
    Ok(match s.strip_suffix(&**p) {
        Some(r) => Value::str(r),
        None => Value::Str(s.clone()),
    })
}

pub fn replace(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    let from = arg_str(a, 1)?;
    let to = arg_str(a, 2)?;
    if from.is_empty() {
        return Err(bad_value("replace: the text to replace cannot be empty"));
    }
    let n = s.matches(&**from).count();
    i.check_str(s.len() + n * to.len())?;
    Ok(Value::from(s.replace(&**from, to)))
}

pub fn split(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    let sep = arg_str(a, 1)?;
    if sep.is_empty() {
        return Err(bad_value(
            "split: the separator cannot be empty; use chars(s)",
        ));
    }
    let parts: Vec<Value> = s.split(&**sep).map(Value::str).collect();
    i.check_len(parts.len())?;
    Ok(Value::array(parts))
}

pub fn join(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let xs = arg_array(a, 0)?;
    let sep = arg_str(a, 1)?;
    let mut out = String::new();
    for (n, x) in xs.iter().enumerate() {
        let Value::Str(s) = x else {
            return Err(super::super::error::Error::new(
                super::super::error::code::TYPE_ARGUMENTS,
                format!("join: element {n} is {}, not a string", x.type_name()),
            )
            .hint("convert the elements with map(xs, str)"));
        };
        if n > 0 {
            out.push_str(sep);
        }
        out.push_str(s);
        i.check_str(out.len())?;
    }
    Ok(Value::from(out))
}

pub fn chars(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    let v: Vec<Value> = s.chars().map(|c| Value::from(c.to_string())).collect();
    i.check_len(v.len())?;
    Ok(Value::array(v))
}

pub fn repeat(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    let n = arg_int(a, 1)?;
    if n < 0 {
        return Err(bad_value(format!(
            "repeat: the count cannot be negative ({n})"
        )));
    }
    let total = (s.len() as u128) * (n as u128);
    i.check_str(usize::try_from(total).unwrap_or(usize::MAX))?;
    Ok(Value::from(s.repeat(n as usize)))
}

fn pad(i: &mut Interp, a: &[Value], left: bool) -> Result<Value> {
    let s = arg_str(a, 0)?;
    let width = arg_int(a, 1)?;
    let fill = if a.len() > 2 {
        let f = arg_str(a, 2)?;
        let mut cs = f.chars();
        match (cs.next(), cs.next()) {
            (Some(c), None) => c,
            _ => return Err(bad_value("the fill must be one character")),
        }
    } else {
        ' '
    };
    let len = s.chars().count() as i64;
    if width <= len {
        return Ok(Value::Str(s.clone()));
    }
    let n = (width - len) as usize;
    i.check_str(s.len() + n * fill.len_utf8())?;
    let padding: String = std::iter::repeat_n(fill, n).collect();
    Ok(Value::from(if left {
        padding + s
    } else {
        format!("{s}{padding}")
    }))
}

pub fn pad_left(i: &mut Interp, a: &[Value]) -> Result<Value> {
    pad(i, a, true)
}

pub fn pad_right(i: &mut Interp, a: &[Value]) -> Result<Value> {
    pad(i, a, false)
}
