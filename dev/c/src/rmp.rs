//! RMP, the rata messaging protocol: clients, servers, and the `status`
//! topic. It wraps `rata_rs::rmp`, so C and C++ programs get the same client
//! and server as Rust ones. Its functions keep RMP's own prefix, `rmp_`.

use rata_rs::rmp::client::{self, Client, ClientOptions, Outgoing};
use rata_rs::rmp::msg::{self, Issue, Level, Status};
use rata_rs::rmp::node::Want;
use rata_rs::rmp::server::{self, Reply, ServerHandle, ServerOptions, Topics};
use rata_rs::rmp::status::{self, Level as StatusLevel, ServiceStatus};
use rata_rs::rmp::{auth, setup};
use serde_json::value::RawValue;
use std::ffi::{CString, c_char, c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::time::Duration;

use crate::{
    Fail, bad_arg, copy_into, cstring, fail, guard, opt_ptr, rmp_error, string_list, text,
};

/// The name of a reply's status, or of a service status's level: "ok",
/// "warn", or "error". `status` is an rmp_status; NULL if it isn't one.
#[unsafe(no_mangle)]
pub extern "C" fn rmp_status_name(status: c_int) -> *const c_char {
    crate::rata_level_name(status)
}

/// The name of an issue's level: "warn" or "error". `level` is an
/// rmp_level; NULL if it isn't one.
#[unsafe(no_mangle)]
pub extern "C" fn rmp_level_name(level: c_int) -> *const c_char {
    match level {
        1 => c"warn".as_ptr(),
        2 => c"error".as_ptr(),
        _ => std::ptr::null(),
    }
}

/// A reply's status.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum rmp_status {
    /// Carried out.
    Ok = 0,
    /// Not carried out because of warnings; may be sent again ignoring them.
    Warn = 1,
    /// Not carried out.
    Error = 2,
}

/// An issue's level.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum rmp_level {
    /// Can be ignored when the request is sent again.
    Warn = 1,
    /// Can't be ignored.
    Error = 2,
}

/// One issue of a reply. The strings belong to the reply.
#[repr(C)]
pub struct rmp_issue {
    /// `RMP_LEVEL_WARN` or `RMP_LEVEL_ERROR`.
    pub level: rmp_level,
    /// The code.
    pub code: *const c_char,
    /// The message.
    pub message: *const c_char,
    /// More detail as JSON, or NULL.
    pub detail_json: *const c_char,
}

fn raw_json(text: &str) -> Result<Box<RawValue>, Fail> {
    RawValue::from_string(text.to_string())
        .map_err(|e| fail("invalid_content", format!("not JSON: {e}")))
}

fn client_error(e: client::Error) -> Fail {
    fail(&e.code, e.message)
}

// ---------------------------------------------------------------- replies

/// A reply received by a client.
pub struct rmp_reply {
    topic: Option<CString>,
    id: Option<CString>,
    status: rmp_status,
    content: Option<CString>,
    issues: Vec<(rmp_level, CString, CString, Option<CString>)>,
}

impl rmp_reply {
    fn from(r: client::Reply) -> rmp_reply {
        rmp_reply {
            topic: r.topic.as_deref().map(cstring),
            id: r.id.as_deref().map(cstring),
            status: match r.status {
                Status::Ok => rmp_status::Ok,
                Status::Warn => rmp_status::Warn,
                Status::Error => rmp_status::Error,
            },
            content: r.content_raw().map(|c| cstring(c.get())),
            issues: r
                .error
                .iter()
                .map(|i| {
                    let level = if i.level == Level::Warn {
                        rmp_level::Warn
                    } else {
                        rmp_level::Error
                    };
                    (
                        level,
                        cstring(&i.code),
                        cstring(&i.message),
                        i.detail.as_ref().map(|d| cstring(&d.to_string())),
                    )
                })
                .collect(),
        }
    }
}

/// The reply's topic, or NULL if the request had none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_reply_topic(r: *const rmp_reply) -> *const c_char {
    unsafe { r.as_ref() }.map_or(std::ptr::null(), |r| opt_ptr(&r.topic))
}

/// The reply's id, or NULL if the request had none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_reply_id(r: *const rmp_reply) -> *const c_char {
    unsafe { r.as_ref() }.map_or(std::ptr::null(), |r| opt_ptr(&r.id))
}

/// The reply's status.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_reply_status(r: *const rmp_reply) -> rmp_status {
    unsafe { r.as_ref() }.map_or(rmp_status::Error, |r| r.status)
}

/// The reply's content as JSON, or NULL if it has none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_reply_content(r: *const rmp_reply) -> *const c_char {
    unsafe { r.as_ref() }.map_or(std::ptr::null(), |r| opt_ptr(&r.content))
}

/// How many issues the reply has (none when its status is OK).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_reply_issue_count(r: *const rmp_reply) -> usize {
    unsafe { r.as_ref() }.map_or(0, |r| r.issues.len())
}

/// Issue number `index`, into `out`. Returns 0, or -1 if there is no such
/// issue.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_reply_issue(
    r: *const rmp_reply,
    index: usize,
    out: *mut rmp_issue,
) -> c_int {
    let (Some(r), Some(out)) = (unsafe { r.as_ref() }, unsafe { out.as_mut() }) else {
        return -1;
    };
    let Some((level, code, message, detail)) = r.issues.get(index) else {
        return -1;
    };
    *out = rmp_issue {
        level: *level,
        code: code.as_ptr(),
        message: message.as_ptr(),
        detail_json: opt_ptr(detail),
    };
    0
}

/// Release a reply.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_reply_free(r: *mut rmp_reply) {
    if !r.is_null() {
        drop(unsafe { Box::from_raw(r) });
    }
}

// ---------------------------------------------------------------- client

/// How a client connects.
pub struct rmp_client_options {
    inner: ClientOptions,
}

/// Options for connecting to `host` and `port`, without TLS or a secret
/// until set. NULL if `host` is NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_options_new(
    host: *const c_char,
    port: u16,
) -> *mut rmp_client_options {
    match unsafe { text(host) } {
        Some(h) => Box::into_raw(Box::new(rmp_client_options {
            inner: ClientOptions::new(h, port),
        })),
        None => std::ptr::null_mut(),
    }
}

/// Use TLS, trusting only the authority certificates in `ca_file` (PEM).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_options_trust_file(
    o: *mut rmp_client_options,
    ca_file: *const c_char,
    err: *mut rmp_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let o = o.as_mut().ok_or_else(|| bad_arg("options"))?;
            let path = text(ca_file).ok_or_else(|| bad_arg("ca_file"))?;
            o.inner.tls = Some(
                setup::client_tls(setup::Trust::File(Path::new(path)))
                    .map_err(|e| fail("invalid_argument", e))?,
            );
            Ok(0)
        })
    }
}

/// Use TLS, trusting the operating system's authorities, plus `ca.crt` in
/// `own_dir` if it isn't NULL (such as a rata install's work/public).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_options_trust_default(
    o: *mut rmp_client_options,
    own_dir: *const c_char,
    err: *mut rmp_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let o = o.as_mut().ok_or_else(|| bad_arg("options"))?;
            let dir = text(own_dir).unwrap_or("");
            let tls = setup::client_tls(setup::Trust::Default(Path::new(dir)))
                .map_err(|e| fail("invalid_argument", e))?;
            o.inner.tls = Some(tls);
            Ok(0)
        })
    }
}

/// Connect without TLS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_options_plain(o: *mut rmp_client_options) {
    if let Some(o) = unsafe { o.as_mut() } {
        o.inner.tls = None;
    }
}

/// The secret to prove if the service asks for one (an `rmp1_...` line).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_options_secret(
    o: *mut rmp_client_options,
    secret: *const c_char,
    err: *mut rmp_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let o = o.as_mut().ok_or_else(|| bad_arg("options"))?;
            let s = text(secret).ok_or_else(|| bad_arg("secret"))?;
            if !auth::valid_secret(s.trim()) {
                return Err(fail("invalid_argument", "not an RMP secret"));
            }
            o.inner.secret = Some(s.trim().to_string());
            Ok(0)
        })
    }
}

/// Time allowed to connect, and the default wait for a reply, in
/// milliseconds (0 leaves a value as it is).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_options_timeouts(
    o: *mut rmp_client_options,
    connect_ms: u32,
    request_ms: u32,
) {
    if let Some(o) = unsafe { o.as_mut() } {
        if connect_ms > 0 {
            o.inner.connect_timeout = Duration::from_millis(u64::from(connect_ms));
        }
        if request_ms > 0 {
            o.inner.request_timeout = Duration::from_millis(u64::from(request_ms));
        }
    }
}

/// The partition letter (A to Z) for generated ids.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_options_partition(
    o: *mut rmp_client_options,
    partition: c_char,
) {
    if let Some(o) = unsafe { o.as_mut() } {
        o.inner.partition = Some(partition as u8 as char);
    }
}

/// In a cluster: which node's copy of the service to connect to, sent to
/// the server: "primary" (the copy on the PRIMARY node: a server that
/// says its node isn't PRIMARY is refused), "local" (the copy here,
/// whatever its node's state), "any", or NULL to say nothing. Options
/// for a service by name set it from the install. Returns 0, or -1 if
/// `want` isn't one of those.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_options_want(
    o: *mut rmp_client_options,
    want: *const c_char,
    err: *mut rmp_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let o = o.as_mut().ok_or_else(|| bad_arg("options"))?;
            if want.is_null() {
                o.inner.want = None;
                return Ok(0);
            }
            let w = text(want).ok_or_else(|| bad_arg("want"))?;
            o.inner.want = Some(Want::parse(w).ok_or_else(|| {
                fail(
                    "invalid_argument",
                    format!("'{w}' is not a want (primary, local, or any)"),
                )
            })?);
            Ok(0)
        })
    }
}

/// Follow the primary: when the connection ends, or a request gets
/// `not_primary`, the client connects again at its next request, to
/// whichever place serves as the primary, waiting up to `ms`
/// milliseconds (then `no_primary`). Requests in flight when it ended
/// fail, and are never sent again. 0: no reconnecting (the default for
/// options made by hand).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_options_reconnect_timeout(o: *mut rmp_client_options, ms: u32) {
    if let Some(o) = unsafe { o.as_mut() } {
        o.inner.reconnect_timeout = (ms > 0).then(|| Duration::from_millis(u64::from(ms)));
    }
}

/// Release client options.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_options_free(o: *mut rmp_client_options) {
    if !o.is_null() {
        drop(unsafe { Box::from_raw(o) });
    }
}

/// A connection to an RMP service.
pub struct rmp_client {
    inner: Client,
    /// The server's node, as rmp_client_node last gave it.
    node: Option<[CString; 3]>,
}

impl rmp_client {
    fn new(inner: Client) -> rmp_client {
        rmp_client { inner, node: None }
    }
}

/// Connect. NULL on failure.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_connect(
    o: *const rmp_client_options,
    err: *mut rmp_error,
) -> *mut rmp_client {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let o = o.as_ref().ok_or_else(|| bad_arg("options"))?;
            let c = Client::connect(o.inner.clone()).map_err(client_error)?;
            Ok(Box::into_raw(Box::new(rmp_client::new(c))))
        })
    }
}

/// Connect to a service by its name in the rata install `$RATA`, with its
/// host, port, TLS, and secret from there. NULL on failure.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_connect_service(
    service: *const c_char,
    err: *mut rmp_error,
) -> *mut rmp_client {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let name = text(service).ok_or_else(|| bad_arg("service"))?;
            let r = rata_rs::env::Rata::from_env()
                .map_err(|e| fail("invalid_argument", e.to_string()))?;
            let cfg =
                rata_rs::Config::load(&r).map_err(|e| fail("invalid_argument", e.to_string()))?;
            let o =
                setup::client_options(&r, &cfg, name).map_err(|e| fail("invalid_argument", e))?;
            let c = Client::connect(o).map_err(client_error)?;
            Ok(Box::into_raw(Box::new(rmp_client::new(c))))
        })
    }
}

/// Send a request with a generated id and wait for its reply. `content` is
/// JSON or NULL; `ignore` lists `n_ignore` warning codes. NULL on failure;
/// release the reply with rmp_reply_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_request(
    c: *mut rmp_client,
    topic: *const c_char,
    content: *const c_char,
    ignore: *const *const c_char,
    n_ignore: usize,
    err: *mut rmp_error,
) -> *mut rmp_reply {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let c = c.as_mut().ok_or_else(|| bad_arg("client"))?;
            let topic = text(topic).ok_or_else(|| bad_arg("topic"))?;
            let content = match text(content) {
                Some(t) => Some(raw_json(t)?),
                None if content.is_null() => None,
                None => return Err(bad_arg("content")),
            };
            let ignore = string_list(ignore, n_ignore, "ignore list", "an ignore code")?;
            let ignore: Vec<&str> = ignore.iter().map(String::as_str).collect();
            let r = c
                .inner
                .request_ignoring(topic, &ignore, content.as_deref())
                .map_err(client_error)?;
            Ok(Box::into_raw(Box::new(rmp_reply::from(r))))
        })
    }
}

/// Send a request without waiting for its reply (get it with
/// rmp_client_recv). `id` may be NULL for none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_send(
    c: *mut rmp_client,
    topic: *const c_char,
    id: *const c_char,
    content: *const c_char,
    ignore: *const *const c_char,
    n_ignore: usize,
    err: *mut rmp_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let c = c.as_mut().ok_or_else(|| bad_arg("client"))?;
            let topic = text(topic).ok_or_else(|| bad_arg("topic"))?;
            let id = if id.is_null() {
                None
            } else {
                Some(text(id).ok_or_else(|| bad_arg("id"))?)
            };
            let content = if content.is_null() {
                None
            } else {
                Some(raw_json(text(content).ok_or_else(|| bad_arg("content"))?)?)
            };
            let ignore = string_list(ignore, n_ignore, "ignore list", "an ignore code")?;
            let ignore: Vec<&str> = ignore.iter().map(String::as_str).collect();
            c.inner.send(&Outgoing {
                topic,
                id,
                ignore: &ignore,
                content: content.as_deref(),
            });
            c.inner.send_now().map_err(client_error)?;
            Ok(0)
        })
    }
}

/// The next reply, in the order replies arrive. NULL on failure.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_recv(
    c: *mut rmp_client,
    err: *mut rmp_error,
) -> *mut rmp_reply {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let c = c.as_mut().ok_or_else(|| bad_arg("client"))?;
            let r = c.inner.recv().map_err(client_error)?;
            Ok(Box::into_raw(Box::new(rmp_reply::from(r))))
        })
    }
}

/// Whether the service asked for a secret (1) or not (0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_challenged(c: *const rmp_client) -> c_int {
    unsafe { c.as_ref() }.map_or(0, |c| c_int::from(c.inner.challenged()))
}

/// The node of the server a client is connected to, in a cluster. The
/// strings belong to the client, and stay valid until its next call.
#[repr(C)]
pub struct rmp_node_info {
    /// The cluster's name.
    pub cluster: *const c_char,
    /// The node's name, such as "NY1".
    pub node: *const c_char,
    /// The node's state, such as "PRIMARY".
    pub state: *const c_char,
    /// The node's epoch.
    pub epoch: u64,
}

/// The node of the server the client is connected to, into `out`: 1 if
/// the server said (it is in a cluster), 0 if not, or -1 if `c` or `out`
/// is NULL. After a reconnect (see rmp_client_options_reconnect_timeout)
/// it is the new server's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_node(c: *mut rmp_client, out: *mut rmp_node_info) -> c_int {
    let (Some(c), Some(out)) = (unsafe { c.as_mut() }, unsafe { out.as_mut() }) else {
        return -1;
    };
    let Some(n) = c.inner.node() else {
        c.node = None;
        return 0;
    };
    let strings = c
        .node
        .insert([cstring(&n.cluster), cstring(&n.node), cstring(&n.state)]);
    *out = rmp_node_info {
        cluster: strings[0].as_ptr(),
        node: strings[1].as_ptr(),
        state: strings[2].as_ptr(),
        epoch: n.epoch,
    };
    1
}

/// Close the connection and release the client.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_close(c: *mut rmp_client) {
    if !c.is_null() {
        let c = unsafe { Box::from_raw(c) };
        let _ = catch_unwind(AssertUnwindSafe(|| c.inner.close()));
    }
}

// ---------------------------------------------------------------- server

/// What `info` reports as the program until rmp_server_options_program
/// sets it: this library and its version.
const DEFAULT_PROGRAM: &str = concat!("rata-dev ", env!("CARGO_PKG_VERSION"), " (c)");

/// How a server runs.
pub struct rmp_server_options {
    inner: ServerOptions,
    listen_set: bool,
}

/// Options for a server named `service`: listening on 127.0.0.1:7767, no
/// TLS, no secrets, until set. NULL if `service` is NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_options_new(service: *const c_char) -> *mut rmp_server_options {
    let Some(name) = (unsafe { text(service) }) else {
        return std::ptr::null_mut();
    };
    let inner = ServerOptions {
        service: name.to_string(),
        server: DEFAULT_PROGRAM.into(),
        ..ServerOptions::default()
    };
    Box::into_raw(Box::new(rmp_server_options {
        inner,
        listen_set: false,
    }))
}

/// Options for `service` from the rata install `$RATA` (its port, listen
/// addresses, TLS, secrets, and other settings). In a cluster, the server
/// follows its node's state: it reports it to clients, refuses those
/// that want the primary while its node isn't PRIMARY, and answers
/// `not_primary` on topics marked with rmp_server_primary_only. NULL on
/// failure.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_options_for_service(
    service: *const c_char,
    err: *mut rmp_error,
) -> *mut rmp_server_options {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let name = text(service).ok_or_else(|| bad_arg("service"))?;
            let r = rata_rs::env::Rata::from_env()
                .map_err(|e| fail("invalid_argument", e.to_string()))?;
            let cfg =
                rata_rs::Config::load(&r).map_err(|e| fail("invalid_argument", e.to_string()))?;
            let svc = cfg
                .lookup(name)
                .map_err(|e| fail("invalid_argument", e.to_string()))?;
            let mut inner = setup::server_options(&r, &cfg, svc, DEFAULT_PROGRAM)
                .map_err(|e| fail("invalid_argument", e))?;
            // In a cluster, follow the node's state, as Rust's
            // ServerOptions::for_service does.
            setup::follow_node(&r, &mut inner);
            Ok(Box::into_raw(Box::new(rmp_server_options {
                inner,
                listen_set: true,
            })))
        })
    }
}

/// Listen on `addr`, such as "0.0.0.0:7767" or "[::1]:7767". The first call
/// replaces the default; later calls add addresses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_options_listen(
    o: *mut rmp_server_options,
    addr: *const c_char,
    err: *mut rmp_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let o = o.as_mut().ok_or_else(|| bad_arg("options"))?;
            let a = text(addr).ok_or_else(|| bad_arg("addr"))?;
            let a: std::net::SocketAddr = a
                .parse()
                .map_err(|e| fail("invalid_argument", format!("{a}: {e}")))?;
            if !o.listen_set {
                o.inner.listen.clear();
                o.listen_set = true;
            }
            o.inner.listen.push(a);
            Ok(0)
        })
    }
}

/// Use TLS with this certificate chain and private key (PEM files).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_options_tls_files(
    o: *mut rmp_server_options,
    cert_file: *const c_char,
    key_file: *const c_char,
    err: *mut rmp_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let o = o.as_mut().ok_or_else(|| bad_arg("options"))?;
            let cert = text(cert_file).ok_or_else(|| bad_arg("cert_file"))?;
            let key = text(key_file).ok_or_else(|| bad_arg("key_file"))?;
            let tls = setup::server_tls_files(Path::new(cert), Path::new(key))
                .map_err(|e| fail("invalid_argument", e))?;
            o.inner.tls = Some(tls);
            Ok(0)
        })
    }
}

/// What `info` reports as the program: its name and version, such as
/// "prices 1.0" (by default, "rata-dev X.Y.Z (c)", with this library's
/// version). Works on options from rmp_server_options_for_service too.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_options_program(
    o: *mut rmp_server_options,
    program: *const c_char,
    err: *mut rmp_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let o = o.as_mut().ok_or_else(|| bad_arg("options"))?;
            let p = text(program).ok_or_else(|| bad_arg("program"))?;
            o.inner.server = p.to_string();
            Ok(0)
        })
    }
}

/// Accept this secret, reported to handlers under `name`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_options_secret(
    o: *mut rmp_server_options,
    name: *const c_char,
    secret: *const c_char,
    err: *mut rmp_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let o = o.as_mut().ok_or_else(|| bad_arg("options"))?;
            let n = text(name).ok_or_else(|| bad_arg("name"))?;
            let s = text(secret).ok_or_else(|| bad_arg("secret"))?;
            o.inner
                .secrets
                .push(auth::Secret::new(n, s).map_err(|e| fail("invalid_argument", e))?);
            Ok(0)
        })
    }
}

/// The largest message, and requests that may wait per connection (0
/// leaves a value as it is).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_options_limits(
    o: *mut rmp_server_options,
    max_message: usize,
    max_inflight: usize,
) {
    if let Some(o) = unsafe { o.as_mut() } {
        if max_message > 0 {
            o.inner.max_message = max_message;
        }
        if max_inflight > 0 {
            o.inner.max_inflight = max_inflight;
        }
    }
}

/// Time allowed for a client to answer the challenge, in milliseconds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_options_handshake_timeout(o: *mut rmp_server_options, ms: u32) {
    if let Some(o) = unsafe { o.as_mut() }
        && ms > 0
    {
        o.inner.handshake_timeout = Duration::from_millis(u64::from(ms));
    }
}

/// Spin instead of sleeping while waiting for the network (1) or not (0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_options_busy_poll(o: *mut rmp_server_options, on: c_int) {
    if let Some(o) = unsafe { o.as_mut() } {
        o.inner.busy_poll = on != 0;
    }
}

/// Threads for slow handlers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_options_workers(o: *mut rmp_server_options, n: usize) {
    if let Some(o) = unsafe { o.as_mut() } {
        o.inner.workers = n;
    }
}

/// Release server options.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_options_free(o: *mut rmp_server_options) {
    if !o.is_null() {
        drop(unsafe { Box::from_raw(o) });
    }
}

/// A request, as a handler sees it. Valid only during the handler.
pub struct rmp_request {
    topic: CString,
    id: Option<CString>,
    content: Option<CString>,
    secret: Option<CString>,
    ignore: Vec<String>,
}

/// What a handler answers: content, or issues.
pub struct rmp_response {
    content: Option<Box<RawValue>>,
    issues: Vec<Issue>,
    ignore: Vec<String>,
    invalid: Option<String>,
}

/// A topic handler. It may run on several threads at once.
pub type rmp_handler = Option<
    unsafe extern "C" fn(req: *const rmp_request, res: *mut rmp_response, user_data: *mut c_void),
>;

/// The request's topic.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_request_topic(r: *const rmp_request) -> *const c_char {
    unsafe { r.as_ref() }.map_or(std::ptr::null(), |r| r.topic.as_ptr())
}

/// The request's id, or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_request_id(r: *const rmp_request) -> *const c_char {
    unsafe { r.as_ref() }.map_or(std::ptr::null(), |r| opt_ptr(&r.id))
}

/// The request's content as JSON, or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_request_content(r: *const rmp_request) -> *const c_char {
    unsafe { r.as_ref() }.map_or(std::ptr::null(), |r| opt_ptr(&r.content))
}

/// The name of the secret the client proved, or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_request_secret(r: *const rmp_request) -> *const c_char {
    unsafe { r.as_ref() }.map_or(std::ptr::null(), |r| opt_ptr(&r.secret))
}

/// Whether the client asked to ignore warnings with `code` (1) or not (0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_request_ignored(r: *const rmp_request, code: *const c_char) -> c_int {
    match (unsafe { r.as_ref() }, unsafe { text(code) }) {
        (Some(r), Some(c)) => c_int::from(r.ignore.iter().any(|i| i == c)),
        _ => 0,
    }
}

unsafe fn push_issue(
    res: *mut rmp_response,
    level: Level,
    code: *const c_char,
    message: *const c_char,
    detail: *const c_char,
) {
    let Some(res) = (unsafe { res.as_mut() }) else {
        return;
    };
    let (Some(code), Some(message)) = (unsafe { text(code) }, unsafe { text(message) }) else {
        res.invalid = Some("an issue's code or message is NULL or not UTF-8".into());
        return;
    };
    let detail = match unsafe { text(detail) } {
        Some(d) => match serde_json::from_str(d) {
            Ok(v) => Some(v),
            Err(e) => {
                res.invalid = Some(format!("an issue's detail is not JSON: {e}"));
                return;
            }
        },
        None => None,
    };
    res.issues.push(Issue {
        level,
        code: code.to_string(),
        message: message.to_string(),
        detail,
    });
}

/// Add a warning: the request stops unless the client ignores `code`.
/// `detail_json` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_response_warn(
    res: *mut rmp_response,
    code: *const c_char,
    message: *const c_char,
    detail_json: *const c_char,
) {
    unsafe { push_issue(res, Level::Warn, code, message, detail_json) }
}

/// Add an error: the request stops. `detail_json` may be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_response_error(
    res: *mut rmp_response,
    code: *const c_char,
    message: *const c_char,
    detail_json: *const c_char,
) {
    unsafe { push_issue(res, Level::Error, code, message, detail_json) }
}

/// Whether the request may go ahead (1): no errors, and every warning
/// ignored. Check everything first, then call this, and act only if it
/// returns 1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_response_proceed(res: *const rmp_response) -> c_int {
    unsafe { res.as_ref() }.map_or(0, |r| c_int::from(left(r).is_empty()))
}

/// Answer with `content_json` (or no content, if NULL). Returns 0, or -1
/// if it isn't valid JSON (the client then gets handler_failed).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_response_ok(
    res: *mut rmp_response,
    content_json: *const c_char,
) -> c_int {
    let Some(res) = (unsafe { res.as_mut() }) else {
        return -1;
    };
    if content_json.is_null() {
        res.content = None;
        return 0;
    }
    match unsafe { text(content_json) }.map(raw_json) {
        Some(Ok(raw)) => {
            res.content = Some(raw);
            0
        }
        _ => {
            res.invalid = Some("the handler's content is not JSON".into());
            -1
        }
    }
}

/// The issues left after the client's `ignore`.
fn left(r: &rmp_response) -> Vec<Issue> {
    r.issues
        .iter()
        .filter(|i| i.level == Level::Error || !r.ignore.contains(&i.code))
        .cloned()
        .collect()
}

/// An RMP server.
pub struct rmp_server {
    opts: Option<ServerOptions>,
    topics: Topics,
    handle: Option<ServerHandle>,
}

/// Topics can only be added before rmp_server_start.
fn not_started(s: &rmp_server) -> Result<(), Fail> {
    if s.opts.is_none() {
        return Err(fail(
            "invalid_argument",
            "the server was already started or stopped; add topics before rmp_server_start",
        ));
    }
    Ok(())
}

/// A server with these options (which it takes over: don't free them).
/// NULL if `o` is NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_new(o: *mut rmp_server_options) -> *mut rmp_server {
    if o.is_null() {
        return std::ptr::null_mut();
    }
    let o = unsafe { Box::from_raw(o) };
    Box::into_raw(Box::new(rmp_server {
        opts: Some(o.inner),
        topics: Topics::new(),
        handle: None,
    }))
}

/// Answer `topic` with `handler`, passing it `user_data`. With `slow` set,
/// the handler runs on a worker thread, so it can't hold up other clients.
/// Add topics before rmp_server_start (after it, this fails with
/// invalid_argument).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_topic(
    s: *mut rmp_server,
    topic: *const c_char,
    handler: rmp_handler,
    user_data: *mut c_void,
    slow: c_int,
    err: *mut rmp_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let s = s.as_mut().ok_or_else(|| bad_arg("server"))?;
            not_started(s)?;
            let topic = text(topic).ok_or_else(|| bad_arg("topic"))?;
            let h = handler.ok_or_else(|| bad_arg("handler"))?;
            let user = user_data as usize;
            let f = move |req: &server::Request<'_>| -> Reply {
                let ignore = req.ignored_codes().to_vec();
                let creq = rmp_request {
                    topic: cstring(req.topic()),
                    id: req.id().map(cstring),
                    content: req.content_raw().map(|c| cstring(c.get())),
                    secret: req.secret().map(cstring),
                    ignore: ignore.clone(),
                };
                let mut res = rmp_response {
                    content: None,
                    issues: Vec::new(),
                    ignore,
                    invalid: None,
                };
                // SAFETY: the caller promised a valid handler and a
                // thread-safe user_data.
                h(&creq, &mut res, user as *mut c_void);
                if let Some(why) = res.invalid {
                    return Reply::error(msg::code::HANDLER_FAILED, why);
                }
                let left = left(&res);
                if !left.is_empty() {
                    return Reply::issues(left);
                }
                match res.content {
                    Some(c) => Reply::raw(c.get().as_bytes().to_vec()),
                    None => Reply::ok(),
                }
            };
            let r = if slow != 0 {
                s.topics.add_slow(topic, f)
            } else {
                s.topics.add(topic, f)
            };
            r.map_err(|e| fail("invalid_argument", e))?;
            Ok(0)
        })
    }
}

/// In a cluster, answer `topic` (added already) only while the server's
/// node is PRIMARY: on any other node it gets `not_primary`, and its
/// handler isn't called; a client that follows the primary then
/// reconnects. Outside a cluster (a server whose options didn't come from
/// rmp_server_options_for_service in a cluster install), this changes
/// nothing. Call it before rmp_server_start. Returns 0, or -1 on failure
/// (invalid_argument: no such topic, or the server was started).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_primary_only(
    s: *mut rmp_server,
    topic: *const c_char,
    err: *mut rmp_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let s = s.as_mut().ok_or_else(|| bad_arg("server"))?;
            not_started(s)?;
            let topic = text(topic).ok_or_else(|| bad_arg("topic"))?;
            s.topics
                .primary_only(topic)
                .map_err(|e| fail("invalid_argument", e))?;
            Ok(0)
        })
    }
}

/// Start serving on a network thread of its own.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_start(s: *mut rmp_server, err: *mut rmp_error) -> c_int {
    unsafe {
        guard(err, -1, || {
            let s = s.as_mut().ok_or_else(|| bad_arg("server"))?;
            let opts = s.opts.take().ok_or_else(|| {
                fail(
                    "invalid_argument",
                    "the server was already started or stopped",
                )
            })?;
            let topics = std::mem::take(&mut s.topics);
            let h = server::start(opts, topics)
                .map_err(|e| fail("connect_failed", format!("cannot serve: {e}")))?;
            s.handle = Some(h);
            Ok(0)
        })
    }
}

/// The port of listen address number `index`, once started; 0 if there is
/// none, or the server isn't running.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_port(s: *const rmp_server, index: usize) -> u16 {
    unsafe { s.as_ref() }
        .and_then(|s| s.handle.as_ref())
        .and_then(|h| h.local_addrs().get(index).map(|a| a.port()))
        .unwrap_or(0)
}

/// Stop the server without releasing it: every client gets an abort
/// (`shutdown`), and this waits for the server's threads, so no handler
/// runs after it returns. A stopped server can't be started again. Returns
/// 0 (also if it was already stopped, or never started), or -1 if `s` is
/// NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_stop(s: *mut rmp_server, err: *mut rmp_error) -> c_int {
    unsafe {
        guard(err, -1, || {
            let s = s.as_mut().ok_or_else(|| bad_arg("server"))?;
            s.opts = None;
            if let Some(h) = s.handle.take() {
                h.stop();
            }
            Ok(0)
        })
    }
}

/// Stop the server (clients get an abort, shutdown) and release it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_free(s: *mut rmp_server) {
    if !s.is_null() {
        let s = unsafe { Box::from_raw(s) };
        let _ = catch_unwind(AssertUnwindSafe(move || drop(s)));
    }
}

// ---------------------------------------------------------------- status

/// A service's status, by the `status` topic convention (docs/reference/rmp-protocol.md): a
/// level, a one-line summary, and fields of the service's own. A handler
/// fills one in; rmp_client_status returns one.
pub struct rmp_service_status {
    inner: ServiceStatus,
    summary: CString,
    fields: Option<CString>,
    invalid: Option<String>,
}

impl rmp_service_status {
    fn new(inner: ServiceStatus) -> rmp_service_status {
        rmp_service_status {
            summary: cstring(&inner.summary),
            inner,
            fields: None,
            invalid: None,
        }
    }
}

fn to_level(l: rmp_status) -> StatusLevel {
    match l {
        rmp_status::Ok => StatusLevel::Ok,
        rmp_status::Warn => StatusLevel::Warn,
        rmp_status::Error => StatusLevel::Error,
    }
}

/// A status handler: it fills in `st`, which starts at RMP_STATUS_OK with
/// an empty summary. It may run on several threads at once.
pub type rmp_status_handler =
    Option<unsafe extern "C" fn(st: *mut rmp_service_status, user_data: *mut c_void)>;

/// Set the level (RMP_STATUS_OK, RMP_STATUS_WARN, or RMP_STATUS_ERROR: the
/// same three words as a reply's status) and the summary (line breaks
/// become spaces). Returns 0, or -1 if `summary` is NULL or not UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_service_status_set(
    st: *mut rmp_service_status,
    level: rmp_status,
    summary: *const c_char,
) -> c_int {
    let Some(st) = (unsafe { st.as_mut() }) else {
        return -1;
    };
    let Some(summary) = (unsafe { text(summary) }) else {
        st.invalid = Some("the status summary is NULL or not UTF-8".into());
        return -1;
    };
    let fields = std::mem::take(&mut st.inner.fields);
    st.inner = ServiceStatus::new(to_level(level), summary);
    st.inner.fields = fields;
    st.summary = cstring(&st.inner.summary);
    0
}

/// Add a field of the service's own: `value_json` is any JSON value. A
/// `level` or `summary` field is ignored. Returns 0, or -1 if the name is
/// NULL or the value isn't JSON (the client then gets handler_failed).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_service_status_field(
    st: *mut rmp_service_status,
    name: *const c_char,
    value_json: *const c_char,
) -> c_int {
    let Some(st) = (unsafe { st.as_mut() }) else {
        return -1;
    };
    let (Some(name), Some(value)) = (unsafe { text(name) }, unsafe { text(value_json) }) else {
        st.invalid = Some("a status field's name or value is NULL or not UTF-8".into());
        return -1;
    };
    match serde_json::from_str::<serde_json::Value>(value) {
        Ok(v) => {
            st.inner = std::mem::replace(&mut st.inner, ServiceStatus::ok("")).field(name, v);
            st.fields = None;
            0
        }
        Err(e) => {
            st.invalid = Some(format!("status field '{name}' is not JSON: {e}"));
            -1
        }
    }
}

/// Give up: the client gets a handler_failed reply with `message`
/// instead of a status.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_service_status_fail(
    st: *mut rmp_service_status,
    message: *const c_char,
) {
    if let Some(st) = unsafe { st.as_mut() } {
        let why = unsafe { text(message) }.unwrap_or("the status handler failed");
        st.invalid = Some(why.to_string());
    }
}

/// The level.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_service_status_level(st: *const rmp_service_status) -> rmp_status {
    match unsafe { st.as_ref() }.map(|s| s.inner.level) {
        Some(StatusLevel::Ok) => rmp_status::Ok,
        Some(StatusLevel::Warn) => rmp_status::Warn,
        _ => rmp_status::Error,
    }
}

/// The summary ("" if none).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_service_status_summary(
    st: *const rmp_service_status,
) -> *const c_char {
    unsafe { st.as_ref() }.map_or(std::ptr::null(), |s| s.summary.as_ptr())
}

/// The service's own fields, as a JSON object ("{}" if none). Valid until
/// the status changes or is freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_service_status_fields(st: *mut rmp_service_status) -> *const c_char {
    let Some(st) = (unsafe { st.as_mut() }) else {
        return std::ptr::null();
    };
    let fields = &st.inner.fields;
    st.fields
        .get_or_insert_with(|| cstring(&serde_json::Value::Object(fields.clone()).to_string()))
        .as_ptr()
}

/// Release a status from rmp_client_status. (A handler's status belongs to
/// the server: don't free it.)
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_service_status_free(st: *mut rmp_service_status) {
    if !st.is_null() {
        drop(unsafe { Box::from_raw(st) });
    }
}

/// Answer the `status` topic with `handler`, passing it `user_data`. With
/// `slow` set, it runs on a worker thread. Add it before rmp_server_start.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_server_status(
    s: *mut rmp_server,
    handler: rmp_status_handler,
    user_data: *mut c_void,
    slow: c_int,
    err: *mut rmp_error,
) -> c_int {
    unsafe {
        guard(err, -1, || {
            let s = s.as_mut().ok_or_else(|| bad_arg("server"))?;
            not_started(s)?;
            let h = handler.ok_or_else(|| bad_arg("handler"))?;
            let user = user_data as usize;
            let f = move |_req: &server::Request<'_>| -> Reply {
                let mut st = rmp_service_status::new(ServiceStatus::ok(""));
                // SAFETY: the caller promised a valid handler and a
                // thread-safe user_data.
                h(&mut st, user as *mut c_void);
                match st.invalid {
                    Some(why) => Reply::error(msg::code::HANDLER_FAILED, why),
                    None => Reply::json(&st.inner.to_json()),
                }
            };
            let r = if slow != 0 {
                s.topics.add_slow(status::TOPIC, f)
            } else {
                s.topics.add(status::TOPIC, f)
            };
            r.map_err(|e| fail("invalid_argument", e))?;
            Ok(0)
        })
    }
}

/// Ask the service for its `status`. NULL on failure: `unknown_topic` when
/// the service doesn't offer it, `invalid_status` when its answer has no
/// valid level. Release the result with rmp_service_status_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_client_status(
    c: *mut rmp_client,
    err: *mut rmp_error,
) -> *mut rmp_service_status {
    unsafe {
        guard(err, std::ptr::null_mut(), || {
            let c = c.as_mut().ok_or_else(|| bad_arg("client"))?;
            let st = c.inner.status().map_err(client_error)?;
            Ok(Box::into_raw(Box::new(rmp_service_status::new(st))))
        })
    }
}

/// A new secret (`rmp1_...`), into `out` of `len` bytes (at least 49).
/// Returns 0, or -1 if `out` is too small.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmp_new_secret(out: *mut c_char, len: usize) -> c_int {
    let s = auth::new_secret();
    if out.is_null() || len < s.len() + 1 {
        return -1;
    }
    let dst = unsafe { std::slice::from_raw_parts_mut(out, len) };
    copy_into(dst, &s);
    0
}
