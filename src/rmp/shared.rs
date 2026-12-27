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
//! A [`SharedClient`] reads its connection on a thread of its own, which
//! hands each reply to the request waiting for its id: any number of
//! requests may wait at once, from any threads, and a slow reply holds up
//! no other. [`SharedClient::request`] waits for the reply;
//! [`SharedClient::request_then`] returns at once and calls a function
//! with the reply when it comes, which is how an event loop (such as
//! Python's asyncio) waits without a thread per request. Replies no request
//! waits for (the replies to [`SharedClient::send`]) go to
//! [`SharedClient::recv`], or to [`SharedClient::on_unclaimed`]'s function.
//!
//! Requests never wait for the network: [`SharedClient::request_then`]
//! and [`SharedClient::send`] queue the message, and a writing thread of
//! the client's sends the queue, in order, so a full send buffer (a server
//! that has stopped reading) never blocks the caller, such as an event
//! loop's thread. The queue has no limit of its own: it holds what the
//! caller sent and the network hasn't taken yet, as Node's and asyncio's
//! sockets do; a server takes it as fast as it reads, and one that takes
//! nothing for the options' `request_timeout` ends the connection.
//!
//! When the connection ends, every waiting request fails with the same
//! error (whether reading or writing failed), and so does every later call.

use super::auth;
use super::client::{self, CLOSED, Client, ClientOptions, Error, Incoming, Outgoing, Reply};
use super::id::IdGen;
use super::msg::{self, Status, code};
use super::status::ServiceStatus;
use super::ws::{self, close, op};
use serde_json::value::RawValue;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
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
    inner: Arc<Inner>,
}

/// How long [`SharedClient::close`] waits for queued messages to go out
/// before it closes the socket anyway.
const CLOSE_FLUSH: Duration = Duration::from_secs(2);

/// Write the TLS records of this much plaintext at a time, so the reading
/// thread can decrypt in between.
const TLS_CHUNK: usize = 64 << 10;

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

/// What the writing thread does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Writing {
    /// Sends what is queued, and waits for more.
    Open,
    /// [`SharedClient::close`]: sends what is queued (the close frame
    /// last), then closes the socket.
    Flush,
    /// The connection ended: drops what is queued, and closes the socket.
    Stop,
}

/// The messages waiting for the writing thread.
struct Outbox {
    /// Masked WebSocket frames, in the order they are to be sent.
    frames: Vec<u8>,
    /// For encoding a message before framing it.
    msg: Vec<u8>,
    rng: u64,
    /// The TLS state has records of its own to send (an alert, a key
    /// update).
    tls: bool,
    writing: Writing,
    /// The writing thread has finished: everything it will write is out.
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
    /// Wakes the writing thread.
    work: Condvar,
    /// Tells `close` the writing thread has finished.
    finished: Condvar,
    /// For closing the socket from any thread (the reading and writing
    /// threads have clones of their own).
    sock: TcpStream,
    /// The TLS state, shared by the reading thread (to decrypt) and the
    /// writing thread (to encrypt); never held during socket I/O.
    tls: Option<Mutex<rustls::ClientConnection>>,
    ids: IdGen,
    secret: Option<String>,
    request_timeout: Duration,
    max_message: usize,
    challenged: AtomicBool,
    reader: Mutex<Option<JoinHandle<()>>>,
    writer: Mutex<Option<JoinHandle<()>>>,
    writer_id: OnceLock<ThreadId>,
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
        let fail = |e: io::Error| Error::new(code::CONNECT_FAILED, e.to_string());
        // The reader blocks until a reply comes; a write that makes no
        // progress for the request timeout ends the connection. (The clones
        // share one socket's settings.)
        p.sock.set_read_timeout(None).map_err(fail)?;
        p.sock
            .set_write_timeout(Some(p.opts.request_timeout.max(Duration::from_millis(1))))
            .map_err(fail)?;
        let rsock = p.sock.try_clone().map_err(fail)?;
        let wsock = p.sock.try_clone().map_err(fail)?;
        let inner = Arc::new(Inner {
            state: Mutex::new(State {
                pending: HashMap::new(),
                abandoned: HashSet::new(),
                queue: p.waiting,
                unclaimed: None,
                error: None,
            }),
            arrived: Condvar::new(),
            outbox: Mutex::new(Outbox {
                frames: Vec::new(),
                msg: Vec::new(),
                rng: p.rng,
                tls: false,
                writing: Writing::Open,
                done: false,
            }),
            work: Condvar::new(),
            finished: Condvar::new(),
            sock: p.sock,
            tls: p.tls.map(Mutex::new),
            ids: p.ids,
            secret: p.opts.secret.clone(),
            request_timeout: p.opts.request_timeout,
            max_message: p.opts.max_message,
            challenged: AtomicBool::new(p.challenged),
            reader: Mutex::new(None),
            writer: Mutex::new(None),
            writer_id: OnceLock::new(),
        });
        let w = inner.clone();
        let handle = std::thread::Builder::new()
            .name("rmp-client-writer".into())
            .spawn(move || w.write_loop(wsock))
            .map_err(fail)?;
        let _ = inner.writer_id.set(handle.thread().id());
        *lock(&inner.writer) = Some(handle);
        // From here on, dropping the client stops the threads.
        let client = SharedClient { inner };
        let r = client.inner.clone();
        let inbuf = p.inbuf;
        let handle = std::thread::Builder::new()
            .name("rmp-client-reader".into())
            .spawn(move || r.read_loop(rsock, inbuf))
            .map_err(fail)?;
        *lock(&client.inner.reader) = Some(handle);
        Ok(client)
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
        self.request_timeout(topic, ignore, content, self.inner.request_timeout)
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
    /// runs on one of the client's threads (the reading thread for a
    /// reply), or on the thread that calls [`SharedClient::close`]: it must
    /// be quick, and must not wait for a reply on this client. There is no
    /// time limit: [`SharedClient::cancel`] stops waiting. Fails only if
    /// the connection has already ended.
    pub fn request_then(
        &self,
        topic: &str,
        ignore: &[&str],
        content: Option<&RawValue>,
        f: impl FnOnce(Result<Reply, Error>) + Send + 'static,
    ) -> Result<String, Error> {
        let id = self.inner.ids.next(topic);
        {
            let mut st = lock(&self.inner.state);
            if let Some(e) = &st.error {
                return Err(e.clone());
            }
            // Before sending, so the reply finds it.
            st.pending.insert(id.clone(), Box::new(f));
        }
        let req = Outgoing {
            topic,
            id: Some(&id),
            ignore,
            content,
        };
        if !self.inner.queue_request(&req) {
            // Closing or ended meanwhile. If the end hasn't taken `f` (to
            // call it with the error), the caller hears it here instead.
            if lock(&self.inner.state).pending.remove(&id).is_some() {
                return Err(self.ended());
            }
        }
        Ok(id)
    }

    /// Stop waiting for the reply to the request with `id`: its function
    /// isn't called, and its reply is dropped when it comes. Returns
    /// whether the request was waiting.
    pub fn cancel(&self, id: &str) -> bool {
        let mut st = lock(&self.inner.state);
        if st.pending.remove(id).is_some() {
            st.abandoned.insert(id.to_string());
            true
        } else {
            false
        }
    }

    /// Queue a request without waiting for its reply, which goes to
    /// [`SharedClient::recv`] (or [`SharedClient::on_unclaimed`]). Fails
    /// only if the connection has already ended; an error writing it ends
    /// the connection, which `recv` and every later call report.
    pub fn send(&self, req: &Outgoing<'_>) -> Result<(), Error> {
        if let Some(e) = &lock(&self.inner.state).error {
            return Err(e.clone());
        }
        if self.inner.queue_request(req) {
            Ok(())
        } else {
            Err(self.ended())
        }
    }

    /// The next reply no request waits for, in the order they arrive,
    /// waiting up to the options' `request_timeout`.
    pub fn recv(&self) -> Result<Reply, Error> {
        self.recv_timeout(self.inner.request_timeout)
    }

    /// [`SharedClient::recv`] with its own time limit.
    pub fn recv_timeout(&self, timeout: Duration) -> Result<Reply, Error> {
        let deadline = Instant::now() + timeout;
        let mut st = lock(&self.inner.state);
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
            st = self
                .inner
                .arrived
                .wait_timeout(st, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// Hand every reply no request waits for to `f` instead of keeping it
    /// for [`SharedClient::recv`] (replies kept so far go to `f` now),
    /// then the error that ends the connection. `f` runs on the reading
    /// thread, as [`SharedClient::request_then`]'s does.
    pub fn on_unclaimed(&self, f: impl Fn(Result<Reply, Error>) + Send + Sync + 'static) {
        let f: OnUnclaimed = Arc::new(f);
        let (queued, ended) = {
            let mut st = lock(&self.inner.state);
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
    }

    /// Ask for the service's `status`, as [`Client::status`] does.
    pub fn status(&self) -> Result<ServiceStatus, Error> {
        let reply = self.request(super::status::TOPIC, &[], None)?;
        status_of(&reply)
    }

    /// Whether the service asked for a secret.
    pub fn challenged(&self) -> bool {
        self.inner.challenged.load(Ordering::SeqCst)
    }

    /// Whether the connection has ended (closed, or failed).
    pub fn is_closed(&self) -> bool {
        lock(&self.inner.state).error.is_some()
    }

    /// Close the connection: every waiting request fails with `closed`,
    /// and so does every later call. What was queued (such as requests
    /// from [`SharedClient::send`]) still goes out, then a WebSocket close,
    /// waiting at most 2 seconds for the server to take it; then the
    /// socket closes. Waits for the client's threads, except the one it is
    /// called from (from a reply's function).
    pub fn close(&self) {
        let flushing = {
            let mut ob = lock(&self.inner.outbox);
            if ob.writing == Writing::Open {
                let mask = ob.mask();
                let payload = ws::close_payload(close::NORMAL, "");
                let was_empty = ob.frames.is_empty();
                ws::encode(&mut ob.frames, op::CLOSE, &payload, Some(mask));
                ob.writing = Writing::Flush;
                if was_empty {
                    self.inner.work.notify_one();
                }
                true
            } else {
                false
            }
        };
        if flushing {
            self.inner.end(closed_by_us());
        }
        let me = std::thread::current().id();
        // On the writing thread itself (from a function called with its
        // error), there's nothing left to write.
        if self.inner.writer_id.get() != Some(&me) {
            self.inner.wait_written(CLOSE_FLUSH);
        }
        // Unblocks a write the server isn't taking, and the reading thread.
        let _ = self.inner.sock.shutdown(Shutdown::Both);
        let writer = lock(&self.inner.writer).take();
        if let Some(h) = writer {
            if h.thread().id() == me {
                *lock(&self.inner.writer) = Some(h);
            } else {
                let _ = h.join();
            }
        }
        let reader = lock(&self.inner.reader).take();
        if let Some(h) = reader {
            if h.thread().id() == me {
                *lock(&self.inner.reader) = Some(h);
            } else {
                let _ = h.join();
            }
        }
    }

    fn ended(&self) -> Error {
        lock(&self.inner.state)
            .error
            .clone()
            .unwrap_or_else(closed_by_us)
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
    fn tls_on(&self) -> bool {
        self.tls.is_some()
    }

    /// Frame a message and queue it for the writing thread. `false` if
    /// the client is closing or the connection has ended (nothing is
    /// queued then).
    fn queue(&self, opcode: u8, encode: impl FnOnce(&mut Vec<u8>)) -> bool {
        let mut ob = lock(&self.outbox);
        if ob.writing != Writing::Open {
            return false;
        }
        let mut m = std::mem::take(&mut ob.msg);
        m.clear();
        encode(&mut m);
        let mask = ob.mask();
        // The writing thread waits only when nothing is queued.
        let was_empty = ob.frames.is_empty();
        ws::encode(&mut ob.frames, opcode, &m, Some(mask));
        ob.msg = m;
        drop(ob);
        if was_empty {
            self.work.notify_one();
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

    /// Have the writing thread send what the TLS state has to send (an
    /// alert, a key update).
    fn queue_tls(&self) {
        let mut ob = lock(&self.outbox);
        if ob.writing == Writing::Stop || ob.tls {
            return;
        }
        let was_idle = ob.frames.is_empty();
        ob.tls = true;
        drop(ob);
        if was_idle {
            self.work.notify_one();
        }
    }

    /// Tell the writing thread the connection is over: it drops what is
    /// queued, unless the client is closing (then it is still sent).
    fn stop_writing(&self) {
        let mut ob = lock(&self.outbox);
        if ob.writing == Writing::Open {
            ob.writing = Writing::Stop;
            ob.frames.clear();
            drop(ob);
            self.work.notify_one();
        }
    }

    /// Wait up to `limit` for the writing thread to finish.
    fn wait_written(&self, limit: Duration) {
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

    /// Wait for frames to send (or TLS records), and swap them into `out`
    /// (empty). `false` when the thread is done.
    fn next_batch(&self, out: &mut Vec<u8>) -> bool {
        let mut ob = lock(&self.outbox);
        loop {
            match ob.writing {
                Writing::Stop => return false,
                _ if !ob.frames.is_empty() || ob.tls => break,
                Writing::Flush => return false,
                Writing::Open => {}
            }
            ob = self.work.wait(ob).unwrap_or_else(|e| e.into_inner());
        }
        std::mem::swap(out, &mut ob.frames);
        ob.tls = false;
        true
    }

    /// The writing thread: sends the queue, in order, until the client
    /// closes or the connection ends; then closes the socket, so the
    /// reading thread stops too.
    fn write_loop(self: Arc<Self>, mut sock: TcpStream) {
        let mut out = Vec::new();
        let mut tls_out = Vec::new();
        let mut failed = None;
        while self.next_batch(&mut out) {
            let r = match &self.tls {
                None => sock.write_all(&out).map_err(|e| self.io(e, "sending")),
                Some(tls) => self.write_tls(tls, &mut sock, &out, &mut tls_out),
            };
            out.clear();
            // Don't keep a large burst's memory.
            out.shrink_to(1 << 20);
            tls_out.shrink_to(1 << 20);
            if let Err(e) = r {
                failed = Some(e);
                break;
            }
        }
        // The write error, before the reading thread sees the socket close,
        // is what every waiting request hears.
        if let Some(e) = failed {
            self.end(e);
        }
        let _ = sock.shutdown(Shutdown::Both);
        {
            let mut ob = lock(&self.outbox);
            ob.done = true;
            ob.writing = Writing::Stop;
            ob.frames = Vec::new();
        }
        self.finished.notify_all();
    }

    /// Encrypt `plain` and send it, a part at a time, after any records
    /// of the TLS state's own (with no `plain`, just those).
    fn write_tls(
        &self,
        tls: &Mutex<rustls::ClientConnection>,
        sock: &mut TcpStream,
        plain: &[u8],
        tls_out: &mut Vec<u8>,
    ) -> Result<(), Error> {
        let mut parts = plain.chunks(TLS_CHUNK);
        let mut part = parts.next().unwrap_or(&[]);
        loop {
            tls_out.clear();
            {
                // Encrypt the part into `tls_out`: rustls takes plaintext
                // only as fast as its records are taken out.
                let mut c = lock(tls);
                let mut rest = part;
                loop {
                    while c.wants_write() {
                        c.write_tls(tls_out).map_err(|e| self.io(e, "sending"))?;
                    }
                    if rest.is_empty() {
                        break;
                    }
                    let n = c.writer().write(rest).map_err(|e| self.io(e, "sending"))?;
                    rest = &rest[n..];
                }
            }
            if !tls_out.is_empty() {
                sock.write_all(tls_out).map_err(|e| self.io(e, "sending"))?;
            }
            match parts.next() {
                Some(p) => part = p,
                None => return Ok(()),
            }
        }
    }

    fn io(&self, e: io::Error, during: &str) -> Error {
        client::io_error(e, during, self.tls_on())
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

    fn read_loop(self: Arc<Self>, mut sock: TcpStream, mut inbuf: Vec<u8>) {
        let mut chunk = vec![0u8; 64 << 10];
        let why = loop {
            match ws::decode(&mut inbuf, false, self.max_message) {
                Err(ws::FrameError::Protocol(why)) => {
                    break Error::new(code::INVALID_MESSAGE, why);
                }
                Err(ws::FrameError::TooBig(n)) => {
                    break Error::new(
                        code::TOO_LARGE,
                        format!("a reply of {n} bytes exceeds the limit"),
                    );
                }
                Ok(Some(f)) => {
                    let payload = inbuf[f.payload.clone()].to_vec();
                    inbuf.drain(..f.len);
                    match self.frame(f.op, &payload) {
                        Ok(()) => continue,
                        Err(e) => break e,
                    }
                }
                Ok(None) => {}
            }
            if let Err(e) = self.fill(&mut sock, &mut chunk, &mut inbuf) {
                break e;
            }
        };
        self.end(why);
    }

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

    /// Read more of the connection into `inbuf`.
    fn fill(
        &self,
        sock: &mut TcpStream,
        chunk: &mut [u8],
        inbuf: &mut Vec<u8>,
    ) -> Result<(), Error> {
        let during = "waiting for a reply";
        let eof = || Error::new(CLOSED, "the server closed the connection");
        let Some(tls) = &self.tls else {
            return match sock.read(chunk) {
                Ok(0) => Err(eof()),
                Ok(n) => {
                    inbuf.extend_from_slice(&chunk[..n]);
                    Ok(())
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(()),
                Err(e) => Err(self.io(e, during)),
            };
        };
        // Decrypted input the TLS state already holds comes first.
        let mut plain = [0u8; 16 << 10];
        let before = inbuf.len();
        let closed = drain(&mut lock(tls), inbuf, &mut plain).map_err(|e| self.io(e, during))?;
        if inbuf.len() > before {
            return Ok(());
        }
        if closed {
            return Err(eof());
        }
        let n = match sock.read(chunk) {
            Ok(0) => return Err(eof()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => return Ok(()),
            Err(e) => return Err(self.io(e, during)),
        };
        // Feed it in, taking the plaintext out as it comes: rustls holds
        // only so much.
        let wants_write = {
            let mut c = lock(tls);
            let mut rest = &chunk[..n];
            while !rest.is_empty() {
                c.read_tls(&mut rest).map_err(|e| self.io(e, during))?;
                c.process_new_packets()
                    .map_err(|e| self.io(io::Error::new(io::ErrorKind::InvalidData, e), during))?;
                // A close_notify: the next fill says so.
                drain(&mut c, inbuf, &mut plain).map_err(|e| self.io(e, during))?;
            }
            c.wants_write()
        };
        if wants_write {
            self.queue_tls();
        }
        Ok(())
    }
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
