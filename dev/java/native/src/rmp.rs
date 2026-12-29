//! RMP, the rata messaging protocol: clients, servers, TLS, secrets, and
//! ids, on `rata_rs::rmp`.
//!
//! A client is a `SharedClient`: any Java thread may send on it (sending
//! only queues; the client's I/O thread writes). A blocking request
//! waits on the calling thread; an async one's reply (or the error that
//! ends the connection) is queued for the client's Java event thread,
//! which reads the queue with `clientNextEvent`. A server's topics are
//! deferred (`Topics::add_deferred`): the network thread queues each
//! request for the server's Java dispatch thread (`serverNext`), and Java
//! answers later with `serverRespond`, from any thread. So the network
//! thread never waits for Java, and no rata thread calls into the JVM.
//! Each request counts toward `max_inflight` until answered, which bounds
//! the queue per connection.
//!
//! In a cluster, options by name say which node's copy a client wants,
//! where else the service is, and how long to wait for a new primary (a
//! `SharedClient` follows it by itself); a client's `node` is the
//! server's node; and a server by name follows its node (the `cluster`
//! feature), answering `not_primary` on its primary-only topics.

use jni::EnvUnowned;
use jni::objects::{JClass, JObjectArray, JString};
use rata_rs::config::{CertSetting, Config};
use rata_rs::env::Rata;
use rata_rs::rmp::client::{self, ClientOptions, Outgoing};
use rata_rs::rmp::id::{DefaultIdPrefix, IdGen, IdPrefix, PREFIX_LEN};
use rata_rs::rmp::msg::{Issue, code};
use rata_rs::rmp::node::Want;
use rata_rs::rmp::server::{self, Deferred, Reply, ServerHandle, ServerOptions, Topics};
use rata_rs::rmp::shared::SharedClient;
use rata_rs::rmp::sock::Tuning;
use rata_rs::rmp::{auth, keys, pki, setup};
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::{Duration, SystemTime};

use crate::{Fail, handles, jstring, jstrings, opt_string, rmp_fail, run, string, strings};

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
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpNewSecret<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
) -> JString<'l> {
    run(&mut env, |env| jstring(env, Some(&auth::new_secret())))
}

/// The proof of `secret` for a challenge's `nonce`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpProof<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    secret: JString<'l>,
    nonce: JString<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        let secret = string(env, &secret, "the secret")?;
        let nonce = string(env, &nonce, "the nonce")?;
        jstring(env, Some(&auth::proof(&secret, &nonce)))
    })
}

/// Whether `secret` is an RMP secret's text.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpValidSecret<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    secret: JString<'l>,
) -> bool {
    run(&mut env, |env| {
        let secret = string(env, &secret, "the secret")?;
        Ok(auth::valid_secret(secret.trim()))
    })
}

/// The secrets in a `.secret` file's text (`name` names it in errors), in
/// order: `invalid_argument` if a line isn't a secret or there is none.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpParseSecrets<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    name: JString<'l>,
    text: JString<'l>,
) -> JObjectArray<'l, JString<'l>> {
    run(&mut env, |env| {
        let name = string(env, &name, "the name")?;
        let text = string(env, &text, "the text")?;
        let s = auth::parse_secrets(&name, &text).map_err(invalid)?;
        let items: Vec<Option<&str>> = s.iter().map(|s| Some(s.text())).collect();
        jstrings(env, &items)
    })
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
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpNextId<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    prefix: JString<'l>,
    partition: JString<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        let prefix = string(env, &prefix, "the prefix")?;
        let partition = string(env, &partition, "the partition")?;
        let b = prefix.as_bytes();
        if b.len() != PREFIX_LEN || !b.iter().all(u8::is_ascii_alphanumeric) {
            return Err(invalid(format!(
                "an id prefix is 4 ASCII letters or digits, not {prefix:?}"
            )));
        }
        let mut p = [0u8; PREFIX_LEN];
        p.copy_from_slice(b);
        let id = IdGen::with(Box::new(Fixed(p)), partition_of(&partition)?).next("");
        jstring(env, Some(&id))
    })
}

/// The default prefix for a request on `topic`, for the account `user`
/// (this process's if null).
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpDefaultIdPrefix<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    user: JString<'l>,
    topic: JString<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        let user = opt_string(env, &user)?;
        let topic = string(env, &topic, "the topic")?;
        let p = match user {
            Some(u) => DefaultIdPrefix::for_user(&u),
            None => DefaultIdPrefix::current(),
        };
        let prefix = String::from_utf8_lossy(&p.prefix(&topic)).into_owned();
        jstring(env, Some(&prefix))
    })
}

/// The partition from RMP_PARTITION, or A.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpEnvPartition<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        jstring(env, Some(&rata_rs::rmp::id::env_partition().to_string()))
    })
}

/// What `info` reports as the program until set otherwise.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpDefaultServerName<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        let name = format!("rata-dev {} (java)", env!("CARGO_PKG_VERSION"));
        jstring(env, Some(&name))
    })
}

/// Why a topic name can't be served (null if it can).
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpCheckTopic<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    name: JString<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        let name = string(env, &name, "the topic")?;
        let why = Topics::new().add(&name, |_| Reply::ok()).err();
        jstring(env, why.as_deref())
    })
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

/// Check client TLS settings (and keep them for connecting): "default"
/// with a folder (or null), or a PEM file of authorities.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpCheckClientTls<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    tls: JString<'l>,
    own_ca_dir: JString<'l>,
) {
    run(&mut env, |env| {
        let tls = string(env, &tls, "tls")?;
        let dir = opt_string(env, &own_ca_dir)?;
        client_tls(&tls, dir.as_deref())?;
        Ok(())
    })
}

/// Check a server's certificate chain and key (PEM text).
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpCheckServerTls<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    cert: JString<'l>,
    key: JString<'l>,
) {
    run(&mut env, |env| {
        let cert = string(env, &cert, "the certificate")?;
        let key = string(env, &key, "the key")?;
        setup::server_tls_pem(cert.as_bytes(), key.as_bytes(), "TLS").map_err(invalid)?;
        Ok(())
    })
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
/// maxMessage, nodelay, tuning, want, alternates, minEpoch,
/// reconnectTimeout}, times in milliseconds; `tls` as `clientConnect`
/// takes it; in a cluster, `want` and the rest as `ClientOptions` has
/// them (`alternates` as [[host, port]]).
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpClientSettings<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    root: JString<'l>,
    name: JString<'l>,
) -> JString<'l> {
    run(&mut env, |env| {
        let root = opt_string(env, &root)?;
        let name = string(env, &name, "the name")?;
        let rata = rata_at(root)?;
        let cfg = Config::load(&rata).map_err(|e| invalid(e.to_string()))?;
        let (o, cert) = setup::client_settings(&rata, &cfg, &name).map_err(invalid)?;
        let public = keys::paths(&rata).1;
        let tls = match cert {
            Some(CertSetting::Off) => "plain".to_string(),
            Some(CertSetting::File(f)) => path_text(&public.join(f)),
            None => "default".to_string(),
        };
        let v = json!({
            "host": o.host,
            "port": o.port,
            "tls": tls,
            "ownCaDir": path_text(&public),
            "secret": o.secret,
            "connectTimeout": o.connect_timeout.as_millis() as u64,
            "requestTimeout": o.request_timeout.as_millis() as u64,
            "maxMessage": o.max_message,
            "nodelay": o.tuning.nodelay,
            "tuning": tuning_json(&o.tuning),
            "want": o.want.map(|w| w.as_str()),
            "alternates": o.alternates.iter().map(|(h, p)| json!([h, p])).collect::<Vec<_>>(),
            "minEpoch": o.min_epoch,
            "reconnectTimeout": o.reconnect_timeout.map(|d| d.as_millis() as u64),
        });
        jstring(env, Some(&v.to_string()))
    })
}

/// A local service's server settings from an install's configuration:
/// the options themselves (which also pick up new TLS settings and
/// secrets after `rata install`), and what Java shows of them.
struct ServerBase {
    o: ServerOptions,
    view: String,
}

/// The server settings of a local service: their id. `rmpServerBaseView`
/// gives {service, listen, tls (true or false), secrets: [[file,
/// secret]], maxMessage, maxInflight, handshakeTimeout, ping, workers},
/// times in milliseconds.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpServerSettings<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    root: JString<'l>,
    name: JString<'l>,
) -> i64 {
    run(&mut env, |env| {
        let root = opt_string(env, &root)?;
        let name = string(env, &name, "the name")?;
        let rata = rata_at(root)?;
        let o = setup::server_options_for(&rata, &name).map_err(Fail::from)?;
        let view = json!({
            "service": o.service,
            "listen": o.listen.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
            "tls": o.tls.is_some(),
            "secrets": o.secrets.iter().map(|s| [s.name.clone(), s.text().to_string()]).collect::<Vec<_>>(),
            "maxMessage": o.max_message,
            "maxInflight": o.max_inflight,
            "handshakeTimeout": o.handshake_timeout.as_millis() as u64,
            "ping": o.ping.as_millis() as u64,
            "workers": o.workers,
        })
        .to_string();
        Ok(handles::put(ServerBase { o, view }))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_rmpServerBaseView<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> JString<'l> {
    run(&mut env, |env| {
        let b = base(id)?;
        jstring(env, Some(&b.view))
    })
}

fn base(id: i64) -> Result<Arc<ServerBase>, Fail> {
    handles::get(id, || invalid("the server options were released"))
}

// ---------------------------------------------------------------- clients

/// A reply as Java gets it: [status, topic, id, content, error], the
/// content and the issues as JSON (null when absent).
fn reply_items(r: &client::Reply) -> [Option<String>; 5] {
    [
        Some(r.status.as_str().to_string()),
        r.topic.clone(),
        r.id.clone(),
        r.content_raw().map(|c| c.get().to_string()),
        (!r.error.is_empty())
            .then(|| serde_json::to_string(&r.error).unwrap_or_else(|_| "[]".into())),
    ]
}

/// What a client's queue holds for its Java event thread.
enum ClientEvent {
    /// The reply to an async request.
    Reply(client::Reply),
    /// The error that ended the connection.
    Failed(client::Error),
    /// Closed: the event thread stops.
    End,
}

struct NativeClient {
    c: SharedClient,
    events: Mutex<mpsc::Receiver<ClientEvent>>,
    /// Cloned into each async request; taken by `close`.
    tx: Mutex<Option<mpsc::Sender<ClientEvent>>>,
}

impl Drop for NativeClient {
    fn drop(&mut self) {
        self.c.close();
    }
}

fn get_client(id: i64) -> Result<Arc<NativeClient>, Fail> {
    handles::get(id, || rmp_fail(client::CLOSED, "the connection is closed"))
}

/// Client options from Java's (JSON): {host, port, tls, ownCaDir, secret,
/// connectTimeout, requestTimeout, maxMessage, partition, nodelay,
/// tuning, want, alternates, minEpoch, reconnectTimeout}, times in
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
    if let Some(w) = v["want"].as_str() {
        o.want =
            Some(Want::parse(w).ok_or_else(|| {
                invalid(format!("want must be primary, local, or any, not {w:?}"))
            })?);
    }
    if let Some(list) = v["alternates"].as_array() {
        for a in list {
            let (Some(h), Some(p)) = (
                a[0].as_str(),
                a[1].as_u64().and_then(|n| u16::try_from(n).ok()),
            ) else {
                return Err(invalid("alternates are [host, port] pairs"));
            };
            o.alternates.push((h.to_string(), p));
        }
    }
    if let Some(n) = v["minEpoch"].as_u64() {
        o.min_epoch = n;
    }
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

/// Connect with these options (JSON): the client's id.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_clientConnect<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    options: JString<'l>,
) -> i64 {
    run(&mut env, |env| {
        let options = string(env, &options, "the options")?;
        let o = client_options(&parse_json("the options", &options)?)?;
        let c = SharedClient::connect(o)?;
        let (tx, rx) = mpsc::channel();
        Ok(handles::put(NativeClient {
            c,
            events: Mutex::new(rx),
            tx: Mutex::new(Some(tx)),
        }))
    })
}

/// Send a request with a generated id and wait for its reply: [status,
/// topic, id, content, error].
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_clientRequest<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    topic: JString<'l>,
    content_json: JString<'l>,
    ignore: JObjectArray<'l, JString<'l>>,
) -> JObjectArray<'l, JString<'l>> {
    run(&mut env, |env| {
        let c = get_client(id)?;
        let topic = string(env, &topic, "the topic")?;
        let content = content(opt_string(env, &content_json)?)?;
        let ignore = strings(env, &ignore)?;
        let ignore: Vec<&str> = ignore.iter().map(String::as_str).collect();
        let reply = c.c.request(&topic, &ignore, content.as_deref())?;
        let items = reply_items(&reply);
        let refs: Vec<Option<&str>> = items.iter().map(Option::as_deref).collect();
        jstrings(env, &refs)
    })
}

/// Send a request with a generated id and return the id at once; its
/// reply goes to the client's queue (`clientNextEvent`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_clientRequestAsync<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    topic: JString<'l>,
    content_json: JString<'l>,
    ignore: JObjectArray<'l, JString<'l>>,
) -> JString<'l> {
    run(&mut env, |env| {
        let c = get_client(id)?;
        let topic = string(env, &topic, "the topic")?;
        let content = content(opt_string(env, &content_json)?)?;
        let ignore = strings(env, &ignore)?;
        let ignore: Vec<&str> = ignore.iter().map(String::as_str).collect();
        let Some(tx) = lock(&c.tx).clone() else {
            return Err(rmp_fail(client::CLOSED, "the connection is closed"));
        };
        let rid =
            c.c.request_then(&topic, &ignore, content.as_deref(), move |r| {
                let _ = tx.send(match r {
                    Ok(reply) => ClientEvent::Reply(reply),
                    Err(e) => ClientEvent::Failed(e),
                });
            })?;
        jstring(env, Some(&rid))
    })
}

/// Wait for the next event of a client's async requests: ["reply",
/// status, topic, id, content, error], ["failed", code, message], or null
/// once the client is closed.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_clientNextEvent<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> JObjectArray<'l, JString<'l>> {
    run(&mut env, |env| {
        let Ok(c) = get_client(id) else {
            return Ok(JObjectArray::<JString>::null());
        };
        let ev = lock(&c.events).recv();
        drop(c);
        match ev {
            Ok(ClientEvent::Reply(r)) => {
                let items = reply_items(&r);
                let mut refs: Vec<Option<&str>> = vec![Some("reply")];
                refs.extend(items.iter().map(Option::as_deref));
                jstrings(env, &refs)
            }
            Ok(ClientEvent::Failed(e)) => {
                jstrings(env, &[Some("failed"), Some(&e.code), Some(&e.message)])
            }
            Ok(ClientEvent::End) | Err(_) => Ok(JObjectArray::<JString>::null()),
        }
    })
}

/// Send a request without waiting for its reply, which `clientRecv`
/// returns.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_clientSend<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    topic: JString<'l>,
    rid: JString<'l>,
    content_json: JString<'l>,
    ignore: JObjectArray<'l, JString<'l>>,
) {
    run(&mut env, |env| {
        let c = get_client(id)?;
        let topic = string(env, &topic, "the topic")?;
        let rid = opt_string(env, &rid)?;
        let content = content(opt_string(env, &content_json)?)?;
        let ignore = strings(env, &ignore)?;
        let ignore: Vec<&str> = ignore.iter().map(String::as_str).collect();
        c.c.send(&Outgoing {
            topic: &topic,
            id: rid.as_deref(),
            ignore: &ignore,
            content: content.as_deref(),
        })?;
        Ok(())
    })
}

/// The next reply no request waits for: [status, topic, id, content,
/// error].
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_clientRecv<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> JObjectArray<'l, JString<'l>> {
    run(&mut env, |env| {
        let c = get_client(id)?;
        let reply = c.c.recv()?;
        let items = reply_items(&reply);
        let refs: Vec<Option<&str>> = items.iter().map(Option::as_deref).collect();
        jstrings(env, &refs)
    })
}

/// Stop waiting for an async request's reply.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_clientCancel<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    rid: JString<'l>,
) -> bool {
    run(&mut env, |env| {
        let rid = string(env, &rid, "the id")?;
        Ok(get_client(id).is_ok_and(|c| c.c.cancel(&rid)))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_clientChallenged<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> bool {
    run(&mut env, |_| Ok(get_client(id)?.c.challenged()))
}

/// The node of the server connected to, as JSON ({cluster, node, state,
/// epoch, primary}), or null outside a cluster.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_clientNode<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> JString<'l> {
    run(&mut env, |env| {
        let out = get_client(id)?.c.node().map(|n| {
            json!({
                "cluster": n.cluster,
                "node": n.node,
                "state": n.state,
                "epoch": n.epoch,
                "primary": n.primary,
            })
            .to_string()
        });
        jstring(env, out.as_deref())
    })
}

/// Whether the client follows the primary, reconnecting as needed.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_clientFollows<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> bool {
    run(&mut env, |_| Ok(get_client(id)?.c.follows()))
}

/// Close the connection: waiting requests fail with `closed`, and the
/// event thread gets its end.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_clientClose<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) {
    run(&mut env, |_| {
        if let Ok(c) = get_client(id) {
            c.c.close();
            if let Some(tx) = lock(&c.tx).take() {
                let _ = tx.send(ClientEvent::End);
            }
        }
        Ok(())
    })
}

// ---------------------------------------------------------------- server

/// A request, waiting for the server's Java dispatch thread.
struct Incoming {
    token: i64,
    connection: u64,
    topic: String,
    id: Option<String>,
    content: Option<String>,
    secret: Option<String>,
    peer: String,
    ignore: Vec<String>,
}

enum ServerEvent {
    Request(Incoming),
    End,
}

struct NativeServer {
    handle: Mutex<Option<ServerHandle>>,
    replies: Arc<Mutex<HashMap<i64, Deferred>>>,
    events: Mutex<mpsc::Receiver<ServerEvent>>,
    tx: Mutex<Option<mpsc::Sender<ServerEvent>>>,
    addrs: Vec<String>,
}

impl NativeServer {
    fn stop(&self) {
        let h = lock(&self.handle).take();
        if let Some(h) = h {
            h.stop();
        }
        lock(&self.replies).clear();
        if let Some(tx) = lock(&self.tx).take() {
            let _ = tx.send(ServerEvent::End);
        }
    }
}

impl Drop for NativeServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn get_server(id: i64) -> Result<Arc<NativeServer>, Fail> {
    handles::get(id, || invalid("the server was closed"))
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

/// Server options from Java's (JSON), on top of `base`'s: service,
/// server, listen, tls ({cert, key} PEM text, null, or "base"), secrets
/// ([[file, secret]] or "base"), maxMessage, maxInflight,
/// handshakeTimeout, ping (milliseconds), busyPoll.
fn server_options(v: &Value, base: Option<&ServerBase>) -> Result<ServerOptions, Fail> {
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
            let (Some(cert), Some(key)) = (t["cert"].as_str(), t["key"].as_str()) else {
                return Err(invalid("tls must be {cert, key} with PEM text, or null"));
            };
            o.tls = Some(
                setup::server_tls_pem(cert.as_bytes(), key.as_bytes(), "TLS").map_err(invalid)?,
            );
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

/// Serve `topics` with these options (JSON) on top of `base`'s (0 for
/// none): the server's id. Every request on them waits for `serverNext`,
/// except on a `primary_only` topic while the server's node (in a
/// cluster) isn't PRIMARY: the network thread answers `not_primary`.
/// A server that can't listen fails with `io_error` (Java throws
/// `IOException`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_serverStart<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    options: JString<'l>,
    base_id: i64,
    topics: JObjectArray<'l, JString<'l>>,
    primary_only: JObjectArray<'l, JString<'l>>,
) -> i64 {
    run(&mut env, |env| {
        let options = string(env, &options, "the options")?;
        let topics = strings(env, &topics)?;
        let primary_only = strings(env, &primary_only)?;
        let base = if base_id == 0 {
            None
        } else {
            Some(base(base_id)?)
        };
        let o = server_options(&parse_json("the options", &options)?, base.as_deref())?;
        let (tx, rx) = mpsc::channel();
        let replies: Arc<Mutex<HashMap<i64, Deferred>>> = Arc::default();
        let next = Arc::new(AtomicI64::new(1));
        let mut t = Topics::new();
        for name in &topics {
            let (tx, replies, next) = (tx.clone(), replies.clone(), next.clone());
            t.add_deferred(name, move |req, d| {
                let token = next.fetch_add(1, Ordering::Relaxed);
                lock(&replies).insert(token, d);
                let r = Incoming {
                    token,
                    connection: req.connection(),
                    topic: req.topic().to_string(),
                    id: req.id().map(str::to_string),
                    content: req.content_raw().map(|c| c.get().to_string()),
                    secret: req.secret().map(str::to_string),
                    peer: req.peer().to_string(),
                    ignore: req.ignored_codes().to_vec(),
                };
                if tx.send(ServerEvent::Request(r)).is_err() {
                    // Stopping: the Deferred answers handler_failed.
                    lock(&replies).remove(&token);
                }
            })
            .map_err(invalid)?;
        }
        for name in &primary_only {
            t.primary_only(name).map_err(invalid)?;
        }
        let h =
            server::start(o, t).map_err(|e| rmp_fail("io_error", format!("cannot serve: {e}")))?;
        let addrs = h.local_addrs().iter().map(|a| a.to_string()).collect();
        Ok(handles::put(NativeServer {
            handle: Mutex::new(Some(h)),
            replies,
            events: Mutex::new(rx),
            tx: Mutex::new(Some(tx)),
            addrs,
        }))
    })
}

/// Wait for the next request: [token, connection, topic, id, content,
/// secret, peer, ignore...], or null once the server has stopped.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_serverNext<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> JObjectArray<'l, JString<'l>> {
    run(&mut env, |env| {
        let Ok(s) = get_server(id) else {
            return Ok(JObjectArray::<JString>::null());
        };
        let ev = lock(&s.events).recv();
        drop(s);
        match ev {
            Ok(ServerEvent::Request(r)) => {
                let token = r.token.to_string();
                let connection = r.connection.to_string();
                let mut items: Vec<Option<&str>> = vec![
                    Some(&token),
                    Some(&connection),
                    Some(&r.topic),
                    r.id.as_deref(),
                    r.content.as_deref(),
                    r.secret.as_deref(),
                    Some(&r.peer),
                ];
                items.extend(r.ignore.iter().map(|s| Some(s.as_str())));
                jstrings(env, &items)
            }
            Ok(ServerEvent::End) | Err(_) => Ok(JObjectArray::<JString>::null()),
        }
    })
}

/// Answer a request ok, with this content (JSON, checked) or none.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_serverRespond<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    token: i64,
    content_json: JString<'l>,
) {
    run(&mut env, |env| {
        let content = opt_string(env, &content_json)?;
        let Ok(s) = get_server(id) else {
            return Ok(());
        };
        let d = lock(&s.replies).remove(&token);
        if let Some(d) = d {
            d.reply(match content {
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
        Ok(())
    })
}

/// Answer a request with issues (JSON: [{level, code, message, detail?}]).
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_serverRespondIssues<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
    token: i64,
    issues_json: JString<'l>,
) {
    run(&mut env, |env| {
        let issues = string(env, &issues_json, "the issues")?;
        let Ok(s) = get_server(id) else {
            return Ok(());
        };
        let d = lock(&s.replies).remove(&token);
        if let Some(d) = d {
            d.reply(match serde_json::from_str::<Vec<Issue>>(&issues) {
                Ok(issues) if !issues.is_empty() => Reply::issues(issues),
                Ok(_) => Reply::error(code::HANDLER_FAILED, "the handler's issues are empty"),
                Err(e) => Reply::error(
                    code::HANDLER_FAILED,
                    format!("the handler's issues aren't valid: {e}"),
                ),
            });
        }
        Ok(())
    })
}

/// The addresses listened on, with the ports given, such as
/// "127.0.0.1:7767" or "[::1]:7767".
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_serverAddrs<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) -> JObjectArray<'l, JString<'l>> {
    run(&mut env, |env| {
        let s = get_server(id)?;
        let items: Vec<Option<&str>> = s.addrs.iter().map(|a| Some(a.as_str())).collect();
        jstrings(env, &items)
    })
}

/// Stop: clients get an abort (`shutdown`); requests still waiting for
/// Java are dropped; the dispatch thread gets its end.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_markuskimius_rata_internal_Native_serverStop<'l>(
    mut env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: i64,
) {
    run(&mut env, |_| {
        if let Ok(s) = get_server(id) {
            s.stop();
        }
        Ok(())
    })
}
