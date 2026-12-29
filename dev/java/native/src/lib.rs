//! The native part of rata-dev for Java: JNI functions over the `rata`
//! crate, so Java programs get the same code as rata's own commands: a
//! rata install and its services, the monitor's and the scheduler's
//! documents and jobs, the node in a cluster, REX, the rata datetime format, and RMP.
//!
//! Every function here is a `native` method of
//! `io.github.markuskimius.rata.internal.Native`, which the Java library
//! around it (`../src/main/java`) calls; this is not an API of its own.
//!
//! Conventions:
//!
//! - Values cross as strings: documents, lists, and RMP content as JSON
//!   text, which the Java side parses with its own reader.
//! - Native objects (an install, a REX environment, a client, a server)
//!   live in a registry ([`handles`]) and cross as a `long` id. A call
//!   with an id that was released fails cleanly; a call in progress keeps
//!   its object alive, so releasing never frees memory in use.
//! - A failure throws a `RataException` (or, for RMP, an `RmpException`)
//!   with its code, message, and where it is. A panic is caught and
//!   thrown as `RataException` `internal`; nothing unwinds into the JVM.
//! - No rata thread ever calls into Java. A server's requests and an async
//!   client's replies wait in a queue that a Java thread reads with a
//!   blocking native call (`serverNext`, `clientNextEvent`), so no native
//!   thread is ever attached to the JVM, and a Java handler never runs on
//!   rata's network thread.

use jni::errors::ErrorPolicy;
use jni::objects::{JClass, JLongArray, JObject, JObjectArray, JString, JValue};
use jni::{Env, EnvUnowned, jni_sig, jni_str};

mod datetime;
mod handles;
mod install;
mod rex;
mod rmp;

/// Why a call failed: the fields of `RataException`.
#[derive(Debug, Clone)]
pub(crate) struct Fail {
    pub(crate) code: String,
    pub(crate) message: String,
    pub(crate) source: Option<String>,
    pub(crate) line: u32,
    pub(crate) column: u32,
    /// An `RmpException` rather than a `RataException`.
    pub(crate) rmp: bool,
    /// The cluster's monitor only warned: nothing changed, and the same
    /// request with `force` would go ahead (`RataException.warning()`).
    pub(crate) warning: bool,
    /// A Java exception is already pending (a JNI call failed): throw
    /// nothing more.
    pub(crate) pending: bool,
}

pub(crate) fn fail(code: &str, message: impl Into<String>) -> Fail {
    Fail {
        code: code.to_string(),
        message: message.into(),
        source: None,
        line: 0,
        column: 0,
        rmp: false,
        warning: false,
        pending: false,
    }
}

pub(crate) fn rmp_fail(code: &str, message: impl Into<String>) -> Fail {
    Fail {
        rmp: true,
        ..fail(code, message)
    }
}

fn clamp(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl From<jni::errors::Error> for Fail {
    fn from(e: jni::errors::Error) -> Fail {
        Fail {
            pending: matches!(e, jni::errors::Error::JavaException),
            ..fail("internal", format!("JNI: {e}"))
        }
    }
}

impl From<rata_rs::Error> for Fail {
    fn from(e: rata_rs::Error) -> Fail {
        let mut f = fail(e.code(), e.to_string());
        if let Some((line, column)) = e.line_column() {
            f.line = clamp(line);
            f.column = clamp(column);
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
            f.line = clamp(loc.line);
            f.column = clamp(loc.column);
        }
        f
    }
}

/// Throw `f` as a Java exception, unless one is already pending.
fn throw(env: &mut Env<'_>, f: &Fail) -> jni::errors::Result<()> {
    if f.pending || env.exception_check() {
        return Ok(());
    }
    let class = if f.rmp {
        env.find_class(jni_str!("io/github/markuskimius/rata/rmp/RmpException"))?
    } else {
        env.find_class(jni_str!("io/github/markuskimius/rata/RataException"))?
    };
    let code = JString::from_str(env, &f.code)?;
    let message = JString::from_str(env, &f.message)?;
    let source = match &f.source {
        Some(s) => JString::from_str(env, s)?,
        None => JString::null(),
    };
    let line = JValue::Int(i32::try_from(f.line).unwrap_or(i32::MAX));
    let column = JValue::Int(i32::try_from(f.column).unwrap_or(i32::MAX));
    let obj = if f.rmp {
        env.new_object(
            &class,
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;II)V"),
            &[
                JValue::Object(&code),
                JValue::Object(&message),
                JValue::Object(&source),
                line,
                column,
            ],
        )?
    } else {
        env.new_object(
            &class,
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;IIZ)V"),
            &[
                JValue::Object(&code),
                JValue::Object(&message),
                JValue::Object(&source),
                line,
                column,
                JValue::Bool(f.warning),
            ],
        )?
    };
    let throwable = env.cast_local::<jni::objects::JThrowable>(obj)?;
    env.throw(&throwable)
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else {
        "a panic".to_string()
    }
}

/// How every native method turns a failure or a panic into a Java
/// exception (and a default return value, which Java never sees).
pub(crate) struct Throw;

impl<T: Default> ErrorPolicy<T, Fail> for Throw {
    type Captures<'unowned_env_local: 'native_method, 'native_method> = ();

    fn on_error<'unowned_env_local: 'native_method, 'native_method>(
        env: &mut Env<'unowned_env_local>,
        _cap: &mut (),
        err: Fail,
    ) -> jni::errors::Result<T> {
        throw(env, &err)?;
        Ok(T::default())
    }

    fn on_panic<'unowned_env_local: 'native_method, 'native_method>(
        env: &mut Env<'unowned_env_local>,
        _cap: &mut (),
        payload: Box<dyn std::any::Any + Send + 'static>,
    ) -> jni::errors::Result<T> {
        let why = panic_text(payload.as_ref());
        throw(
            env,
            &fail(
                "internal",
                format!("an internal error occurred in rata-dev: {why}"),
            ),
        )?;
        Ok(T::default())
    }
}

/// Run a native method's body: its value, or its failure (or panic)
/// thrown as a Java exception.
pub(crate) fn run<'l, T: Default + 'l>(
    env: &mut EnvUnowned<'l>,
    f: impl FnOnce(&mut Env<'l>) -> Result<T, Fail>,
) -> T {
    env.with_env(f).resolve::<Throw>()
}

// ---------------------------------------------------------------- values in and out

/// A Java string argument, or None for null.
pub(crate) fn opt_string(env: &Env<'_>, s: &JString<'_>) -> Result<Option<String>, Fail> {
    if s.is_null() {
        Ok(None)
    } else {
        Ok(Some(s.try_to_string(env)?))
    }
}

/// A Java string argument that may not be null.
pub(crate) fn string(env: &Env<'_>, s: &JString<'_>, what: &str) -> Result<String, Fail> {
    opt_string(env, s)?.ok_or_else(|| fail("invalid_argument", format!("{what} is null")))
}

/// A `String[]` argument (null as empty; null elements are an error).
pub(crate) fn strings(
    env: &mut Env<'_>,
    a: &JObjectArray<'_, JString<'_>>,
) -> Result<Vec<String>, Fail> {
    if a.is_null() {
        return Ok(Vec::new());
    }
    let n = a.len(env)?;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let s: JString = a.get_element(env, i)?;
        out.push(string(env, &s, "a name")?);
    }
    Ok(out)
}

/// A Java string, or null for None.
pub(crate) fn jstring<'l>(env: &mut Env<'l>, s: Option<&str>) -> Result<JString<'l>, Fail> {
    match s {
        Some(s) => Ok(JString::from_str(env, s)?),
        None => Ok(JString::null()),
    }
}

/// A `String[]`, its elements null where None.
pub(crate) fn jstrings<'l>(
    env: &mut Env<'l>,
    items: &[Option<&str>],
) -> Result<JObjectArray<'l, JString<'l>>, Fail> {
    let a = JObjectArray::<JString>::new(env, items.len(), JString::null())?;
    for (i, s) in items.iter().enumerate() {
        if let Some(s) = s {
            let js = JString::from_str(env, s)?;
            a.set_element(env, i, &js)?;
            env.delete_local_ref(js);
        }
    }
    Ok(a)
}

/// A `long[]`.
pub(crate) fn jlongs<'l>(env: &mut Env<'l>, items: &[i64]) -> Result<JLongArray<'l>, Fail> {
    let a = JLongArray::new(env, items.len())?;
    a.set_region(env, 0, items)?;
    Ok(a)
}

// ---------------------------------------------------------------- general

/// The library's version, such as "X.Y.Z".
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_version<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        jstring(env, Some(env!("CARGO_PKG_VERSION")))
    })
}

/// Release a native object: an install, a REX environment, server
/// settings, a client, or a server. Calls in progress keep it until they
/// return.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_release<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) {
    run(&mut env, |_| {
        handles::release(id);
        Ok(())
    })
}

/// Throw a test failure of each kind, for the tests of the error path:
/// "rata", "rmp", "rex" (with a location), or "panic".
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_selfTest<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    what: JString<'l>,
) -> JObject<'l> {
    run(&mut env, |env| {
        let what = string(env, &what, "what")?;
        match what.as_str() {
            "rata" => Err(fail("test_code", "a test failure")),
            "rmp" => Err(rmp_fail("test_code", "a test failure")),
            "rex" => Err(Fail {
                source: Some("test.rex".into()),
                line: 3,
                column: 7,
                ..fail("rex.test.kind", "a test failure")
            }),
            "panic" => panic!("a test panic"),
            _ => Ok(JObject::null()),
        }
    })
}
