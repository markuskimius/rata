//! A client that many threads can use at once.
//!
//! ```no_run
//! use rata::rmp::client::ClientOptions;
//! use rata::rmp::shared::SharedClient;
//! let c = SharedClient::connect(ClientOptions::new("localhost", 7767)).unwrap();
//! std::thread::scope(|s| {
//!     for _ in 0..4 {
//!         // Each thread waits for its own reply on the one connection.
//!         s.spawn(|| c.request("ping", &[], None).unwrap());
//!     }
//! });
//! c.close();
//! ```
//!
//! A [`SharedClient`] does its connection's I/O on a thread of its own,
//! which hands each reply to the request waiting for its id: any number of
//! requests may wait at once, from any threads, and a slow reply holds up
//! no other. [`SharedClient::request`] waits for the reply;
//! [`SharedClient::request_then`] returns at once and calls a function
//! with the reply when it comes, which is how an event loop (such as
//! Python's asyncio) waits without a thread per request. Replies no request
//! waits for (the replies to [`SharedClient::send`]) go to
//! [`SharedClient::recv`], or to [`SharedClient::on_unclaimed`]'s function.
//!
//! Requests never wait for the network: [`SharedClient::request_then`]
//! and [`SharedClient::send`] queue the message, and the client's thread
//! sends the queue, in order, so a full send buffer (a server that has
//! stopped reading) never blocks the caller, such as an event loop's
//! thread. The queue has no limit of its own: it holds what the caller
//! sent and the network hasn't taken yet, as Node's and asyncio's sockets
//! do; a server takes it as fast as it reads, and one that takes nothing
//! for the options' `request_timeout` ends the connection.
//!
//! The thread's socket is non-blocking (mio): it waits only for the socket
//! to be ready or for a caller to wake it, never in a read or a write, so
//! [`SharedClient::close`] takes a bounded time on every platform.
//!
//! When the connection ends, every waiting request fails with the same
//! error (whether reading or writing failed), and so does every later call.

use super::auth;
use super::client::{self, CLOSED, Client, ClientOptions, Error, Incoming, Outgoing, Reply};
use super::id::IdGen;
use super::msg::{self, Status, code};
use super::sock::{NoSigpipe, Tuning};
use super::status::ServiceStatus;
use super::ws::{self, close, op};
use mio::net::TcpStream;
use mio::{Events, Interest, Poll, Token, Waker};
use serde_json::value::RawValue;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, mpsc};
use std::thread::{JoinHandle, ThreadId};
use std::time::{Duration, Instant};

/// What [`SharedClient::request_then`] calls with the reply, or with the
/// error that ended the connection.
pub type OnReply = Box<dyn FnOnce(Result<Reply, Error>) + Send>;

/// What [`SharedClient::on_unclaimed`] calls with each reply no request
/// waits for, and then with the error that ended the connection.
pub type OnUnclaimed = Arc<dyn Fn(Result<Reply, Error>) + Send + Sync>;

/// A connection to an RMP service that many threads can use at once.
/// Closing it (or dropping it) ends the connection.
pub struct SharedClient {
    link: Arc<Link>,
}

/// The client's connection now, and, for a client that follows the
/// primary, what it needs to connect again.
struct Link {
    cur: Mutex<Arc<Inner>>,
    follow: Option<Follow>,
}

struct Follow {
    /// Every place, `want`, and the rest, for connecting again.
    opts: ClientOptions,
    /// How long a held request waits.
    limit: Duration,
    /// One id generator for every connection, so ids never repeat.
    ids: IdGen,
    st: Mutex<FollowState>,
    /// A reply for `recv`, or the close.
    arrived: Condvar,
}

struct FollowState {
    reconnecting: bool,
    closed: bool,
    /// Requests made while reconnecting.
    held: Vec<Held>,
    /// The caller's [`SharedClient::on_unclaimed`].
    unclaimed: Option<OnUnclaimed>,
    /// Replies for `recv`.
    queue: VecDeque<Reply>,
    /// The highest epoch seen: a primary must have at least this one.
    min_epoch: u64,
}

/// A request waiting for the client to connect again.
struct Held {
    id: Option<String>,
    topic: String,
    ignore: Vec<String>,
    content: Option<Box<RawValue>>,
    f: Option<OnReply>,
    since: Instant,
}

/// How long [`SharedClient::close`] waits for queued messages to go out
/// (and for the server to close its side) before it closes the socket
/// anyway.
const CLOSE_FLUSH: Duration = Duration::from_secs(2);

/// The socket's token, and the waker's.
const SOCK: Token = Token(0);
const WAKE: Token = Token(1);

/// Chunks read at most before the thread writes and takes new messages.
const READ_BURST: usize = 16;

struct State {
    /// Requests waiting for their replies, by id.
    pending: HashMap<String, OnReply>,
    /// Ids of requests that stopped waiting: their replies are dropped.
    abandoned: HashSet<String>,
    /// Replies no request waits for, for `recv`.
    queue: VecDeque<Reply>,
    unclaimed: Option<OnUnclaimed>,
    /// Why the connection ended, once it has.
    error: Option<Error>,
}

/// What the I/O thread is to do with the connection.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Writing {
    /// Send what is queued, and wait for more.
    Open,
    /// [`SharedClient::close`]: send what is queued (the close frame
    /// last), then wait for the server to close its side; at this time at
    /// the latest, close the socket.
    Flush(Instant),
    /// Close the socket now (the connection ended, or closing took too
    /// long): what is queued is dropped.
    Stop,
}

/// The messages waiting for the I/O thread.
struct Outbox {
    /// Masked WebSocket frames, in the order they are to be sent.
    frames: Vec<u8>,
    /// For encoding a message before framing it.
    msg: Vec<u8>,
    rng: u64,
    writing: Writing,
    /// The I/O thread has finished, and the socket is closed.
    done: bool,
}

impl Outbox {
    fn mask(&mut self) -> [u8; 4] {
        // xorshift64: unpredictable enough for WebSocket masks.
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        (x as u32).to_ne_bytes()
    }
}

struct Inner {
    state: Mutex<State>,
    arrived: Condvar,
    outbox: Mutex<Outbox>,
    /// Tells `close` the I/O thread has finished.
    finished: Condvar,
    /// Wakes the I/O thread from its `poll`: there is something to send,
    /// or to stop.
    waker: Waker,
    ids: IdGen,
    secret: Option<String>,
    request_timeout: Duration,
    max_message: usize,
    challenged: AtomicBool,
    io: Mutex<Option<JoinHandle<()>>>,
    io_id: OnceLock<ThreadId>,
    /// The server's node, from its upgrade response.
    node: Mutex<Option<super::node::NodeInfo>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn closed_by_us() -> Error {
    Error::new(CLOSED, "the connection was closed")
}

impl SharedClient {
    /// Connect, upgrade to WebSocket, and answer the challenge if the
    /// service sends one, as [`Client::connect`] does; then start reading.
    /// With the options' `reconnect_timeout`, the client follows the
    /// primary ([`ClientOptions::reconnect_timeout`]).
    pub fn connect(opts: ClientOptions) -> Result<SharedClient, Error> {
        SharedClient::from_client(Client::connect(opts)?)
    }

    /// Connect to the service `name` with its settings from the rata
    /// install in `$RATA` ([`ClientOptions::for_service`]).
    pub fn connect_service(name: &str) -> Result<SharedClient, Error> {
        SharedClient::connect(ClientOptions::for_service(name)?)
    }

    /// Share a connected client: its replies received so far wait for
    /// [`SharedClient::recv`].
    pub fn from_client(c: Client) -> Result<SharedClient, Error> {
        let p = c.into_parts();
        let Some(limit) = p.opts.reconnect_timeout else {
            let inner = start_io(p, None)?;
            return Ok(SharedClient {
                link: Arc::new(Link {
                    cur: Mutex::new(inner),
                    follow: None,
                }),
            });
        };
        let opts = p.opts.clone();
        let min_epoch = p.node.as_ref().map_or(0, |n| n.epoch);
        let ids = IdGen::new();
        let link = Arc::new_cyclic(|weak: &std::sync::Weak<Link>| {
            let hook = follow_hook(weak.clone());
            let inner = match start_io(p, Some(hook)) {
                Ok(i) => i,
                Err(e) => {
                    return Link {
                        cur: Mutex::new(dead_inner(e)),
                        follow: None,
                    };
                }
            };
            Link {
                cur: Mutex::new(inner),
                follow: Some(Follow {
                    opts,
                    limit,
                    ids,
                    st: Mutex::new(FollowState {
                        reconnecting: false,
                        closed: false,
                        held: Vec::new(),
                        unclaimed: None,
                        queue: VecDeque::new(),
                        min_epoch,
                    }),
                    arrived: Condvar::new(),
                }),
            }
        });
        if link.follow.is_none() {
            return Err(lock(&link.cur).ended());
        }
        Ok(SharedClient { link })
    }

    fn cur(&self) -> Arc<Inner> {
        lock(&self.link.cur).clone()
    }

    /// Send a request with a generated id and wait for its reply, up to
    /// the options' `request_timeout` (then `timeout`; the connection stays
    /// open, and a reply that comes later is dropped). Any number of
    /// threads may wait at once. The time limit holds even while the
    /// request waits to be written.
    pub fn request(
        &self,
        topic: &str,
        ignore: &[&str],
        content: Option<&RawValue>,
    ) -> Result<Reply, Error> {
        let t = self.cur().request_timeout;
        self.request_timeout(topic, ignore, content, t)
    }

    /// [`SharedClient::request`] with its own time limit.
    pub fn request_timeout(
        &self,
        topic: &str,
        ignore: &[&str],
        content: Option<&RawValue>,
        timeout: Duration,
    ) -> Result<Reply, Error> {
        let (tx, rx) = mpsc::sync_channel(1);
        let id = self.request_then(topic, ignore, content, move |r| {
            let _ = tx.send(r);
        })?;
        match rx.recv_timeout(timeout) {
            Ok(r) => r,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.cancel(&id);
                Err(Error::new(
                    code::TIMEOUT,
                    format!("timed out waiting for the reply to '{topic}'"),
                ))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(self.ended()),
        }
    }

    /// Queue a request with a generated id and return its id at once,
    /// without waiting for the network; `f` is called with the reply when
    /// it comes, or with the error that ends the connection first. `f`
    /// runs on the client's I/O thread, or on the thread that calls
    /// [`SharedClient::close`]: it must be quick (the client reads and
    /// writes nothing meanwhile), and must not wait for a reply on this
    /// client. There is no time limit: [`SharedClient::cancel`] stops
    /// waiting. Fails only if the connection has already ended.
    ///
    /// A client that follows the primary holds a request made while it
    /// reconnects, and sends it once connected; one held longer than
    /// `reconnect_timeout` fails with `no_primary`.
    pub fn request_then(
        &self,
        topic: &str,
        ignore: &[&str],
        content: Option<&RawValue>,
        f: impl FnOnce(Result<Reply, Error>) + Send + 'static,
    ) -> Result<String, Error> {
        let Some(fw) = &self.link.follow else {
            let inner = self.cur();
            let id = inner.ids.next(topic);
            return match inner.request_with_id(&id, topic, ignore, content, Box::new(f)) {
                Ok(()) => Ok(id),
                Err((e, Some(_))) => Err(e),
                // The end took `f` and calls it with the error.
                Err((_, None)) => Ok(id),
            };
        };
        let id = fw.ids.next(topic);
        let weak = Arc::downgrade(&self.link);
        let f: OnReply = Box::new(move |r: Result<Reply, Error>| {
            if let Ok(reply) = &r
                && reply.error.iter().any(|i| i.code == code::NOT_PRIMARY)
                && let Some(link) = weak.upgrade()
            {
                // Not the primary any more: connect to the one that is.
                close_inner(&lock(&link.cur).clone());
            }
            f(r)
        });
        let held = |f: OnReply| Held {
            id: Some(id.clone()),
            topic: topic.to_string(),
            ignore: ignore.iter().map(|s| s.to_string()).collect(),
            content: content.map(|c| c.to_owned()),
            f: Some(f),
            since: Instant::now(),
        };
        let f = {
            let st = lock(&fw.st);
            if st.closed {
                return Err(closed_by_us());
            }
            if st.reconnecting {
                drop(st);
                self.link.hold(held(f));
                return Ok(id);
            }
            f
        };
        match self.cur().request_with_id(&id, topic, ignore, content, f) {
            Ok(()) => Ok(id),
            // The connection just ended: hold the request for the next.
            Err((_, Some(f))) => {
                self.link.lost();
                self.link.hold(held(f));
                Ok(id)
            }
            Err((_, None)) => Ok(id),
        }
    }

    /// Stop waiting for the reply to the request with `id`: its function
    /// isn't called, and its reply is dropped when it comes. Returns
    /// whether the request was waiting.
    pub fn cancel(&self, id: &str) -> bool {
        if let Some(fw) = &self.link.follow {
            let mut st = lock(&fw.st);
            if let Some(i) = st.held.iter().position(|h| h.id.as_deref() == Some(id)) {
                st.held.remove(i);
                return true;
            }
        }
        self.cur().cancel(id)
    }

    /// Queue a request without waiting for its reply, which goes to
    /// [`SharedClient::recv`] (or [`SharedClient::on_unclaimed`]). Fails
    /// only if the connection has already ended; an error writing it ends
    /// the connection, which `recv` and every later call report.
    pub fn send(&self, req: &Outgoing<'_>) -> Result<(), Error> {
        let Some(fw) = &self.link.follow else {
            let inner = self.cur();
            if let Some(e) = &lock(&inner.state).error {
                return Err(e.clone());
            }
            return if inner.queue_request(req) {
                Ok(())
            } else {
                Err(inner.ended())
            };
        };
        let held = || Held {
            id: req.id.map(str::to_string),
            topic: req.topic.to_string(),
            ignore: req.ignore.iter().map(|s| s.to_string()).collect(),
            content: req.content.map(|c| c.to_owned()),
            f: None,
            since: Instant::now(),
        };
        {
            let st = lock(&fw.st);
            if st.closed {
                return Err(closed_by_us());
            }
            if st.reconnecting {
                drop(st);
                self.link.hold(held());
                return Ok(());
            }
        }
        if !self.cur().queue_request(req) {
            self.link.lost();
            self.link.hold(held());
        }
        Ok(())
    }

    /// The next reply no request waits for, in the order they arrive,
    /// waiting up to the options' `request_timeout`.
    pub fn recv(&self) -> Result<Reply, Error> {
        let t = self.cur().request_timeout;
        self.recv_timeout(t)
    }

    /// [`SharedClient::recv`] with its own time limit.
    pub fn recv_timeout(&self, timeout: Duration) -> Result<Reply, Error> {
        let deadline = Instant::now() + timeout;
        let Some(fw) = &self.link.follow else {
            let inner = self.cur();
            let mut st = lock(&inner.state);
            loop {
                if let Some(r) = st.queue.pop_front() {
                    return Ok(r);
                }
                if let Some(e) = &st.error {
                    return Err(e.clone());
                }
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(Error::new(code::TIMEOUT, "timed out waiting for a reply"));
                }
                st = inner
                    .arrived
                    .wait_timeout(st, left)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
        };
        let mut st = lock(&fw.st);
        loop {
            if let Some(r) = st.queue.pop_front() {
                return Ok(r);
            }
            if st.closed {
                return Err(closed_by_us());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::new(code::TIMEOUT, "timed out waiting for a reply"));
            }
            st = fw
                .arrived
                .wait_timeout(st, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// Hand every reply no request waits for to `f` instead of keeping it
    /// for [`SharedClient::recv`] (replies kept so far go to `f` now),
    /// then the error that ends the connection. `f` runs on the client's
    /// I/O thread, as [`SharedClient::request_then`]'s does. A client
    /// that follows the primary calls it with an error only when it is
    /// closed, not when it reconnects.
    pub fn on_unclaimed(&self, f: impl Fn(Result<Reply, Error>) + Send + Sync + 'static) {
        let f: OnUnclaimed = Arc::new(f);
        let Some(fw) = &self.link.follow else {
            let inner = self.cur();
            let (queued, ended) = {
                let mut st = lock(&inner.state);
                let ended = st.error.clone();
                // Kept only while replies can come: the function may hold
                // what holds this client.
                if ended.is_none() {
                    st.unclaimed = Some(f.clone());
                }
                (std::mem::take(&mut st.queue), ended)
            };
            for r in queued {
                f(Ok(r));
            }
            if let Some(e) = ended {
                f(Err(e));
            }
            return;
        };
        let (queued, closed) = {
            let mut st = lock(&fw.st);
            if !st.closed {
                st.unclaimed = Some(f.clone());
            }
            (std::mem::take(&mut st.queue), st.closed)
        };
        for r in queued {
            f(Ok(r));
        }
        if closed {
            f(Err(closed_by_us()));
        }
    }

    /// Ask for the service's `status`, as [`Client::status`] does.
    pub fn status(&self) -> Result<ServiceStatus, Error> {
        let reply = self.request(super::status::TOPIC, &[], None)?;
        status_of(&reply)
    }

    /// Whether the service asked for a secret.
    pub fn challenged(&self) -> bool {
        self.cur().challenged.load(Ordering::SeqCst)
    }

    /// The node of the server connected to, if it is in a cluster and
    /// said (`Rmp-Node`), as of the connection's upgrade.
    pub fn node(&self) -> Option<super::node::NodeInfo> {
        lock(&self.cur().node).clone()
    }

    /// Whether the client follows the primary, reconnecting as needed.
    pub fn follows(&self) -> bool {
        self.link.follow.is_some()
    }

    /// Whether the connection has ended (closed, or failed). A client that
    /// follows the primary ends only when it is closed.
    pub fn is_closed(&self) -> bool {
        match &self.link.follow {
            Some(fw) => lock(&fw.st).closed,
            None => lock(&self.cur().state).error.is_some(),
        }
    }

    /// Close the connection: every waiting request fails with `closed`,
    /// and so does every later call. What was queued (such as requests
    /// from [`SharedClient::send`]) still goes out, then a WebSocket close;
    /// the client then waits for the server to close its side, at most 2
    /// seconds in all, and closes the socket. Waits for the client's
    /// thread, unless it is called on it (from a reply's function): the
    /// thread then finishes the close itself.
    pub fn close(&self) {
        let mut tell = None;
        if let Some(fw) = &self.link.follow {
            let held = {
                let mut st = lock(&fw.st);
                if !st.closed {
                    st.closed = true;
                    tell = st.unclaimed.take();
                }
                std::mem::take(&mut st.held)
            };
            fw.arrived.notify_all();
            for h in held {
                if let Some(f) = h.f {
                    f(Err(closed_by_us()));
                }
            }
        }
        let inner = self.cur();
        close_inner(&inner);
        if inner.io_id.get() != Some(&std::thread::current().id()) {
            // The thread stops by itself at the close's deadline; this is
            // in case it is late (busy in a reply's function).
            inner.wait_done(CLOSE_FLUSH + Duration::from_millis(200));
            inner.stop();
            let io = lock(&inner.io).take();
            if let Some(h) = io {
                let _ = h.join();
            }
        }
        if let Some(u) = tell {
            u(Err(closed_by_us()));
        }
    }

    fn ended(&self) -> Error {
        if let Some(fw) = &self.link.follow
            && lock(&fw.st).closed
        {
            return closed_by_us();
        }
        self.cur().ended()
    }
}

/// Queue the close frame and fail what waits (the first close only); the
/// I/O thread then flushes and closes the socket.
fn close_inner(inner: &Arc<Inner>) {
    let closing = {
        let mut ob = lock(&inner.outbox);
        if ob.writing == Writing::Open {
            let mask = ob.mask();
            let payload = ws::close_payload(close::NORMAL, "");
            ws::encode(&mut ob.frames, op::CLOSE, &payload, Some(mask));
            ob.writing = Writing::Flush(Instant::now() + CLOSE_FLUSH);
            true
        } else {
            false
        }
    };
    if closing {
        inner.wake();
        inner.end(closed_by_us());
    }
}

/// What a following client hears from each connection: replies no
/// request waits for, and the error that ends it (then it reconnects).
fn follow_hook(weak: std::sync::Weak<Link>) -> OnUnclaimed {
    Arc::new(move |r: Result<Reply, Error>| {
        let Some(link) = weak.upgrade() else {
            return;
        };
        let Some(fw) = &link.follow else {
            return;
        };
        match r {
            Ok(reply) => {
                let mut st = lock(&fw.st);
                match st.unclaimed.clone() {
                    Some(u) => {
                        drop(st);
                        u(Ok(reply));
                    }
                    None => {
                        st.queue.push_back(reply);
                        drop(st);
                        fw.arrived.notify_all();
                    }
                }
            }
            Err(_) => link.lost(),
        }
    })
}

/// A connection that never was, for an error while starting.
fn dead_inner(e: Error) -> Arc<Inner> {
    // Only `ended` is ever asked of it.
    let poll = Poll::new().expect("a poll");
    let waker = Waker::new(poll.registry(), WAKE).expect("a waker");
    Arc::new(Inner {
        state: Mutex::new(State {
            pending: HashMap::new(),
            abandoned: HashSet::new(),
            queue: VecDeque::new(),
            unclaimed: None,
            error: Some(e),
        }),
        arrived: Condvar::new(),
        outbox: Mutex::new(Outbox {
            frames: Vec::new(),
            msg: Vec::new(),
            rng: 1,
            writing: Writing::Stop,
            done: true,
        }),
        finished: Condvar::new(),
        waker,
        ids: IdGen::new(),
        secret: None,
        request_timeout: Duration::from_secs(1),
        max_message: 0,
        challenged: AtomicBool::new(false),
        io: Mutex::new(None),
        io_id: OnceLock::new(),
        node: Mutex::new(None),
    })
}

/// Start the I/O thread for a connected client's parts. `unclaimed` is
/// set before anything is read.
fn start_io(p: client::Parts, unclaimed: Option<OnUnclaimed>) -> Result<Arc<Inner>, Error> {
    let fail = |e: io::Error| Error::new(code::CONNECT_FAILED, e.to_string());
    // From here on nothing waits in a socket call: the I/O thread
    // waits only in `poll`, which the waker interrupts.
    p.sock.set_nonblocking(true).map_err(fail)?;
    let mut sock = TcpStream::from_std(p.sock);
    let poll = Poll::new().map_err(fail)?;
    poll.registry()
        .register(&mut sock, SOCK, Interest::READABLE | Interest::WRITABLE)
        .map_err(fail)?;
    let waker = Waker::new(poll.registry(), WAKE).map_err(fail)?;
    let mut queue = p.waiting;
    if let Some(u) = &unclaimed {
        for r in queue.drain(..) {
            u(Ok(r));
        }
    }
    let inner = Arc::new(Inner {
        state: Mutex::new(State {
            pending: HashMap::new(),
            abandoned: HashSet::new(),
            queue,
            unclaimed,
            error: None,
        }),
        arrived: Condvar::new(),
        outbox: Mutex::new(Outbox {
            frames: Vec::new(),
            msg: Vec::new(),
            rng: p.rng,
            writing: Writing::Open,
            done: false,
        }),
        finished: Condvar::new(),
        waker,
        ids: p.ids,
        secret: p.opts.secret.clone(),
        request_timeout: p.opts.request_timeout,
        max_message: p.opts.max_message,
        challenged: AtomicBool::new(p.challenged),
        io: Mutex::new(None),
        io_id: OnceLock::new(),
        node: Mutex::new(p.node),
    });
    let io = Io {
        inner: inner.clone(),
        poll,
        sock,
        tls: p.tls,
        notified: false,
        inbuf: p.inbuf,
        chunk: vec![0u8; 64 << 10],
        out: Vec::new(),
        out_pos: 0,
        stalled: None,
        shut: false,
        tuning: p.opts.tuning,
    };
    let handle = std::thread::Builder::new()
        .name("rmp-client".into())
        .spawn(move || io.run())
        .map_err(fail)?;
    let _ = inner.io_id.set(handle.thread().id());
    *lock(&inner.io) = Some(handle);
    Ok(inner)
}

impl Link {
    /// Hold a request until the client is connected again.
    fn hold(&self, h: Held) {
        let Some(fw) = &self.follow else {
            return;
        };
        let mut st = lock(&fw.st);
        if st.closed {
            drop(st);
            if let Some(f) = h.f {
                f(Err(closed_by_us()));
            }
            return;
        }
        st.held.push(h);
    }

    /// The connection ended: connect again, on a thread of its own,
    /// unless the client is closed or already reconnecting.
    fn lost(self: &Arc<Self>) {
        let Some(fw) = &self.follow else {
            return;
        };
        {
            let mut st = lock(&fw.st);
            if st.closed || st.reconnecting {
                return;
            }
            st.reconnecting = true;
        }
        let weak = Arc::downgrade(self);
        let started = std::thread::Builder::new()
            .name("rmp-reconnect".into())
            .spawn(move || reconnect(weak));
        if started.is_err() {
            lock(&fw.st).reconnecting = false;
        }
    }
}

/// Connect again until a place serves as the primary (with an epoch at
/// least the last one seen), or the client is closed; meanwhile, fail
/// held requests older than `reconnect_timeout` with `no_primary`.
fn reconnect(weak: std::sync::Weak<Link>) {
    loop {
        let (opts, limit) = {
            let Some(link) = weak.upgrade() else {
                return;
            };
            let Some(fw) = &link.follow else {
                return;
            };
            let expired = {
                let mut st = lock(&fw.st);
                if st.closed {
                    return;
                }
                let now = Instant::now();
                let (old, keep): (Vec<Held>, Vec<Held>) = std::mem::take(&mut st.held)
                    .into_iter()
                    .partition(|h| now.duration_since(h.since) >= fw.limit);
                st.held = keep;
                old
            };
            for h in expired {
                if let Some(f) = h.f {
                    f(Err(Error::new(
                        code::NO_PRIMARY,
                        format!("no primary to send '{}' to within {:?}", h.topic, fw.limit),
                    )));
                }
            }
            let mut opts = fw.opts.clone();
            opts.min_epoch = lock(&fw.st).min_epoch;
            (opts, fw.limit)
        };
        let _ = limit;
        let connected = Client::connect(opts);
        let Some(link) = weak.upgrade() else {
            return;
        };
        let Some(fw) = &link.follow else {
            return;
        };
        let c = match connected {
            Ok(c) => c,
            Err(_) => {
                drop(link);
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
        };
        let p = c.into_parts();
        let epoch = p.node.as_ref().map_or(0, |n| n.epoch);
        let inner = match start_io(p, Some(follow_hook(weak.clone()))) {
            Ok(i) => i,
            Err(_) => continue,
        };
        let held = {
            let mut st = lock(&fw.st);
            if st.closed {
                drop(st);
                close_inner(&inner);
                return;
            }
            st.min_epoch = st.min_epoch.max(epoch);
            *lock(&link.cur) = inner.clone();
            st.reconnecting = false;
            std::mem::take(&mut st.held)
        };
        for h in held {
            let ignore: Vec<&str> = h.ignore.iter().map(String::as_str).collect();
            match (h.f, &h.id) {
                (Some(f), Some(id)) => {
                    if let Err((e, Some(f))) =
                        inner.request_with_id(id, &h.topic, &ignore, h.content.as_deref(), f)
                    {
                        f(Err(e));
                    }
                }
                _ => {
                    inner.queue_request(&Outgoing {
                        topic: &h.topic,
                        id: h.id.as_deref(),
                        ignore: &ignore,
                        content: h.content.as_deref(),
                    });
                }
            }
        }
        // It may have ended already, before the hook could reconnect.
        if lock(&inner.state).error.is_some() {
            link.lost();
        }
        return;
    }
}

impl Drop for SharedClient {
    fn drop(&mut self) {
        self.close();
    }
}

/// The `status` in a reply, as [`Client::status`] reads it.
pub(crate) fn status_of(reply: &Reply) -> Result<ServiceStatus, Error> {
    if reply.status != Status::Ok {
        return Err(match reply.error.first() {
            Some(i) => Error::new(&i.code, i.message.clone()),
            None => Error::new(code::HANDLER_FAILED, "the status request failed"),
        });
    }
    ServiceStatus::parse(reply.content_raw().map(|r| r.get()))
        .map_err(|e| Error::new(code::INVALID_STATUS, e))
}

impl Inner {
    /// Queue a request with the id given. On failure (the connection has
    /// ended), the error, and `f` back unless the end already called it.
    #[allow(clippy::type_complexity)]
    fn request_with_id(
        &self,
        id: &str,
        topic: &str,
        ignore: &[&str],
        content: Option<&RawValue>,
        f: OnReply,
    ) -> Result<(), (Error, Option<OnReply>)> {
        {
            let mut st = lock(&self.state);
            if let Some(e) = &st.error {
                return Err((e.clone(), Some(f)));
            }
            // Before sending, so the reply finds it.
            st.pending.insert(id.to_string(), f);
        }
        let req = Outgoing {
            topic,
            id: Some(id),
            ignore,
            content,
        };
        if !self.queue_request(&req) {
            // Closing or ended meanwhile. If the end hasn't taken `f` (to
            // call it with the error), the caller gets it back.
            let back = lock(&self.state).pending.remove(id);
            return Err((self.ended(), back));
        }
        Ok(())
    }

    fn cancel(&self, id: &str) -> bool {
        let mut st = lock(&self.state);
        if st.pending.remove(id).is_some() {
            st.abandoned.insert(id.to_string());
            true
        } else {
            false
        }
    }

    fn ended(&self) -> Error {
        lock(&self.state).error.clone().unwrap_or_else(closed_by_us)
    }

    fn wake(&self) {
        // Fails only if the I/O thread's poll is gone: it has finished.
        let _ = self.waker.wake();
    }

    /// Frame a message and queue it for the I/O thread. `false` if the
    /// client is closing or the connection has ended (nothing is queued
    /// then).
    fn queue(&self, opcode: u8, encode: impl FnOnce(&mut Vec<u8>)) -> bool {
        let mut ob = lock(&self.outbox);
        if ob.writing != Writing::Open {
            return false;
        }
        let mut m = std::mem::take(&mut ob.msg);
        m.clear();
        encode(&mut m);
        let mask = ob.mask();
        // The I/O thread takes everything queued each time it wakes, so
        // only the first message since then needs to wake it.
        let was_empty = ob.frames.is_empty();
        ws::encode(&mut ob.frames, opcode, &m, Some(mask));
        ob.msg = m;
        drop(ob);
        if was_empty {
            self.wake();
        }
        true
    }

    fn queue_request(&self, req: &Outgoing<'_>) -> bool {
        self.queue(op::TEXT, |m| {
            msg::write_request(
                m,
                req.topic,
                req.id,
                req.ignore,
                req.content.map(|c| c.get().as_bytes()),
            )
        })
    }

    /// Tell the I/O thread the connection is over: it drops what is
    /// queued, unless the client is closing (then it is still sent).
    fn stop_writing(&self) {
        let mut ob = lock(&self.outbox);
        if ob.writing == Writing::Open {
            ob.writing = Writing::Stop;
            ob.frames.clear();
            drop(ob);
            self.wake();
        }
    }

    /// Have the I/O thread close the socket and finish now.
    fn stop(&self) {
        let mut ob = lock(&self.outbox);
        if !ob.done {
            ob.writing = Writing::Stop;
            ob.frames.clear();
            drop(ob);
            self.wake();
        }
    }

    /// Wait up to `limit` for the I/O thread to finish.
    fn wait_done(&self, limit: Duration) {
        let deadline = Instant::now() + limit;
        let mut ob = lock(&self.outbox);
        while !ob.done {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            ob = self
                .finished
                .wait_timeout(ob, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// The connection is over: record why (the first reason wins), stop
    /// writing, and fail every waiting request with it.
    fn end(&self, e: Error) {
        let (pending, err, tell) = {
            let mut st = lock(&self.state);
            if st.error.is_none() {
                st.error = Some(e);
            }
            let err = st.error.clone().expect("set");
            st.abandoned.clear();
            // Told once, then let go (it may hold what holds this client).
            let tell = st.unclaimed.take();
            (std::mem::take(&mut st.pending), err, tell)
        };
        // After the error is recorded, so a request that finds the queue
        // shut also finds the error.
        self.stop_writing();
        self.arrived.notify_all();
        for (_, f) in pending {
            f(Err(err.clone()));
        }
        if let Some(u) = tell {
            u(Err(err));
        }
    }

    /// Hand a reply to the request waiting for it, or to `recv`.
    fn deliver(&self, r: Reply) {
        let mut st = lock(&self.state);
        if let Some(id) = r.id.as_deref() {
            if let Some(f) = st.pending.remove(id) {
                drop(st);
                f(Ok(r));
                return;
            }
            if st.abandoned.remove(id) {
                return;
            }
        }
        match st.unclaimed.clone() {
            Some(u) => {
                drop(st);
                u(Ok(r));
            }
            None => {
                st.queue.push_back(r);
                drop(st);
                self.arrived.notify_all();
            }
        }
    }

    /// Handle one frame from the server.
    fn frame(&self, opcode: u8, payload: &[u8]) -> Result<(), Error> {
        match opcode {
            op::PING => {
                self.queue(op::PONG, |m| m.extend_from_slice(payload));
                Ok(())
            }
            op::PONG => Ok(()),
            op::CLOSE => {
                let code = ws::close_code(payload).unwrap_or(close::NORMAL);
                let reason = String::from_utf8_lossy(payload.get(2..).unwrap_or(&[])).to_string();
                Err(Error::new(
                    CLOSED,
                    format!("the server closed the connection ({code}) {reason}").trim(),
                ))
            }
            op::TEXT => match client::parse_message(payload)? {
                Some(Incoming::Reply(r)) => {
                    self.deliver(r);
                    Ok(())
                }
                Some(Incoming::Challenge(nonce)) => {
                    self.challenged.store(true, Ordering::SeqCst);
                    match &self.secret {
                        // Asked for a secret we don't have: the server will abort.
                        None => Ok(()),
                        Some(s) => {
                            let proof = auth::proof(s, &nonce);
                            self.queue(op::TEXT, |m| msg::write_response(m, &proof));
                            Ok(())
                        }
                    }
                }
                None => Ok(()),
            },
            _ => Err(Error::new(
                code::INVALID_MESSAGE,
                "the server sent a binary frame",
            )),
        }
    }
}

/// The I/O thread's own: the non-blocking socket, its poll, and the TLS
/// state. Only this thread encrypts, decrypts, reads, and writes, so the
/// TLS state needs no lock.
struct Io {
    inner: Arc<Inner>,
    poll: Poll,
    sock: TcpStream,
    tls: Option<rustls::ClientConnection>,
    /// The TLS close_notify is queued.
    notified: bool,
    /// Input not yet handled (plaintext).
    inbuf: Vec<u8>,
    chunk: Vec<u8>,
    /// Frames to write (plaintext), from `out_pos` on.
    out: Vec<u8>,
    out_pos: usize,
    /// Since when the socket has taken nothing while there is output.
    stalled: Option<Instant>,
    /// Closing: everything is written and the write side is shut.
    shut: bool,
    tuning: Tuning,
}

/// What one read brought.
#[derive(PartialEq, Eq)]
enum Got {
    Data,
    /// The data, then the end of the stream.
    End,
}

impl Io {
    fn run(mut self) {
        if let Some(e) = self.serve() {
            self.inner.end(e);
        }
        let _ = self.sock.shutdown(Shutdown::Both);
        let _ = self.poll.registry().deregister(&mut self.sock);
        let inner = self.inner.clone();
        // Closes the socket before `close` hears the thread is done.
        drop(self);
        {
            let mut ob = lock(&inner.outbox);
            ob.done = true;
            ob.writing = Writing::Stop;
            ob.frames = Vec::new();
        }
        inner.finished.notify_all();
    }

    /// Run the connection until it ends: `Some` with the error that ended
    /// it, `None` when closing has finished (or the client stopped it).
    fn serve(&mut self) -> Option<Error> {
        let mut events = Events::with_capacity(8);
        // Input that came with the upgrade (and plaintext the TLS state
        // already holds) comes first.
        if let Err(e) = self.start() {
            return Some(e);
        }
        let mut readable = true;
        loop {
            let open = lock(&self.inner.outbox).writing == Writing::Open;
            let mut more = false;
            if readable {
                match self.read(!open) {
                    Ok(m) => more = m,
                    // Closing, the end of the stream is what it waits for.
                    Err(e) => return if open { Some(e) } else { None },
                }
            }
            // What callers queued, and pongs and challenge answers.
            let closing = match self.take() {
                Writing::Stop => return None,
                Writing::Flush(deadline) => Some(deadline),
                Writing::Open => None,
            };
            let mut done = match self.flush() {
                Ok(d) => d,
                Err(e) => return Some(e),
            };
            if closing.is_some() && done && !self.shut {
                if let Some(t) = &mut self.tls
                    && !self.notified
                {
                    t.send_close_notify();
                    self.notified = true;
                    done = match self.flush() {
                        Ok(d) => d,
                        Err(e) => return Some(e),
                    };
                }
                if done {
                    // Everything, the close frame last, is out: the server
                    // answers and closes its side, which the reads wait for.
                    if self.sock.shutdown(Shutdown::Write).is_err() {
                        return None;
                    }
                    self.shut = true;
                }
            }
            let now = Instant::now();
            let stall_limit = self.stalled.and_then(|s| {
                s.checked_add(self.inner.request_timeout.max(Duration::from_millis(1)))
            });
            if let Some(t) = stall_limit
                && now >= t
            {
                let tls = self.tls.is_some();
                return Some(client::io_error(
                    io::ErrorKind::TimedOut.into(),
                    "sending",
                    tls,
                ));
            }
            if let Some(t) = closing
                && now >= t
            {
                return None;
            }
            let wake_at = match (stall_limit, closing) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            let timeout = if more {
                Some(Duration::ZERO)
            } else {
                wake_at.map(|t| t.saturating_duration_since(now))
            };
            if let Err(e) = self.poll.poll(&mut events, timeout)
                && e.kind() != io::ErrorKind::Interrupted
            {
                return Some(Error::new(
                    code::CONNECT_FAILED,
                    format!("waiting for the connection: {e}"),
                ));
            }
            // Writes are tried every time round while there is output, so
            // only reads need an event (or the last read's leftovers).
            readable = more
                || events.iter().any(|e| {
                    e.token() == SOCK && (e.is_readable() || e.is_read_closed() || e.is_error())
                });
        }
    }

    fn tls_io(&self, e: io::Error, during: &str) -> Error {
        client::io_error(e, during, self.tls.is_some())
    }

    /// Handle what came before the thread started.
    fn start(&mut self) -> Result<(), Error> {
        if let Some(t) = &mut self.tls {
            let during = "waiting for a reply";
            let ended = t
                .process_new_packets()
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
                .and_then(|_| drain(t, &mut self.inbuf, &mut self.chunk));
            match ended {
                Ok(false) => {}
                Ok(true) => {
                    self.process()?;
                    return Err(eof());
                }
                Err(e) => return Err(self.tls_io(e, during)),
            }
        }
        self.process()
    }

    /// Move what callers queued to the end of `out`; returns what the
    /// client is to do.
    fn take(&mut self) -> Writing {
        let mut ob = lock(&self.inner.outbox);
        if !ob.frames.is_empty() {
            if self.out_pos == self.out.len() {
                self.out.clear();
                self.out_pos = 0;
                std::mem::swap(&mut self.out, &mut ob.frames);
            } else {
                if self.out_pos > self.out.len() / 2 {
                    self.out.drain(..self.out_pos);
                    self.out_pos = 0;
                }
                self.out.extend_from_slice(&ob.frames);
                ob.frames.clear();
            }
        }
        ob.writing
    }

    /// Read what the server sent, a chunk at a time, handling each
    /// complete frame (or, with `discard`, dropping it). `Ok(true)` when it
    /// stopped with more perhaps waiting; the end of the stream is an
    /// error (`closed`), after the frames before it.
    fn read(&mut self, discard: bool) -> Result<bool, Error> {
        let during = "waiting for a reply";
        for _ in 0..READ_BURST {
            let got = match &mut self.tls {
                None => match self.sock.read(&mut self.chunk) {
                    Ok(0) => Got::End,
                    Ok(n) => {
                        self.inbuf.extend_from_slice(&self.chunk[..n]);
                        Got::Data
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(false),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(self.tls_io(e, during)),
                },
                Some(t) => match t.read_tls(&mut self.sock) {
                    Ok(0) => Got::End,
                    Ok(_) => {
                        if let Err(e) = t.process_new_packets() {
                            // Let rustls send its alert, then give up.
                            let _ = t.write_tls(&mut NoSigpipe(&mut self.sock));
                            let e = io::Error::new(io::ErrorKind::InvalidData, e);
                            return Err(self.tls_io(e, during));
                        }
                        // Take the plaintext out as it comes: rustls holds
                        // only so much. A close_notify ends the stream.
                        match drain(t, &mut self.inbuf, &mut self.chunk) {
                            Ok(false) => Got::Data,
                            Ok(true) => Got::End,
                            Err(e) => return Err(self.tls_io(e, during)),
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(false),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(self.tls_io(e, during)),
                },
            };
            if self.tuning.quickack {
                self.tuning.after_read(socket2::SockRef::from(&self.sock));
            }
            if discard {
                self.inbuf.clear();
            } else {
                self.process()?;
            }
            if got == Got::End {
                return Err(eof());
            }
        }
        Ok(true)
    }

    /// Handle every complete frame in `inbuf`.
    fn process(&mut self) -> Result<(), Error> {
        let mut pos = 0;
        let r = loop {
            match ws::decode(&mut self.inbuf[pos..], false, self.inner.max_message) {
                Err(ws::FrameError::Protocol(why)) => {
                    break Err(Error::new(code::INVALID_MESSAGE, why));
                }
                Err(ws::FrameError::TooBig(n)) => {
                    break Err(Error::new(
                        code::TOO_LARGE,
                        format!("a reply of {n} bytes exceeds the limit"),
                    ));
                }
                Ok(None) => break Ok(()),
                Ok(Some(f)) => {
                    let payload = &self.inbuf[pos + f.payload.start..pos + f.payload.end];
                    pos += f.len;
                    if let Err(e) = self.inner.frame(f.op, payload) {
                        break Err(e);
                    }
                }
            }
        };
        self.inbuf.drain(..pos);
        r
    }

    /// Write what's queued, as far as the socket takes it. `Ok(true)` once
    /// everything is out.
    fn flush(&mut self) -> Result<bool, Error> {
        let mut progress = false;
        let r: io::Result<bool> = match &mut self.tls {
            None => loop {
                if self.out_pos == self.out.len() {
                    break Ok(true);
                }
                match self.sock.write(&self.out[self.out_pos..]) {
                    Ok(0) => break Err(io::ErrorKind::WriteZero.into()),
                    Ok(n) => {
                        self.out_pos += n;
                        progress = true;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break Ok(false),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => break Err(e),
                }
            },
            Some(t) => 'out: loop {
                while t.wants_write() {
                    match t.write_tls(&mut NoSigpipe(&mut self.sock)) {
                        Ok(0) => break 'out Err(io::ErrorKind::WriteZero.into()),
                        Ok(_) => progress = true,
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => break 'out Ok(false),
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        Err(e) => break 'out Err(e),
                    }
                }
                if self.out_pos == self.out.len() {
                    break Ok(true);
                }
                // rustls takes plaintext only as far as its records are
                // written out (64 KiB), so memory stays bounded.
                match t.writer().write(&self.out[self.out_pos..]) {
                    Ok(0) if !t.wants_write() => {
                        break Err(io::Error::other("TLS took no data"));
                    }
                    Ok(n) => self.out_pos += n,
                    Err(e) => break Err(e),
                }
            },
        };
        match r {
            Ok(true) => {
                self.stalled = None;
                self.out.clear();
                self.out_pos = 0;
                // Don't keep a large burst's memory.
                self.out.shrink_to(1 << 20);
                Ok(true)
            }
            Ok(false) => {
                if progress || self.stalled.is_none() {
                    self.stalled = Some(Instant::now());
                }
                Ok(false)
            }
            Err(e) => Err(self.tls_io(e, "sending")),
        }
    }
}

fn eof() -> Error {
    Error::new(CLOSED, "the server closed the connection")
}

/// Move the plaintext `c` holds into `inbuf`. Returns whether the server
/// closed the TLS session (a close_notify, after the data before it).
fn drain(
    c: &mut rustls::ClientConnection,
    inbuf: &mut Vec<u8>,
    plain: &mut [u8],
) -> io::Result<bool> {
    loop {
        match c.reader().read(plain) {
            Ok(0) => return Ok(true),
            Ok(n) => inbuf.extend_from_slice(&plain[..n]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(false),
            Err(e) => return Err(e),
        }
    }
}
