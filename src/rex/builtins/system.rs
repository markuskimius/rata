//! System functions and errors.

use super::super::error::{Error, Result, code};
use super::super::eval::Interp;
use super::super::value::Value;
use super::arg_str;

pub fn env(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let name = arg_str(a, 0)?;
    match std::env::var(&**name) {
        Ok(v) => Ok(Value::from(v)),
        Err(std::env::VarError::NotPresent) => match a.get(1) {
            Some(d) => Ok(d.clone()),
            None => Err(Error::new(
                code::VALUE_ENV,
                format!("the environment variable {name} is not set"),
            )
            .hint(format!("give a default: env(\"{name}\", \"...\")"))),
        },
        Err(std::env::VarError::NotUnicode(_)) => Err(Error::new(
            code::VALUE_ENV,
            format!("the environment variable {name} is not valid Unicode"),
        )),
    }
}

pub fn os(_: &mut Interp, _: &[Value]) -> Result<Value> {
    Ok(Value::str(std::env::consts::OS))
}

pub fn arch(_: &mut Interp, _: &[Value]) -> Result<Value> {
    Ok(Value::str(std::env::consts::ARCH))
}

pub fn hostname(_: &mut Interp, _: &[Value]) -> Result<Value> {
    sysinfo::System::host_name()
        .map(Value::from)
        .ok_or_else(|| Error::new(code::VALUE_ENV, "cannot find the host's name"))
}

pub fn cpus(_: &mut Interp, _: &[Value]) -> Result<Value> {
    let n = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    Ok(Value::Int(n as i64))
}

pub fn error(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let msg = arg_str(a, 0)?;
    Err(Error::new(code::USER_ERROR, msg.to_string()))
}

pub fn assert(_: &mut Interp, a: &[Value]) -> Result<Value> {
    let ok = match &a[0] {
        Value::Bool(b) => *b,
        v => {
            return Err(Error::new(
                code::TYPE_CONDITION,
                format!("assert needs true or false, not {}", v.type_name()),
            ));
        }
    };
    if ok {
        return Ok(Value::Bool(true));
    }
    let msg = match a.get(1) {
        Some(_) => arg_str(a, 1)?.to_string(),
        None => "assertion failed".to_string(),
    };
    Err(Error::new(code::USER_ASSERT, msg))
}
