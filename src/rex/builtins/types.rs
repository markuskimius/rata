//! Types and conversion.

use super::super::error::{Error, Result, code};
use super::super::eval::Interp;
use super::super::json;
use super::super::value::{Value, format_float};
use super::{arg_int, arg_num, arg_str};

pub fn type_(_: &mut Interp, a: &[Value]) -> Result<Value> {
    Ok(Value::str(a[0].type_name()))
}

fn base_arg(a: &[Value]) -> Result<Option<u32>> {
    if a.len() < 2 {
        return Ok(None);
    }
    let b = arg_int(a, 1)?;
    if !(2..=36).contains(&b) {
        return Err(super::bad_value(format!(
            "the base must be 2 to 36, not {b}"
        )));
    }
    Ok(Some(b as u32))
}

fn int_to_base(n: i64, base: u32) -> String {
    if n == 0 {
        return "0".into();
    }
    let neg = n < 0;
    let mut u = n.unsigned_abs();
    let mut digits = Vec::new();
    while u > 0 {
        digits.push(std::char::from_digit((u % base as u64) as u32, base).unwrap());
        u /= base as u64;
    }
    if neg {
        digits.push('-');
    }
    digits.iter().rev().collect()
}

pub fn str_(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let base = base_arg(a)?;
    if base.is_some() && !matches!(a[0], Value::Int(_)) {
        return Err(Error::new(
            code::TYPE_ARGUMENTS,
            format!(
                "a base is only allowed for an int, not {}",
                a[0].type_name()
            ),
        ));
    }
    Ok(match &a[0] {
        Value::Null => Value::str("null"),
        Value::Bool(b) => Value::str(if *b { "true" } else { "false" }),
        Value::Int(i) => Value::from(match base {
            Some(b) => int_to_base(*i, b),
            None => i.to_string(),
        }),
        Value::Float(f) => Value::from(format_float(*f)),
        Value::Str(s) => Value::Str(s.clone()),
        v => {
            return Err(Error::new(
                code::TYPE_ARGUMENTS,
                format!("str cannot convert {}", v.type_name()),
            )
            .hint("use to_json for arrays and objects"));
        }
    })
}

/// A float to an int, dropping the fraction.
pub fn float_to_int(f: f64) -> Result<i64> {
    if f.is_nan() || f.is_infinite() {
        return Err(Error::new(
            code::VALUE_CONVERT,
            format!("{} cannot be an int", format_float(f)),
        ));
    }
    let t = f.trunc();
    if !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&t) {
        return Err(Error::new(
            code::VALUE_CONVERT,
            format!("{} is out of the int range", format_float(f)),
        ));
    }
    Ok(t as i64)
}

pub fn int(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let base = base_arg(a)?;
    if base.is_some() && !matches!(a[0], Value::Str(_)) {
        return Err(Error::new(
            code::TYPE_ARGUMENTS,
            format!(
                "a base is only allowed for a string, not {}",
                a[0].type_name()
            ),
        ));
    }
    match &a[0] {
        Value::Int(i) => Ok(Value::Int(*i)),
        Value::Float(f) => Ok(Value::Int(float_to_int(*f)?)),
        Value::Str(s) => {
            let radix = base.unwrap_or(10);
            let ok = {
                let body = s.strip_prefix(['+', '-']).unwrap_or(s);
                !body.is_empty() && body.chars().all(|c| c.is_digit(radix))
            };
            let parsed = if ok {
                i64::from_str_radix(s, radix).ok()
            } else {
                None
            };
            parsed.map(Value::Int).ok_or_else(|| {
                Error::new(
                    code::VALUE_CONVERT,
                    format!(
                        "\"{s}\" is not an int{}",
                        match base {
                            Some(b) => format!(" in base {b}"),
                            None => String::new(),
                        }
                    ),
                )
            })
        }
        v => Err(Error::new(
            code::TYPE_ARGUMENTS,
            format!("int cannot convert {}", v.type_name()),
        )),
    }
}

/// Whether `s` is a float as rex accepts it in `float()`.
fn float_text_ok(s: &str) -> bool {
    let body = s.strip_prefix(['+', '-']).unwrap_or(s);
    if body == "nan" || body == "inf" {
        return true;
    }
    let b = body.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let start = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i > start
    };
    if !digits(&mut i) {
        return false;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        if !digits(&mut i) {
            return false;
        }
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        if !digits(&mut i) {
            return false;
        }
    }
    i == b.len()
}

pub fn float(_: &mut Interp, a: &[Value]) -> Result<Value> {
    match &a[0] {
        Value::Int(i) => Ok(Value::Float(*i as f64)),
        Value::Float(f) => Ok(Value::Float(*f)),
        Value::Str(s) => {
            let bad = || Error::new(code::VALUE_CONVERT, format!("\"{s}\" is not a float"));
            if !float_text_ok(s) {
                return Err(bad());
            }
            let f: f64 = s.parse().map_err(|_| bad())?;
            let body = s.strip_prefix(['+', '-']).unwrap_or(s);
            if f.is_infinite() && body != "inf" {
                return Err(Error::new(
                    code::VALUE_CONVERT,
                    format!("\"{s}\" is too large for a float"),
                ));
            }
            Ok(Value::Float(f))
        }
        v => Err(Error::new(
            code::TYPE_ARGUMENTS,
            format!("float cannot convert {}", v.type_name()),
        )),
    }
}

pub fn bool_(_: &mut Interp, a: &[Value]) -> Result<Value> {
    match &a[0] {
        Value::Bool(b) => Ok(Value::Bool(*b)),
        Value::Str(s) => match &**s {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            _ => Err(Error::new(
                code::VALUE_CONVERT,
                format!("\"{s}\" is not \"true\" or \"false\""),
            )
            .hint("use truthy(x) for a loose test")),
        },
        v => Err(Error::new(
            code::TYPE_ARGUMENTS,
            format!("bool cannot convert {}", v.type_name()),
        )
        .hint("use truthy(x) for a loose test")),
    }
}

/// The loose truth of a value.
pub fn is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0 && !f.is_nan(),
        Value::Str(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        Value::Func(_) => true,
    }
}

pub fn truthy(_: &mut Interp, a: &[Value]) -> Result<Value> {
    Ok(Value::Bool(is_truthy(&a[0])))
}

/// Round the exact decimal value of `x` to `digits` decimals, halves away
/// from zero. Returns the text without a sign if the result is zero.
pub fn round_decimal(x: f64, digits: usize) -> String {
    // The exact decimal expansion of any finite f64 has at most 1074
    // digits after the point.
    let exact = format!("{:.1100}", x.abs());
    let (int_part, frac) = exact.split_once('.').unwrap();
    let mut digits_vec: Vec<u8> = int_part.bytes().chain(frac.bytes().take(digits)).collect();
    let next = frac.as_bytes().get(digits).copied().unwrap_or(b'0');
    if next >= b'5' {
        let mut i = digits_vec.len();
        loop {
            if i == 0 {
                digits_vec.insert(0, b'1');
                break;
            }
            i -= 1;
            if digits_vec[i] == b'9' {
                digits_vec[i] = b'0';
            } else {
                digits_vec[i] += 1;
                break;
            }
        }
    }
    let n_int = digits_vec.len() - digits;
    let mut s = String::from_utf8(digits_vec[..n_int].to_vec()).unwrap();
    if digits > 0 {
        s.push('.');
        s.push_str(std::str::from_utf8(&digits_vec[n_int..]).unwrap());
    }
    let zero = s.bytes().all(|c| c == b'0' || c == b'.');
    if x.is_sign_negative() && !zero {
        s.insert(0, '-');
    }
    s
}

pub fn fixed(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let x = arg_num(a, 0)?;
    let d = arg_int(a, 1)?;
    if !(0..=20).contains(&d) {
        return Err(super::bad_value(format!(
            "fixed takes 0 to 20 digits, not {d}"
        )));
    }
    if !x.is_finite() {
        return Ok(Value::from(format_float(x)));
    }
    if let Value::Int(i) = a[0] {
        let mut s = i.to_string();
        if d > 0 {
            s.push('.');
            s.push_str(&"0".repeat(d as usize));
        }
        return Ok(Value::from(s));
    }
    Ok(Value::from(round_decimal(x, d as usize)))
}

pub fn to_json(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let mut out = String::new();
    json::write(&a[0], &mut out)?;
    Ok(Value::from(out))
}

pub fn from_json(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let s = arg_str(a, 0)?;
    json::parse(s, i.limits.nesting)
}

pub fn is_nan(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let x = arg_num(a, 0)?;
    Ok(Value::Bool(x.is_nan()))
}

pub fn is_inf(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let x = arg_num(a, 0)?;
    Ok(Value::Bool(x.is_infinite()))
}
