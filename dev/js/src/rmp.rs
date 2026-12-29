//! RMP, the rata messaging protocol: clients, servers, TLS, secrets, and
//! ids, on `rata_rs::rmp`.
//!
//! A client is a `SharedClient`: requests are queued from Node's thread
//! (its I/O thread sends them, so a full send buffer never blocks the
//! event loop), and its I/O thread hands each reply (and the error that
//! ends the connection) to a JavaScript function through a threadsafe
//! function. A server's topics are deferred
//! (`Topics::add_deferred`): the network thread hands each request to a
//! JavaScript function the same way, and JavaScript answers later with
//! `respond`, so the network thread never waits for JavaScript; each
//! counts toward `max_inflight` until answered, which bounds what waits
//! for the event loop.
//!
//! In a cluster, a client says which node's copy it wants (`want`), where
//! else the service is (`alternates`), and how long new requests wait
//! while it reconnects to the primary (`reconnectTimeout`); by name, these
//! come from the install. A server started by name follows its node, and
//! answers its primary-only topics only while the node is PRIMARY.

use napi::Status;
use napi::bindgen_prelude::{AsyncTask, Unknown};
use napi::threadsafe_function::{ThreadsafeFunction, ThreadsafeFunctionCallMode};
use napi_derive::napi;
use rata_rs::config::{CertSetting, Config, Want};
use rata_rs::env::Rata;
use rata_rs::rmp::client::{self, ClientOptions, Outgoing};
use rata_rs::rmp::id::{DefaultIdPrefix, IdGen, IdPrefix, PREFIX_LEN};
use rata_rs::rmp::msg::{Issue, code};
use rata_rs::rmp::server::{self, Deferred, Reply, ServerHandle, ServerOptions, Topics};
use rata_rs::rmp::shared::SharedClient;
use rata_rs::rmp::sock::Tuning;
use rata_rs::rmp::{auth, keys, pki, setup};
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use crate::{Blocking, Fail, blocking, rmp_fail};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn invalid(message: impl Into<String>) -> Fail {
    rmp_fail(code::INVALID_ARGUMENT, message)
}

fn ms(what: &str, v: &Value) -> Result<Option<Duration>, Fail> {
    match v {
        Value::Null => Ok(None),
        Value::Number(n) => n
            .as_f64()
            .and_then(|f| Duration::try_from_secs_f64(f / 1000.0).ok())
            .map(Some)
            .ok_or_else(|| invalid(format!("{what} must be a number of milliseconds, not {n}"))),
        other => Err(invalid(format!(
            "{what} must be a number of milliseconds, not {other}"
        ))),
    }
}

fn count(what: &str, v: &Value) -> Result<Option<usize>, Fail> {
    match v {
        Value::Null => Ok(None),
        v => v
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| invalid(format!("{what} must be a whole number, not {v}"))),
    }
}

fn parse_json(what: &str, text: &str) -> Result<Value, Fail> {
    serde_json::from_str(text).map_err(|e| invalid(format!("{what}: {e}")))
}

fn rata_at(root: Option<String>) -> Result<Rata, Fail> {
    match root {
        Some(r) => Rata::from_path(PathBuf::from(r)).map_err(|e| invalid(e.to_string())),
        None => Rata::from_env().map_err(|e| invalid(e.to_string())),
    }
}

fn path_text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

// ---------------------------------------------------------------- secrets, ids

/// A new secret's text (`rmp1_...`).
#[napi]
pub fn new_secret() -> String {
    auth::new_secret()
}

/// The proof of `secret` for a challenge's `nonce`.
#[napi]
pub fn proof(secret: String, nonce: String) -> String {
    auth::proof(&secret, &nonce)
}

/// The secrets in a `.secret` file, in order.
#[napi]
pub fn read_secrets(path: String) -> napi::Result<Vec<String>> {
    let s = auth::read_secrets(Path::new(&path)).map_err(Fail::from)?;
    Ok(s.iter().map(|s| s.text().to_string()).collect())
}

struct Fixed([u8; PREFIX_LEN]);

impl IdPrefix for Fixed {
    fn prefix(&self, _topic: &str) -> [u8; PREFIX_LEN] {
        self.0
    }
}

fn partition_of(p: &str) -> Result<char, Fail> {
    let mut chars = p.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if rata_rs::rmp::id::valid_partition(c) => Ok(c),
        _ => Err(invalid(format!(
            "the partition must be one letter, A to Z, not {p:?}"
        ))),
    }
}

/// The next generated id, with this prefix (4 ASCII letters or digits)
/// and partition, from the process's one counter (which every client's
/// generated ids share).
#[napi]
pub fn next_id(prefix: String, partition: String) -> napi::Result<String> {
    let b = prefix.as_bytes();
    if b.len() != PREFIX_LEN || !b.iter().all(u8::is_ascii_alphanumeric) {
        return Err(invalid(format!(
            "an id prefix is 4 ASCII letters or digits, not {prefix:?}"
        ))
        .into());
    }
    let mut p = [0u8; PREFIX_LEN];
    p.copy_from_slice(b);
    Ok(IdGen::with(Box::new(Fixed(p)), partition_of(&partition)?).next(""))
}

/// The default prefix for a request on `topic`, for the account `user`
/// (this process's if null).
#[napi]
pub fn default_id_prefix(user: Option<String>, topic: String) -> String {
    let p = match user {
        Some(u) => DefaultIdPrefix::for_user(&u),
        None => DefaultIdPrefix::current(),
    };
    String::from_utf8_lossy(&p.prefix(&topic)).into_owned()
}

/// The partition from RMP_PARTITION, or A.
#[napi]
pub fn env_partition() -> String {
    rata_rs::rmp::id::env_partition().to_string()
}

/// What `info` reports as the program until set otherwise.
#[napi]
pub fn default_server_name() -> String {
    format!("rata-dev {} (node)", env!("CARGO_PKG_VERSION"))
}

// ---------------------------------------------------------------- TLS and tuning

/// Client TLS, kept while its file is unchanged: loading the operating
/// system's authorities takes a while (about 120 ms).
type TlsKey = (bool, String, Option<SystemTime>);

static CLIENT_TLS: Mutex<Vec<(TlsKey, Arc<rustls::ClientConfig>)>> = Mutex::new(Vec::new());

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// The client TLS `tls` stands for: "plain" (none), "default" (the
/// operating system's authorities, plus `ca.crt` in `own_ca_dir`), or the
/// path of a PEM file whose authorities alone are trusted.
fn client_tls(
    tls: &str,
    own_ca_dir: Option<&str>,
) -> Result<Option<Arc<rustls::ClientConfig>>, Fail> {
    if tls == "plain" {
        return Ok(None);
    }
    let default = tls == "default";
    let path = if default {
        own_ca_dir.unwrap_or("")
    } else {
        tls
    };
    let stamp = if default {
        mtime(&Path::new(path).join(pki::CA_CRT))
    } else {
        mtime(Path::new(path))
    };
    let key = (default, path.to_string(), stamp);
    if let Some((_, cfg)) = lock(&CLIENT_TLS).iter().find(|(k, _)| *k == key) {
        return Ok(Some(cfg.clone()));
    }
    let trust = if default {
        setup::Trust::Default(Path::new(path))
    } else {
        setup::Trust::File(Path::new(path))
    };
    let cfg = setup::client_tls(trust).map_err(invalid)?;
    let mut cache = lock(&CLIENT_TLS);
    cache.retain(|(k, _)| !(k.0 == key.0 && k.1 == key.1));
    cache.push((key, cfg.clone()));
    Ok(Some(cfg))
}

fn tuning_json(t: &Tuning) -> Value {
    let ms = |d: Option<Duration>| d.map(|d| d.as_millis() as u64);
    json!({
        "nodelay": t.nodelay,
        "quickack": t.quickack,
        "keepalive": ms(t.keepalive),
        "userTimeout": ms(t.user_timeout),
        "sendBuffer": t.send_buffer,
        "recvBuffer": t.recv_buffer,
        "dscp": t.dscp,
    })
}

fn tuning_from(v: &Value) -> Result<Tuning, Fail> {
    let mut t = Tuning::default();
    if !v.is_object() {
        return Ok(t);
    }
    if let Some(b) = v["nodelay"].as_bool() {
        t.nodelay = b;
    }
    if let Some(b) = v["quickack"].as_bool() {
        t.quickack = b;
    }
    t.keepalive = ms("keepalive", &v["keepalive"])?;
    t.user_timeout = ms("userTimeout", &v["userTimeout"])?;
    t.send_buffer = count("sendBuffer", &v["sendBuffer"])?;
    t.recv_buffer = count("recvBuffer", &v["recvBuffer"])?;
    t.dscp = v["dscp"].as_u64().and_then(|n| u8::try_from(n).ok());
    Ok(t)
}

// ---------------------------------------------------------------- settings by name

/// A service's client settings from an install's configuration, as JSON:
/// {host, port, tls, ownCaDir, secret, connectTimeout, requestTimeout,
/// maxMessage, nodelay, want, alternates, reconnectTimeout, tuning}, times
/// in milliseconds; `tls` as `ClientOptions.tls` takes it.
#[napi]
pub fn client_settings(root: Option<String>, name: String) -> napi::Result<String> {
    Ok(client_settings_json(root, &name)?.to_string())
}

fn client_settings_json(root: Option<String>, name: &str) -> Result<Value, Fail> {
    let rata = rata_at(root)?;
    let cfg = Config::load(&rata).map_err(|e| invalid(e.to_string()))?;
    let (o, cert) = setup::client_settings(&rata, &cfg, name).map_err(invalid)?;
    let public = keys::paths(&rata).1;
    let tls = match cert {
        Some(CertSetting::Off) => "plain".to_string(),
        Some(CertSetting::File(f)) => path_text(&public.join(f)),
        None => "default".to_string(),
    };
    Ok(json!({
        "host": o.host,
        "port": o.port,
        "tls": tls,
        "ownCaDir": path_text(&public),
        "secret": o.secret,
        "connectTimeout": o.connect_timeout.as_millis() as u64,
        "requestTimeout": o.request_timeout.as_millis() as u64,
        "maxMessage": o.max_message,
        "nodelay": o.tuning.nodelay,
        "want": o.want.map(Want::as_str),
        "alternates": o.alternates.iter().map(|(h, p)| json!({"host": h, "port": p})).collect::<Vec<_>>(),
        "reconnectTimeout": o.reconnect_timeout.map(|d| d.as_millis() as u64),
        "tuning": tuning_json(&o.tuning),
    }))
}

/// A local service's server settings from an install's configuration:
/// what JavaScript shows (`view`, JSON), and the options themselves, which
/// also pick up new TLS settings and secrets after `rata install`.
#[napi]
pub struct NativeServerBase {
    o: ServerOptions,
    view: String,
}

#[napi]
impl NativeServerBase {
    /// {service, listen, tls: {cert, key} (PEM) or null, secrets: [[file,
    /// secret]], maxMessage, maxInflight, handshakeTimeout, ping}, times in
    /// milliseconds.
    #[napi(getter)]
    pub fn view(&self) -> String {
        self.view.clone()
    }
}

#[napi]
pub fn server_settings(root: Option<String>, name: String) -> napi::Result<NativeServerBase> {
    let rata = rata_at(root)?;
    let o = setup::server_options_for(&rata, &name).map_err(Fail::from)?;
    let tls = if o.tls.is_some() {
        let private = keys::paths(&rata).0;
        let read = |f: &str| {
            std::fs::read_to_string(private.join(f))
                .map_err(|e| invalid(format!("{}: {e}", private.join(f).display())))
        };
        json!({ "cert": read(pki::HOST_CRT)?, "key": read(pki::HOST_KEY)? })
    } else {
        Value::Null
    };
    let view = json!({
        "service": o.service,
        "listen": o.listen.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
        "tls": tls,
        "secrets": o.secrets.iter().map(|s| [s.name.clone(), s.text().to_string()]).collect::<Vec<_>>(),
        "maxMessage": o.max_message,
        "maxInflight": o.max_inflight,
        "handshakeTimeout": o.handshake_timeout.as_millis() as u64,
        "ping": o.ping.as_millis() as u64,
    })
    .to_string();
    Ok(NativeServerBase { o, view })
}

// ---------------------------------------------------------------- clients

/// A reply, as JavaScript gets it; the issues as JSON.
#[napi(object)]
pub struct ReplyData {
    pub status: String,
    pub topic: Option<String>,
    pub id: Option<String>,
    pub content_json: Option<String>,
    pub error_json: Option<String>,
}

/// What a client's I/O thread hands to JavaScript: the reply to the
/// request with id `request`, a reply no request waits for (`request`
/// null), the error that ended the connection (`code` and `message`,
/// `request` null), or, for a client that follows the primary, the
/// failure of the request with id `request` (`code` and `message`).
#[napi(object)]
pub struct ClientEvent {
    pub request: Option<String>,
    pub reply: Option<ReplyData>,
    pub code: Option<String>,
    pub message: Option<String>,
}

fn reply_data(r: &client::Reply) -> ReplyData {
    ReplyData {
        status: r.status.as_str().to_string(),
        topic: r.topic.clone(),
        id: r.id.clone(),
        content_json: r.content_raw().map(|c| c.get().to_string()),
        error_json: (!r.error.is_empty())
            .then(|| serde_json::to_string(&r.error).unwrap_or_else(|_| "[]".into())),
    }
}

fn event(request: Option<String>, r: Result<client::Reply, client::Error>) -> ClientEvent {
    match r {
        Ok(reply) => ClientEvent {
            request,
            reply: Some(reply_data(&reply)),
            code: None,
            message: None,
        },
        Err(e) => ClientEvent {
            request,
            reply: None,
            code: Some(e.code),
            message: Some(e.message),
        },
    }
}

type OnEvent = ThreadsafeFunction<ClientEvent, Unknown<'static>, ClientEvent, Status, false>;

/// Client options from JavaScript's (JSON): {host, port, tls, ownCaDir,
/// secret, connectTimeout, requestTimeout, maxMessage, partition, nodelay,
/// want, alternates ([{host, port}]), reconnectTimeout, tuning}, times in
/// milliseconds.
fn client_options(v: &Value) -> Result<ClientOptions, Fail> {
    let host = v["host"]
        .as_str()
        .ok_or_else(|| invalid("the options need a host"))?;
    let port = match &v["port"] {
        Value::Null => rata_rs::rmp::msg::DEFAULT_PORT,
        p => p
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .ok_or_else(|| invalid(format!("port must be 0 to 65535, not {p}")))?,
    };
    let mut o = ClientOptions::new(host, port);
    let tls = v["tls"].as_str().unwrap_or("plain");
    o.tls = client_tls(tls, v["ownCaDir"].as_str())?;
    if let Some(s) = v["secret"].as_str() {
        if !auth::valid_secret(s.trim()) {
            return Err(invalid("the secret is not an RMP secret (rmp1_...)"));
        }
        o.secret = Some(s.trim().to_string());
    }
    if let Some(d) = ms("connectTimeout", &v["connectTimeout"])? {
        o.connect_timeout = d;
    }
    if let Some(d) = ms("requestTimeout", &v["requestTimeout"])? {
        o.request_timeout = d;
    }
    if let Some(n) = count("maxMessage", &v["maxMessage"])? {
        o.max_message = n;
    }
    if let Some(p) = v["partition"].as_str() {
        o.partition = Some(partition_of(p)?);
    }
    o.tuning = tuning_from(&v["tuning"])?;
    if let Some(b) = v["nodelay"].as_bool() {
        o.tuning.nodelay = b;
    }
    o.want = match &v["want"] {
        Value::Null => None,
        w => Some(w.as_str().and_then(Want::parse).ok_or_else(|| {
            invalid(format!(
                "want must be \"primary\", \"local\", \"any\", or null, not {w}"
            ))
        })?),
    };
    o.alternates = match &v["alternates"] {
        Value::Null => Vec::new(),
        Value::Array(list) => list
            .iter()
            .map(|a| {
                let host = a["host"].as_str();
                let port = a["port"].as_u64().and_then(|n| u16::try_from(n).ok());
                match (host, port) {
                    (Some(h), Some(p)) => Ok((h.to_string(), p)),
                    _ => Err(invalid(format!(
                        "alternates are {{host, port}} objects, not {a}"
                    ))),
                }
            })
            .collect::<Result<_, _>>()?,
        other => return Err(invalid(format!("alternates must be a list, not {other}"))),
    };
    o.reconnect_timeout = ms("reconnectTimeout", &v["reconnectTimeout"])?;
    Ok(o)
}

fn content(text: Option<String>) -> Result<Option<Box<RawValue>>, Fail> {
    text.map(|t| {
        RawValue::from_string(t).map_err(|e| {
            rmp_fail(
                code::INVALID_CONTENT,
                format!("the content isn't JSON: {e}"),
            )
        })
    })
    .transpose()
}

/// A connection to an RMP service, shared by every request.
#[napi]
pub struct NativeClient {
    c: SharedClient,
    /// Let go once the connection is over, so Node can exit.
    on_event: Mutex<Option<Arc<OnEvent>>>,
}

fn open(o: ClientOptions, on_event: OnEvent) -> Result<NativeClient, Fail> {
    let c = SharedClient::connect(o)?;
    let on_event = Arc::new(on_event);
    let f = on_event.clone();
    c.on_unclaimed(move |r| {
        f.call(event(None, r), ThreadsafeFunctionCallMode::NonBlocking);
    });
    Ok(NativeClient {
        c,
        on_event: Mutex::new(Some(on_event)),
    })
}

/// Connect with these options (JSON); `on_event` gets every reply and the
/// end of the connection.
#[napi(ts_return_type = "Promise<NativeClient>")]
pub fn client_connect(options: String, on_event: OnEvent) -> AsyncTask<Blocking<NativeClient>> {
    blocking(move || {
        let o = client_options(&parse_json("the options", &options)?)?;
        open(o, on_event)
    })
}

#[napi]
impl NativeClient {
    /// Send a request with a generated id; its reply goes to `on_event`
    /// with `request` set to the id, which this returns. A client that
    /// follows the primary also hands `on_event` each request's failure
    /// (the connection it was sent on ended, or `no_primary`), with
    /// `request` set, since its connection's end isn't the client's.
    #[napi]
    pub fn request(
        &self,
        topic: String,
        content_json: Option<String>,
        ignore: Vec<String>,
    ) -> napi::Result<String> {
        let content = content(content_json)?;
        let ignore: Vec<&str> = ignore.iter().map(String::as_str).collect();
        let Some(f) = lock(&self.on_event).clone() else {
            return Err(rmp_fail(client::CLOSED, "the connection is closed").into());
        };
        // The id, once known, and a failure that came before it was.
        let slot: Arc<Mutex<(Option<String>, Option<client::Error>)>> = Arc::default();
        let follows = self.c.follows();
        let (f2, slot2) = (f.clone(), slot.clone());
        let id = self
            .c
            .request_then(&topic, &ignore, content.as_deref(), move |r| match r {
                Ok(reply) => {
                    let id = reply.id.clone();
                    f2.call(
                        event(id, Ok(reply)),
                        ThreadsafeFunctionCallMode::NonBlocking,
                    );
                }
                // Otherwise the error that ends the connection goes to
                // on_event once, as unclaimed.
                Err(e) if follows => {
                    let mut s = lock(&slot2);
                    match s.0.clone() {
                        Some(id) => {
                            drop(s);
                            f2.call(
                                event(Some(id), Err(e)),
                                ThreadsafeFunctionCallMode::NonBlocking,
                            );
                        }
                        None => s.1 = Some(e),
                    }
                }
                Err(_) => {}
            })
            .map_err(Fail::from)?;
        let early = {
            let mut s = lock(&slot);
            s.0 = Some(id.clone());
            s.1.take()
        };
        if let Some(e) = early {
            f.call(
                event(Some(id.clone()), Err(e)),
                ThreadsafeFunctionCallMode::NonBlocking,
            );
        }
        Ok(id)
    }

    /// Send a request without waiting for its reply, which `on_event` gets
    /// as unclaimed.
    #[napi]
    pub fn send(
        &self,
        topic: String,
        id: Option<String>,
        content_json: Option<String>,
        ignore: Vec<String>,
    ) -> napi::Result<()> {
        let content = content(content_json)?;
        let ignore: Vec<&str> = ignore.iter().map(String::as_str).collect();
        self.c
            .send(&Outgoing {
                topic: &topic,
                id: id.as_deref(),
                ignore: &ignore,
                content: content.as_deref(),
            })
            .map_err(Fail::from)?;
        Ok(())
    }

    /// Stop waiting for a request's reply.
    #[napi]
    pub fn cancel(&self, id: String) -> bool {
        self.c.cancel(&id)
    }

    #[napi(getter)]
    pub fn challenged(&self) -> bool {
        self.c.challenged()
    }

    /// The node of the server connected to, as JSON: {cluster, node,
    /// state, epoch, primary}; null outside a cluster.
    #[napi]
    pub fn node(&self) -> Option<String> {
        self.c.node().map(|n| {
            json!({
                "cluster": n.cluster,
                "node": n.node,
                "state": n.state,
                "epoch": n.epoch,
                "primary": n.primary,
            })
            .to_string()
        })
    }

    /// Whether the client follows the primary, reconnecting as needed.
    #[napi(getter)]
    pub fn follows(&self) -> bool {
        self.c.follows()
    }

    /// Close the connection (waiting requests get `closed`), and let go
    /// of `on_event`, so Node can exit.
    #[napi]
    pub fn close(&self) {
        self.c.close();
        lock(&self.on_event).take();
    }
}

// ---------------------------------------------------------------- server

/// A request, as JavaScript gets it; `token` names it in `respond`.
#[napi(object)]
pub struct ServerRequest {
    pub token: u32,
    pub topic: String,
    pub id: Option<String>,
    pub content_json: Option<String>,
    pub ignore: Vec<String>,
    pub secret: Option<String>,
    pub peer: String,
    /// The connection it came on (a number no other connection has had).
    pub connection: f64,
}

type OnRequest = ThreadsafeFunction<ServerRequest, Unknown<'static>, ServerRequest, Status, false>;

#[derive(Default)]
struct Waiting {
    next: AtomicU32,
    replies: Mutex<HashMap<u32, Deferred>>,
}

/// An RMP server whose handlers are JavaScript functions.
#[napi]
pub struct NativeServer {
    handle: Mutex<Option<ServerHandle>>,
    waiting: Arc<Waiting>,
    started: std::sync::atomic::AtomicBool,
}

fn listen_addrs(listen: &[String]) -> Result<Vec<SocketAddr>, Fail> {
    let mut out = Vec::new();
    for a in listen {
        if let Ok(sa) = a.parse::<SocketAddr>() {
            out.push(sa);
            continue;
        }
        let found = a
            .to_socket_addrs()
            .map_err(|e| invalid(format!("listen address {a:?}: {e}")))?;
        out.extend(found);
    }
    Ok(out)
}

fn pem(v: &Value) -> Option<Vec<u8>> {
    match v {
        Value::String(s) => Some(s.clone().into_bytes()),
        _ => None,
    }
}

/// Server options from JavaScript's (JSON), on top of `base`'s: service,
/// server, listen, tls ({cert, key} PEM text, null, or "base"), secrets
/// ([[file, secret]] or "base"), maxMessage, maxInflight,
/// handshakeTimeout, ping (milliseconds), busyPoll.
fn server_options(v: &Value, base: Option<&NativeServerBase>) -> Result<ServerOptions, Fail> {
    let mut o = base.map(|b| b.o.clone()).unwrap_or_default();
    if let Some(s) = v["service"].as_str() {
        o.service = s.to_string();
    }
    if let Some(s) = v["server"].as_str() {
        o.server = s.to_string();
    }
    if let Some(l) = v["listen"].as_array() {
        let l: Vec<String> = l
            .iter()
            .map(|a| {
                a.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| invalid("listen addresses are strings"))
            })
            .collect::<Result<_, _>>()?;
        o.listen = listen_addrs(&l)?;
    }
    match &v["tls"] {
        Value::String(s) if s == "base" && base.is_some() => {}
        Value::Null => {
            o.tls = None;
            o.reload = None;
        }
        t => {
            let (Some(cert), Some(key)) = (pem(&t["cert"]), pem(&t["key"])) else {
                return Err(invalid("tls must be {cert, key} with PEM text, or null"));
            };
            o.tls = Some(setup::server_tls_pem(&cert, &key, "the tls option").map_err(invalid)?);
            o.reload = None;
        }
    }
    match &v["secrets"] {
        Value::String(s) if s == "base" && base.is_some() => {}
        Value::Null => {
            o.secrets = Vec::new();
            o.reload = None;
        }
        Value::Array(list) => {
            o.secrets = list
                .iter()
                .map(|pair| match (pair[0].as_str(), pair[1].as_str()) {
                    (Some(n), Some(s)) => auth::Secret::new(n, s.trim())
                        .map_err(|e| invalid(format!("secret {n:?}: {e}"))),
                    _ => Err(invalid("secrets are [file name, secret] pairs")),
                })
                .collect::<Result<_, _>>()?;
            o.reload = None;
        }
        other => return Err(invalid(format!("secrets must be a list, not {other}"))),
    }
    if let Some(n) = count("maxMessage", &v["maxMessage"])? {
        o.max_message = n;
    }
    if let Some(n) = count("maxInflight", &v["maxInflight"])? {
        o.max_inflight = n;
    }
    if let Some(d) = ms("handshakeTimeout", &v["handshakeTimeout"])? {
        o.handshake_timeout = d;
    }
    if let Some(d) = ms("ping", &v["ping"])? {
        o.ping = d;
    }
    if let Some(b) = v["busyPoll"].as_bool() {
        o.busy_poll = b;
    }
    Ok(o)
}

/// What a handler answers through `respond_issues`, as JSON:
/// [{level, code, message, detail?}].
fn issues_reply(json: &str) -> Reply {
    match serde_json::from_str::<Vec<Issue>>(json) {
        Ok(issues) => Reply::issues(issues),
        Err(e) => Reply::error(
            code::HANDLER_FAILED,
            format!("the handler's issues aren't valid: {e}"),
        ),
    }
}

impl Default for NativeServer {
    fn default() -> Self {
        Self::new()
    }
}

#[napi]
impl NativeServer {
    #[napi(constructor)]
    pub fn new() -> NativeServer {
        NativeServer {
            handle: Mutex::new(None),
            waiting: Arc::new(Waiting::default()),
            started: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Check a topic name as `start` will (null if it is fine, else why).
    #[napi]
    pub fn check_topic(name: String) -> Option<String> {
        Topics::new().add(&name, |_| Reply::ok()).err()
    }

    /// Serve `topics` with these options (JSON) on top of `base`'s;
    /// `on_request` gets every request on them, to answer with `respond`
    /// or `respond_issues`. In a cluster, the topics in `primary_only` are
    /// answered only while the server's node is PRIMARY (elsewhere,
    /// `not_primary`, without `on_request` hearing of them).
    #[napi]
    pub fn start(
        &self,
        options: String,
        base: Option<&NativeServerBase>,
        topics: Vec<String>,
        primary_only: Vec<String>,
        on_request: OnRequest,
    ) -> napi::Result<()> {
        if self.started.swap(true, Ordering::SeqCst) {
            return Err(invalid("the server was already started").into());
        }
        let o = server_options(&parse_json("the options", &options)?, base)?;
        let on_request = Arc::new(on_request);
        let mut t = Topics::new();
        for name in &topics {
            let (f, waiting) = (on_request.clone(), self.waiting.clone());
            t.add_deferred(name, move |req, d| {
                let token = waiting.next.fetch_add(1, Ordering::Relaxed);
                lock(&waiting.replies).insert(token, d);
                let r = ServerRequest {
                    token,
                    topic: req.topic().to_string(),
                    id: req.id().map(str::to_string),
                    content_json: req.content_raw().map(|c| c.get().to_string()),
                    ignore: req.ignored_codes().to_vec(),
                    secret: req.secret().map(str::to_string),
                    peer: req.peer().to_string(),
                    connection: req.connection() as f64,
                };
                if f.call(r, ThreadsafeFunctionCallMode::NonBlocking) != Status::Ok {
                    // Node is going away: answer handler_failed.
                    lock(&waiting.replies).remove(&token);
                }
            })
            .map_err(invalid)?;
        }
        for name in &primary_only {
            t.primary_only(name).map_err(invalid)?;
        }
        let h = server::start(o, t)
            .map_err(|e| rmp_fail(code::CONNECT_FAILED, format!("cannot serve: {e}")))?;
        *lock(&self.handle) = Some(h);
        Ok(())
    }

    /// Answer a request ok, with this content (JSON, checked) or none.
    #[napi]
    pub fn respond(&self, token: u32, content_json: Option<String>) {
        if let Some(d) = lock(&self.waiting.replies).remove(&token) {
            d.reply(match content_json {
                None => Reply::ok(),
                Some(c) => match serde_json::from_str::<&RawValue>(&c) {
                    Ok(_) => Reply::raw(c.into_bytes()),
                    Err(e) => Reply::error(
                        code::HANDLER_FAILED,
                        format!("the handler's content is not JSON: {e}"),
                    ),
                },
            });
        }
    }

    /// Answer a request with issues (JSON: [{level, code, message,
    /// detail?}]).
    #[napi]
    pub fn respond_issues(&self, token: u32, issues_json: String) {
        if let Some(d) = lock(&self.waiting.replies).remove(&token) {
            d.reply(issues_reply(&issues_json));
        }
    }

    /// The addresses listened on, with the ports given, such as
    /// "127.0.0.1:7767" or "[::1]:7767".
    #[napi]
    pub fn addrs(&self) -> Vec<String> {
        lock(&self.handle)
            .as_ref()
            .map(|h| h.local_addrs().iter().map(|a| a.to_string()).collect())
            .unwrap_or_default()
    }

    #[napi(getter)]
    pub fn running(&self) -> bool {
        lock(&self.handle).is_some()
    }

    /// Stop: clients get an abort (`shutdown`). Requests still waiting for
    /// JavaScript are dropped.
    #[napi]
    pub fn stop(&self) {
        self.started.store(true, Ordering::SeqCst);
        let h = lock(&self.handle).take();
        if let Some(h) = h {
            h.stop();
        }
        lock(&self.waiting.replies).clear();
    }
}
