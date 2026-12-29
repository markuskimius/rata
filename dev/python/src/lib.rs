//! `rata._rata`: the native part of rata-dev for Python.
//!
//! It wraps the `rata` crate, so Python programs get the same code as
//! rata's own commands: a rata install and its services, the monitor's and
//! the scheduler's documents and jobs, the node in a cluster, REX, the rata
//! datetime format, and RMP. The Python package around it (`python/rata`) turns what this
//! returns (tuples and JSON text) into Python classes and values; this
//! module is not an API of its own.
//!
//! Conventions:
//!
//! - Every call that can wait (starting services, a network round trip,
//!   waiting for a job) releases the GIL while it waits.
//! - Errors are `rata.Error` (RMP's are its subclass `rata.rmp.RmpError`),
//!   both defined in `rata._errors`, with a code, a message, and, for REX
//!   and configuration errors, where.
//! - Documents and RMP content cross as JSON text; the Python side parses
//!   it with `json`.
//! - Python code runs on rata's threads (handlers, callbacks) only with
//!   the GIL taken, and never once the interpreter is shutting down.

use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::PyType;

mod datetime;
mod install;
mod rex;
mod rmp;

/// Why a call failed: the fields of `rata.Error`.
#[derive(Debug, Clone)]
pub(crate) struct Fail {
    pub(crate) code: String,
    pub(crate) message: String,
    pub(crate) source: Option<String>,
    pub(crate) line: Option<u32>,
    pub(crate) column: Option<u32>,
    /// Raised as `RmpError` rather than `Error`.
    pub(crate) rmp: bool,
    /// In a cluster: the monitor only warned, and nothing changed.
    pub(crate) warning: bool,
}

pub(crate) fn fail(code: &str, message: impl Into<String>) -> Fail {
    Fail {
        code: code.to_string(),
        message: message.into(),
        source: None,
        line: None,
        column: None,
        rmp: false,
        warning: false,
    }
}

pub(crate) fn rmp_fail(code: &str, message: impl Into<String>) -> Fail {
    Fail {
        rmp: true,
        ..fail(code, message)
    }
}

impl From<rata_rs::Error> for Fail {
    fn from(e: rata_rs::Error) -> Fail {
        let mut f = fail(e.code(), e.to_string());
        if let Some((line, column)) = e.line_column() {
            f.line = Some(u32::try_from(line).unwrap_or(u32::MAX));
            f.column = Some(u32::try_from(column).unwrap_or(u32::MAX));
        }
        if let rata_rs::Error::ConfigInvalid { path, .. } = &e {
            f.source = Some(path.display().to_string());
        }
        if let rata_rs::Error::Cluster { warning, .. } = &e {
            f.warning = *warning;
        }
        f
    }
}

impl From<rata_rs::rmp::Error> for Fail {
    fn from(e: rata_rs::rmp::Error) -> Fail {
        rmp_fail(&e.code, e.message)
    }
}

impl From<rata_rs::rex::Error> for Fail {
    fn from(e: rata_rs::rex::Error) -> Fail {
        let mut f = fail(&e.code, e.message.clone());
        if let Some(hint) = &e.hint {
            f.message = format!("{}; hint: {hint}", e.message);
        }
        if let Some(loc) = &e.location {
            f.source = Some(loc.source.clone());
            f.line = Some(u32::try_from(loc.line).unwrap_or(u32::MAX));
            f.column = Some(u32::try_from(loc.column).unwrap_or(u32::MAX));
        }
        f
    }
}

static ERROR: PyOnceLock<Py<PyType>> = PyOnceLock::new();
static RMP_ERROR: PyOnceLock<Py<PyType>> = PyOnceLock::new();

fn error_class<'py>(py: Python<'py>, rmp: bool) -> PyResult<&'py Bound<'py, PyType>> {
    let (cell, name) = if rmp {
        (&RMP_ERROR, "RmpError")
    } else {
        (&ERROR, "Error")
    };
    cell.import(py, "rata._errors", name)
}

impl Fail {
    /// The Python exception.
    pub(crate) fn into_py(self, py: Python<'_>) -> PyErr {
        match error_class(py, self.rmp) {
            Ok(cls) => {
                match cls.call1((
                    self.code,
                    self.message,
                    self.source,
                    self.line,
                    self.column,
                    self.warning,
                )) {
                    Ok(e) => PyErr::from_value(e),
                    Err(e) => e,
                }
            }
            Err(e) => e,
        }
    }
}

impl From<Fail> for PyErr {
    fn from(f: Fail) -> PyErr {
        Python::attach(|py| f.into_py(py))
    }
}

/// The library's version, such as "X.Y.Z".
#[pyfunction]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[pymodule]
fn _rata(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(version, m)?)?;
    install::register(m)?;
    rex::register(m)?;
    datetime::register(m)?;
    rmp::register(m)?;
    Ok(())
}
