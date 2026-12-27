//! REX, the rata expression language: evaluating a program to JSON, and
//! rendering a TOML template, as `rata install` does. Calls run on the
//! calling Java thread; an environment is behind a lock, so threads may
//! share one.

use jni::EnvUnowned;
use jni::objects::{JClass, JString};
use rata_rs::rex::{Env, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::{Fail, fail, handles, jstring, opt_string, run, string};

/// The limits `rexSetLimit` takes, by name.
const LIMITS: [&str; 7] = [
    "depth",
    "nesting",
    "steps",
    "string_bytes",
    "entries",
    "regex_bytes",
    "include_depth",
];

struct NativeEnv {
    env: Mutex<Env>,
    /// Whether the system functions are on (the environment can't say).
    system: Mutex<bool>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn get(id: i64) -> Result<Arc<NativeEnv>, Fail> {
    handles::get(id, || fail("closed", "the REX environment was closed"))
}

/// A new environment: the built-in functions, file access off.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rexNew<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
) -> i64 {
    run(&mut env, |_| {
        Ok(handles::put(NativeEnv {
            env: Mutex::new(Env::new()),
            system: Mutex::new(true),
        }))
    })
}

/// Give `name` the value `json` (JSON text).
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rexSetJson<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    name: JString<'l>,
    json: JString<'l>,
) {
    run(&mut env, |jenv| {
        let e = get(id)?;
        let name = string(jenv, &name, "the name")?;
        let json = string(jenv, &json, "the value")?;
        let mut env = lock(&e.env);
        let v = Value::from_json(&json, env.limits().nesting)?;
        env.set(&name, v);
        Ok(())
    })
}

/// Evaluate a program and keep the names it defines at its top level.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rexDefine<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    text: JString<'l>,
    source: JString<'l>,
) {
    run(&mut env, |jenv| {
        let e = get(id)?;
        let text = string(jenv, &text, "the text")?;
        let source = string(jenv, &source, "the source")?;
        lock(&e.env).define(&text, &source)?;
        Ok(())
    })
}

/// Evaluate a program: its value as compact JSON text.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rexEvalJson<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    text: JString<'l>,
    source: JString<'l>,
) -> JString<'l> {
    run(&mut env, |jenv| {
        let e = get(id)?;
        let text = string(jenv, &text, "the text")?;
        let source = string(jenv, &source, "the source")?;
        let json = {
            let v = lock(&e.env).eval(&text, &source)?;
            v.to_json()?
        };
        jstring(jenv, Some(&json))
    })
}

/// Render a TOML template.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rexRender<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    text: JString<'l>,
    source: JString<'l>,
) -> JString<'l> {
    run(&mut env, |jenv| {
        let e = get(id)?;
        let text = string(jenv, &text, "the text")?;
        let source = string(jenv, &source, "the source")?;
        let out = {
            let env = lock(&e.env);
            let src = rata_rs::rex::Source::new(&source, &text);
            rata_rs::rex::template::render_toml(&env, &src)?
        };
        jstring(jenv, Some(&out))
    })
}

/// Turn file access on, from `root` (an absolute folder), or off (null).
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rexSetFileRoot<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    root: JString<'l>,
) {
    run(&mut env, |jenv| {
        let e = get(id)?;
        let root = opt_string(jenv, &root)?.map(PathBuf::from);
        if let Some(r) = &root
            && !r.is_absolute()
        {
            return Err(fail(
                "invalid_argument",
                format!("the file root must be absolute: {}", r.display()),
            ));
        }
        lock(&e.env).set_file_root(root);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rexFileRoot<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> JString<'l> {
    run(&mut env, |jenv| {
        let e = get(id)?;
        let root = lock(&e.env)
            .file_root()
            .map(|p| p.to_string_lossy().into_owned());
        jstring(jenv, root.as_deref())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rexSetSystemFunctions<
    'l,
>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    on: bool,
) {
    run(&mut env, |_| {
        let e = get(id)?;
        lock(&e.env).set_system_functions(on);
        *lock(&e.system) = on;
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rexSystemFunctions<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> bool {
    run(&mut env, |_| Ok(*lock(&get(id)?.system)))
}

/// Change a limit, by name (`steps`, `string_bytes`, …).
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rexSetLimit<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    name: JString<'l>,
    value: i64,
) {
    run(&mut env, |jenv| {
        let e = get(id)?;
        let name = string(jenv, &name, "the name")?;
        let too_big = || {
            fail(
                "invalid_argument",
                format!("{value} is out of range for {name}"),
            )
        };
        let n = u64::try_from(value).map_err(|_| too_big())?;
        let mut env = lock(&e.env);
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
                ));
            }
        }
        Ok(())
    })
}

/// Every limit, by its native name, as JSON text.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rexLimits<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> JString<'l> {
    run(&mut env, |jenv| {
        let e = get(id)?;
        let json = {
            let env = lock(&e.env);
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
        };
        jstring(jenv, Some(&json))
    })
}
