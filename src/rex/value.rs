//! rex values.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use super::builtins::Builtin;
use super::error::{Error, code};
use super::eval::Closure;

/// A rex value. Values never change, so cloning one is cheap and clones
/// may be shared between threads.
#[derive(Clone)]
pub enum Value {
    /// `null`
    Null,
    /// `true` or `false`
    Bool(bool),
    /// A signed 64-bit int.
    Int(i64),
    /// An IEEE 754 binary64 float.
    Float(f64),
    /// A string.
    Str(Arc<str>),
    /// An array.
    Array(Arc<Vec<Value>>),
    /// An object.
    Object(Arc<Object>),
    /// A function.
    Func(Func),
}

/// A function value.
#[derive(Clone)]
pub enum Func {
    /// A function written in rex.
    Closure(Arc<Closure>),
    /// A built-in function.
    Builtin(&'static Builtin),
    /// A function supplied by the program using rex.
    Host(Arc<HostFn>),
}

/// The signature of a host function.
pub type HostFnImpl = dyn Fn(&[Value]) -> Result<Value, Error> + Send + Sync;

/// A function supplied by the program using rex.
pub struct HostFn {
    /// Its name, for error messages.
    pub name: String,
    /// The function.
    pub f: Box<HostFnImpl>,
}

/// An object: string keys in insertion order.
#[derive(Clone, Default)]
pub struct Object {
    entries: Vec<(Arc<str>, Value)>,
    index: HashMap<Arc<str>, usize>,
}

impl Object {
    /// An empty object.
    pub fn new() -> Object {
        Object::default()
    }

    /// The number of keys.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there are no keys.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The value of `key`.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.index.get(key).map(|&i| &self.entries[i].1)
    }

    /// Whether `key` is present.
    pub fn contains_key(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }

    /// Set `key`, keeping its position if it exists. Returns whether the
    /// key already existed.
    pub fn insert(&mut self, key: Arc<str>, value: Value) -> bool {
        if let Some(&i) = self.index.get(&key) {
            self.entries[i].1 = value;
            true
        } else {
            self.index.insert(key.clone(), self.entries.len());
            self.entries.push((key, value));
            false
        }
    }

    /// The entries in order.
    pub fn iter(&self) -> impl Iterator<Item = (&Arc<str>, &Value)> {
        self.entries.iter().map(|(k, v)| (k, v))
    }

    /// The keys in order.
    pub fn keys(&self) -> impl Iterator<Item = &Arc<str>> {
        self.entries.iter().map(|(k, _)| k)
    }
}

impl FromIterator<(Arc<str>, Value)> for Object {
    fn from_iter<T: IntoIterator<Item = (Arc<str>, Value)>>(iter: T) -> Self {
        let mut o = Object::new();
        for (k, v) in iter {
            o.insert(k, v);
        }
        o
    }
}

impl Value {
    /// The type name, as `type()` returns it.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Str(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
            Value::Func(_) => "function",
        }
    }

    /// A string value.
    pub fn str(s: impl AsRef<str>) -> Value {
        Value::Str(Arc::from(s.as_ref()))
    }

    /// An array value.
    pub fn array(v: Vec<Value>) -> Value {
        Value::Array(Arc::new(v))
    }

    /// An object value.
    pub fn object(o: Object) -> Value {
        Value::Object(Arc::new(o))
    }

    /// The value as compact JSON text, as `to_json()` writes it. A
    /// function, or a float that is not finite, is the error
    /// `rex.value.json`.
    pub fn to_json(&self) -> Result<String, Error> {
        let mut out = String::new();
        super::json::write(self, &mut out)?;
        Ok(out)
    }

    /// A value from JSON text, as `from_json()` reads it: objects keep
    /// their keys' order, and integers that fit an `int` are ints. Text
    /// that is not JSON, or nests deeper than `max_depth`, is an error
    /// (`rex.value.json`, `rex.limit.nesting`).
    pub fn from_json(text: &str, max_depth: u32) -> Result<Value, Error> {
        super::json::parse(text, max_depth)
    }

    /// Deep equality, as `==` defines it. Comparing functions is an
    /// error.
    pub fn equals(&self, other: &Value) -> Result<bool, Error> {
        Ok(match (self, other) {
            (Value::Null, Value::Null) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a == b,
            (Value::Int(a), Value::Float(b)) | (Value::Float(b), Value::Int(a)) => {
                cmp_int_float(*a, *b) == Some(std::cmp::Ordering::Equal)
            }
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Array(a), Value::Array(b)) => {
                if a.len() != b.len() {
                    return Ok(false);
                }
                for (x, y) in a.iter().zip(b.iter()) {
                    if !x.equals(y)? {
                        return Ok(false);
                    }
                }
                true
            }
            (Value::Object(a), Value::Object(b)) => {
                if a.len() != b.len() {
                    return Ok(false);
                }
                for (k, x) in a.iter() {
                    match b.get(k) {
                        Some(y) if x.equals(y)? => {}
                        _ => return Ok(false),
                    }
                }
                true
            }
            (Value::Func(_), _) | (_, Value::Func(_)) => {
                return Err(Error::new(
                    code::TYPE_OPERAND,
                    "functions cannot be compared",
                ));
            }
            _ => false,
        })
    }
}

/// Compare an int and a float exactly. `None` if the float is `nan`.
pub fn cmp_int_float(i: i64, f: f64) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    if f.is_nan() {
        return None;
    }
    if f >= 9_223_372_036_854_775_808.0 {
        return Some(Ordering::Less);
    }
    if f < -9_223_372_036_854_775_808.0 {
        return Some(Ordering::Greater);
    }
    let t = f.trunc();
    let ti = t as i64;
    match i.cmp(&ti) {
        Ordering::Equal => {
            let frac = f - t;
            Some(if frac > 0.0 {
                Ordering::Less
            } else if frac < 0.0 {
                Ordering::Greater
            } else {
                Ordering::Equal
            })
        }
        o => Some(o),
    }
}

/// Format a float as rex writes it: the shortest text that reads back as
/// the same float, always with a `.` or an exponent; `nan`, `inf`, `-inf`.
pub fn format_float(f: f64) -> String {
    if f.is_nan() {
        "nan".into()
    } else if f.is_infinite() {
        if f > 0.0 { "inf".into() } else { "-inf".into() }
    } else {
        format!("{f:?}")
    }
}

/// Quote a string as a rex (and JSON) string literal.
pub fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

impl fmt::Display for Value {
    /// The value as rex source text (functions as `<function name>`).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Null => f.write_str("null"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => f.write_str(&format_float(*x)),
            Value::Str(s) => {
                let mut out = String::new();
                quote(s, &mut out);
                f.write_str(&out)
            }
            Value::Array(a) => {
                f.write_str("[")?;
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{v}")?;
                }
                f.write_str("]")
            }
            Value::Object(o) => {
                f.write_str("{")?;
                for (i, (k, v)) in o.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    let mut key = String::new();
                    quote(k, &mut key);
                    write!(f, "{key}: {v}")?;
                }
                f.write_str("}")
            }
            Value::Func(func) => write!(f, "<function {}>", func.name()),
        }
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Func {
    /// The function's name, for messages: its `const` name, `fn at L:C`,
    /// or the built-in's name.
    pub fn name(&self) -> String {
        match self {
            Func::Closure(c) => c.display_name(),
            Func::Builtin(b) => b.name.to_string(),
            Func::Host(h) => h.name.clone(),
        }
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Value {
        Value::Bool(b)
    }
}
impl From<i64> for Value {
    fn from(i: i64) -> Value {
        Value::Int(i)
    }
}
impl From<f64> for Value {
    fn from(f: f64) -> Value {
        Value::Float(f)
    }
}
impl From<&str> for Value {
    fn from(s: &str) -> Value {
        Value::str(s)
    }
}
impl From<String> for Value {
    fn from(s: String) -> Value {
        Value::Str(Arc::from(s))
    }
}
impl From<Vec<Value>> for Value {
    fn from(v: Vec<Value>) -> Value {
        Value::array(v)
    }
}
impl From<Object> for Value {
    fn from(o: Object) -> Value {
        Value::object(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip() {
        let v = Value::from_json(r#"{"b":[1,2.5,"x",null,true],"a":{}}"#, 16).unwrap();
        assert_eq!(
            v.to_json().unwrap(),
            r#"{"b":[1,2.5,"x",null,true],"a":{}}"#
        );
        assert_eq!(
            v.to_string(),
            r#"{"b": [1, 2.5, "x", null, true], "a": {}}"#
        );
        assert_eq!(
            Value::from_json("[[[1]]]", 2).unwrap_err().code,
            "rex.limit.nesting"
        );
        assert_eq!(
            Value::from_json("{nope", 16).unwrap_err().code,
            "rex.value.json"
        );
        assert_eq!(
            Value::Float(f64::NAN).to_json().unwrap_err().code,
            "rex.value.json"
        );
    }
}
