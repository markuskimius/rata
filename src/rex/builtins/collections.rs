//! Strings and collections, arrays, and objects.

use std::cmp::Ordering;
use std::sync::Arc;

use super::super::error::{Error, Result, code};
use super::super::eval::{Interp, compare};
use super::super::value::{Object, Value};
use super::{arg_array, arg_func, arg_int, arg_object, arg_str, bad_value, want_bool};

pub fn len(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let n = match &a[0] {
        Value::Str(s) => s.chars().count(),
        Value::Array(v) => v.len(),
        Value::Object(o) => o.len(),
        v => {
            return Err(Error::new(
                code::TYPE_ARGUMENTS,
                format!(
                    "len needs a string, array, or object, not {}",
                    v.type_name()
                ),
            ));
        }
    };
    Ok(Value::Int(n as i64))
}

pub fn contains(_: &mut Interp, a: &[Value]) -> Result<Value> {
    match &a[0] {
        Value::Str(s) => Ok(Value::Bool(s.contains(&**arg_str(a, 1)?))),
        Value::Array(v) => {
            for x in v.iter() {
                if x.equals(&a[1])? {
                    return Ok(Value::Bool(true));
                }
            }
            Ok(Value::Bool(false))
        }
        v => Err(Error::new(
            code::TYPE_ARGUMENTS,
            format!("contains needs a string or array, not {}", v.type_name()),
        )
        .hint("use has(o, key) for objects")),
    }
}

pub fn index_of(_: &mut Interp, a: &[Value]) -> Result<Value> {
    match &a[0] {
        Value::Str(s) => {
            let part = arg_str(a, 1)?;
            Ok(match s.find(&**part) {
                Some(b) => Value::Int(s[..b].chars().count() as i64),
                None => Value::Null,
            })
        }
        Value::Array(v) => {
            for (i, x) in v.iter().enumerate() {
                if x.equals(&a[1])? {
                    return Ok(Value::Int(i as i64));
                }
            }
            Ok(Value::Null)
        }
        v => Err(Error::new(
            code::TYPE_ARGUMENTS,
            format!("index_of needs a string or array, not {}", v.type_name()),
        )),
    }
}

/// Clamp `start..end` (negative counts from the end) to `0..len`.
fn clamp_range(start: i64, end: Option<i64>, len: usize) -> (usize, usize) {
    let len = len as i64;
    let fix = |i: i64| -> i64 {
        let i = if i < 0 { len.saturating_add(i) } else { i };
        i.clamp(0, len)
    };
    let s = fix(start);
    let e = end.map(fix).unwrap_or(len);
    (s as usize, e.max(s) as usize)
}

pub fn slice(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let start = arg_int(a, 1)?;
    let end = if a.len() > 2 {
        Some(arg_int(a, 2)?)
    } else {
        None
    };
    match &a[0] {
        Value::Str(s) => {
            let n = s.chars().count();
            let (st, en) = clamp_range(start, end, n);
            Ok(Value::from(
                s.chars().skip(st).take(en - st).collect::<String>(),
            ))
        }
        Value::Array(v) => {
            let (st, en) = clamp_range(start, end, v.len());
            Ok(Value::array(v[st..en].to_vec()))
        }
        v => Err(Error::new(
            code::TYPE_ARGUMENTS,
            format!("slice needs a string or array, not {}", v.type_name()),
        )),
    }
}

pub fn map(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let xs = arg_array(a, 0)?.clone();
    let f = arg_func(a, 1)?.clone();
    let mut out = Vec::with_capacity(xs.len());
    for x in xs.iter() {
        out.push(i.callback(&f, vec![x.clone()])?);
    }
    Ok(Value::array(out))
}

pub fn filter(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let xs = arg_array(a, 0)?.clone();
    let f = arg_func(a, 1)?.clone();
    let mut out = Vec::new();
    for x in xs.iter() {
        if want_bool(i.callback(&f, vec![x.clone()])?)? {
            out.push(x.clone());
        }
    }
    Ok(Value::array(out))
}

pub fn reduce(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let xs = arg_array(a, 0)?.clone();
    let f = arg_func(a, 2)?.clone();
    let mut acc = a[1].clone();
    for x in xs.iter() {
        acc = i.callback(&f, vec![acc, x.clone()])?;
    }
    Ok(acc)
}

pub fn find(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let xs = arg_array(a, 0)?.clone();
    let f = arg_func(a, 1)?.clone();
    for x in xs.iter() {
        if want_bool(i.callback(&f, vec![x.clone()])?)? {
            return Ok(x.clone());
        }
    }
    Ok(Value::Null)
}

pub fn any(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let xs = arg_array(a, 0)?.clone();
    let f = arg_func(a, 1)?.clone();
    for x in xs.iter() {
        if want_bool(i.callback(&f, vec![x.clone()])?)? {
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(false))
}

pub fn all(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let xs = arg_array(a, 0)?.clone();
    let f = arg_func(a, 1)?.clone();
    for x in xs.iter() {
        if !want_bool(i.callback(&f, vec![x.clone()])?)? {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}

/// Check that sort keys are all numbers or all strings.
fn check_sortable(keys: &[Value]) -> Result<()> {
    let numbers = keys
        .iter()
        .all(|k| matches!(k, Value::Int(_) | Value::Float(_)));
    let strings = keys.iter().all(|k| matches!(k, Value::Str(_)));
    if numbers || strings {
        Ok(())
    } else {
        let bad = keys
            .iter()
            .find(|k| !matches!(k, Value::Int(_) | Value::Float(_) | Value::Str(_)));
        Err(Error::new(
            code::TYPE_ARGUMENTS,
            match bad {
                Some(b) => format!(
                    "cannot sort {}; sort needs numbers or strings",
                    b.type_name()
                ),
                None => "cannot sort a mix of numbers and strings".to_string(),
            },
        ))
    }
}

fn sort_cmp(a: &Value, b: &Value) -> Ordering {
    let nan = |v: &Value| matches!(v, Value::Float(f) if f.is_nan());
    match (nan(a), nan(b)) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        _ => compare(a, b).ok().flatten().unwrap_or(Ordering::Equal),
    }
}

pub fn sort(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let xs = arg_array(a, 0)?;
    check_sortable(xs)?;
    let mut v = xs.to_vec();
    v.sort_by(sort_cmp);
    Ok(Value::array(v))
}

pub fn sort_by(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let xs = arg_array(a, 0)?.clone();
    let f = arg_func(a, 1)?.clone();
    let mut keys = Vec::with_capacity(xs.len());
    for x in xs.iter() {
        keys.push(i.callback(&f, vec![x.clone()])?);
    }
    check_sortable(&keys)?;
    let mut idx: Vec<usize> = (0..xs.len()).collect();
    idx.sort_by(|&p, &q| sort_cmp(&keys[p], &keys[q]));
    Ok(Value::array(
        idx.into_iter().map(|k| xs[k].clone()).collect(),
    ))
}

pub fn reverse(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let mut v = arg_array(a, 0)?.to_vec();
    v.reverse();
    Ok(Value::array(v))
}

pub fn unique(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let xs = arg_array(a, 0)?;
    let mut out: Vec<Value> = Vec::new();
    for x in xs.iter() {
        let mut seen = false;
        for y in &out {
            if x.equals(y)? {
                seen = true;
                break;
            }
        }
        if !seen {
            out.push(x.clone());
        }
    }
    Ok(Value::array(out))
}

pub fn flatten(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let xs = arg_array(a, 0)?;
    let mut out = Vec::new();
    for x in xs.iter() {
        match x {
            Value::Array(inner) => out.extend(inner.iter().cloned()),
            x => out.push(x.clone()),
        }
        i.check_len(out.len())?;
    }
    Ok(Value::array(out))
}

pub fn zip(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let x = arg_array(a, 0)?;
    let y = arg_array(a, 1)?;
    Ok(Value::array(
        x.iter()
            .zip(y.iter())
            .map(|(p, q)| Value::array(vec![p.clone(), q.clone()]))
            .collect(),
    ))
}

pub fn enumerate(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let x = arg_array(a, 0)?;
    Ok(Value::array(
        x.iter()
            .enumerate()
            .map(|(n, v)| Value::array(vec![Value::Int(n as i64), v.clone()]))
            .collect(),
    ))
}

pub fn range(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let start = arg_int(a, 0)?;
    let end = arg_int(a, 1)?;
    let step = if a.len() > 2 { arg_int(a, 2)? } else { 1 };
    if step == 0 {
        return Err(bad_value("range: the step cannot be 0"));
    }
    let (s, e, st) = (start as i128, end as i128, step as i128);
    let count = if st > 0 {
        if e > s { (e - s + st - 1) / st } else { 0 }
    } else if s > e {
        (s - e + (-st) - 1) / (-st)
    } else {
        0
    };
    i.check_len(usize::try_from(count).unwrap_or(usize::MAX))?;
    let out = (0..count)
        .map(|k| Value::Int((s + k * st) as i64))
        .collect();
    Ok(Value::array(out))
}

pub fn sum(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let xs = arg_array(a, 0)?;
    let mut int_sum: i64 = 0;
    let mut float_sum: Option<f64> = None;
    for (n, x) in xs.iter().enumerate() {
        match (x, &mut float_sum) {
            (Value::Int(i), None) => {
                int_sum = int_sum
                    .checked_add(*i)
                    .ok_or_else(|| Error::new(code::VALUE_OVERFLOW, "int overflow"))?;
            }
            (Value::Int(i), Some(f)) => *f += *i as f64,
            (Value::Float(x), None) => float_sum = Some(int_sum as f64 + x),
            (Value::Float(x), Some(f)) => *f += x,
            (v, _) => {
                return Err(Error::new(
                    code::TYPE_ARGUMENTS,
                    format!("sum: element {n} is {}, not a number", v.type_name()),
                ));
            }
        }
    }
    Ok(match float_sum {
        Some(f) => Value::Float(f),
        None => Value::Int(int_sum),
    })
}

pub fn keys(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let o = arg_object(a, 0)?;
    Ok(Value::array(
        o.keys().map(|k| Value::Str(k.clone())).collect(),
    ))
}

pub fn values(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let o = arg_object(a, 0)?;
    Ok(Value::array(o.iter().map(|(_, v)| v.clone()).collect()))
}

pub fn entries(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let o = arg_object(a, 0)?;
    Ok(Value::array(
        o.iter()
            .map(|(k, v)| Value::array(vec![Value::Str(k.clone()), v.clone()]))
            .collect(),
    ))
}

pub fn from_entries(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let xs = arg_array(a, 0)?;
    let mut o = Object::new();
    for (n, x) in xs.iter().enumerate() {
        let pair = match x {
            Value::Array(p) if p.len() == 2 => p,
            _ => {
                return Err(Error::new(
                    code::TYPE_ARGUMENTS,
                    format!("from_entries: element {n} must be a [key, value] pair"),
                ));
            }
        };
        let Value::Str(k) = &pair[0] else {
            return Err(Error::new(
                code::TYPE_KEY,
                format!(
                    "from_entries: the key of element {n} is {}, not a string",
                    pair[0].type_name()
                ),
            ));
        };
        if o.insert(k.clone(), pair[1].clone()) {
            return Err(Error::new(
                code::VALUE_DUPLICATE,
                format!("from_entries: the key \"{k}\" appears twice"),
            ));
        }
    }
    Ok(Value::object(o))
}

pub fn has(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let o = arg_object(a, 0)?;
    let k = arg_str(a, 1)?;
    Ok(Value::Bool(o.contains_key(k)))
}

pub fn merge(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let mut o = Object::new();
    for i in 0..a.len() {
        for (k, v) in arg_object(a, i)?.iter() {
            o.insert(k.clone(), v.clone());
        }
    }
    Ok(Value::object(o))
}

fn deep(base: &Object, over: &Object) -> Object {
    let mut o = base.clone();
    for (k, v) in over.iter() {
        let merged = match (o.get(k), v) {
            (Some(Value::Object(x)), Value::Object(y)) => Value::object(deep(x, y)),
            _ => v.clone(),
        };
        o.insert(k.clone(), merged);
    }
    o
}

pub fn merge_deep(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let mut o = Object::new();
    for i in 0..a.len() {
        o = deep(&o, arg_object(a, i)?);
    }
    Ok(Value::object(o))
}

fn key_list(a: &[Value], i: usize) -> Result<Vec<Arc<str>>> {
    let xs = arg_array(a, i)?;
    xs.iter()
        .map(|k| match k {
            Value::Str(s) => Ok(s.clone()),
            v => Err(Error::new(
                code::TYPE_ARGUMENTS,
                format!("keys must be strings, not {}", v.type_name()),
            )),
        })
        .collect()
}

pub fn pick(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let o = arg_object(a, 0)?;
    let ks = key_list(a, 1)?;
    Ok(Value::object(
        o.iter()
            .filter(|(k, _)| ks.contains(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    ))
}

pub fn omit(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let o = arg_object(a, 0)?;
    let ks = key_list(a, 1)?;
    Ok(Value::object(
        o.iter()
            .filter(|(k, _)| !ks.contains(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    ))
}

pub fn map_values(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let o = arg_object(a, 0)?.clone();
    let f = arg_func(a, 1)?.clone();
    let mut out = Object::new();
    for (k, v) in o.iter() {
        out.insert(k.clone(), i.callback(&f, vec![v.clone()])?);
    }
    Ok(Value::object(out))
}
