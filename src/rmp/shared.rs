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
//! When the connection ends, every waiting request fails with the same
//! error, and so does every later call.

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
use std::sync::{Arc, Condvar, Mutex, MutexGuard, mpsc};
use std::thread::JoinHandle;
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

struct Writer {
    sock: TcpStream,
    rng: u64,
    msg: Vec<u8>,
    frame: Vec<u8>,
    tls_out: Vec<u8>,
}

struct Inner {
    state: Mutex<State>,
    arrived: Condvar,
    /// Taken for every write, before `tls` when both are needed.
    writer: Mutex<Writer>,
    /// The TLS state, shared by the reader (to decrypt) and writers (to
    /// encrypt); never held during socket I/O.
    tls: Option<Mutex<rustls::ClientConnection>>,
    ids: IdGen,
    secret: Option<String>,
    request_timeout: Duration,
    max_message: usize,
    challenged: AtomicBool,
    reader: Mutex<Option<JoinHandle<()>>>,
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
        // The reader blocks until a reply comes; a write may take up to the
        // request timeout. (Both clones share one socket's settings.)
        p.sock.set_read_timeout(None).map_err(fail)?;
        p.sock
            .set_write_timeout(Some(p.opts.request_timeout.max(Duration::from_millis(1))))
            .map_err(fail)?;
        let rsock = p.sock.try_clone().map_err(fail)?;
        let inner = Arc::new(Inner {
            state: Mutex::new(State {
                pending: HashMap::new(),
                abandoned: HashSet::new(),
                queue: p.waiting,
                unclaimed: None,
                error: None,
            }),
            arrived: Condvar::new(),
            writer: Mutex::new(Writer {
                sock: p.sock,
                rng: p.rng,
                msg: Vec::new(),
                frame: Vec::new(),
                tls_out: Vec::new(),
            }),
            tls: p.tls.map(Mutex::new),
            ids: p.ids,
            secret: p.opts.secret.clone(),
            request_timeout: p.opts.request_timeout,
            max_message: p.opts.max_message,
            challenged: AtomicBool::new(p.challenged),
            reader: Mutex::new(None),
        });
        let r = inner.clone();
        let inbuf = p.inbuf;
        let handle = std::thread::Builder::new()
            .name("rmp-client-reader".into())
            .spawn(move || r.read_loop(rsock, inbuf))
            .map_err(fail)?;
        *lock(&inner.reader) = Some(handle);
        Ok(SharedClient { inner })
    }

    /// Send a request with a generated id and wait for its reply, up to
    /// the options' `request_timeout` (then `timeout`; the connection stays
    /// open, and a reply that comes later is dropped). Any number of
    /// threads may wait at once.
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

    /// Send a request with a generated id and return its id at once; `f`
    /// is called with the reply when it comes, or with the error that ends
    /// the connection first. `f` runs on the client's reading thread: it
    /// must be quick, and must not wait for a reply on this client. There
    /// is no time limit: [`SharedClient::cancel`] stops waiting.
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
        if let Err(e) = self.inner.write_request(&req) {
            lock(&self.inner.state).pending.remove(&id);
            self.inner.end(e.clone());
            return Err(e);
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

    /// Send a request without waiting for its reply, which goes to
    /// [`SharedClient::recv`] (or [`SharedClient::on_unclaimed`]).
    pub fn send(&self, req: &Outgoing<'_>) -> Result<(), Error> {
        if let Some(e) = &lock(&self.inner.state).error {
            return Err(e.clone());
        }
        self.inner.write_request(req).inspect_err(|e| {
            self.inner.end(e.clone());
        })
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
    /// and so does every later call. Waits for the reading thread, unless
    /// called from it (from a reply's function).
    pub fn close(&self) {
        let first = lock(&self.inner.state).error.is_none();
        if first {
            self.inner.end(closed_by_us());
            let mut w = lock(&self.inner.writer);
            let payload = ws::close_payload(close::NORMAL, "");
            let _ = self.inner.write_frame(&mut w, op::CLOSE, &payload);
            let _ = w.sock.shutdown(Shutdown::Both);
        }
        let handle = lock(&self.inner.reader).take();
        if let Some(h) = handle {
            if h.thread().id() == std::thread::current().id() {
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

    /// Frame and send one message or control frame.
    fn write_frame(&self, w: &mut Writer, opcode: u8, payload: &[u8]) -> Result<(), Error> {
        let mut x = w.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        w.rng = x;
        let mask = (x as u32).to_ne_bytes();
        w.frame.clear();
        ws::encode(&mut w.frame, opcode, payload, Some(mask));
        let Writer {
            sock,
            frame,
            tls_out,
            ..
        } = w;
        let r = match &self.tls {
            None => sock.write_all(frame),
            Some(tls) => {
                tls_out.clear();
                {
                    // Encrypt it all into `tls_out`: rustls takes plaintext only
                    // as fast as its records are taken out.
                    let mut c = lock(tls);
                    let mut rest: &[u8] = frame;
                    while !rest.is_empty() {
                        let n = c.writer().write(rest).map_err(|e| self.io(e, "sending"))?;
                        rest = &rest[n..];
                        while c.wants_write() {
                            c.write_tls(tls_out).map_err(|e| self.io(e, "sending"))?;
                        }
                    }
                }
                sock.write_all(tls_out)
            }
        };
        r.and_then(|_| sock.flush())
            .map_err(|e| self.io(e, "sending"))
    }

    fn write_request(&self, req: &Outgoing<'_>) -> Result<(), Error> {
        let mut w = lock(&self.writer);
        let mut m = std::mem::take(&mut w.msg);
        m.clear();
        msg::write_request(
            &mut m,
            req.topic,
            req.id,
            req.ignore,
            req.content.map(|c| c.get().as_bytes()),
        );
        let r = self.write_frame(&mut w, op::TEXT, &m);
        w.msg = m;
        r
    }

    /// Send what the TLS state has to send (an alert, a key update).
    fn flush_tls(&self) -> Result<(), Error> {
        let Some(tls) = &self.tls else {
            return Ok(());
        };
        let mut w = lock(&self.writer);
        w.tls_out.clear();
        {
            let mut c = lock(tls);
            while c.wants_write() {
                c.write_tls(&mut w.tls_out)
                    .map_err(|e| self.io(e, "sending"))?;
            }
        }
        let Writer { sock, tls_out, .. } = &mut *w;
        if tls_out.is_empty() {
            return Ok(());
        }
        sock.write_all(tls_out).map_err(|e| self.io(e, "sending"))
    }

    fn io(&self, e: io::Error, during: &str) -> Error {
        client::io_error(e, during, self.tls_on())
    }

    /// The connection is over: record why (the first reason wins), and
    /// fail every waiting request with it.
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
                let mut w = lock(&self.writer);
                self.write_frame(&mut w, op::PONG, payload)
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
                            let mut w = lock(&self.writer);
                            let mut m = Vec::new();
                            msg::write_response(&mut m, &auth::proof(s, &nonce));
                            self.write_frame(&mut w, op::TEXT, &m)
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
            self.flush_tls()?;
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
