//! REX, the rata expression language: evaluating a program to JSON, and
//! rendering a TOML template, as `rata install` does. The synchronous
//! calls run on the calling thread (REX is computation, bounded by the
//! `steps` limit, plus the file reads `glob` and `include` make); the
//! `_async` ones on Node's thread pool.

use napi::bindgen_prelude::AsyncTask;
use napi_derive::napi;
use rata_rs::rex::{Env, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::{Blocking, Fail, blocking, fail};

/// The limits `set_limit` takes, by name.
const LIMITS: [&str; 7] = [
    "depth",
    "nesting",
    "steps",
    "string_bytes",
    "entries",
    "regex_bytes",
    "include_depth",
];

type Shared = Arc<Mutex<Env>>;

fn lock(env: &Shared) -> MutexGuard<'_, Env> {
    env.lock().unwrap_or_else(|e| e.into_inner())
}

fn eval_json(env: &Shared, text: &str, source: &str) -> Result<String, Fail> {
    let v = lock(env).eval(text, source)?;
    Ok(v.to_json()?)
}

fn render(env: &Shared, text: &str, source: &str) -> Result<String, Fail> {
    let env = lock(env);
    let src = rata_rs::rex::Source::new(source, text);
    Ok(rata_rs::rex::template::render_toml(&env, &src)?)
}

/// A REX environment: the built-in functions, and the names a program
/// sets or defines.
#[napi]
pub struct RexEnv {
    env: Shared,
}

impl Default for RexEnv {
    fn default() -> Self {
        Self::new()
    }
}

#[napi]
impl RexEnv {
    #[napi(constructor)]
    pub fn new() -> RexEnv {
        RexEnv {
            env: Arc::new(Mutex::new(Env::new())),
        }
    }

    /// Give `name` the value `json` (JSON text).
    #[napi]
    pub fn set_json(&self, name: String, json: String) -> napi::Result<()> {
        let mut env = lock(&self.env);
        let v = Value::from_json(&json, env.limits().nesting).map_err(Fail::from)?;
        env.set(&name, v);
        Ok(())
    }

    /// Evaluate a program and keep the names it defines at its top level.
    #[napi]
    pub fn define(&self, text: String, source: String) -> napi::Result<()> {
        lock(&self.env).define(&text, &source).map_err(Fail::from)?;
        Ok(())
    }

    /// Evaluate a program: its value as compact JSON text.
    #[napi]
    pub fn eval_json(&self, text: String, source: String) -> napi::Result<String> {
        Ok(eval_json(&self.env, &text, &source)?)
    }

    /// `eval_json` on Node's thread pool.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn eval_json_async(&self, text: String, source: String) -> AsyncTask<Blocking<String>> {
        let env = self.env.clone();
        blocking(move || eval_json(&env, &text, &source))
    }

    /// Render a TOML template.
    #[napi]
    pub fn render(&self, text: String, source: String) -> napi::Result<String> {
        Ok(render(&self.env, &text, &source)?)
    }

    /// `render` on Node's thread pool.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn render_async(&self, text: String, source: String) -> AsyncTask<Blocking<String>> {
        let env = self.env.clone();
        blocking(move || render(&env, &text, &source))
    }

    /// Turn file access on, from `root` (an absolute folder), or off.
    #[napi]
    pub fn set_file_root(&self, root: Option<String>) -> napi::Result<()> {
        let root = root.map(PathBuf::from);
        if let Some(r) = &root
            && !r.is_absolute()
        {
            return Err(fail(
                "invalid_argument",
                format!("the file root must be absolute: {}", r.display()),
            )
            .into());
        }
        lock(&self.env).set_file_root(root);
        Ok(())
    }

    #[napi]
    pub fn file_root(&self) -> Option<String> {
        lock(&self.env)
            .file_root()
            .map(|p| p.to_string_lossy().into_owned())
    }

    #[napi]
    pub fn set_system_functions(&self, on: bool) {
        lock(&self.env).set_system_functions(on);
    }

    /// Change a limit, by name. `value` must be a whole number of at least
    /// 0 and at most 2^53 - 1.
    #[napi]
    pub fn set_limit(&self, name: String, value: f64) -> napi::Result<()> {
        let too_big = || {
            fail(
                "invalid_argument",
                format!("{value} is out of range for {name}"),
            )
        };
        if !(value.is_finite()
            && value >= 0.0
            && value.fract() == 0.0
            && value < 9.007_199_254_740_992e15)
        {
            return Err(too_big().into());
        }
        let n = value as u64;
        let mut env = lock(&self.env);
        let l = env.limits_mut();
        let u32v = || u32::try_from(n).map_err(|_| too_big());
        let usizev = || usize::try_from(n).map_err(|_| too_big());
        match name.as_str() {
            "depth" => l.depth = u32v()?,
            "nesting" => l.nesting = u32v()?,
            "steps" => l.steps = n,
            "string_bytes" => l.string_bytes = usizev()?,
            "entries" => l.entries = usizev()?,
            "regex_bytes" => l.regex_bytes = usizev()?,
            "include_depth" => l.include_depth = u32v()?,
            _ => {
                return Err(fail(
                    "invalid_argument",
                    format!("no limit {name:?} (one of: {})", LIMITS.join(", ")),
                )
                .into());
            }
        }
        Ok(())
    }

    /// Every limit, by name, as JSON text.
    #[napi]
    pub fn limits(&self) -> String {
        let env = lock(&self.env);
        let l = env.limits();
        serde_json::json!({
            "depth": l.depth,
            "nesting": l.nesting,
            "steps": l.steps,
            "string_bytes": l.string_bytes,
            "entries": l.entries,
            "regex_bytes": l.regex_bytes,
            "include_depth": l.include_depth,
        })
        .to_string()
    }
}
