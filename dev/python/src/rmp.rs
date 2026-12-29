//! RMP, the rata messaging protocol: clients, servers, TLS, secrets, and
//! ids, on `rata_rs::rmp`. Replies cross as tuples, content as JSON text.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyList;
use rata_rs::env::Rata;
use rata_rs::rmp::client::{self, ClientOptions, Outgoing};
use rata_rs::rmp::id::{DefaultIdPrefix, IdGen, IdPrefix, PREFIX_LEN};
use rata_rs::rmp::msg::{Issue, Level, code};
use rata_rs::rmp::node::{NodeInfo, Want};
use rata_rs::rmp::server::{self, Reply, ServerHandle, ServerOptions, Topics};
use rata_rs::rmp::shared::SharedClient as RsShared;
use rata_rs::rmp::status::ServiceStatus;
use rata_rs::rmp::{auth, setup};
use serde_json::value::RawValue;
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::{Fail, rmp_fail};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn invalid(message: impl Into<String>) -> Fail {
    rmp_fail(code::INVALID_ARGUMENT, message)
}

fn secs(what: &str, s: f64) -> Result<Duration, Fail> {
    Duration::try_from_secs_f64(s)
        .map_err(|_| invalid(format!("{what} must be a number of seconds, not {s}")))
}

// ---------------------------------------------------------------- TLS

/// TLS settings for a client: which authorities it trusts.
#[pyclass(frozen, module = "rata._rata")]
pub struct ClientTls {
    cfg: Arc<rustls::ClientConfig>,
}

/// TLS settings for a server: its certificate chain and key.
#[pyclass(frozen, module = "rata._rata")]
pub struct ServerTls {
    cfg: Arc<rustls::ServerConfig>,
}

/// TCP settings, from an install's configuration.
#[pyclass(frozen, module = "rata._rata")]
pub struct Tuning {
    t: rata_rs::rmp::sock::Tuning,
}

#[pymethods]
impl Tuning {
    #[getter]
    fn nodelay(&self) -> bool {
        self.t.nodelay
    }
}

/// TLS for a client: only the authorities in `ca_file`, or else the
/// operating system's plus `ca.crt` in `own_dir`.
#[pyfunction]
#[pyo3(signature = (ca_file=None, own_dir=None))]
fn client_tls(
    py: Python<'_>,
    ca_file: Option<PathBuf>,
    own_dir: Option<PathBuf>,
) -> PyResult<ClientTls> {
    let cfg = py.detach(|| {
        let trust = match &ca_file {
            Some(f) => setup::Trust::File(f),
            None => setup::Trust::Default(own_dir.as_deref().unwrap_or(Path::new(""))),
        };
        setup::client_tls(trust).map_err(invalid)
    })?;
    Ok(ClientTls { cfg })
}

/// TLS for a server, from a PEM certificate chain and private key.
#[pyfunction]
fn server_tls(cert_file: PathBuf, key_file: PathBuf) -> PyResult<ServerTls> {
    let cfg = setup::server_tls_files(&cert_file, &key_file).map_err(invalid)?;
    Ok(ServerTls { cfg })
}

// ---------------------------------------------------------------- secrets, ids, status

#[pyfunction]
fn new_secret() -> String {
    auth::new_secret()
}

#[pyfunction]
fn proof(secret: &str, nonce: &str) -> String {
    auth::proof(secret, nonce)
}

#[pyfunction]
fn valid_secret(secret: &str) -> bool {
    auth::valid_secret(secret)
}

/// The secrets in a `.secret` file, in order.
#[pyfunction]
fn read_secrets(path: PathBuf) -> PyResult<Vec<String>> {
    let s = auth::read_secrets(&path).map_err(Fail::from)?;
    Ok(s.iter().map(|s| s.text().to_string()).collect())
}

/// Read a `status` reply's content: (level, summary, the fields as JSON).
#[pyfunction]
#[pyo3(signature = (content_json=None))]
fn parse_status(content_json: Option<&str>) -> PyResult<(String, String, String)> {
    let st = ServiceStatus::parse(content_json).map_err(|e| rmp_fail(code::INVALID_STATUS, e))?;
    Ok(status_tuple(&st))
}

fn status_tuple(st: &ServiceStatus) -> (String, String, String) {
    (
        st.level.as_str().to_string(),
        st.summary.clone(),
        serde_json::Value::Object(st.fields.clone()).to_string(),
    )
}

struct Fixed([u8; PREFIX_LEN]);

impl IdPrefix for Fixed {
    fn prefix(&self, _topic: &str) -> [u8; PREFIX_LEN] {
        self.0
    }
}

fn partition_of(p: &str) -> Result<char, PyErr> {
    let mut chars = p.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if rata_rs::rmp::id::valid_partition(c) => Ok(c),
        _ => Err(PyValueError::new_err(format!(
            "the partition must be one letter, A to Z, not {p:?}"
        ))),
    }
}

/// The next generated id, with this prefix (4 ASCII letters or digits)
/// and partition, from the process's one counter.
#[pyfunction]
fn next_id(prefix: &str, partition: &str) -> PyResult<String> {
    let b = prefix.as_bytes();
    if b.len() != PREFIX_LEN || !b.iter().all(u8::is_ascii_alphanumeric) {
        return Err(PyValueError::new_err(format!(
            "an id prefix is 4 ASCII letters or digits, not {prefix:?}"
        )));
    }
    let mut p = [0u8; PREFIX_LEN];
    p.copy_from_slice(b);
    Ok(IdGen::with(Box::new(Fixed(p)), partition_of(partition)?).next(""))
}

/// The default prefix for a request on `topic`, for the account `user`
/// (this process's if None).
#[pyfunction]
#[pyo3(signature = (user, topic))]
fn default_id_prefix(user: Option<&str>, topic: &str) -> String {
    let p = match user {
        Some(u) => DefaultIdPrefix::for_user(u),
        None => DefaultIdPrefix::current(),
    };
    String::from_utf8_lossy(&p.prefix(topic)).into_owned()
}

/// The partition from RMP_PARTITION, or A.
#[pyfunction]
fn env_partition() -> String {
    rata_rs::rmp::id::env_partition().to_string()
}

// ---------------------------------------------------------------- settings by name

fn rata_at(root: Option<PathBuf>) -> Result<Rata, Fail> {
    match root {
        Some(r) => Rata::from_path(&r).map_err(|e| invalid(e.to_string())),
        None => Rata::from_env().map_err(|e| invalid(e.to_string())),
    }
}

/// A service's client settings from an install's configuration.
#[pyfunction]
#[pyo3(signature = (root, name))]
fn client_settings(py: Python<'_>, root: Option<PathBuf>, name: &str) -> PyResult<Py<PyAny>> {
    let (o, public) = py.detach(|| -> Result<_, Fail> {
        let rata = rata_at(root)?;
        let o = setup::client_options_for(&rata, name)?;
        Ok((o, rata_rs::rmp::keys::paths(&rata).1))
    })?;
    let d = pyo3::types::PyDict::new(py);
    d.set_item("host", &o.host)?;
    d.set_item("port", o.port)?;
    d.set_item("tls", o.tls.map(|cfg| ClientTls { cfg }))?;
    d.set_item("own_ca_dir", public.to_string_lossy().into_owned())?;
    d.set_item("secret", &o.secret)?;
    d.set_item("connect_timeout", o.connect_timeout.as_secs_f64())?;
    d.set_item("request_timeout", o.request_timeout.as_secs_f64())?;
    d.set_item("max_message", o.max_message)?;
    d.set_item("nodelay", o.tuning.nodelay)?;
    d.set_item("tuning", Tuning { t: o.tuning })?;
    d.set_item("want", o.want.map(Want::as_str))?;
    d.set_item("alternates", o.alternates)?;
    d.set_item("min_epoch", o.min_epoch)?;
    d.set_item(
        "reconnect_timeout",
        o.reconnect_timeout.map(|t| t.as_secs_f64()),
    )?;
    Ok(d.into_any().unbind())
}

/// A local service's server settings from an install's configuration.
#[pyclass(frozen, module = "rata._rata")]
pub struct ServerBase {
    o: ServerOptions,
}

#[pymethods]
impl ServerBase {
    #[getter]
    fn service(&self) -> &str {
        &self.o.service
    }
    #[getter]
    fn listen(&self) -> Vec<String> {
        self.o.listen.iter().map(|a| a.to_string()).collect()
    }
    #[getter]
    fn tls(&self) -> Option<ServerTls> {
        self.o.tls.clone().map(|cfg| ServerTls { cfg })
    }
    #[getter]
    fn secrets(&self) -> Vec<(String, String)> {
        self.o
            .secrets
            .iter()
            .map(|s| (s.name.clone(), s.text().to_string()))
            .collect()
    }
    #[getter]
    fn max_message(&self) -> usize {
        self.o.max_message
    }
    #[getter]
    fn max_inflight(&self) -> usize {
        self.o.max_inflight
    }
    #[getter]
    fn handshake_timeout(&self) -> f64 {
        self.o.handshake_timeout.as_secs_f64()
    }
    #[getter]
    fn ping(&self) -> f64 {
        self.o.ping.as_secs_f64()
    }
    #[getter]
    fn workers(&self) -> usize {
        self.o.workers
    }
    #[getter]
    fn busy_poll(&self) -> bool {
        self.o.busy_poll
    }
}

#[pyfunction]
#[pyo3(signature = (root, name))]
fn server_settings(py: Python<'_>, root: Option<PathBuf>, name: &str) -> PyResult<ServerBase> {
    let o = py.detach(|| -> Result<_, Fail> {
        let rata = rata_at(root)?;
        Ok(setup::server_options_for(&rata, name)?)
    })?;
    Ok(ServerBase { o })
}

// ---------------------------------------------------------------- replies

/// (level, code, message, detail as JSON)
type IssueTuple = (String, String, String, Option<String>);
/// (status, topic, id, content as JSON, issues)
type ReplyTuple = (
    &'static str,
    Option<String>,
    Option<String>,
    Option<String>,
    Vec<IssueTuple>,
);

fn reply_tuple(r: client::Reply) -> ReplyTuple {
    (
        r.status.as_str(),
        r.topic.clone(),
        r.id.clone(),
        r.content_raw().map(|c| c.get().to_string()),
        r.error
            .iter()
            .map(|i| {
                (
                    i.level.as_str().to_string(),
                    i.code.clone(),
                    i.message.clone(),
                    i.detail.as_ref().map(|d| d.to_string()),
                )
            })
            .collect(),
    )
}

fn raw_content(content: Option<&str>) -> Result<Option<Box<RawValue>>, Fail> {
    content
        .map(|t| {
            RawValue::from_string(t.to_string()).map_err(|e| {
                rmp_fail(
                    code::INVALID_CONTENT,
                    format!("the content isn't JSON: {e}"),
                )
            })
        })
        .transpose()
}

// ---------------------------------------------------------------- clients

#[allow(clippy::too_many_arguments)]
fn client_options(
    host: &str,
    port: u16,
    tls: Option<&ClientTls>,
    secret: Option<&str>,
    connect_timeout: f64,
    request_timeout: f64,
    max_message: usize,
    partition: Option<&str>,
    tuning: Option<&Tuning>,
    nodelay: bool,
    cluster: &Cluster,
) -> PyResult<ClientOptions> {
    let mut o = ClientOptions::new(host, port);
    o.tls = tls.map(|t| t.cfg.clone());
    if let Some(s) = secret {
        if !auth::valid_secret(s.trim()) {
            return Err(invalid("the secret is not an RMP secret (rmp1_...)").into());
        }
        o.secret = Some(s.trim().to_string());
    }
    o.connect_timeout = secs("connect_timeout", connect_timeout)?;
    o.request_timeout = secs("request_timeout", request_timeout)?;
    o.max_message = max_message;
    if let Some(p) = partition {
        o.partition = Some(partition_of(p)?);
    }
    if let Some(t) = tuning {
        o.tuning = t.t.clone();
    }
    o.tuning.nodelay = nodelay;
    let (want, alternates, min_epoch, reconnect_timeout) = cluster;
    if let Some(w) = want {
        o.want = Some(Want::parse(w).ok_or_else(|| {
            invalid(format!(
                "want must be \"primary\", \"local\", or \"any\", not {w:?}"
            ))
        })?);
    }
    o.alternates = alternates.clone();
    o.min_epoch = *min_epoch;
    o.reconnect_timeout = reconnect_timeout
        .map(|t| secs("reconnect_timeout", t))
        .transpose()?;
    Ok(o)
}

/// A client's options in a cluster: (want, alternates, min_epoch,
/// reconnect_timeout): which node's copy it wants (`primary`, `local`,
/// `any`), the other places the service is, the lowest epoch a primary
/// may have, and how long to wait for a new primary.
type Cluster = (Option<String>, Vec<(String, u16)>, u64, Option<f64>);

/// (cluster, node, state, epoch, primary)
type NodeTuple = (String, String, String, u64, Option<String>);

fn node_tuple(n: &NodeInfo) -> NodeTuple {
    (
        n.cluster.clone(),
        n.node.clone(),
        n.state.clone(),
        n.epoch,
        n.primary.clone(),
    )
}

enum Conn {
    Open(Box<client::Client>),
    Ended(Fail),
}

/// A blocking connection. Calls from several threads take turns.
#[pyclass(frozen, module = "rata._rata")]
pub struct Client {
    conn: Mutex<Conn>,
    challenged: AtomicBool,
    /// It follows the primary: a failed request doesn't end it, since the
    /// next one connects again.
    follows: bool,
}

impl Client {
    /// Run `f` on the open connection; an error other than a timeout ends
    /// it, and every later call fails with the same error.
    fn with<T>(
        &self,
        f: impl FnOnce(&mut client::Client) -> Result<T, client::Error>,
    ) -> Result<T, Fail> {
        let mut g = lock(&self.conn);
        let c = match &mut *g {
            Conn::Open(c) => c,
            Conn::Ended(e) => return Err(e.clone()),
        };
        match f(c) {
            Ok(v) => Ok(v),
            Err(e) => {
                let fl = Fail::from(e.clone());
                if e.code != code::TIMEOUT && !self.follows {
                    *g = Conn::Ended(fl.clone());
                }
                Err(fl)
            }
        }
    }
}

#[pymethods]
impl Client {
    #[staticmethod]
    #[allow(clippy::too_many_arguments)]
    #[pyo3(signature = (host, port, tls, secret, connect_timeout, request_timeout, max_message, partition, tuning, nodelay, cluster))]
    fn connect(
        py: Python<'_>,
        host: &str,
        port: u16,
        tls: Option<PyRef<'_, ClientTls>>,
        secret: Option<&str>,
        connect_timeout: f64,
        request_timeout: f64,
        max_message: usize,
        partition: Option<&str>,
        tuning: Option<PyRef<'_, Tuning>>,
        nodelay: bool,
        cluster: Cluster,
    ) -> PyResult<Client> {
        let o = client_options(
            host,
            port,
            tls.as_deref(),
            secret,
            connect_timeout,
            request_timeout,
            max_message,
            partition,
            tuning.as_deref(),
            nodelay,
            &cluster,
        )?;
        let follows = o.reconnect_timeout.is_some();
        let c = py.detach(|| client::Client::connect(o).map_err(Fail::from))?;
        Ok(Client {
            challenged: AtomicBool::new(c.challenged()),
            conn: Mutex::new(Conn::Open(Box::new(c))),
            follows,
        })
    }

    /// Send a request with a generated id and wait for its reply.
    fn request(
        &self,
        py: Python<'_>,
        topic: &str,
        content_json: Option<&str>,
        ignore: Vec<String>,
    ) -> PyResult<ReplyTuple> {
        let content = raw_content(content_json)?;
        let r = py.detach(|| {
            let ignore: Vec<&str> = ignore.iter().map(String::as_str).collect();
            let r = self.with(|c| c.request_ignoring(topic, &ignore, content.as_deref()));
            self.note(r)
        })?;
        Ok(reply_tuple(r))
    }

    /// Send a request without waiting for its reply.
    fn send(
        &self,
        py: Python<'_>,
        topic: &str,
        id: Option<&str>,
        content_json: Option<&str>,
        ignore: Vec<String>,
    ) -> PyResult<()> {
        let content = raw_content(content_json)?;
        Ok(py.detach(|| {
            let ignore: Vec<&str> = ignore.iter().map(String::as_str).collect();
            self.with(|c| {
                c.send(&Outgoing {
                    topic,
                    id,
                    ignore: &ignore,
                    content: content.as_deref(),
                });
                c.send_now()
            })
        })?)
    }

    /// The next reply, in the order replies arrive.
    fn recv(&self, py: Python<'_>) -> PyResult<ReplyTuple> {
        let r = py.detach(|| {
            let r = self.with(|c| c.recv());
            self.note(r)
        })?;
        Ok(reply_tuple(r))
    }

    /// The service's status: (level, summary, the fields as JSON).
    fn status(&self, py: Python<'_>) -> PyResult<(String, String, String)> {
        let st = py.detach(|| {
            let r = self.with(|c| c.status());
            self.note(r)
        })?;
        Ok(status_tuple(&st))
    }

    #[getter]
    fn challenged(&self) -> bool {
        self.challenged.load(Ordering::SeqCst)
    }

    /// In a cluster, the server's node: (cluster, node, state, epoch,
    /// primary); None outside one. It waits for a request in progress.
    fn node(&self, py: Python<'_>) -> Option<NodeTuple> {
        py.detach(|| match &*lock(&self.conn) {
            Conn::Open(c) => c.node().map(node_tuple),
            Conn::Ended(_) => None,
        })
    }

    /// Close the connection politely.
    fn close(&self, py: Python<'_>) {
        py.detach(|| {
            let mut g = lock(&self.conn);
            let old = std::mem::replace(
                &mut *g,
                Conn::Ended(rmp_fail(client::CLOSED, "the connection was closed")),
            );
            if let Conn::Open(c) = old {
                (*c).close();
            }
        });
    }
}

impl Client {
    /// Keep `challenged` current (a challenge can come with a reply).
    fn note<T>(&self, r: Result<T, Fail>) -> Result<T, Fail> {
        if let Conn::Open(c) = &*lock(&self.conn) {
            self.challenged.store(c.challenged(), Ordering::SeqCst);
        }
        r
    }
}

/// A connection many threads (or an event loop) can use at once: replies
/// come back through functions, called on its I/O thread.
#[pyclass(frozen, module = "rata._rata")]
pub struct SharedClient {
    inner: Option<RsShared>,
}

impl SharedClient {
    fn c(&self) -> &RsShared {
        self.inner.as_ref().expect("set until dropped")
    }
}

impl Drop for SharedClient {
    fn drop(&mut self) {
        // Closing waits for the I/O thread, which may be waiting for
        // the GIL to call a function: let it go meanwhile.
        if let Some(c) = self.inner.take() {
            Python::attach(|py| py.detach(move || drop(c)));
        }
    }
}

/// Call `f` with the reply (a tuple) or the error (an RmpError), on a
/// thread of rata's; never once Python is shutting down.
fn call_back(f: &Py<PyAny>, r: Result<client::Reply, client::Error>) {
    Python::try_attach(|py| {
        let arg = match r {
            Ok(reply) => reply_tuple(reply).into_pyobject(py).map(|v| v.into_any()),
            Err(e) => Ok(Fail::from(e)
                .into_py(py)
                .into_value(py)
                .into_bound(py)
                .into_any()),
        };
        let called = arg.and_then(|a| f.call1(py, (a,)));
        if let Err(e) = called {
            e.write_unraisable(py, None);
        }
    });
}

#[pymethods]
impl SharedClient {
    #[staticmethod]
    #[allow(clippy::too_many_arguments)]
    #[pyo3(signature = (host, port, tls, secret, connect_timeout, request_timeout, max_message, partition, tuning, nodelay, cluster))]
    fn connect(
        py: Python<'_>,
        host: &str,
        port: u16,
        tls: Option<PyRef<'_, ClientTls>>,
        secret: Option<&str>,
        connect_timeout: f64,
        request_timeout: f64,
        max_message: usize,
        partition: Option<&str>,
        tuning: Option<PyRef<'_, Tuning>>,
        nodelay: bool,
        cluster: Cluster,
    ) -> PyResult<SharedClient> {
        let o = client_options(
            host,
            port,
            tls.as_deref(),
            secret,
            connect_timeout,
            request_timeout,
            max_message,
            partition,
            tuning.as_deref(),
            nodelay,
            &cluster,
        )?;
        let c = py.detach(|| RsShared::connect(o).map_err(Fail::from))?;
        Ok(SharedClient { inner: Some(c) })
    }

    /// Send a request with a generated id; `callback` gets the reply or
    /// the error that ends the connection. Returns the id.
    fn request_then(
        &self,
        py: Python<'_>,
        topic: &str,
        content_json: Option<&str>,
        ignore: Vec<String>,
        callback: Py<PyAny>,
    ) -> PyResult<String> {
        let content = raw_content(content_json)?;
        Ok(py.detach(|| {
            let ignore: Vec<&str> = ignore.iter().map(String::as_str).collect();
            self.c()
                .request_then(topic, &ignore, content.as_deref(), move |r| {
                    call_back(&callback, r)
                })
                .map_err(Fail::from)
        })?)
    }

    /// Stop waiting for a request's reply.
    fn cancel(&self, id: &str) -> bool {
        self.c().cancel(id)
    }

    /// Send a request without waiting for its reply.
    fn send(
        &self,
        py: Python<'_>,
        topic: &str,
        id: Option<&str>,
        content_json: Option<&str>,
        ignore: Vec<String>,
    ) -> PyResult<()> {
        let content = raw_content(content_json)?;
        Ok(py.detach(|| {
            let ignore: Vec<&str> = ignore.iter().map(String::as_str).collect();
            self.c()
                .send(&Outgoing {
                    topic,
                    id,
                    ignore: &ignore,
                    content: content.as_deref(),
                })
                .map_err(Fail::from)
        })?)
    }

    /// Hand replies no request waits for, then the error that ends the
    /// connection, to `callback`.
    fn on_unclaimed(&self, py: Python<'_>, callback: Py<PyAny>) {
        py.detach(|| self.c().on_unclaimed(move |r| call_back(&callback, r)));
    }

    #[getter]
    fn challenged(&self) -> bool {
        self.c().challenged()
    }

    /// In a cluster, the server's node: (cluster, node, state, epoch,
    /// primary); None outside one.
    fn node(&self) -> Option<NodeTuple> {
        self.c().node().as_ref().map(node_tuple)
    }

    /// Whether it follows the primary, reconnecting as needed.
    #[getter]
    fn follows(&self) -> bool {
        self.c().follows()
    }

    /// Close the connection; waiting requests get `closed`.
    fn close(&self, py: Python<'_>) {
        py.detach(|| self.c().close());
    }
}

// ---------------------------------------------------------------- server

/// What `info` reports as the program until set otherwise.
const DEFAULT_PROGRAM: &str = concat!("rata-dev ", env!("CARGO_PKG_VERSION"), " (python)");

#[pyfunction]
fn default_server_name() -> &'static str {
    DEFAULT_PROGRAM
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

struct ServerState {
    opts: Option<ServerOptions>,
    topics: Topics,
    handle: Option<ServerHandle>,
}

/// An RMP server whose handlers are Python callables.
#[pyclass(frozen, module = "rata._rata")]
pub struct Server {
    state: Mutex<ServerState>,
}

impl Drop for Server {
    fn drop(&mut self) {
        // Stopping waits for handlers, which may be waiting for the GIL.
        let handle = lock(&self.state).handle.take();
        if let Some(h) = handle {
            Python::attach(|py| py.detach(move || h.stop()));
        }
    }
}

/// A handler's answer: None (ok, no content), a str (ok, JSON content), or
/// a list of (level, code, message, detail JSON or None) issues.
fn reply_from(v: &Bound<'_, PyAny>) -> Reply {
    let bad = |why: String| Reply::error(code::HANDLER_FAILED, why);
    if v.is_none() {
        return Reply::ok();
    }
    if let Ok(s) = v.extract::<String>() {
        return match serde_json::from_str::<&RawValue>(&s) {
            Ok(_) => Reply::raw(s.into_bytes()),
            Err(e) => bad(format!("the handler's content is not JSON: {e}")),
        };
    }
    let Ok(list) = v.cast::<PyList>() else {
        return bad("the handler returned something other than content or issues".into());
    };
    let mut issues = Vec::new();
    for item in list.iter() {
        let Ok((level, code_, message, detail)) =
            item.extract::<(String, String, String, Option<String>)>()
        else {
            return bad("an issue is not (level, code, message, detail)".into());
        };
        let level = match Level::parse(&level) {
            Some(l) => l,
            None => return bad(format!("an issue's level is {level:?}")),
        };
        let detail = match detail.map(|d| serde_json::from_str(&d)).transpose() {
            Ok(d) => d,
            Err(e) => return bad(format!("an issue's detail is not JSON: {e}")),
        };
        issues.push(Issue {
            level,
            code: code_,
            message,
            detail,
        });
    }
    Reply::issues(issues)
}

fn call_handler(h: &Py<PyAny>, req: &server::Request<'_>) -> Reply {
    let topic = req.topic();
    let answered = Python::try_attach(|py| {
        let peer = req.peer();
        let args = (
            topic,
            req.id(),
            req.content_raw().map(|c| c.get()),
            req.ignored_codes().to_vec(),
            req.secret(),
            (peer.ip().to_string(), peer.port()),
        );
        match h.call1(py, args) {
            Ok(v) => reply_from(v.bind(py)),
            Err(e) => {
                let text = e.value(py).to_string();
                let why = if text.is_empty() {
                    format!("the '{topic}' handler failed")
                } else {
                    text
                };
                Reply::error(code::HANDLER_FAILED, why)
            }
        }
    });
    answered.unwrap_or_else(|| Reply::error(code::SHUTDOWN, "the service is stopping"))
}

#[pymethods]
impl Server {
    #[new]
    fn new() -> Server {
        Server {
            state: Mutex::new(ServerState {
                opts: Some(ServerOptions::default()),
                topics: Topics::new(),
                handle: None,
            }),
        }
    }

    /// Answer `topic` with `handler`, called with (topic, id, content JSON,
    /// ignore, secret, peer).
    fn topic(&self, topic: &str, handler: Py<PyAny>, slow: bool) -> PyResult<()> {
        let mut st = lock(&self.state);
        if st.opts.is_none() {
            return Err(PyValueError::new_err(
                "the server was already started; add topics before start()",
            ));
        }
        let f = move |req: &server::Request<'_>| call_handler(&handler, req);
        let r = if slow {
            st.topics.add_slow(topic, f)
        } else {
            st.topics.add(topic, f)
        };
        r.map_err(PyValueError::new_err)
    }

    /// In a cluster, answer `topic` (already added) with `not_primary` on
    /// any node but the primary.
    fn primary_only(&self, topic: &str) -> PyResult<()> {
        let mut st = lock(&self.state);
        if st.opts.is_none() {
            return Err(PyValueError::new_err(
                "the server was already started; mark topics before start()",
            ));
        }
        st.topics.primary_only(topic).map_err(PyValueError::new_err)
    }

    /// Start serving on threads of its own, with these options (on top of
    /// `base`'s, from an install's configuration, if given).
    #[allow(clippy::too_many_arguments)]
    #[pyo3(signature = (service, server, listen, tls, secrets, max_message, max_inflight, handshake_timeout, ping, workers, busy_poll, base=None))]
    fn start(
        &self,
        py: Python<'_>,
        service: String,
        server: String,
        listen: Vec<String>,
        tls: Option<PyRef<'_, ServerTls>>,
        secrets: Vec<(String, String)>,
        max_message: usize,
        max_inflight: usize,
        handshake_timeout: f64,
        ping: f64,
        workers: usize,
        busy_poll: bool,
        base: Option<PyRef<'_, ServerBase>>,
    ) -> PyResult<()> {
        let mut o = base.map(|b| b.o.clone()).unwrap_or_default();
        o.service = service;
        o.server = server;
        o.listen = listen_addrs(&listen)?;
        o.tls = tls.map(|t| t.cfg.clone());
        o.secrets = secrets
            .iter()
            .map(|(n, s)| {
                auth::Secret::new(n.as_str(), s.trim())
                    .map_err(|e| invalid(format!("secret {n:?}: {e}")))
            })
            .collect::<Result<_, _>>()?;
        o.max_message = max_message;
        o.max_inflight = max_inflight;
        o.handshake_timeout = secs("handshake_timeout", handshake_timeout)?;
        o.ping = secs("ping", ping)?;
        o.workers = workers.max(1);
        o.busy_poll = busy_poll;
        let mut st = lock(&self.state);
        if st.opts.take().is_none() {
            return Err(invalid("the server was already started or stopped").into());
        }
        let topics = std::mem::take(&mut st.topics);
        let h = py
            .detach(|| server::start(o, topics))
            .map_err(|e| rmp_fail(code::CONNECT_FAILED, format!("cannot serve: {e}")))?;
        st.handle = Some(h);
        Ok(())
    }

    /// The addresses listened on, with the ports given.
    fn addrs(&self) -> Vec<(String, u16)> {
        lock(&self.state)
            .handle
            .as_ref()
            .map(|h| {
                h.local_addrs()
                    .iter()
                    .map(|a| (a.ip().to_string(), a.port()))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[getter]
    fn running(&self) -> bool {
        lock(&self.state).handle.is_some()
    }

    /// Stop: clients get an abort (`shutdown`); waits for running handlers.
    fn stop(&self, py: Python<'_>) {
        let h = {
            let mut st = lock(&self.state);
            st.opts = None;
            st.handle.take()
        };
        if let Some(h) = h {
            py.detach(move || h.stop());
        }
    }
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<ClientTls>()?;
    m.add_class::<ServerTls>()?;
    m.add_class::<Tuning>()?;
    m.add_class::<ServerBase>()?;
    m.add_class::<Client>()?;
    m.add_class::<SharedClient>()?;
    m.add_class::<Server>()?;
    m.add_function(wrap_pyfunction!(client_tls, m)?)?;
    m.add_function(wrap_pyfunction!(server_tls, m)?)?;
    m.add_function(wrap_pyfunction!(new_secret, m)?)?;
    m.add_function(wrap_pyfunction!(proof, m)?)?;
    m.add_function(wrap_pyfunction!(valid_secret, m)?)?;
    m.add_function(wrap_pyfunction!(read_secrets, m)?)?;
    m.add_function(wrap_pyfunction!(parse_status, m)?)?;
    m.add_function(wrap_pyfunction!(next_id, m)?)?;
    m.add_function(wrap_pyfunction!(default_id_prefix, m)?)?;
    m.add_function(wrap_pyfunction!(env_partition, m)?)?;
    m.add_function(wrap_pyfunction!(client_settings, m)?)?;
    m.add_function(wrap_pyfunction!(server_settings, m)?)?;
    m.add_function(wrap_pyfunction!(default_server_name, m)?)?;
    m.add("DEFAULT_PORT", rata_rs::rmp::msg::DEFAULT_PORT)?;
    m.add("SUBPROTOCOL", rata_rs::rmp::msg::SUBPROTOCOL)?;
    Ok(())
}
