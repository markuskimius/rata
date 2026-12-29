//! An RMP server: one network thread answering requests on topics.
//!
//! ```no_run
//! use rata::rmp::server::{Reply, ServerOptions, Topics};
//! let mut topics = Topics::new();
//! topics.add("hello", |_req| Reply::json(&"world")).unwrap();
//! let server = rata::rmp::server::start(ServerOptions::default(), topics).unwrap();
//! println!("listening on {:?}", server.local_addrs());
//! ```
//!
//! Every connection lives on the network thread, which reads requests,
//! runs their handlers, and writes replies, with no handoff between
//! threads. A handler added with [`Topics::add_slow`] runs on a small pool
//! of worker threads instead, so it can't hold up other clients. A handler
//! added with [`Topics::add_deferred`] is called on the network thread and
//! replies later, from any thread, through a [`Deferred`]: for an event
//! loop (such as Node's) that does the work elsewhere. Slow and deferred
//! requests count toward [`ServerOptions::max_inflight`] until they are
//! answered; beyond it, a request gets `busy`. Handlers must be
//! thread-safe either way.

use super::auth::{self, Secret};
use super::msg::{self, Issue, Level, ParseError, code, kind};
use super::sock::NoSigpipe;
use super::ws::{self, close, op};
use mio::net::{TcpListener, TcpStream};
use mio::{Events, Interest, Poll, Token, Waker};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::value::RawValue;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The topics every service answers.
pub const BUILTIN_TOPICS: [&str; 2] = ["info", "ping"];

/// Stop reading from a connection while this much output is waiting.
const OUT_LIMIT: usize = 8 << 20;
const READ_CHUNK: usize = 64 << 10;
const WAKER: Token = Token(usize::MAX);
const TIMER_TICK: Duration = Duration::from_millis(250);
/// How long a closed connection keeps reading (and discarding) input, so
/// what the client was still sending doesn't make the system reset the
/// connection before the client reads the close (Windows discards received
/// data on a reset).
const DRAIN_LIMIT: Duration = Duration::from_secs(2);

// ---------------------------------------------------------------- handler API

/// A request, as a handler sees it.
pub struct Request<'a> {
    topic: &'a str,
    id: Option<&'a str>,
    ignore: &'a [String],
    content: Option<&'a RawValue>,
    secret: Option<&'a str>,
    peer: SocketAddr,
    connection: u64,
}

impl<'a> Request<'a> {
    /// The topic.
    pub fn topic(&self) -> &'a str {
        self.topic
    }

    /// The client's id, if it sent one.
    pub fn id(&self) -> Option<&'a str> {
        self.id
    }

    /// The content, unparsed.
    pub fn content_raw(&self) -> Option<&'a RawValue> {
        self.content
    }

    /// The content, parsed as `T`. A missing content parses as `null`. On
    /// failure, the `invalid_content` reply to return.
    pub fn content<T: DeserializeOwned>(&self) -> Result<T, Reply> {
        let text = self.content.map_or("null", |c| c.get());
        serde_json::from_str(text).map_err(|e| Reply::error(code::INVALID_CONTENT, e.to_string()))
    }

    /// The warning codes the client asked to ignore.
    pub fn ignored_codes(&self) -> &'a [String] {
        self.ignore
    }

    /// Whether the client asked to ignore warnings with `code`.
    pub fn ignored(&self, code: &str) -> bool {
        self.ignore.iter().any(|c| c == code)
    }

    /// The name of the secret the client proved, if any.
    pub fn secret(&self) -> Option<&'a str> {
        self.secret
    }

    /// The client's address.
    pub fn peer(&self) -> SocketAddr {
        self.peer
    }

    /// The connection the request came on: a number no other connection
    /// to this server has had.
    pub fn connection(&self) -> u64 {
        self.connection
    }

    /// Start collecting warnings and errors before acting on the request.
    pub fn checks(&self) -> Checks<'_> {
        Checks {
            ignore: self.ignore,
            issues: Vec::new(),
        }
    }
}

/// Warnings and errors found while checking a request. Check everything
/// first, then call [`Checks::finish`], and act only if it says so.
pub struct Checks<'r> {
    ignore: &'r [String],
    issues: Vec<Issue>,
}

impl Checks<'_> {
    /// A warning: the request stops unless the client ignores `code`.
    pub fn warn(&mut self, code: &str, message: impl Into<String>) -> &mut Self {
        self.push(Issue::new(Level::Warn, code, message))
    }

    /// An error: the request stops.
    pub fn error(&mut self, code: &str, message: impl Into<String>) -> &mut Self {
        self.push(Issue::new(Level::Error, code, message))
    }

    /// [`Checks::warn`] with `detail`, any JSON value ([`Issue::with_detail`]).
    pub fn warn_with_detail(
        &mut self,
        code: &str,
        message: impl Into<String>,
        detail: impl Serialize,
    ) -> &mut Self {
        self.push(Issue::warn(code, message).with_detail(detail))
    }

    /// [`Checks::error`] with `detail`, any JSON value ([`Issue::with_detail`]).
    pub fn error_with_detail(
        &mut self,
        code: &str,
        message: impl Into<String>,
        detail: impl Serialize,
    ) -> &mut Self {
        self.push(Issue::error(code, message).with_detail(detail))
    }

    /// Add an issue, such as one built with [`Issue::with_detail`].
    pub fn push(&mut self, issue: Issue) -> &mut Self {
        self.issues.push(issue);
        self
    }

    /// `Ok` if the request may go ahead: no errors, and every warning
    /// ignored. Otherwise the reply to return, listing what's left.
    pub fn finish(self) -> Result<(), Reply> {
        let ignore = self.ignore;
        let left: Vec<Issue> = self
            .issues
            .into_iter()
            .filter(|i| i.level == Level::Error || !ignore.contains(&i.code))
            .collect();
        if left.is_empty() {
            Ok(())
        } else {
            Err(Reply::issues(left))
        }
    }
}

enum Content {
    Owned(Vec<u8>),
    Shared(Arc<[u8]>),
}

enum ReplyKind {
    Ok(Option<Content>),
    Issues(Vec<Issue>),
}

/// What a handler returns.
pub struct Reply(ReplyKind);

impl Reply {
    /// `ok`, without content.
    pub fn ok() -> Reply {
        Reply(ReplyKind::Ok(None))
    }

    /// `ok`, with `value` as the content.
    pub fn json<T: Serialize + ?Sized>(value: &T) -> Reply {
        match serde_json::to_vec(value) {
            Ok(v) => Reply(ReplyKind::Ok(Some(Content::Owned(v)))),
            Err(e) => Reply::error(
                code::HANDLER_FAILED,
                format!("the result couldn't be written as JSON: {e}"),
            ),
        }
    }

    /// `ok`, with content that is already JSON. It is sent as is: it must be
    /// valid JSON.
    pub fn raw(json: Vec<u8>) -> Reply {
        Reply(ReplyKind::Ok(Some(Content::Owned(json))))
    }

    /// `ok`, with shared content that is already JSON (no copy per request).
    pub fn shared(json: Arc<[u8]>) -> Reply {
        Reply(ReplyKind::Ok(Some(Content::Shared(json))))
    }

    /// A reply with one error.
    pub fn error(code: &str, message: impl Into<String>) -> Reply {
        Reply::issues(vec![Issue::error(code, message)])
    }

    /// A reply with one error with `detail`, any JSON value
    /// ([`Issue::with_detail`]).
    pub fn error_with_detail(
        code: &str,
        message: impl Into<String>,
        detail: impl Serialize,
    ) -> Reply {
        Reply::issues(vec![Issue::error(code, message).with_detail(detail)])
    }

    /// A reply with these issues; `ok` if there are none.
    pub fn issues(issues: Vec<Issue>) -> Reply {
        if issues.is_empty() {
            Reply::ok()
        } else {
            Reply(ReplyKind::Issues(issues))
        }
    }
}

/// A topic's handler.
pub type Handler = Arc<dyn Fn(&Request<'_>) -> Reply + Send + Sync>;

/// A deferred topic's handler ([`Topics::add_deferred`]).
pub type DeferredHandler = Arc<dyn Fn(&Request<'_>, Deferred) + Send + Sync>;

/// How a topic is handled.
#[derive(Clone)]
enum Kind {
    /// On the network thread.
    Quick(Handler),
    /// On a worker thread.
    Slow(Handler),
    /// Started on the network thread, answered later through a [`Deferred`].
    Deferred(DeferredHandler),
}

/// The topics a server answers, besides the built-in ones.
#[derive(Default, Clone)]
pub struct Topics {
    map: HashMap<String, Kind>,
    /// Topics answered only while the node is PRIMARY.
    primary_only: std::collections::HashSet<String>,
}

impl Topics {
    /// No topics.
    pub fn new() -> Topics {
        Topics::default()
    }

    /// Add a topic handled on the network thread. Handlers there must be
    /// quick: while one runs, no other client is served.
    pub fn add<F>(&mut self, topic: &str, f: F) -> Result<(), String>
    where
        F: Fn(&Request<'_>) -> Reply + Send + Sync + 'static,
    {
        self.insert(topic, Kind::Quick(Arc::new(f)))
    }

    /// Add a topic handled on a worker thread, for handlers that may take a
    /// while (reading files, for example).
    pub fn add_slow<F>(&mut self, topic: &str, f: F) -> Result<(), String>
    where
        F: Fn(&Request<'_>) -> Reply + Send + Sync + 'static,
    {
        self.insert(topic, Kind::Slow(Arc::new(f)))
    }

    /// Add a topic whose handler replies later: `f` is called on the
    /// network thread with the request and a [`Deferred`], and must return
    /// at once (copying what it needs from the request); the reply goes out
    /// when [`Deferred::reply`] is called, from any thread. A `Deferred`
    /// dropped without a reply answers `handler_failed`. This is for
    /// handlers that run on an event loop of their own, such as
    /// JavaScript's in rata-dev for Node.
    ///
    /// A deferred request counts toward `max_inflight` on its connection
    /// from when it is handed to `f` until its `Deferred` is answered or
    /// dropped, as a slow handler's does while it waits or runs; beyond the
    /// limit, the request gets `busy` and `f` isn't called. So the requests
    /// waiting for an event loop are never more than `max_inflight` per
    /// connection, however fast a client sends.
    pub fn add_deferred<F>(&mut self, topic: &str, f: F) -> Result<(), String>
    where
        F: Fn(&Request<'_>, Deferred) + Send + Sync + 'static,
    {
        self.insert(topic, Kind::Deferred(Arc::new(f)))
    }

    /// Answer the `status` topic ([`super::status`]) with what `f`
    /// returns, on the network thread: `f` must be quick.
    pub fn add_status<F>(&mut self, f: F) -> Result<(), String>
    where
        F: Fn() -> super::status::ServiceStatus + Send + Sync + 'static,
    {
        self.add(super::status::TOPIC, move |_req| {
            Reply::json(&f().to_json())
        })
    }

    /// [`Topics::add_status`] on a worker thread, for an `f` that may take
    /// a while.
    pub fn add_status_slow<F>(&mut self, f: F) -> Result<(), String>
    where
        F: Fn() -> super::status::ServiceStatus + Send + Sync + 'static,
    {
        self.add_slow(super::status::TOPIC, move |_req| {
            Reply::json(&f().to_json())
        })
    }

    fn insert(&mut self, topic: &str, h: Kind) -> Result<(), String> {
        if !msg::valid_topic(topic) {
            return Err(format!(
                "'{topic}' is not a valid topic name (letters, digits, and _)"
            ));
        }
        if BUILTIN_TOPICS.contains(&topic) {
            return Err(format!("'{topic}' is a built-in topic"));
        }
        if self.map.contains_key(topic) {
            return Err(format!("topic '{topic}' is already defined"));
        }
        self.map.insert(topic.to_string(), h);
        Ok(())
    }

    /// In a cluster, answer `topic` (added already) only while the
    /// server's node is PRIMARY: on any other node it gets `not_primary`,
    /// and its handler isn't called. A client that follows the primary
    /// reconnects when it gets that. Outside a cluster (a server that
    /// follows no node), this changes nothing.
    pub fn primary_only(&mut self, topic: &str) -> Result<(), String> {
        if !self.map.contains_key(topic) {
            return Err(format!("no topic '{topic}' to make primary-only"));
        }
        self.primary_only.insert(topic.to_string());
        Ok(())
    }

    fn has_slow(&self) -> bool {
        self.map.values().any(|k| matches!(k, Kind::Slow(_)))
    }
}

/// A request's reply, to give later ([`Topics::add_deferred`]): send it
/// to any thread, and call [`Deferred::reply`] once the answer is known.
/// Dropping it without a reply answers `handler_failed`. Until either, it
/// holds one of its connection's `max_inflight` places.
pub struct Deferred {
    to: Option<DeferredTo>,
}

struct DeferredTo {
    slot: usize,
    generation: u64,
    topic: String,
    id: Option<String>,
    results: mpsc::Sender<Done>,
    waker: Arc<Waker>,
}

impl Deferred {
    /// The request's topic.
    pub fn topic(&self) -> &str {
        self.to.as_ref().map_or("", |t| t.topic.as_str())
    }

    /// The request's id, if the client sent one.
    pub fn id(&self) -> Option<&str> {
        self.to.as_ref().and_then(|t| t.id.as_deref())
    }

    /// Send the reply. If the client has gone, or the server has stopped,
    /// it is dropped.
    pub fn reply(mut self, reply: Reply) {
        self.send(reply);
    }

    fn send(&mut self, reply: Reply) {
        if let Some(t) = self.to.take() {
            let done = Done {
                slot: t.slot,
                generation: t.generation,
                topic: t.topic,
                id: t.id,
                reply,
                counted: true,
            };
            if t.results.send(done).is_ok() {
                let _ = t.waker.wake();
            }
        }
    }
}

impl Drop for Deferred {
    fn drop(&mut self) {
        if self.to.is_some() {
            let why = format!("the '{}' handler never replied", self.topic());
            self.send(Reply::error(code::HANDLER_FAILED, why));
        }
    }
}

impl std::fmt::Debug for Deferred {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deferred")
            .field("topic", &self.topic())
            .field("id", &self.id())
            .finish()
    }
}

// ---------------------------------------------------------------- options

/// New TLS settings and secrets, from a [`Reloader`].
pub type Reloaded = (Option<Arc<rustls::ServerConfig>>, Vec<Secret>);

/// Called whenever a client connects. Returns new TLS settings and secrets
/// when they changed (such as after `rata install`), so a running service
/// uses them from its next connection on without restarting.
#[derive(Clone)]
pub struct Reloader(pub Arc<dyn Fn() -> Option<Reloaded> + Send + Sync>);

impl std::fmt::Debug for Reloader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reloader")
    }
}

/// How a server runs.
#[derive(Clone, Debug)]
pub struct ServerOptions {
    /// The service's name, reported by `info`.
    pub service: String,
    /// The program and its version, reported by `info`.
    pub server: String,
    /// Addresses to listen on. Port 0 picks a free port.
    pub listen: Vec<SocketAddr>,
    /// TLS. With it, clients on other machines must use TLS; clients on
    /// this machine may use either.
    pub tls: Option<Arc<rustls::ServerConfig>>,
    /// Secrets the server accepts. With none, no challenge is sent and
    /// anyone who can connect is served.
    pub secrets: Vec<Secret>,
    /// The largest message accepted, in bytes.
    pub max_message: usize,
    /// Requests that may wait per connection: on slow handlers, or for a
    /// deferred handler's reply. More get `busy`.
    pub max_inflight: usize,
    /// Time allowed for the WebSocket upgrade and, when secrets are
    /// required, the `response`.
    pub handshake_timeout: Duration,
    /// Send a WebSocket ping after this long without hearing from a client.
    /// Zero turns it off.
    pub ping: Duration,
    /// Spin instead of sleeping while waiting for the network.
    pub busy_poll: bool,
    /// Worker threads for slow handlers (started only if there are any).
    pub workers: usize,
    /// CPUs for the network threads, in order (there is one network thread
    /// for now, so only the first is used). Empty: no pinning. Linux only.
    pub cpu: Vec<usize>,
    /// `SCHED_FIFO` priority for the network thread, 1 to 99; 0: normal
    /// scheduling. Linux only.
    pub realtime: u8,
    /// Lock the process's memory when the server starts. Linux only.
    pub lock_memory: bool,
    /// TCP settings for connections.
    pub tuning: super::sock::Tuning,
    /// Picks up new TLS settings and secrets as clients connect.
    pub reload: Option<Reloader>,
    /// In a cluster: the node's state, which the server reports in its
    /// upgrade response (`Rmp-Node`) and checks each client's
    /// `Rmp-Node-Want` against. `None`: the server follows no node.
    pub node: Option<Arc<super::node::NodeView>>,
    /// When the node leaves PRIMARY, end the connections of clients that
    /// want the primary (with an `abort`, `not_primary`), so they
    /// reconnect to the new one.
    pub close_on_role_change: bool,
}

impl Default for ServerOptions {
    fn default() -> ServerOptions {
        ServerOptions {
            service: String::new(),
            server: format!("rata {}", env!("CARGO_PKG_VERSION")),
            listen: vec![SocketAddr::from(([127, 0, 0, 1], msg::DEFAULT_PORT))],
            tls: None,
            secrets: Vec::new(),
            max_message: 1 << 20,
            max_inflight: 64,
            handshake_timeout: Duration::from_secs(5),
            ping: Duration::from_secs(30),
            busy_poll: false,
            workers: 2,
            cpu: Vec::new(),
            realtime: 0,
            lock_memory: false,
            tuning: super::sock::Tuning::default(),
            reload: None,
            node: None,
            close_on_role_change: true,
        }
    }
}

impl ServerOptions {
    /// Options for serving the local service `name` (matched as `rata`
    /// commands match names), with its settings from the rata install in
    /// `$RATA`: where to listen, TLS, secrets, and limits. `server`, what
    /// `info` reports as the program, keeps its default; set it with
    /// `ServerOptions { server: "prices 1.0".into(), ..ServerOptions::for_service("PRICES")? }`.
    ///
    /// Fails with `invalid_argument` if `$RATA` isn't a rata install, or
    /// the service isn't configured, is remote, or has no port.
    pub fn for_service(name: &str) -> Result<ServerOptions, super::Error> {
        super::setup::server_options_for(&super::setup::rata_from_env()?, name)
    }

    /// [`ServerOptions::for_service`] in the rata install `rata`.
    pub fn for_service_in(
        rata: &crate::env::Rata,
        name: &str,
    ) -> Result<ServerOptions, super::Error> {
        super::setup::server_options_for(rata, name)
    }
}

// ---------------------------------------------------------------- handle

/// A running server. Dropping it stops the server.
pub struct ServerHandle {
    addrs: Vec<SocketAddr>,
    stop: Arc<AtomicBool>,
    waker: Arc<Waker>,
    thread: Option<JoinHandle<()>>,
}

impl ServerHandle {
    /// The addresses it listens on (with the actual ports).
    pub fn local_addrs(&self) -> &[SocketAddr] {
        &self.addrs
    }

    /// Stop: every client gets an `abort` (`shutdown`) and the connection
    /// closes. Waits for the network thread to finish.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.waker.wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Start a server on its own network thread.
pub fn start(opts: ServerOptions, topics: Topics) -> io::Result<ServerHandle> {
    if opts.workers == 0 && topics.has_slow() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "slow topics need at least one worker",
        ));
    }
    let poll = Poll::new()?;
    let waker = Arc::new(Waker::new(poll.registry(), WAKER)?);
    let mut listeners = Vec::new();
    let mut addrs = Vec::new();
    for (i, a) in opts.listen.iter().enumerate() {
        let mut l = crate::rmp::sock::listen(*a)?;
        poll.registry()
            .register(&mut l, Token(i), Interest::READABLE)?;
        addrs.push(l.local_addr()?);
        listeners.push(l);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let info = info_content(&opts, &topics);
    if let Some(v) = &opts.node {
        // A change wakes the network thread, which then closes the
        // connections that wanted the primary, if the node left it.
        let w = Arc::downgrade(&waker);
        v.on_change(move || {
            if let Some(w) = w.upgrade() {
                let _ = w.wake();
            }
        });
    }
    let node_gen = opts.node.as_ref().map_or(0, |v| v.generation());
    let (results_tx, results) = mpsc::channel();
    let pool = topics
        .has_slow()
        .then(|| Pool::start(opts.workers, results_tx.clone(), waker.clone()));
    let mut lp = Loop {
        poll,
        listeners,
        conns: Vec::new(),
        free: Vec::new(),
        next_gen: 0,
        opts,
        topics,
        info,
        stop: stop.clone(),
        pool,
        results,
        results_tx,
        waker: waker.clone(),
        chunk: vec![0u8; READ_CHUNK],
        node_gen,
    };
    if lp.opts.lock_memory {
        super::sched::lock_memory()?;
    }
    // The network thread applies its scheduling options, then says whether
    // they worked before it starts serving.
    let (cpu, realtime) = (lp.opts.cpu.first().copied(), lp.opts.realtime);
    let (ready_tx, ready) = mpsc::sync_channel(1);
    let thread = std::thread::Builder::new()
        .name("rmp-server".into())
        .spawn(move || {
            let set = cpu
                .map_or(Ok(()), super::sched::pin_current_thread)
                .and_then(|()| match realtime {
                    0 => Ok(()),
                    p => super::sched::realtime_current_thread(p),
                });
            let ok = set.is_ok();
            let _ = ready_tx.send(set);
            if ok {
                lp.run();
            }
        })?;
    match ready.recv() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            let _ = thread.join();
            return Err(e);
        }
        Err(_) => {
            let _ = thread.join();
            return Err(io::Error::other("the network thread failed to start"));
        }
    }
    Ok(ServerHandle {
        addrs,
        stop,
        waker,
        thread: Some(thread),
    })
}

fn info_content(opts: &ServerOptions, topics: &Topics) -> Arc<[u8]> {
    let mut names: Vec<&str> = topics
        .map
        .keys()
        .map(String::as_str)
        .chain(BUILTIN_TOPICS)
        .collect();
    names.sort_unstable();
    #[derive(Serialize)]
    struct Info<'a> {
        service: &'a str,
        server: &'a str,
        max_message: usize,
        max_inflight: usize,
        topics: Vec<&'a str>,
    }
    let v = serde_json::to_vec(&Info {
        service: &opts.service,
        server: &opts.server,
        max_message: opts.max_message,
        max_inflight: opts.max_inflight,
        topics: names,
    })
    .expect("info is serializable");
    v.into()
}

// ---------------------------------------------------------------- workers

struct Job {
    slot: usize,
    generation: u64,
    handler: Handler,
    topic: String,
    id: Option<String>,
    ignore: Vec<String>,
    content: Option<Box<RawValue>>,
    secret: Option<String>,
    peer: SocketAddr,
}

struct Done {
    slot: usize,
    generation: u64,
    topic: String,
    id: Option<String>,
    reply: Reply,
    /// It counted toward `max_inflight` (a slow or deferred handler's).
    counted: bool,
}

struct Pool {
    jobs: Option<mpsc::Sender<Job>>,
    threads: Vec<JoinHandle<()>>,
}

impl Pool {
    fn start(n: usize, results: mpsc::Sender<Done>, waker: Arc<Waker>) -> Pool {
        let (tx, rx) = mpsc::channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        let threads = (0..n)
            .map(|i| {
                let (rx, results, waker) = (rx.clone(), results.clone(), waker.clone());
                std::thread::Builder::new()
                    .name(format!("rmp-worker-{i}"))
                    .spawn(move || {
                        loop {
                            let job = match rx.lock() {
                                Ok(rx) => match rx.recv() {
                                    Ok(j) => j,
                                    Err(_) => return,
                                },
                                Err(_) => return,
                            };
                            let req = Request {
                                topic: &job.topic,
                                id: job.id.as_deref(),
                                ignore: &job.ignore,
                                content: job.content.as_deref(),
                                secret: job.secret.as_deref(),
                                peer: job.peer,
                                connection: job.generation,
                            };
                            let reply = run_handler(&job.handler, &req);
                            let done = Done {
                                slot: job.slot,
                                generation: job.generation,
                                topic: job.topic,
                                id: job.id,
                                reply,
                                counted: true,
                            };
                            if results.send(done).is_err() {
                                return;
                            }
                            let _ = waker.wake();
                        }
                    })
                    .expect("spawning a worker thread")
            })
            .collect();
        Pool {
            jobs: Some(tx),
            threads,
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.jobs = None;
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn run_handler(h: &Handler, req: &Request<'_>) -> Reply {
    catch_unwind(AssertUnwindSafe(|| h(req))).unwrap_or_else(|_| {
        Reply::error(
            code::HANDLER_FAILED,
            format!("the '{}' handler failed", req.topic),
        )
    })
}

// ---------------------------------------------------------------- connections

enum Phase {
    /// TLS is configured: waiting for the first byte to tell TLS from plain.
    Sniff,
    /// Waiting for the WebSocket upgrade request.
    Upgrade,
    /// Messages flow.
    Open,
}

enum Auth {
    /// No secrets: nothing to prove.
    None,
    /// A challenge was sent; the response hasn't come yet.
    Pending(String),
    /// Proved (or not required).
    Done(Option<String>),
}

struct Conn {
    sock: TcpStream,
    peer: SocketAddr,
    generation: u64,
    tls: Option<Box<rustls::ServerConnection>>,
    phase: Phase,
    auth: Auth,
    inbuf: Vec<u8>,
    out: Vec<u8>,
    out_pos: usize,
    writable_interest: bool,
    read_paused: bool,
    closing: bool,
    /// Set once everything is written after a close: input is read and
    /// discarded until the client closes or this time passes.
    draining: Option<Instant>,
    inflight: usize,
    deadline: Option<Instant>,
    last_rx: Instant,
    pinged: bool,
    /// The client's `Rmp-Node-Want` is `primary`.
    want_primary: bool,
}

impl Conn {
    fn pending_out(&self) -> usize {
        self.out.len() - self.out_pos
            + self
                .tls
                .as_ref()
                .map_or(0, |t| if t.wants_write() { 1 } else { 0 })
    }

    /// Queue a server message as a text frame.
    fn send_message(&mut self, f: impl FnOnce(&mut Vec<u8>)) {
        let start = self.out.len();
        f(&mut self.out);
        ws::wrap_text(&mut self.out, start);
    }

    fn send_control(&mut self, opcode: u8, payload: &[u8]) {
        ws::encode(&mut self.out, opcode, payload, None);
    }

    /// Send an `abort`, then close with `close_code`.
    fn abort(&mut self, code: &str, message: &str, close_code: u16) {
        self.send_message(|o| msg::write_abort(o, code, message));
        self.close(close_code, message);
    }

    fn close(&mut self, close_code: u16, reason: &str) {
        if !self.closing {
            self.send_control(op::CLOSE, &ws::close_payload(close_code, reason));
            self.closing = true;
        }
    }

    /// Write out as much as possible. `Ok(true)` when everything went out.
    fn flush(&mut self) -> io::Result<bool> {
        match &mut self.tls {
            None => {
                while self.out_pos < self.out.len() {
                    match self.sock.write(&self.out[self.out_pos..]) {
                        Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                        Ok(n) => self.out_pos += n,
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(false),
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        Err(e) => return Err(e),
                    }
                }
                self.out.clear();
                self.out_pos = 0;
                Ok(true)
            }
            Some(tls) => {
                if !self.out.is_empty() {
                    tls.writer().write_all(&self.out)?;
                    self.out.clear();
                }
                while tls.wants_write() {
                    match tls.write_tls(&mut NoSigpipe(&mut self.sock)) {
                        Ok(_) => {}
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(false),
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        Err(e) => return Err(e),
                    }
                }
                Ok(true)
            }
        }
    }

    /// Read what's available into `inbuf`, up to about one chunk. Returns
    /// `Ok(None)` at end of stream, `Ok(Some(0))` when nothing was there.
    fn read_some(&mut self, chunk: &mut [u8]) -> io::Result<Option<usize>> {
        match &mut self.tls {
            None => loop {
                match self.sock.read(chunk) {
                    Ok(0) => return Ok(None),
                    Ok(n) => {
                        self.inbuf.extend_from_slice(&chunk[..n]);
                        return Ok(Some(n));
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(Some(0)),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(e),
                }
            },
            Some(tls) => {
                let n = loop {
                    match tls.read_tls(&mut self.sock) {
                        Ok(n) => break n,
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(Some(0)),
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        Err(e) => return Err(e),
                    }
                };
                if n == 0 {
                    return Ok(None);
                }
                if let Err(e) = tls.process_new_packets() {
                    // Let rustls send its alert, then give up.
                    let _ = tls.write_tls(&mut NoSigpipe(&mut self.sock));
                    return Err(io::Error::new(io::ErrorKind::InvalidData, e));
                }
                let mut got = 0;
                loop {
                    match tls.reader().read(chunk) {
                        Ok(0) => break,
                        Ok(m) => {
                            self.inbuf.extend_from_slice(&chunk[..m]);
                            got += m;
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                        Err(e) => return Err(e),
                    }
                }
                // TLS records may arrive without plaintext (handshake): count
                // the raw bytes so the caller keeps reading.
                Ok(Some(got.max(1)))
            }
        }
    }
}

// ---------------------------------------------------------------- loop

struct Loop {
    poll: Poll,
    listeners: Vec<TcpListener>,
    conns: Vec<Option<Conn>>,
    free: Vec<usize>,
    next_gen: u64,
    opts: ServerOptions,
    topics: Topics,
    info: Arc<[u8]>,
    stop: Arc<AtomicBool>,
    pool: Option<Pool>,
    results: mpsc::Receiver<Done>,
    /// For deferred replies ([`Deferred`]).
    results_tx: mpsc::Sender<Done>,
    waker: Arc<Waker>,
    chunk: Vec<u8>,
    /// The node state's generation last acted on.
    node_gen: u64,
}

impl Loop {
    fn first_conn(&self) -> usize {
        self.listeners.len()
    }

    fn run(&mut self) {
        let mut events = Events::with_capacity(1024);
        let mut next_tick = Instant::now() + TIMER_TICK;
        let timeout = if self.opts.busy_poll {
            Some(Duration::ZERO)
        } else {
            Some(TIMER_TICK)
        };
        loop {
            if self.stop.load(Ordering::SeqCst) {
                self.shutdown();
                return;
            }
            if let Err(e) = self.poll.poll(&mut events, timeout)
                && e.kind() != io::ErrorKind::Interrupted
            {
                return;
            }
            for ev in events.iter() {
                let t = ev.token();
                if t == WAKER {
                    continue;
                }
                if t.0 < self.listeners.len() {
                    self.accept(t.0);
                } else {
                    let slot = t.0 - self.first_conn();
                    if ev.is_writable() {
                        self.on_writable(slot);
                    }
                    if ev.is_readable() || ev.is_read_closed() || ev.is_error() {
                        self.on_readable(slot);
                    }
                }
            }
            self.collect_results();
            self.node_changes();
            let now = Instant::now();
            if now >= next_tick {
                self.timers(now);
                next_tick = now + TIMER_TICK;
            }
        }
    }

    /// After the node's state changed: if it isn't PRIMARY any more, end
    /// the connections that wanted the primary.
    fn node_changes(&mut self) {
        let Some(v) = &self.opts.node else {
            return;
        };
        let g = v.generation();
        if g == self.node_gen {
            return;
        }
        self.node_gen = g;
        if !self.opts.close_on_role_change {
            return;
        }
        let info = v.get();
        if info.as_ref().is_some_and(|i| i.is_primary()) {
            return;
        }
        let why = match &info {
            Some(i) => format!("{} is now {}", i.node, i.state),
            None => "this node's state isn't known".to_string(),
        };
        for slot in 0..self.conns.len() {
            let Some(c) = self.conns[slot].as_mut() else {
                continue;
            };
            if c.want_primary && matches!(c.phase, Phase::Open) && !c.closing {
                c.abort(code::NOT_PRIMARY, &why, close::NOT_PRIMARY);
                self.flush(slot);
            }
        }
    }

    fn accept(&mut self, i: usize) {
        loop {
            match self.listeners[i].accept() {
                Ok((sock, peer)) => self.add_conn(sock, peer),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
    }

    fn add_conn(&mut self, mut sock: TcpStream, peer: SocketAddr) {
        if let Some(r) = &self.opts.reload
            && let Some((tls, secrets)) = (r.0)()
        {
            self.opts.tls = tls;
            self.opts.secrets = secrets;
        }
        self.opts.tuning.apply(socket2::SockRef::from(&sock));
        let slot = self.free.pop().unwrap_or_else(|| {
            self.conns.push(None);
            self.conns.len() - 1
        });
        let token = Token(slot + self.first_conn());
        if self
            .poll
            .registry()
            .register(&mut sock, token, Interest::READABLE)
            .is_err()
        {
            self.free.push(slot);
            return;
        }
        self.next_gen += 1;
        let now = Instant::now();
        let phase = if self.opts.tls.is_some() {
            Phase::Sniff
        } else {
            Phase::Upgrade
        };
        self.conns[slot] = Some(Conn {
            sock,
            peer,
            generation: self.next_gen,
            tls: None,
            phase,
            auth: Auth::None,
            inbuf: Vec::new(),
            out: Vec::new(),
            out_pos: 0,
            writable_interest: false,
            read_paused: false,
            closing: false,
            draining: None,
            inflight: 0,
            deadline: Some(now + self.opts.handshake_timeout),
            last_rx: now,
            pinged: false,
            want_primary: false,
        });
        // Data may already be waiting.
        self.on_readable(slot);
    }

    fn remove(&mut self, slot: usize) {
        if let Some(mut c) = self.conns[slot].take() {
            let _ = self.poll.registry().deregister(&mut c.sock);
            let _ = c.sock.shutdown(Shutdown::Both);
            self.free.push(slot);
        }
    }

    fn on_readable(&mut self, slot: usize) {
        loop {
            let Some(c) = self.conns[slot].as_mut() else {
                return;
            };
            if c.draining.is_some() {
                loop {
                    match c.sock.read(&mut self.chunk) {
                        Ok(0) => return self.remove(slot),
                        Ok(_) => {}
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        Err(_) => return self.remove(slot),
                    }
                }
            }
            if c.pending_out() > OUT_LIMIT {
                c.read_paused = true;
                break;
            }
            if let Phase::Sniff = c.phase {
                let mut b = [0u8; 1];
                match c.sock.peek(&mut b) {
                    Ok(0) => return self.remove(slot),
                    Ok(_) if b[0] == 0x16 => {
                        let cfg = self.opts.tls.clone().expect("sniffing only with TLS");
                        match rustls::ServerConnection::new(cfg) {
                            Ok(mut t) => {
                                t.set_buffer_limit(None);
                                c.tls = Some(Box::new(t));
                                c.phase = Phase::Upgrade;
                            }
                            Err(_) => return self.remove(slot),
                        }
                    }
                    // Plain is only for clients on this machine.
                    Ok(_) if c.peer.ip().is_loopback() => c.phase = Phase::Upgrade,
                    Ok(_) => return self.remove(slot),
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(_) => return self.remove(slot),
                }
            }
            match c.read_some(&mut self.chunk) {
                Ok(None) | Err(_) => return self.remove(slot),
                Ok(Some(0)) => break,
                Ok(Some(_)) => {
                    c.last_rx = Instant::now();
                    c.pinged = false;
                    if self.opts.tuning.quickack {
                        self.opts.tuning.after_read(socket2::SockRef::from(&c.sock));
                    }
                }
            }
            self.process(slot);
        }
        self.flush(slot);
    }

    fn on_writable(&mut self, slot: usize) {
        self.flush(slot);
        let resume = self.conns[slot]
            .as_ref()
            .is_some_and(|c| c.read_paused && c.pending_out() <= OUT_LIMIT / 2);
        if resume {
            if let Some(c) = self.conns[slot].as_mut() {
                c.read_paused = false;
            }
            self.on_readable(slot);
        }
    }

    /// Write what's queued; watch for writability while some remains;
    /// close once a closing connection has drained.
    fn flush(&mut self, slot: usize) {
        let Some(c) = self.conns[slot].as_mut() else {
            return;
        };
        let done = match c.flush() {
            Ok(d) => d,
            Err(_) => return self.remove(slot),
        };
        if done && c.closing {
            if c.draining.is_some() {
                return;
            }
            if let Some(t) = c.tls.as_mut() {
                t.send_close_notify();
                let _ = t.write_tls(&mut NoSigpipe(&mut c.sock));
            }
            if c.sock.shutdown(Shutdown::Write).is_err() {
                return self.remove(slot);
            }
            c.draining = Some(Instant::now() + DRAIN_LIMIT);
            c.read_paused = false;
            if c.writable_interest {
                let token = Token(slot + self.listeners.len());
                if self
                    .poll
                    .registry()
                    .reregister(&mut c.sock, token, Interest::READABLE)
                    .is_err()
                {
                    return self.remove(slot);
                }
                c.writable_interest = false;
            }
            // Input may already be waiting.
            return self.on_readable(slot);
        }
        let want = !done;
        if want != c.writable_interest {
            let interest = if want {
                Interest::READABLE | Interest::WRITABLE
            } else {
                Interest::READABLE
            };
            let token = Token(slot + self.listeners.len());
            if self
                .poll
                .registry()
                .reregister(&mut c.sock, token, interest)
                .is_err()
            {
                return self.remove(slot);
            }
            c.writable_interest = want;
        }
    }

    /// Handle everything complete in a connection's input.
    fn process(&mut self, slot: usize) {
        let Some(mut c) = self.conns[slot].take() else {
            return;
        };
        if let Phase::Upgrade = c.phase
            && c.tls.is_none()
            && c.inbuf.first() == Some(&0x16)
        {
            // A TLS client, and this server doesn't use TLS: close at once so
            // the client can tell.
            c.closing = true;
            c.inbuf.clear();
        }
        if let Phase::Upgrade = c.phase
            && !c.closing
        {
            match ws::head_end(&c.inbuf) {
                None if c.inbuf.len() > ws::MAX_HEAD => {
                    c.out.extend_from_slice(b"HTTP/1.1 431 Request Header Fields Too Large\r\nConnection: close\r\n\r\n");
                    c.closing = true;
                }
                None => {}
                Some(end) => match ws::accept_on(
                    &c.inbuf[..end],
                    self.opts
                        .node
                        .as_ref()
                        .map(|v| v.get())
                        .as_ref()
                        .map(|i| i.as_ref()),
                ) {
                    Ok(resp) => {
                        c.want_primary =
                            ws::wanted(&c.inbuf[..end]) == Some(super::node::Want::Primary);
                        c.inbuf.drain(..end);
                        c.out.extend_from_slice(&resp);
                        c.phase = Phase::Open;
                        if self.opts.secrets.is_empty() {
                            c.auth = Auth::Done(None);
                            c.deadline = None;
                        } else {
                            // The challenge goes out with the 101 response.
                            let n = auth::nonce();
                            c.send_message(|o| msg::write_challenge(o, &n));
                            c.auth = Auth::Pending(n);
                        }
                    }
                    Err(resp) => {
                        c.out.extend_from_slice(&resp);
                        c.closing = true;
                    }
                },
            }
        }
        if let Phase::Open = c.phase {
            // Work on the input outside the connection, so payloads can be
            // borrowed while the connection is written to.
            let mut inbuf = std::mem::take(&mut c.inbuf);
            let mut pos = 0;
            while !c.closing {
                match ws::decode(&mut inbuf[pos..], true, self.opts.max_message) {
                    Ok(None) => break,
                    Err(ws::FrameError::Protocol(why)) => c.close(close::PROTOCOL, why),
                    Err(ws::FrameError::TooBig(n)) => c.abort(
                        code::TOO_LARGE,
                        &format!("message of {n} bytes exceeds {}", self.opts.max_message),
                        close::TOO_BIG,
                    ),
                    Ok(Some(f)) => {
                        let (start, end) = (pos + f.payload.start, pos + f.payload.end);
                        pos += f.len;
                        match f.op {
                            op::TEXT => self.message(slot, &mut c, &inbuf[start..end]),
                            op::PING => c.send_control(op::PONG, &inbuf[start..end]),
                            op::PONG => {}
                            op::CLOSE => {
                                let code =
                                    ws::close_code(&inbuf[start..end]).unwrap_or(close::NORMAL);
                                c.close(code, "");
                            }
                            _ => c.close(close::UNSUPPORTED, "RMP uses text frames only"),
                        }
                    }
                }
            }
            inbuf.drain(..pos.min(inbuf.len()));
            c.inbuf = inbuf;
        }
        self.conns[slot] = Some(c);
    }

    /// Handle one message.
    fn message(&mut self, slot: usize, c: &mut Conn, payload: &[u8]) {
        let env = match msg::parse(payload) {
            Ok(env) => env,
            Err(ParseError::Json(e)) => {
                return c.abort(code::INVALID_JSON, &e, close::INVALID_DATA);
            }
            Err(ParseError::Shape {
                kind: Some(k),
                topic,
                id,
                message,
            }) if k == kind::REQUEST => {
                if let Auth::Pending(_) = c.auth {
                    return c.abort(
                        code::AUTH_REQUIRED,
                        "this service requires a secret",
                        close::AUTH_FAILED,
                    );
                }
                let issues = [Issue::error(code::INVALID_MESSAGE, message)];
                return c.send_message(|o| {
                    msg::write_reply_issues(o, topic.as_deref(), id.as_deref(), &issues)
                });
            }
            Err(ParseError::Shape { kind: Some(k), .. }) if k == kind::RESPONSE => {
                return c.abort(
                    code::AUTH_INVALID,
                    "the response's proof is not a string",
                    close::AUTH_FAILED,
                );
            }
            Err(ParseError::Shape { message, .. }) => {
                return c.abort(code::UNKNOWN_TYPE, &message, close::POLICY);
            }
        };
        match &*env.kind {
            kind::RESPONSE => {
                if let Auth::Pending(nonce) = &c.auth {
                    let proof = env.proof.as_deref().unwrap_or("");
                    match auth::verify(&self.opts.secrets, nonce, proof) {
                        Some(s) => {
                            c.auth = Auth::Done(Some(s.name.clone()));
                            c.deadline = None;
                        }
                        None => c.abort(
                            code::AUTH_INVALID,
                            "no secret matches the response",
                            close::AUTH_FAILED,
                        ),
                    }
                }
            }
            kind::REQUEST => {
                if let Auth::Pending(_) = c.auth {
                    return c.abort(
                        code::AUTH_REQUIRED,
                        "this service requires a secret",
                        close::AUTH_FAILED,
                    );
                }
                self.request(slot, c, env);
            }
            other => {
                let m = format!("unknown message type '{other}'");
                c.abort(code::UNKNOWN_TYPE, &m, close::POLICY);
            }
        }
    }

    fn request(&mut self, slot: usize, c: &mut Conn, env: msg::Envelope<'_>) {
        let id = env.id.as_deref();
        let Some(topic) = env.topic.as_deref() else {
            let issues = [Issue::error(code::INVALID_MESSAGE, "'topic' is missing")];
            return c.send_message(|o| msg::write_reply_issues(o, None, id, &issues));
        };
        match topic {
            "ping" => return c.send_message(|o| msg::write_reply_ok(o, Some(topic), id, None)),
            "info" => {
                let info = self.info.clone();
                return c.send_message(|o| msg::write_reply_ok(o, Some(topic), id, Some(&info)));
            }
            _ => {}
        }
        let Some(kind) = self.topics.map.get(topic).cloned() else {
            let issues = [Issue::error(
                code::UNKNOWN_TOPIC,
                format!("no topic '{topic}'"),
            )];
            return c.send_message(|o| msg::write_reply_issues(o, Some(topic), id, &issues));
        };
        if let Some(v) = &self.opts.node
            && self.topics.primary_only.contains(topic)
        {
            let info = v.get();
            if !info.as_ref().is_some_and(|i| i.is_primary()) {
                let why = match &info {
                    Some(i) => format!(
                        "'{topic}' is served only on the primary, and {} is {}{}",
                        i.node,
                        i.state,
                        i.primary
                            .as_ref()
                            .map(|p| format!("; the primary is {p}"))
                            .unwrap_or_default()
                    ),
                    None => format!(
                        "'{topic}' is served only on the primary, and this node's state isn't known"
                    ),
                };
                let issues = [Issue::error(code::NOT_PRIMARY, why)];
                return c.send_message(|o| msg::write_reply_issues(o, Some(topic), id, &issues));
            }
        }
        let ignore: Vec<String> = env.ignore.iter().flatten().map(|s| s.to_string()).collect();
        let secret = match &c.auth {
            Auth::Done(s) => s.clone(),
            _ => None,
        };
        if matches!(kind, Kind::Slow(_) | Kind::Deferred(_)) && c.inflight >= self.opts.max_inflight
        {
            let issues = [Issue::error(
                code::BUSY,
                format!("{} requests already waiting", self.opts.max_inflight),
            )];
            return c.send_message(|o| msg::write_reply_issues(o, Some(topic), id, &issues));
        }
        let handler = match kind {
            Kind::Quick(h) => h,
            Kind::Slow(handler) => {
                let job = Job {
                    slot,
                    generation: c.generation,
                    handler,
                    topic: topic.to_string(),
                    id: id.map(str::to_string),
                    ignore,
                    content: env.content.map(|r| r.to_owned()),
                    secret,
                    peer: c.peer,
                };
                if let Some(tx) = self.pool.as_ref().and_then(|p| p.jobs.as_ref())
                    && tx.send(job).is_ok()
                {
                    c.inflight += 1;
                    return;
                }
                let issues = [Issue::error(code::HANDLER_FAILED, "no worker is available")];
                return c.send_message(|o| msg::write_reply_issues(o, Some(topic), id, &issues));
            }
            Kind::Deferred(h) => {
                let req = Request {
                    topic,
                    id,
                    ignore: &ignore,
                    content: env.content,
                    secret: secret.as_deref(),
                    peer: c.peer,
                    connection: c.generation,
                };
                let later = Deferred {
                    to: Some(DeferredTo {
                        slot,
                        generation: c.generation,
                        topic: topic.to_string(),
                        id: id.map(str::to_string),
                        results: self.results_tx.clone(),
                        waker: self.waker.clone(),
                    }),
                };
                // Counted until the Deferred is answered or dropped.
                c.inflight += 1;
                // A panic drops the Deferred, which answers handler_failed.
                let _ = catch_unwind(AssertUnwindSafe(|| h(&req, later)));
                return;
            }
        };
        let req = Request {
            topic,
            id,
            ignore: &ignore,
            content: env.content,
            secret: secret.as_deref(),
            peer: c.peer,
            connection: c.generation,
        };
        let reply = run_handler(&handler, &req);
        write_reply(c, Some(topic), id, reply);
    }

    /// Send replies from the worker pool and deferred handlers.
    fn collect_results(&mut self) {
        let mut touched = Vec::new();
        while let Ok(done) = self.results.try_recv() {
            let Some(c) = self.conns.get_mut(done.slot).and_then(Option::as_mut) else {
                continue;
            };
            if c.generation != done.generation {
                continue; // The client left; the slot was reused.
            }
            if done.counted {
                c.inflight = c.inflight.saturating_sub(1);
            }
            if !c.closing {
                write_reply(c, Some(&done.topic), done.id.as_deref(), done.reply);
            }
            touched.push(done.slot);
        }
        touched.sort_unstable();
        touched.dedup();
        for slot in touched {
            self.flush(slot);
        }
    }

    fn timers(&mut self, now: Instant) {
        for slot in 0..self.conns.len() {
            let Some(c) = self.conns[slot].as_mut() else {
                continue;
            };
            if let Some(d) = c.draining {
                if now >= d {
                    self.remove(slot);
                }
                continue;
            }
            if c.closing {
                continue;
            }
            let expired = c.deadline.is_some_and(|d| now >= d);
            if expired && !matches!(c.phase, Phase::Open) {
                // Never finished the upgrade.
                self.remove(slot);
                continue;
            }
            if expired {
                c.close(close::HANDSHAKE_TIMEOUT, "no response to the challenge");
            } else if let Phase::Open = c.phase
                && !self.opts.ping.is_zero()
                && !c.pinged
                && now.duration_since(c.last_rx) >= self.opts.ping
            {
                c.send_control(op::PING, b"");
                c.pinged = true;
            }
            self.flush(slot);
        }
    }

    fn shutdown(&mut self) {
        for slot in 0..self.conns.len() {
            let Some(c) = self.conns[slot].as_mut() else {
                continue;
            };
            if let Phase::Open = c.phase {
                let m = if self.opts.service.is_empty() {
                    "the service is stopping".to_string()
                } else {
                    format!("{} is stopping", self.opts.service)
                };
                c.abort(code::SHUTDOWN, &m, close::GOING_AWAY);
                let _ = c.sock.set_nodelay(true);
                let _ = c.flush();
                if let Some(t) = c.tls.as_mut() {
                    t.send_close_notify();
                    let _ = t.write_tls(&mut NoSigpipe(&mut c.sock));
                }
            }
            self.remove(slot);
        }
        self.pool = None;
    }
}

fn write_reply(c: &mut Conn, topic: Option<&str>, id: Option<&str>, reply: Reply) {
    match reply.0 {
        ReplyKind::Ok(None) => c.send_message(|o| msg::write_reply_ok(o, topic, id, None)),
        ReplyKind::Ok(Some(Content::Owned(v))) => {
            c.send_message(|o| msg::write_reply_ok(o, topic, id, Some(&v)))
        }
        ReplyKind::Ok(Some(Content::Shared(v))) => {
            c.send_message(|o| msg::write_reply_ok(o, topic, id, Some(&v)))
        }
        ReplyKind::Issues(issues) => {
            c.send_message(|o| msg::write_reply_issues(o, topic, id, &issues))
        }
    }
}
