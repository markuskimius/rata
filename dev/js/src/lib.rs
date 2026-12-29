//! The native part of rata-dev for Node.
//!
//! It wraps the `rata` crate, so Node programs get the same code as rata's
//! own commands: a rata install and its services, the monitor's and the
//! scheduler's documents and jobs, the node in a cluster, REX, the rata
//! datetime format, and RMP.
//! The package around it (`lib/`) turns what this returns (JSON text and
//! plain values) into JavaScript classes and values; this module is not an
//! API of its own.
//!
//! Conventions:
//!
//! - Every call that can wait (scanning processes, starting services, a
//!   network round trip, waiting for a job) runs on Node's thread pool and
//!   returns a Promise ([`blocking`]); the event loop never waits.
//! - A failure is a JavaScript `Error` whose message is
//!   [`ERROR_MARK`] followed by JSON (`code`, `message`, `source`, `line`,
//!   `column`, `rmp`, `warning`), which `lib/` turns into a `RataError` or
//!   `RmpError`.
//! - Documents and RMP content cross as JSON text.
//! - JavaScript runs only on Node's thread: handlers and replies reach it
//!   through threadsafe functions, and RMP handlers answer through
//!   `rata::rmp::server::Deferred`, so no rata thread waits for JavaScript.

// napi-derive registers the exports only outside tests, so a test build
// sees them as unused.
#![cfg_attr(test, allow(dead_code))]

use napi::bindgen_prelude::{AsyncTask, ToNapiValue, TypeName};
use napi::{Env, Task};
use napi_derive::napi;

mod datetime;
mod install;
mod rex;
mod rmp;

/// What a native error's message starts with; JSON follows.
pub const ERROR_MARK: &str = "\u{1}rata-error:";

/// Why a call failed: the fields of `RataError`.
#[derive(Debug, Clone)]
pub(crate) struct Fail {
    pub(crate) code: String,
    pub(crate) message: String,
    pub(crate) source: Option<String>,
    pub(crate) line: Option<u32>,
    pub(crate) column: Option<u32>,
    /// An `RmpError` rather than a `RataError`.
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

impl From<Fail> for napi::Error {
    fn from(f: Fail) -> napi::Error {
        let json = serde_json::json!({
            "code": f.code,
            "message": f.message,
            "source": f.source,
            "line": f.line,
            "column": f.column,
            "rmp": f.rmp,
            "warning": f.warning,
        });
        napi::Error::from_reason(format!("{ERROR_MARK}{json}"))
    }
}

/// A blocking call, run on Node's thread pool ([`blocking`]).
pub struct Blocking<T: Send + 'static> {
    f: Option<Box<dyn FnOnce() -> Result<T, Fail> + Send>>,
}

impl<T: Send + 'static + ToNapiValue + TypeName> Task for Blocking<T> {
    type Output = T;
    type JsValue = T;

    fn compute(&mut self) -> napi::Result<T> {
        let f = self.f.take().expect("computed once");
        f().map_err(napi::Error::from)
    }

    fn resolve(&mut self, _env: Env, output: T) -> napi::Result<T> {
        Ok(output)
    }
}

/// Run `f` on Node's thread pool: a Promise of its value.
pub(crate) fn blocking<T: Send + 'static + ToNapiValue + TypeName>(
    f: impl FnOnce() -> Result<T, Fail> + Send + 'static,
) -> AsyncTask<Blocking<T>> {
    AsyncTask::new(Blocking {
        f: Some(Box::new(f)),
    })
}

/// The library's version, such as "X.Y.Z".
#[napi]
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
