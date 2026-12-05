//! The evaluator.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::Limits;
use super::ast::*;
use super::builtins::Builtin;
use super::error::{Error, Location, Result, TraceEntry, code};
use super::source::{Source, Span};
use super::value::{Func, Object, Value, cmp_int_float};

/// How deep Rust-level evaluation may recurse, whatever the limits say.
/// Evaluation runs on a thread with a large stack (see `run`), so this is
/// far below what would overflow it.
const MAX_NEST: u32 = 20_000;

/// The stack size of the evaluation thread.
const STACK_SIZE: usize = 256 * 1024 * 1024;

/// Run `f` on a thread with a large stack, so deep evaluation cannot
/// overflow the caller's stack.
pub fn run<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    if cfg!(target_family = "wasm") {
        return f();
    }
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .name("rex".into())
            .stack_size(STACK_SIZE)
            .spawn_scoped(s, f)
            .expect("cannot start the rex evaluation thread")
            .join()
            .unwrap_or_else(|p| std::panic::resume_unwind(p))
    })
}

/// A frame: the slots of one program or function call.
pub struct Frame {
    slots: Box<[OnceLock<Value>]>,
    parent: Option<Arc<Frame>>,
}

impl Frame {
    /// A frame with `n` empty slots.
    pub fn new(n: usize, parent: Option<Arc<Frame>>) -> Arc<Frame> {
        Arc::new(Frame {
            slots: (0..n).map(|_| OnceLock::new()).collect(),
            parent,
        })
    }

    /// The value in slot `i`, if set.
    pub fn get(&self, i: u32) -> Option<&Value> {
        self.slots.get(i as usize).and_then(|s| s.get())
    }

    fn set(&self, i: u32, v: Value) {
        if let Some(s) = self.slots.get(i as usize) {
            let _ = s.set(v);
        }
    }
}

/// A function written in rex, with the frame it was defined in.
pub struct Closure {
    def: Arc<FnDef>,
    frame: Arc<Frame>,
    source: Arc<Source>,
}

impl Closure {
    /// The name for messages: `fn name`, or `fn at L:C`.
    pub fn display_name(&self) -> String {
        match &self.def.name {
            Some(n) => format!("fn {n}"),
            None => {
                let (l, c) = self.source.line_col(self.def.span.start);
                format!("fn at {l}:{c}")
            }
        }
    }

    fn defined_at(&self) -> String {
        Location::new(&self.source, self.def.span).to_string()
    }
}

/// Names visible from outside a program, with their values.
pub trait Globals: Sync {
    /// The value of `name`.
    fn get(&self, name: &str) -> Option<Value>;

    /// The directory relative file paths start from, if file access is
    /// on.
    fn file_root(&self) -> Option<&std::path::Path> {
        None
    }
}

/// The evaluator's state for one run.
pub struct Interp<'g> {
    globals: &'g dyn Globals,
    /// The limits in force.
    pub limits: Limits,
    steps: u64,
    calls: u32,
    nest: u32,
    source: Arc<Source>,
    call_span: Span,
    regexes: HashMap<String, Arc<regex::Regex>>,
}

fn type_err(msg: impl Into<String>) -> Error {
    Error::new(code::TYPE_OPERAND, msg)
}

impl<'g> Interp<'g> {
    /// A new evaluator.
    /// The directory relative file paths start from, if file access is
    /// on.
    pub fn file_root(&self) -> Option<&std::path::Path> {
        self.globals.file_root()
    }

    pub fn new(globals: &'g dyn Globals, limits: Limits, source: Arc<Source>) -> Interp<'g> {
        Interp {
            globals,
            limits,
            steps: 0,
            calls: 0,
            nest: 0,
            source,
            call_span: Span::default(),
            regexes: HashMap::new(),
        }
    }

    /// Switch to another source (for the next program to evaluate).
    pub fn set_source(&mut self, source: Arc<Source>) {
        self.source = source;
    }

    /// The globals.
    pub fn globals(&self) -> &'g dyn Globals {
        self.globals
    }

    fn at(&self, e: Error, span: Span) -> Error {
        e.at(&self.source, span)
    }

    /// Check a string's size against the limit.
    pub fn check_str(&self, len: usize) -> Result<()> {
        if len > self.limits.string_bytes {
            return Err(Error::new(
                code::LIMIT_SIZE,
                format!(
                    "a string would be longer than the limit of {} bytes",
                    self.limits.string_bytes
                ),
            ));
        }
        Ok(())
    }

    /// Check an array's or object's size against the limit.
    pub fn check_len(&self, len: usize) -> Result<()> {
        if len > self.limits.entries {
            return Err(Error::new(
                code::LIMIT_SIZE,
                format!(
                    "an array or object would have more than the limit of {} entries",
                    self.limits.entries
                ),
            ));
        }
        Ok(())
    }

    /// Count one step.
    pub fn step(&mut self) -> Result<()> {
        self.steps += 1;
        if self.steps > self.limits.steps {
            return Err(Error::new(
                code::LIMIT_STEPS,
                format!(
                    "evaluation took more than the limit of {} steps",
                    self.limits.steps
                ),
            ));
        }
        Ok(())
    }

    /// A compiled regex, cached.
    pub fn regex(&mut self, pattern: &str) -> Result<Arc<regex::Regex>> {
        if let Some(r) = self.regexes.get(pattern) {
            return Ok(r.clone());
        }
        let r = regex::RegexBuilder::new(pattern)
            .size_limit(self.limits.regex_bytes)
            .build()
            .map_err(|e| match e {
                regex::Error::CompiledTooBig(n) => Error::new(
                    code::LIMIT_REGEX,
                    format!("the regex is larger than the limit of {n} bytes when compiled"),
                ),
                e => Error::new(code::VALUE_REGEX, format!("invalid regex: {e}")),
            })?;
        let r = Arc::new(r);
        self.regexes.insert(pattern.to_string(), r.clone());
        Ok(r)
    }

    /// Evaluate a program's expression in a new frame with `nslots`
    /// slots. Returns the value and the frame.
    pub fn eval_program(&mut self, e: &Expr, nslots: usize) -> Result<(Value, Arc<Frame>)> {
        let frame = Frame::new(nslots, None);
        let v = self.eval(e, &frame)?;
        Ok((v, frame))
    }

    /// Bind `pattern` to `value` in a new frame with `nslots` slots
    /// (a template `for` pass).
    pub fn bind_new_frame(
        &mut self,
        pattern: &Pattern,
        value: Value,
        nslots: usize,
    ) -> Result<Arc<Frame>> {
        let frame = Frame::new(nslots, None);
        self.bind(pattern, value, &frame)?;
        Ok(frame)
    }

    /// Evaluate `e` in `frame`.
    pub fn eval(&mut self, e: &Expr, frame: &Arc<Frame>) -> Result<Value> {
        self.step().map_err(|err| self.at(err, e.span))?;
        self.nest += 1;
        if self.nest > MAX_NEST {
            self.nest -= 1;
            return Err(self.at(
                Error::new(code::LIMIT_DEPTH, "evaluation is nested too deeply"),
                e.span,
            ));
        }
        let r = self.eval_inner(e, frame);
        self.nest -= 1;
        r
    }

    fn eval_inner(&mut self, e: &Expr, frame: &Arc<Frame>) -> Result<Value> {
        match &e.kind {
            ExprKind::Lit(v) => Ok(v.clone()),
            ExprKind::MinIntMagnitude => Err(self.at(
                Error::new(code::SYNTAX_NUMBER, "this int does not fit in 64 bits"),
                e.span,
            )),
            ExprKind::Name(n) => self.read_name(n, e.span, frame),
            ExprKind::Array(elems) => {
                let v = self.eval_elems(elems, frame)?;
                Ok(Value::array(v))
            }
            ExprKind::Object(entries) => self.eval_object(entries, frame),
            ExprKind::Fn(def) => Ok(Value::Func(Func::Closure(Arc::new(Closure {
                def: def.clone(),
                frame: frame.clone(),
                source: self.source.clone(),
            })))),
            ExprKind::Const(p, v) => {
                let val = self.eval(v, frame)?;
                self.bind(p, val.clone(), frame)?;
                Ok(val)
            }
            ExprKind::Seq(xs) => {
                let mut last = Value::Null;
                for x in xs {
                    last = self.eval(x, frame)?;
                }
                Ok(last)
            }
            ExprKind::Cond(c, a, b) => {
                if self.condition(c, frame)? {
                    self.eval(a, frame)
                } else {
                    self.eval(b, frame)
                }
            }
            ExprKind::Coalesce(a, b) => {
                let v = self.eval(a, frame)?;
                if let Value::Null = v {
                    self.eval(b, frame)
                } else {
                    Ok(v)
                }
            }
            ExprKind::And(a, b) => {
                if self.condition(a, frame)? {
                    Ok(Value::Bool(self.condition(b, frame)?))
                } else {
                    Ok(Value::Bool(false))
                }
            }
            ExprKind::Or(a, b) => {
                if self.condition(a, frame)? {
                    Ok(Value::Bool(true))
                } else {
                    Ok(Value::Bool(self.condition(b, frame)?))
                }
            }
            ExprKind::Not(a) => Ok(Value::Bool(!self.condition(a, frame)?)),
            ExprKind::Neg(a) => {
                let v = self.eval(a, frame)?;
                match v {
                    Value::Int(i) => i.checked_neg().map(Value::Int).ok_or_else(|| {
                        self.at(Error::new(code::VALUE_OVERFLOW, "int overflow"), e.span)
                    }),
                    Value::Float(f) => Ok(Value::Float(-f)),
                    v => Err(self.at(type_err(format!("cannot negate {}", v.type_name())), e.span)),
                }
            }
            ExprKind::Binary(op, a, b) => {
                let l = self.eval(a, frame)?;
                let r = self.eval(b, frame)?;
                binary(*op, &l, &r, self).map_err(|err| self.at(err, e.span))
            }
            ExprKind::Chain(base, ops) => self.eval_chain(base, ops, frame),
        }
    }

    fn condition(&mut self, c: &Expr, frame: &Arc<Frame>) -> Result<bool> {
        match self.eval(c, frame)? {
            Value::Bool(b) => Ok(b),
            v => Err(self.at(
                Error::new(
                    code::TYPE_CONDITION,
                    format!("a condition must be true or false, not {}", v.type_name()),
                )
                .hint("compare explicitly, or use truthy(x)"),
                c.span,
            )),
        }
    }

    fn read_name(&self, n: &Name, span: Span, frame: &Arc<Frame>) -> Result<Value> {
        match n.slot {
            Slot::Local { up, index } => {
                let mut f = frame;
                for _ in 0..up {
                    f = f.parent.as_ref().expect("resolved frame depth");
                }
                f.get(index).cloned().ok_or_else(|| {
                    self.at(
                        Error::new(
                            code::NAME_UNINITIALIZED,
                            format!("`{}` is used before it has a value", n.name),
                        ),
                        span,
                    )
                })
            }
            Slot::Global | Slot::Unresolved => self.globals.get(&n.name).ok_or_else(|| {
                self.at(
                    Error::new(code::NAME_UNKNOWN, format!("`{}` is not defined", n.name)),
                    span,
                )
            }),
        }
    }

    fn eval_elems(&mut self, elems: &[Elem], frame: &Arc<Frame>) -> Result<Vec<Value>> {
        let mut out = Vec::with_capacity(elems.len());
        for el in elems {
            match el {
                Elem::Value(x) => out.push(self.eval(x, frame)?),
                Elem::Spread(x) => match self.eval(x, frame)? {
                    Value::Array(a) => out.extend(a.iter().cloned()),
                    v => {
                        return Err(self.at(
                            Error::new(
                                code::TYPE_SPREAD,
                                format!("only an array can be spread here, not {}", v.type_name()),
                            ),
                            x.span,
                        ));
                    }
                },
            }
            self.check_len(out.len())
                .map_err(|e| self.at(e, el_span(el)))?;
        }
        Ok(out)
    }

    fn eval_object(&mut self, entries: &[Entry], frame: &Arc<Frame>) -> Result<Value> {
        let mut o = Object::new();
        let mut explicit = std::collections::HashSet::new();
        for en in entries {
            match en {
                Entry::Pair(k, v) => {
                    let key = match self.eval(k, frame)? {
                        Value::Str(s) => s,
                        kv => {
                            return Err(self.at(
                                Error::new(
                                    code::TYPE_KEY,
                                    format!(
                                        "an object key must be a string, not {}",
                                        kv.type_name()
                                    ),
                                )
                                .hint("convert it with str()"),
                                k.span,
                            ));
                        }
                    };
                    if !explicit.insert(key.clone()) {
                        return Err(self.at(
                            Error::new(
                                code::VALUE_DUPLICATE,
                                format!("the key \"{key}\" appears twice"),
                            ),
                            k.span,
                        ));
                    }
                    let val = self.eval(v, frame)?;
                    o.insert(key, val);
                }
                Entry::Spread(x) => match self.eval(x, frame)? {
                    Value::Object(src) => {
                        for (k, v) in src.iter() {
                            o.insert(k.clone(), v.clone());
                        }
                    }
                    v => {
                        return Err(self.at(
                            Error::new(
                                code::TYPE_SPREAD,
                                format!("only an object can be spread here, not {}", v.type_name()),
                            ),
                            x.span,
                        ));
                    }
                },
            }
            self.check_len(o.len())
                .map_err(|e| self.at(e, entry_span(en)))?;
        }
        Ok(Value::object(o))
    }

    fn eval_chain(&mut self, base: &Expr, ops: &[PostOp], frame: &Arc<Frame>) -> Result<Value> {
        let mut v = self.eval(base, frame)?;
        for op in ops {
            match op {
                PostOp::Member {
                    key,
                    optional,
                    span,
                } => {
                    if *optional && matches!(v, Value::Null) {
                        return Ok(Value::Null);
                    }
                    match self.get_key(&v, key, *span)? {
                        Some(x) => v = x,
                        None if *optional => return Ok(Value::Null),
                        None => return Err(self.missing_key(&v, key, *span)),
                    }
                }
                PostOp::Index {
                    index,
                    default,
                    optional,
                    span,
                } => {
                    if *optional && matches!(v, Value::Null) {
                        return Ok(Value::Null);
                    }
                    let i = self.eval(index, frame)?;
                    let got = match (&v, &i) {
                        (Value::Array(a), Value::Int(n)) => {
                            let len = a.len() as i64;
                            let idx = if *n < 0 { len + n } else { *n };
                            if idx >= 0 && idx < len {
                                Some(a[idx as usize].clone())
                            } else {
                                None
                            }
                        }
                        (Value::Array(_), other) => {
                            return Err(self.at(
                                Error::new(
                                    code::TYPE_INDEX,
                                    format!(
                                        "an array index must be an int, not {}",
                                        other.type_name()
                                    ),
                                ),
                                index.span,
                            ));
                        }
                        (Value::Object(_), Value::Str(k)) => self.get_key(&v, k, *span)?,
                        (Value::Object(_), other) => {
                            return Err(self.at(
                                Error::new(
                                    code::TYPE_INDEX,
                                    format!(
                                        "an object key must be a string, not {}",
                                        other.type_name()
                                    ),
                                ),
                                index.span,
                            ));
                        }
                        _ => {
                            return Err(self.index_type_error(&v, *span));
                        }
                    };
                    match got {
                        Some(x) => v = x,
                        None => {
                            if let Some(d) = default {
                                v = self.eval(d, frame)?;
                            } else if *optional {
                                return Ok(Value::Null);
                            } else if let Value::Int(n) = i {
                                let len = if let Value::Array(a) = &v { a.len() } else { 0 };
                                return Err(self.at(
                                    Error::new(
                                        code::VALUE_INDEX,
                                        format!(
                                            "index {n} is out of range for an array of length {len}"
                                        ),
                                    ),
                                    *span,
                                ));
                            } else if let Value::Str(k) = &i {
                                return Err(self.missing_key(&v, k, *span));
                            }
                        }
                    }
                }
                PostOp::Call { args, span } => {
                    let argv = self.eval_elems(args, frame)?;
                    v = self.call(&v, argv, *span)?;
                }
            }
        }
        Ok(v)
    }

    fn index_type_error(&self, v: &Value, span: Span) -> Error {
        let msg = match v {
            Value::Null => "cannot read a key or index of null".to_string(),
            Value::Str(_) => "strings cannot be indexed".to_string(),
            v => format!("cannot read a key or index of {}", v.type_name()),
        };
        let mut e = Error::new(code::TYPE_INDEX, msg);
        match v {
            Value::Null => e = e.hint("use ?. to give null instead"),
            Value::Str(_) => e = e.hint("use slice(s, i, i + 1) or chars(s)"),
            _ => {}
        }
        self.at(e, span)
    }

    fn get_key(&self, v: &Value, key: &str, span: Span) -> Result<Option<Value>> {
        match v {
            Value::Object(o) => Ok(o.get(key).cloned()),
            v => Err(self.index_type_error(v, span)),
        }
    }

    fn missing_key(&self, _v: &Value, key: &str, span: Span) -> Error {
        self.at(
            Error::new(code::VALUE_KEY, format!("no key \"{key}\"")).hint(format!(
                "use [\"{key}\", default] or ?. if it may be missing"
            )),
            span,
        )
    }

    /// Call a function value.
    pub fn call(&mut self, f: &Value, args: Vec<Value>, span: Span) -> Result<Value> {
        let Value::Func(func) = f else {
            return Err(self.at(
                Error::new(
                    code::TYPE_CALL,
                    format!("cannot call {}; it is not a function", f.type_name()),
                ),
                span,
            ));
        };
        match func {
            Func::Closure(c) => self.call_closure(c, args, span),
            Func::Builtin(b) => self.call_builtin(b, &args, span),
            Func::Host(h) => (h.f)(&args).map_err(|e| self.at(e, span)),
        }
    }

    /// Call a function from a built-in, at the built-in's call site.
    pub fn callback(&mut self, f: &Value, args: Vec<Value>) -> Result<Value> {
        let span = self.call_span;
        self.call(f, args, span)
    }

    fn call_builtin(&mut self, b: &'static Builtin, args: &[Value], span: Span) -> Result<Value> {
        if args.len() < b.min || args.len() > b.max {
            let want = if b.min == b.max {
                format!("{} argument{}", b.min, if b.min == 1 { "" } else { "s" })
            } else if b.max == usize::MAX {
                format!("at least {} arguments", b.min)
            } else {
                format!("{} to {} arguments", b.min, b.max)
            };
            return Err(self.at(
                Error::new(
                    code::TYPE_ARGUMENTS,
                    format!("{} takes {want}, got {}", b.name, args.len()),
                ),
                span,
            ));
        }
        let saved = self.call_span;
        self.call_span = span;
        let r = (b.f)(self, args);
        self.call_span = saved;
        r.map_err(|e| self.at(e, span))
    }

    fn call_closure(&mut self, c: &Arc<Closure>, args: Vec<Value>, span: Span) -> Result<Value> {
        let def = &c.def;
        let required = def.params.iter().filter(|p| p.default.is_none()).count();
        if args.len() < required || (def.rest.is_none() && args.len() > def.params.len()) {
            let want = if def.rest.is_some() {
                format!("at least {required}")
            } else if required == def.params.len() {
                format!("{required}")
            } else {
                format!("{required} to {}", def.params.len())
            };
            return Err(self.at(
                Error::new(
                    code::TYPE_ARGUMENTS,
                    format!(
                        "{} takes {want} argument{}, got {}",
                        c.display_name(),
                        if want == "1" { "" } else { "s" },
                        args.len()
                    ),
                ),
                span,
            ));
        }
        self.calls += 1;
        if self.calls > self.limits.depth {
            self.calls -= 1;
            return Err(self.at(
                Error::new(
                    code::LIMIT_DEPTH,
                    format!(
                        "function calls are nested more than {} deep",
                        self.limits.depth
                    ),
                ),
                span,
            ));
        }
        let caller_source = std::mem::replace(&mut self.source, c.source.clone());
        let frame = Frame::new(def.nslots, Some(c.frame.clone()));
        let r = (|| {
            let mut args = args.into_iter();
            for p in &def.params {
                let v = match args.next() {
                    Some(v) => v,
                    None => self.eval(p.default.as_ref().expect("checked count"), &frame)?,
                };
                self.bind(&p.pattern, v, &frame)?;
            }
            if let Some(r) = &def.rest {
                let extra: Vec<Value> = args.collect();
                self.bind(r, Value::array(extra), &frame)?;
            }
            self.eval(&def.body, &frame)
        })();
        self.source = caller_source;
        self.calls -= 1;
        r.map_err(|mut e| {
            e.trace.push(TraceEntry {
                function: c.display_name(),
                defined_at: Some(c.defined_at()),
                called_from: Location::new(&self.source, span).to_string(),
            });
            e
        })
    }

    /// Bind a pattern to a value in `frame`.
    pub fn bind(&mut self, p: &Pattern, v: Value, frame: &Arc<Frame>) -> Result<()> {
        match p {
            Pattern::Bind(b) => {
                frame.set(b.slot, v);
                Ok(())
            }
            Pattern::Discard(_) => Ok(()),
            Pattern::Array { items, rest, span } => {
                let Value::Array(a) = v else {
                    return Err(self.at(
                        Error::new(
                            code::TYPE_PATTERN,
                            format!("an array pattern needs an array, not {}", v.type_name()),
                        ),
                        *span,
                    ));
                };
                for (i, item) in items.iter().enumerate() {
                    let x = match a.get(i) {
                        Some(x) => x.clone(),
                        None => match &item.default {
                            Some(d) => self.eval(d, frame)?,
                            None => {
                                return Err(self.at(
                                    Error::new(
                                        code::VALUE_PATTERN,
                                        format!(
                                            "the pattern needs at least {} elements, but the array has {}",
                                            i + 1,
                                            a.len()
                                        ),
                                    ),
                                    item.pattern.span(),
                                ));
                            }
                        },
                    };
                    self.bind(&item.pattern, x, frame)?;
                }
                match rest {
                    Rest::Exact if a.len() > items.len() => Err(self.at(
                        Error::new(
                            code::VALUE_PATTERN,
                            format!(
                                "the pattern has {} elements, but the array has {}",
                                items.len(),
                                a.len()
                            ),
                        )
                        .hint("add `...` to ignore the rest"),
                        *span,
                    )),
                    Rest::Exact | Rest::Ignore => Ok(()),
                    Rest::Bind(rp) => {
                        let extra = a.get(items.len()..).unwrap_or(&[]).to_vec();
                        self.bind(rp, Value::array(extra), frame)
                    }
                }
            }
            Pattern::Object {
                entries,
                rest,
                span,
            } => {
                let Value::Object(o) = v else {
                    return Err(self.at(
                        Error::new(
                            code::TYPE_PATTERN,
                            format!("an object pattern needs an object, not {}", v.type_name()),
                        ),
                        *span,
                    ));
                };
                let mut used = std::collections::HashSet::new();
                for en in entries {
                    let key = match self.eval(&en.key, frame)? {
                        Value::Str(s) => s,
                        kv => {
                            return Err(self.at(
                                Error::new(
                                    code::TYPE_KEY,
                                    format!(
                                        "an object key must be a string, not {}",
                                        kv.type_name()
                                    ),
                                ),
                                en.key.span,
                            ));
                        }
                    };
                    let x = match o.get(&key) {
                        Some(x) => x.clone(),
                        None => match &en.default {
                            Some(d) => self.eval(d, frame)?,
                            None => {
                                return Err(self.at(
                                    Error::new(
                                        code::VALUE_PATTERN,
                                        format!("the object has no key \"{key}\""),
                                    )
                                    .hint("give a default with `= value`"),
                                    en.key.span,
                                ));
                            }
                        },
                    };
                    used.insert(key);
                    self.bind(&en.pattern, x, frame)?;
                }
                match rest {
                    Rest::Exact => {
                        if let Some(k) = o.keys().find(|k| !used.contains(*k)) {
                            return Err(self.at(
                                Error::new(
                                    code::VALUE_PATTERN,
                                    format!(
                                        "the object has a key the pattern does not list: \"{k}\""
                                    ),
                                )
                                .hint("add `...` to ignore the other keys"),
                                *span,
                            ));
                        }
                        Ok(())
                    }
                    Rest::Ignore => Ok(()),
                    Rest::Bind(rp) => {
                        let extra: Object = o
                            .iter()
                            .filter(|(k, _)| !used.contains(*k))
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect();
                        self.bind(rp, Value::object(extra), frame)
                    }
                }
            }
        }
    }
}

fn el_span(el: &Elem) -> Span {
    match el {
        Elem::Value(x) | Elem::Spread(x) => x.span,
    }
}

fn entry_span(en: &Entry) -> Span {
    match en {
        Entry::Pair(k, v) => k.span.to(v.span),
        Entry::Spread(x) => x.span,
    }
}

/// Compare two values with `<` and friends. `None` if unordered (`nan`).
pub fn compare(l: &Value, r: &Value) -> Result<Option<std::cmp::Ordering>> {
    use std::cmp::Ordering;
    Ok(match (l, r) {
        (Value::Int(a), Value::Int(b)) => Some(a.cmp(b)),
        (Value::Float(a), Value::Float(b)) => a.partial_cmp(b),
        (Value::Int(a), Value::Float(b)) => cmp_int_float(*a, *b),
        (Value::Float(a), Value::Int(b)) => cmp_int_float(*b, *a).map(Ordering::reverse),
        (Value::Str(a), Value::Str(b)) => Some(a.cmp(b)),
        _ => {
            return Err(type_err(format!(
                "cannot compare {} and {}",
                l.type_name(),
                r.type_name()
            )));
        }
    })
}

fn overflow() -> Error {
    Error::new(code::VALUE_OVERFLOW, "int overflow")
}

fn div_zero(op: &str) -> Error {
    Error::new(code::VALUE_DIVISION, format!("int `{op}` by zero"))
        .hint("use a float to get inf or nan")
}

fn as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

/// Floor division for ints. `None` on division by zero or overflow.
fn int_floor_div(a: i64, b: i64) -> Option<i64> {
    let q = a.checked_div(b)?;
    if (a % b != 0) && ((a < 0) != (b < 0)) {
        Some(q - 1)
    } else {
        Some(q)
    }
}

fn int_floor_rem(a: i64, b: i64) -> i64 {
    let r = a.wrapping_rem(b);
    if r != 0 && ((r < 0) != (b < 0)) {
        r + b
    } else {
        r
    }
}

fn float_floor_rem(a: f64, b: f64) -> f64 {
    let r = a % b;
    if r != 0.0 && ((r < 0.0) != (b < 0.0)) {
        r + b
    } else {
        r
    }
}

/// Apply a binary operator.
pub fn binary(op: BinOp, l: &Value, r: &Value, interp: &Interp) -> Result<Value> {
    use Value::*;
    let mismatch = || {
        let verb = match op {
            BinOp::Add => "add",
            BinOp::Sub => "subtract",
            BinOp::Mul => "multiply",
            BinOp::Div | BinOp::FloorDiv => "divide",
            BinOp::Rem => "take the remainder of",
            BinOp::Pow => "raise",
            _ => "compare",
        };
        let mut e = type_err(format!(
            "cannot {verb} {} and {}",
            l.type_name(),
            r.type_name()
        ));
        if op == BinOp::Add && (matches!(l, Str(_)) || matches!(r, Str(_))) {
            e = e.hint("convert with str()");
        }
        e
    };
    match op {
        BinOp::Eq => return Ok(Bool(l.equals(r)?)),
        BinOp::Ne => return Ok(Bool(!l.equals(r)?)),
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            use std::cmp::Ordering::*;
            let o = compare(l, r)?;
            return Ok(Bool(match (op, o) {
                (_, None) => false,
                (BinOp::Lt, Some(o)) => o == Less,
                (BinOp::Le, Some(o)) => o != Greater,
                (BinOp::Gt, Some(o)) => o == Greater,
                (_, Some(o)) => o != Less,
            }));
        }
        _ => {}
    }
    match (op, l, r) {
        (BinOp::Add, Str(a), Str(b)) => {
            interp.check_str(a.len() + b.len())?;
            let mut s = String::with_capacity(a.len() + b.len());
            s.push_str(a);
            s.push_str(b);
            Ok(Value::from(s))
        }
        (BinOp::Add, Array(a), Array(b)) => {
            interp.check_len(a.len() + b.len())?;
            let mut v = Vec::with_capacity(a.len() + b.len());
            v.extend(a.iter().cloned());
            v.extend(b.iter().cloned());
            Ok(Value::array(v))
        }
        (_, Int(a), Int(b)) => {
            let (a, b) = (*a, *b);
            match op {
                BinOp::Add => a.checked_add(b).map(Int).ok_or_else(overflow),
                BinOp::Sub => a.checked_sub(b).map(Int).ok_or_else(overflow),
                BinOp::Mul => a.checked_mul(b).map(Int).ok_or_else(overflow),
                BinOp::Div => {
                    if b == 0 {
                        Err(div_zero("/"))
                    } else {
                        Ok(Float(a as f64 / b as f64))
                    }
                }
                BinOp::FloorDiv => {
                    if b == 0 {
                        Err(div_zero("//"))
                    } else {
                        int_floor_div(a, b).map(Int).ok_or_else(overflow)
                    }
                }
                BinOp::Rem => {
                    if b == 0 {
                        Err(div_zero("%"))
                    } else {
                        Ok(Int(int_floor_rem(a, b)))
                    }
                }
                BinOp::Pow => {
                    if b < 0 {
                        Err(Error::new(
                            code::VALUE_ARGUMENT,
                            "an int raised to a negative int power",
                        )
                        .hint(format!("use a float: {a}.0 ** {b}")))
                    } else {
                        let e = u32::try_from(b).unwrap_or(u32::MAX);
                        match a {
                            0 | 1 => Ok(Int(if b == 0 { 1 } else { a })),
                            -1 => Ok(Int(if b % 2 == 0 { 1 } else { -1 })),
                            _ => a.checked_pow(e).map(Int).ok_or_else(overflow),
                        }
                    }
                }
                _ => unreachable!(),
            }
        }
        (_, Int(_) | Float(_), Int(_) | Float(_)) => {
            let (a, b) = (as_f64(l).unwrap(), as_f64(r).unwrap());
            Ok(Float(match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                BinOp::Div => a / b,
                BinOp::FloorDiv => (a / b).floor(),
                BinOp::Rem => float_floor_rem(a, b),
                BinOp::Pow => a.powf(b),
                _ => unreachable!(),
            }))
        }
        _ => Err(mismatch()),
    }
}
