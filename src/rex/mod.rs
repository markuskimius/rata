//! rex: the rata expression language.
//!
//! The language is described in Part II of the book, `docs/rex/`, with
//! the built-ins in `docs/reference/rex-functions.md`; the design is in
//! `docs/design/rex.md`.
//!
//! ```
//! use rata::rex::{Env, Value};
//!
//! let mut env = Env::new();
//! env.define("const base = 8080; const port = fn(n) { base + n };", "defs")
//!     .unwrap();
//! let v = env.eval("port(1)", "expr").unwrap();
//! assert_eq!(v.to_string(), "8081");
//! ```
//!
//! Every program is parsed and checked before any of it runs, so syntax
//! errors and unknown names are reported without evaluating anything.
//! Evaluation runs on a thread of its own with a large stack, so deeply
//! nested code reaches a [`Limits`] error rather than overflowing the
//! caller's stack.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod ast;
pub mod builtins;
pub mod error;
mod eval;
mod json;
mod lex;
mod parse;
mod resolve;
pub mod source;
pub mod template;
pub mod value;

pub use error::{Error, Location, Result, TraceEntry};
pub use eval::Closure;
pub use source::{Source, Span};
pub use value::{Func, HostFn, Object, Value};

use eval::{Globals, Interp};
use resolve::Names;

/// Resource limits. Reaching one is an ordinary `rex.limit.*` error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// How deep function calls may nest.
    pub depth: u32,
    /// How deep expressions may nest in the source (and in `from_json`).
    pub nesting: u32,
    /// How many evaluation steps one run may take.
    pub steps: u64,
    /// The longest string, in bytes.
    pub string_bytes: usize,
    /// The most entries in an array or object.
    pub entries: usize,
    /// The largest compiled regex, in bytes.
    pub regex_bytes: usize,
    /// How deep template `include`s may nest.
    pub include_depth: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            depth: 256,
            nesting: 256,
            steps: 10_000_000,
            string_bytes: 16 * 1024 * 1024,
            entries: 1_000_000,
            regex_bytes: 1024 * 1024,
            include_depth: 16,
        }
    }
}

/// Makes the environment an included template is rendered in, from the
/// including template's environment and the included file's path as
/// written. See [`Env::set_include_env`].
pub type IncludeEnvFn = dyn Fn(&Env, &str) -> Env + Send + Sync;

/// An environment: the built-ins, names set by the program using rex,
/// and names defined with [`Env::define`].
#[derive(Clone)]
pub struct Env {
    names: HashMap<Arc<str>, Value>,
    defined: HashSet<Arc<str>>,
    limits: Limits,
    system: bool,
    file_root: Option<Arc<Path>>,
    include_env: Option<Arc<IncludeEnvFn>>,
}

impl Default for Env {
    fn default() -> Self {
        Env::new()
    }
}

impl std::fmt::Debug for Env {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut names: Vec<_> = self.names.keys().collect();
        names.sort();
        f.debug_struct("Env")
            .field("names", &names)
            .field("limits", &self.limits)
            .field("system", &self.system)
            .field("file_root", &self.file_root)
            .finish()
    }
}

impl Globals for Env {
    fn get(&self, name: &str) -> Option<Value> {
        if let Some(v) = self.names.get(name) {
            return Some(v.clone());
        }
        builtins::by_name()
            .get(name)
            .filter(|b| self.system || !b.system)
            .map(|b| Value::Func(Func::Builtin(b)))
    }

    fn file_root(&self) -> Option<&Path> {
        self.file_root.as_deref()
    }
}

impl Names for Env {
    fn has(&self, name: &str) -> bool {
        Globals::get(self, name).is_some()
    }

    fn all(&self) -> Vec<Arc<str>> {
        self.names
            .keys()
            .cloned()
            .chain(
                builtins::BUILTINS
                    .iter()
                    .filter(|b| self.system || !b.system)
                    .map(|b| Arc::from(b.name)),
            )
            .collect()
    }

    fn is_builtin(&self, name: &str) -> bool {
        !self.names.contains_key(name)
            && builtins::by_name()
                .get(name)
                .is_some_and(|b| self.system || !b.system)
    }

    fn is_defined_here(&self, name: &str) -> bool {
        self.defined.contains(name)
    }
}

/// A parsed and checked program, ready to run in the [`Env`] it was
/// compiled for.
pub struct Program {
    source: Arc<Source>,
    expr: ast::Expr,
    nslots: usize,
    top_names: Vec<(Arc<str>, u32)>,
}

impl Program {
    /// The source.
    pub fn source(&self) -> &Arc<Source> {
        &self.source
    }

    /// The names the program defines at its top level.
    pub fn defined_names(&self) -> impl Iterator<Item = &str> {
        self.top_names.iter().map(|(n, _)| &**n)
    }
}

impl Env {
    /// An environment with the built-ins and default limits.
    pub fn new() -> Env {
        Env {
            names: HashMap::new(),
            defined: HashSet::new(),
            limits: Limits::default(),
            system: true,
            file_root: None,
            include_env: None,
        }
    }

    /// Turn file access on or off. With a root directory, `glob()` and
    /// the template statement `include` work, and relative paths start
    /// from `root`; without one (the default) they are `rex.io.disabled`
    /// errors.
    pub fn set_file_root(&mut self, root: Option<PathBuf>) {
        self.file_root = root.map(Arc::from);
    }

    /// The file root, if file access is on.
    pub fn file_root(&self) -> Option<&Path> {
        self.file_root.as_deref()
    }

    /// Set how the environment of an included template is made. By
    /// default it is a copy of the including template's environment (the
    /// names a template defines are never passed on).
    pub fn set_include_env(&mut self, f: impl Fn(&Env, &str) -> Env + Send + Sync + 'static) {
        self.include_env = Some(Arc::new(f));
    }

    /// The environment for a template included as `path`.
    pub fn include_env(&self, path: &str) -> Env {
        match &self.include_env {
            Some(f) => {
                let mut e = f(self, path);
                if e.include_env.is_none() {
                    e.include_env = Some(f.clone());
                }
                e
            }
            None => self.clone(),
        }
    }

    /// The limits.
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// The limits, to change.
    pub fn limits_mut(&mut self) -> &mut Limits {
        &mut self.limits
    }

    /// Turn the system functions (`env`, `os`, `arch`, `hostname`,
    /// `cpus`) on or off. They are on by default.
    pub fn set_system_functions(&mut self, on: bool) {
        self.system = on;
    }

    /// Set a name to a value, replacing any earlier value. Programs may
    /// read it, and may hide it with a `const` of their own.
    pub fn set(&mut self, name: &str, value: Value) {
        self.names.insert(Arc::from(name), value);
    }

    /// The value of a name.
    pub fn get(&self, name: &str) -> Option<Value> {
        Globals::get(self, name)
    }

    /// Register a host function. A dotted name such as `mypkg.lookup`
    /// makes (or extends) an object `mypkg` holding the function
    /// `lookup`.
    pub fn register(
        &mut self,
        name: &str,
        f: impl Fn(&[Value]) -> Result<Value> + Send + Sync + 'static,
    ) {
        let func = Value::Func(Func::Host(Arc::new(HostFn {
            name: name.to_string(),
            f: Box::new(f),
        })));
        let parts: Vec<&str> = name.split('.').collect();
        let (first, rest) = parts.split_first().expect("split gives at least one part");
        let current = self.names.get(*first).cloned();
        let v = Self::insert_path(current, rest, func);
        self.names.insert(Arc::from(*first), v);
    }

    fn insert_path(current: Option<Value>, path: &[&str], leaf: Value) -> Value {
        let Some((key, rest)) = path.split_first() else {
            return leaf;
        };
        let mut obj = match current {
            Some(Value::Object(o)) => (*o).clone(),
            _ => Object::new(),
        };
        let child = obj.get(key).cloned();
        obj.insert(Arc::from(*key), Self::insert_path(child, rest, leaf));
        Value::object(obj)
    }

    /// Parse and check a program.
    pub fn compile(&self, text: &str, source_name: &str) -> Result<Program> {
        self.compile_source(Source::new(source_name, text))
    }

    /// Parse and check a program from a [`Source`].
    pub fn compile_source(&self, source: Arc<Source>) -> Result<Program> {
        self.compile_inner(source, false)
    }

    fn compile_inner(&self, source: Arc<Source>, defining: bool) -> Result<Program> {
        eval::run(|| {
            let mut expr = parse::parse_program(&source, self.limits.nesting)?;
            let r = resolve::resolve(&source, &mut expr, self, defining)?;
            Ok(Program {
                source,
                expr,
                nslots: r.nslots,
                top_names: r.top_names,
            })
        })
    }

    /// Run a compiled program and return its value.
    pub fn run(&self, program: &Program) -> Result<Value> {
        Ok(self.run_frame(program)?.0)
    }

    fn run_frame(&self, program: &Program) -> Result<(Value, Arc<eval::Frame>)> {
        eval::run(|| {
            let mut interp = Interp::new(self, self.limits, program.source.clone());
            interp.eval_program(&program.expr, program.nslots)
        })
    }

    /// Evaluate a program. Its `const`s are local to it.
    pub fn eval(&self, text: &str, source_name: &str) -> Result<Value> {
        let p = self.compile(text, source_name)?;
        self.run(&p)
    }

    /// Evaluate a program and keep the names it defines at its top level,
    /// for later programs. Returns the program's value. Defining a name
    /// that an earlier `define` defined is an error.
    pub fn define(&mut self, text: &str, source_name: &str) -> Result<Value> {
        let p = self.compile_inner(Source::new(source_name, text), true)?;
        self.define_program(&p)
    }

    fn define_program(&mut self, program: &Program) -> Result<Value> {
        let (v, frame) = self.run_frame(program)?;
        for (name, slot) in &program.top_names {
            if let Some(val) = frame.get(*slot) {
                self.names.insert(name.clone(), val.clone());
                self.defined.insert(name.clone());
            }
        }
        Ok(v)
    }
}

#[cfg(test)]
mod tests;
