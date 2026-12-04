//! Regex, with Rust's `regex` crate.

use super::super::error::Result;
use super::super::eval::Interp;
use super::super::value::{Object, Value};
use super::arg_str;

pub fn test(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    let re = i.regex(arg_str(a, 1)?)?;
    Ok(Value::Bool(re.is_match(s)))
}

fn match_object(re: &regex::Regex, s: &str, caps: &regex::Captures) -> Value {
    let whole = caps.get(0).unwrap();
    let mut o = Object::new();
    o.insert("text".into(), Value::str(whole.as_str()));
    o.insert(
        "start".into(),
        Value::Int(s[..whole.start()].chars().count() as i64),
    );
    let groups = (1..caps.len())
        .map(|g| match caps.get(g) {
            Some(m) => Value::str(m.as_str()),
            None => Value::Null,
        })
        .collect();
    o.insert("groups".into(), Value::array(groups));
    let mut named = Object::new();
    for name in re.capture_names().flatten() {
        named.insert(
            name.into(),
            match caps.name(name) {
                Some(m) => Value::str(m.as_str()),
                None => Value::Null,
            },
        );
    }
    o.insert("named".into(), Value::object(named));
    Value::object(o)
}

pub fn match_(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    let re = i.regex(arg_str(a, 1)?)?;
    Ok(match re.captures(s) {
        Some(c) => match_object(&re, s, &c),
        None => Value::Null,
    })
}

pub fn match_all(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    let re = i.regex(arg_str(a, 1)?)?;
    let mut out = Vec::new();
    for c in re.captures_iter(s) {
        out.push(match_object(&re, s, &c));
        i.check_len(out.len())?;
    }
    Ok(Value::array(out))
}

pub fn replace(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    let re = i.regex(arg_str(a, 1)?)?;
    let with = arg_str(a, 2)?;
    let out = re.replace_all(s, &**with).into_owned();
    i.check_str(out.len())?;
    Ok(Value::from(out))
}

pub fn split(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    let re = i.regex(arg_str(a, 1)?)?;
    let parts: Vec<Value> = re.split(s).map(Value::str).collect();
    i.check_len(parts.len())?;
    Ok(Value::array(parts))
}
