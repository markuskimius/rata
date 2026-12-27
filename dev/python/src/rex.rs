//! REX, the rata expression language: evaluating a program to JSON, and
//! rendering a TOML template, as `rata install` does.

use pyo3::prelude::*;
use rata_rs::rex::{Env, Value};
use std::path::PathBuf;
use std::sync::Mutex;

use crate::{Fail, fail};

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

/// A REX environment: the built-in functions, and the names a program
/// sets or defines.
#[pyclass(frozen, module = "rata._rata")]
pub struct RexEnv {
    env: Mutex<Env>,
}

impl RexEnv {
    fn env(&self) -> std::sync::MutexGuard<'_, Env> {
        self.env.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[pymethods]
impl RexEnv {
    #[new]
    fn new() -> RexEnv {
        RexEnv {
            env: Mutex::new(Env::new()),
        }
    }

    /// Give `name` the value `json` (JSON text).
    fn set_json(&self, name: &str, json: &str) -> PyResult<()> {
        let mut env = self.env();
        let v = Value::from_json(json, env.limits().nesting).map_err(Fail::from)?;
        env.set(name, v);
        Ok(())
    }

    /// Evaluate a program and keep the names it defines at its top level.
    fn define(&self, py: Python<'_>, text: &str, source: &str) -> PyResult<()> {
        Ok(py.detach(|| -> Result<(), Fail> {
            self.env().define(text, source)?;
            Ok(())
        })?)
    }

    /// Evaluate a program: its value as compact JSON text.
    fn eval_json(&self, py: Python<'_>, text: &str, source: &str) -> PyResult<String> {
        Ok(py.detach(|| -> Result<String, Fail> {
            let v = self.env().eval(text, source)?;
            Ok(v.to_json()?)
        })?)
    }

    /// Render a TOML template.
    fn render(&self, py: Python<'_>, text: &str, source: &str) -> PyResult<String> {
        Ok(py.detach(|| -> Result<String, Fail> {
            let env = self.env();
            let src = rata_rs::rex::Source::new(source, text);
            Ok(rata_rs::rex::template::render_toml(&env, &src)?)
        })?)
    }

    /// Turn file access on, from `root` (an absolute folder), or off.
    #[pyo3(signature = (root=None))]
    fn set_file_root(&self, root: Option<PathBuf>) -> PyResult<()> {
        if let Some(r) = &root
            && !r.is_absolute()
        {
            return Err(fail(
                "invalid_argument",
                format!("the file root must be absolute: {}", r.display()),
            )
            .into());
        }
        self.env().set_file_root(root);
        Ok(())
    }

    fn file_root(&self) -> Option<String> {
        self.env()
            .file_root()
            .map(|p| p.to_string_lossy().into_owned())
    }

    fn set_system_functions(&self, on: bool) {
        self.env().set_system_functions(on);
    }

    /// Change a limit, by name.
    fn set_limit(&self, name: &str, value: u64) -> PyResult<()> {
        let mut env = self.env();
        let l = env.limits_mut();
        let too_big =
            || pyo3::exceptions::PyValueError::new_err(format!("{value} is too large for {name}"));
        let u32v = || u32::try_from(value).map_err(|_| too_big());
        let usizev = || usize::try_from(value).map_err(|_| too_big());
        match name {
            "depth" => l.depth = u32v()?,
            "nesting" => l.nesting = u32v()?,
            "steps" => l.steps = value,
            "string_bytes" => l.string_bytes = usizev()?,
            "entries" => l.entries = usizev()?,
            "regex_bytes" => l.regex_bytes = usizev()?,
            "include_depth" => l.include_depth = u32v()?,
            _ => {
                return Err(pyo3::exceptions::PyValueError::new_err(format!(
                    "no limit {name:?} (one of: {})",
                    LIMITS.join(", ")
                )));
            }
        }
        Ok(())
    }

    /// Every limit, by name.
    fn limits(&self) -> Vec<(&'static str, u64)> {
        let env = self.env();
        let l = env.limits();
        vec![
            ("depth", u64::from(l.depth)),
            ("nesting", u64::from(l.nesting)),
            ("steps", l.steps),
            ("string_bytes", l.string_bytes as u64),
            ("entries", l.entries as u64),
            ("regex_bytes", l.regex_bytes as u64),
            ("include_depth", u64::from(l.include_depth)),
        ]
    }
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<RexEnv>()?;
    Ok(())
}
