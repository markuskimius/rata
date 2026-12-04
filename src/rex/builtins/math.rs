//! Math.

use super::super::error::{Error, Result, code};
use super::super::eval::{Interp, compare};
use super::super::value::Value;
use super::types::{float_to_int, round_decimal};
use super::{arg_int, arg_num};

fn number(a: &[Value], i: usize) -> Result<&Value> {
    arg_num(a, i)?;
    Ok(&a[i])
}

pub fn abs(_: &mut Interp, a: &[Value]) -> Result<Value> {
    match number(a, 0)? {
        Value::Int(i) => i
            .checked_abs()
            .map(Value::Int)
            .ok_or_else(|| Error::new(code::VALUE_OVERFLOW, "int overflow")),
        Value::Float(f) => Ok(Value::Float(f.abs())),
        _ => unreachable!(),
    }
}

pub fn sign(_: &mut Interp, a: &[Value]) -> Result<Value> {
    match number(a, 0)? {
        Value::Int(i) => Ok(Value::Int(i.signum())),
        Value::Float(f) => {
            if f.is_nan() {
                Err(Error::new(code::VALUE_CONVERT, "nan has no sign"))
            } else if *f > 0.0 {
                Ok(Value::Int(1))
            } else if *f < 0.0 {
                Ok(Value::Int(-1))
            } else {
                Ok(Value::Int(0))
            }
        }
        _ => unreachable!(),
    }
}

fn extreme(a: &[Value], want: std::cmp::Ordering) -> Result<Value> {
    let mut best = number(a, 0)?;
    if matches!(best, Value::Float(f) if f.is_nan()) {
        return Ok(Value::Float(f64::NAN));
    }
    for i in 1..a.len() {
        let x = number(a, i)?;
        if matches!(x, Value::Float(f) if f.is_nan()) {
            return Ok(Value::Float(f64::NAN));
        }
        if compare(x, best)? == Some(want) {
            best = x;
        }
    }
    Ok(best.clone())
}

pub fn min(_: &mut Interp, a: &[Value]) -> Result<Value> {
    extreme(a, std::cmp::Ordering::Less)
}

pub fn max(_: &mut Interp, a: &[Value]) -> Result<Value> {
    extreme(a, std::cmp::Ordering::Greater)
}

pub fn clamp(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let x = number(a, 0)?;
    let lo = number(a, 1)?;
    let hi = number(a, 2)?;
    if compare(lo, hi)? == Some(std::cmp::Ordering::Greater) {
        return Err(super::bad_value("clamp: low is greater than high"));
    }
    if matches!(x, Value::Float(f) if f.is_nan()) {
        return Ok(x.clone());
    }
    if compare(x, lo)? == Some(std::cmp::Ordering::Less) {
        Ok(lo.clone())
    } else if compare(x, hi)? == Some(std::cmp::Ordering::Greater) {
        Ok(hi.clone())
    } else {
        Ok(x.clone())
    }
}

fn to_int(a: &[Value], f: fn(f64) -> f64) -> Result<Value> {
    match number(a, 0)? {
        Value::Int(i) => Ok(Value::Int(*i)),
        Value::Float(x) => Ok(Value::Int(float_to_int(f(*x))?)),
        _ => unreachable!(),
    }
}

pub fn floor(_: &mut Interp, a: &[Value]) -> Result<Value> {
    to_int(a, f64::floor)
}

pub fn ceil(_: &mut Interp, a: &[Value]) -> Result<Value> {
    to_int(a, f64::ceil)
}

pub fn trunc(_: &mut Interp, a: &[Value]) -> Result<Value> {
    to_int(a, f64::trunc)
}

pub fn round(_: &mut Interp, a: &[Value]) -> Result<Value> {
    if a.len() == 1 {
        return to_int(a, f64::round);
    }
    let x = arg_num(a, 0)?;
    let d = arg_int(a, 1)?;
    if !(0..=15).contains(&d) {
        return Err(super::bad_value(format!(
            "round takes 0 to 15 digits, not {d}"
        )));
    }
    if !x.is_finite() || matches!(a[0], Value::Int(_)) {
        return Ok(Value::Float(x));
    }
    let s = round_decimal(x, d as usize);
    Ok(Value::Float(s.parse().unwrap_or(x)))
}

fn float_fn(a: &[Value], f: fn(f64) -> f64) -> Result<Value> {
    Ok(Value::Float(f(arg_num(a, 0)?)))
}

pub fn sqrt(_: &mut Interp, a: &[Value]) -> Result<Value> {
    float_fn(a, f64::sqrt)
}

pub fn exp(_: &mut Interp, a: &[Value]) -> Result<Value> {
    float_fn(a, f64::exp)
}

pub fn ln(_: &mut Interp, a: &[Value]) -> Result<Value> {
    float_fn(a, f64::ln)
}

pub fn log2(_: &mut Interp, a: &[Value]) -> Result<Value> {
    float_fn(a, f64::log2)
}

pub fn log10(_: &mut Interp, a: &[Value]) -> Result<Value> {
    float_fn(a, f64::log10)
}
