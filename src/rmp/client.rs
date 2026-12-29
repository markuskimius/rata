//! A blocking RMP client.
//!
//! ```no_run
//! use rata::rmp::client::{Client, ClientOptions};
//! let mut c = Client::connect(ClientOptions::new("localhost", 7767)).unwrap();
//! let reply = c.request("info", None::<&()>).unwrap();
//! println!("{:?}", reply.content_raw());
//! ```
//!
//! [`Client::request`] sends one request and waits for its reply. To have
//! several requests waiting at once, use [`Client::send`] and
//! [`Client::recv`].

use super::auth;
use super::id::IdGen;
use super::msg::{self, AbortReason, Issue, Status, code, kind};
use super::sock::NoSigpipe;
use super::ws::{self, close, op};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::value::RawValue;
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A client library error: a code from `docs/reference/rmp-protocol.md` and a message. When
/// the server aborts, the code is the abort's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// The code, such as `connect_failed` or `auth_invalid`.
    pub code: String,
    /// A description for people.
    pub message: String,
}

impl Error {
    /// An error with `code` and `message`.
    pub fn new(code: &str, message: impl Into<String>) -> Error {
        Error {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for Error {}

/// The code for a connection the server closed without an `abort`.
pub const CLOSED: &str = "closed";

/// How to reach a service.
#[derive(Clone)]
pub struct ClientOptions {
    /// Host name or address.
    pub host: String,
    /// Port.
    pub port: u16,
    /// TLS; `None` connects without encryption.
    pub tls: Option<Arc<rustls::ClientConfig>>,
    /// The secret to prove, if the service asks for one.
    pub secret: Option<String>,
    /// Time allowed to connect, including TLS and the upgrade.
    pub connect_timeout: Duration,
    /// Default time to wait for a reply.
    pub request_timeout: Duration,
    /// The largest message accepted, in bytes.
    pub max_message: usize,
    /// TCP settings.
    pub tuning: super::sock::Tuning,
    /// The partition letter for generated ids (default: `RMP_PARTITION`,
    /// or `A`).
    pub partition: Option<char>,
    /// In a cluster: which node's copy of the service to connect to,
    /// sent as `Rmp-Node-Want` (`None` sends nothing). With `primary`, a
    /// server that says it isn't on the PRIMARY node is refused, and so
    /// is one with an epoch below `min_epoch`.
    pub want: Option<super::node::Want>,
    /// Other places the service may be (host and port), tried in order
    /// after `host` and `port` until one serves what `want` asks for. In
    /// a cluster, the service's other nodes.
    pub alternates: Vec<(String, u16)>,
    /// The lowest epoch a primary may have: a server that reports a
    /// lower one is a stale primary, and is refused.
    pub min_epoch: u64,
    /// Follow the primary: when the connection ends (or a request gets
    /// `not_primary`), a [`super::shared::SharedClient`] connects again
    /// to whichever place serves as the primary, and new requests wait up
    /// to this long meanwhile (then fail with `no_primary`). Requests in
    /// flight when it ended fail, and are never sent again. `None`: no
    /// reconnecting.
    pub reconnect_timeout: Option<Duration>,
}

impl std::fmt::Debug for ClientOptions {
    /// Every field but the secret's text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientOptions")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls", &self.tls.is_some())
            .field("secret", &self.secret.as_ref().map(|_| "…"))
            .field("connect_timeout", &self.connect_timeout)
            .field("request_timeout", &self.request_timeout)
            .field("max_message", &self.max_message)
            .field("tuning", &self.tuning)
            .field("partition", &self.partition)
            .field("want", &self.want)
            .field("alternates", &self.alternates)
            .field("min_epoch", &self.min_epoch)
            .field("reconnect_timeout", &self.reconnect_timeout)
            .finish()
    }
}

impl ClientOptions {
    /// Defaults: no TLS, no secret, 5 s to connect, 10 s per request.
    pub fn new(host: &str, port: u16) -> ClientOptions {
        ClientOptions {
            host: host.to_string(),
            port,
            tls: None,
            secret: None,
            connect_timeout: Duration::from_secs(5),
            request_timeout: Duration::from_secs(10),
            max_message: 1 << 20,
            tuning: super::sock::Tuning::default(),
            partition: None,
            want: None,
            alternates: Vec::new(),
            min_epoch: 0,
            reconnect_timeout: None,
        }
    }

    /// Only this place's copy of the service, whatever its node's state:
    /// `want = local`, no alternates, no reconnecting. For asking each
    /// node's own services, as the monitor does.
    pub fn local_only(mut self) -> ClientOptions {
        self.want = Some(super::node::Want::Local);
        self.alternates.clear();
        self.reconnect_timeout = None;
        self
    }

    /// Every place to try, in order: `host` and `port`, then
    /// `alternates`.
    pub fn places(&self) -> Vec<(String, u16)> {
        let mut v = vec![(self.host.clone(), self.port)];
        v.extend(self.alternates.iter().cloned());
        v
    }

    /// Options for connecting to the service `name` (matched as `rata`
    /// commands match names), with its settings from the rata install in
    /// `$RATA`: a remote service's host, or loopback for a local one; its
    /// port, TLS, the secret to prove, and timeouts.
    ///
    /// Fails with `invalid_argument` if `$RATA` isn't a rata install, or
    /// the service isn't configured or doesn't serve RMP.
    pub fn for_service(name: &str) -> Result<ClientOptions, Error> {
        super::setup::client_options_for(&super::setup::rata_from_env()?, name)
    }

    /// [`ClientOptions::for_service`] in the rata install `rata`.
    pub fn for_service_in(rata: &crate::env::Rata, name: &str) -> Result<ClientOptions, Error> {
        super::setup::client_options_for(rata, name)
    }
}

/// A reply from the server.
#[derive(Debug, Clone)]
pub struct Reply {
    /// The topic, copied from the request.
    pub topic: Option<String>,
    /// The id, copied from the request.
    pub id: Option<String>,
    /// `ok`, `warn`, or `error`.
    pub status: Status,
    /// The issues, when `status` isn't `ok`.
    pub error: Vec<Issue>,
    content: Option<Box<RawValue>>,
}

impl Reply {
    /// The content, unparsed.
    pub fn content_raw(&self) -> Option<&RawValue> {
        self.content.as_deref()
    }

    /// The content, parsed as `T` (a missing content parses as `null`).
    pub fn content<T: DeserializeOwned>(&self) -> Result<T, serde_json::Error> {
        serde_json::from_str(self.content.as_deref().map_or("null", |c| c.get()))
    }
}

/// A request to send with [`Client::send`].
pub struct Outgoing<'a> {
    /// The topic.
    pub topic: &'a str,
    /// The id; `None` sends none.
    pub id: Option<&'a str>,
    /// Warning codes to ignore.
    pub ignore: &'a [&'a str],
    /// The content, already JSON.
    pub content: Option<&'a RawValue>,
}

enum Stream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, NoSigpipe<TcpStream>>>),
}

impl Stream {
    fn tcp(&self) -> &TcpStream {
        match self {
            Stream::Plain(s) => s,
            Stream::Tls(s) => &s.sock.0,
        }
    }
}

impl Read for Stream {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        match self {
            Stream::Plain(s) => s.read(b),
            Stream::Tls(s) => s.read(b),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        match self {
            Stream::Plain(s) => s.write(b),
            Stream::Tls(s) => s.write(b),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Stream::Plain(s) => s.flush(),
            Stream::Tls(s) => s.flush(),
        }
    }
}

/// What a frame turned out to be.
pub(crate) enum Incoming {
    Reply(Reply),
    Challenge(String),
}

/// A connection to an RMP service.
pub struct Client {
    stream: Stream,
    inbuf: Vec<u8>,
    chunk: Vec<u8>,
    wbuf: Vec<u8>,
    msgbuf: Vec<u8>,
    waiting: VecDeque<Reply>,
    ids: IdGen,
    rng: u64,
    opts: ClientOptions,
    challenged: bool,
    /// The server's node, from its `Rmp-Node` header.
    node: Option<super::node::NodeInfo>,
    /// Where it connected (one of the options' places).
    place: (String, u16),
    /// Following the primary: the connection ended, or the server said
    /// it isn't the primary; the next request connects again.
    broken: bool,
}

/// Turn an I/O error into a library error, recognizing TLS failures.
pub(crate) fn io_error(e: io::Error, during: &str, tls: bool) -> Error {
    if let Some(t) = e.get_ref().and_then(|x| x.downcast_ref::<rustls::Error>()) {
        use rustls::CertificateError as C;
        return match t {
            rustls::Error::InvalidCertificate(
                C::NotValidForName | C::NotValidForNameContext { .. },
            ) => Error::new(
                code::CERT_NAME,
                format!("the server's certificate doesn't name this host: {t}"),
            ),
            rustls::Error::InvalidCertificate(_) => Error::new(
                code::UNTRUSTED_CERT,
                format!("the server's certificate isn't trusted: {t}"),
            ),
            rustls::Error::InvalidMessage(_) | rustls::Error::InappropriateMessage { .. } => {
                Error::new(
                    code::TLS_MISMATCH,
                    format!("the server didn't answer with TLS ({t}); it may not use TLS"),
                )
            }
            _ => Error::new(code::CONNECT_FAILED, format!("TLS failed {during}: {t}")),
        };
    }
    match e.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => {
            Error::new(code::TIMEOUT, format!("timed out {during}"))
        }
        io::ErrorKind::UnexpectedEof
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted
            if during == "connecting" =>
        {
            let hint = if tls {
                "it may not use TLS"
            } else {
                "it may require TLS"
            };
            Error::new(
                code::TLS_MISMATCH,
                format!("the server closed the connection while connecting; {hint}"),
            )
        }
        _ => Error::new(code::CONNECT_FAILED, format!("{e} {during}")),
    }
}

impl Client {
    /// Connect, upgrade to WebSocket, and answer the challenge if the
    /// service sends one. With `alternates`, tries each place in turn
    /// until one serves what `want` asks for; with `want = primary`, fails
    /// with `no_primary` if none does.
    pub fn connect(opts: ClientOptions) -> Result<Client, Error> {
        use super::node::Want;
        if opts.alternates.is_empty() {
            let place = (opts.host.clone(), opts.port);
            return Client::connect_to(opts.clone(), place, opts);
        }
        let mut why = Vec::new();
        let mut last = None;
        for place in opts.places() {
            match Client::connect_to(opts.clone(), place.clone(), opts.clone()) {
                Ok(c) => return Ok(c),
                Err(e) => {
                    why.push(format!("{}:{}: {}", place.0, place.1, e.message));
                    last = Some(e);
                }
            }
        }
        match (opts.want, last) {
            (Some(Want::Primary), _) | (_, None) => Err(Error::new(
                code::NO_PRIMARY,
                format!("no place serves the primary ({})", why.join("; ")),
            )),
            (_, Some(e)) => Err(e),
        }
    }

    /// Connect to one place; the client keeps `full`, the options with
    /// every place, for reconnecting.
    fn connect_to(
        mut opts: ClientOptions,
        place: (String, u16),
        full: ClientOptions,
    ) -> Result<Client, Error> {
        opts.host = place.0.clone();
        opts.port = place.1;
        let deadline = Instant::now() + opts.connect_timeout;
        let addrs: Vec<_> = (opts.host.as_str(), opts.port)
            .to_socket_addrs()
            .map_err(|e| Error::new(code::CONNECT_FAILED, format!("{}: {e}", opts.host)))?
            .collect();
        let mut last = Error::new(code::CONNECT_FAILED, format!("{}: no address", opts.host));
        let mut sock = None;
        for a in addrs {
            match TcpStream::connect_timeout(&a, opts.connect_timeout) {
                Ok(s) => {
                    sock = Some(s);
                    break;
                }
                Err(e) => {
                    last = Error::new(
                        code::CONNECT_FAILED,
                        format!("{}:{}: {e}", opts.host, opts.port),
                    )
                }
            }
        }
        let sock = sock.ok_or(last)?;
        let setup = |e: io::Error| Error::new(code::CONNECT_FAILED, e.to_string());
        opts.tuning.apply(socket2::SockRef::from(&sock));
        sock.set_read_timeout(Some(opts.connect_timeout))
            .map_err(setup)?;
        sock.set_write_timeout(Some(opts.connect_timeout))
            .map_err(setup)?;
        let stream = match &opts.tls {
            None => Stream::Plain(sock),
            Some(cfg) => {
                let name = rustls::pki_types::ServerName::try_from(opts.host.clone())
                    .map_err(|e| Error::new(code::CONNECT_FAILED, format!("{}: {e}", opts.host)))?;
                let conn = rustls::ClientConnection::new(cfg.clone(), name)
                    .map_err(|e| Error::new(code::CONNECT_FAILED, e.to_string()))?;
                Stream::Tls(Box::new(rustls::StreamOwned::new(conn, NoSigpipe(sock))))
            }
        };
        let mut seed = [0u8; 8];
        aws_lc_rs::rand::fill(&mut seed)
            .map_err(|_| Error::new(code::CONNECT_FAILED, "no random numbers"))?;
        let mut c = Client {
            stream,
            inbuf: Vec::new(),
            chunk: vec![0u8; 64 << 10],
            wbuf: Vec::new(),
            msgbuf: Vec::new(),
            waiting: VecDeque::new(),
            ids: match opts.partition {
                Some(p) if super::id::valid_partition(p) => {
                    IdGen::with(Box::new(super::id::DefaultIdPrefix::current()), p)
                }
                _ => IdGen::new(),
            },
            rng: u64::from_ne_bytes(seed) | 1,
            opts,
            challenged: false,
            node: None,
            place,
            broken: false,
        };
        c.upgrade(deadline)?;
        c.set_timeout(c.opts.request_timeout)?;
        c.opts = full;
        Ok(c)
    }

    /// The server's node, if it is in a cluster and said
    /// (`Rmp-Node`): its name, state, and epoch.
    pub fn node(&self) -> Option<&super::node::NodeInfo> {
        self.node.as_ref()
    }

    /// Where the client connected: one of the options' places.
    pub fn place(&self) -> (&str, u16) {
        (&self.place.0, self.place.1)
    }

    /// Connect to the service `name`, with its settings from the rata
    /// install in `$RATA` ([`ClientOptions::for_service`]).
    pub fn connect_service(name: &str) -> Result<Client, Error> {
        Client::connect(ClientOptions::for_service(name)?)
    }

    /// [`Client::connect_service`] in the rata install `rata`.
    pub fn connect_service_in(rata: &crate::env::Rata, name: &str) -> Result<Client, Error> {
        Client::connect(ClientOptions::for_service_in(rata, name)?)
    }

    fn set_timeout(&self, t: Duration) -> Result<(), Error> {
        let t = Some(t.max(Duration::from_millis(1)));
        let s = self.stream.tcp();
        s.set_read_timeout(t)
            .and_then(|_| s.set_write_timeout(t))
            .map_err(|e| Error::new(code::CONNECT_FAILED, e.to_string()))
    }

    fn tls(&self) -> bool {
        matches!(self.stream, Stream::Tls(_))
    }

    fn upgrade(&mut self, deadline: Instant) -> Result<(), Error> {
        let key = auth::b64(&self.next_rand().to_ne_bytes(), false);
        let req = ws::request_wanting(
            &format!("{}:{}", self.opts.host, self.opts.port),
            &key,
            self.opts.want,
        );
        let tls = self.tls();
        self.stream
            .write_all(&req)
            .and_then(|_| self.stream.flush())
            .map_err(|e| io_error(e, "connecting", tls))?;
        let end = loop {
            if let Some(end) = ws::head_end(&self.inbuf) {
                break end;
            }
            if self.inbuf.len() > ws::MAX_HEAD {
                return Err(Error::new(
                    code::CONNECT_FAILED,
                    "the server's upgrade response is too long",
                ));
            }
            self.fill("connecting")?;
        };
        let head = &self.inbuf[..end];
        self.node = ws::header_of(head, super::node::NODE_HEADER)
            .and_then(|v| super::node::NodeInfo::parse(&v));
        if head.starts_with(b"HTTP/1.1 421") {
            let body = String::from_utf8_lossy(&self.inbuf[end..])
                .trim()
                .to_string();
            return Err(Error::new(
                code::NOT_PRIMARY,
                if body.is_empty() {
                    "the server isn't on the node wanted".to_string()
                } else {
                    body
                },
            ));
        }
        if let Err(why) = ws::check_response(head, &self.inbuf[end..], &key) {
            return Err(Error::new(
                code::CONNECT_FAILED,
                format!("the server refused the upgrade: {why}"),
            ));
        }
        // A server that doesn't check what the client wants is checked
        // here: one that says it isn't the primary, or is a stale one.
        if self.opts.want == Some(super::node::Want::Primary)
            && let Some(n) = &self.node
        {
            if !n.is_primary() {
                return Err(Error::new(
                    code::NOT_PRIMARY,
                    format!("{} is {}, not PRIMARY", n.node, n.state),
                ));
            }
            if n.epoch < self.opts.min_epoch {
                return Err(Error::new(
                    code::NOT_PRIMARY,
                    format!(
                        "{} is a stale primary (epoch {}, but {} was seen)",
                        n.node, n.epoch, self.opts.min_epoch
                    ),
                ));
            }
        }
        self.inbuf.drain(..end);
        // A service that accepts secrets sends its challenge with the
        // upgrade response. Wait briefly for it only if we have a secret.
        if self.opts.secret.is_some() {
            let wait = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_secs(1));
            self.set_timeout(wait)?;
            match self.next_incoming() {
                Ok(Incoming::Challenge(n)) => self.answer(&n)?,
                Ok(Incoming::Reply(r)) => self.waiting.push_back(r),
                Err(e) if e.code == code::TIMEOUT => {} // No challenge: none needed.
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn answer(&mut self, nonce: &str) -> Result<(), Error> {
        self.challenged = true;
        let Some(secret) = self.opts.secret.clone() else {
            return Ok(());
        };
        self.msgbuf.clear();
        msg::write_response(&mut self.msgbuf, &auth::proof(&secret, nonce));
        self.write_message()?;
        self.flush()
    }

    /// Whether the service asked for a secret.
    pub fn challenged(&self) -> bool {
        self.challenged
    }

    /// The address connected to.
    pub fn peer_addr(&self) -> Option<std::net::SocketAddr> {
        self.stream.tcp().peer_addr().ok()
    }

    /// Whether the connection uses TLS.
    pub fn is_tls(&self) -> bool {
        self.tls()
    }

    fn next_rand(&mut self) -> u64 {
        // xorshift64: unpredictable enough for WebSocket masks.
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    /// Frame `msgbuf` into `wbuf`.
    fn write_message(&mut self) -> Result<(), Error> {
        let mask = (self.next_rand() as u32).to_ne_bytes();
        ws::encode(&mut self.wbuf, op::TEXT, &self.msgbuf, Some(mask));
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        let tls = self.tls();
        let r = self
            .stream
            .write_all(&self.wbuf)
            .and_then(|_| self.stream.flush());
        self.wbuf.clear();
        r.map_err(|e| io_error(e, "sending", tls))
    }

    fn fill(&mut self, during: &str) -> Result<(), Error> {
        let tls = self.tls();
        match self.stream.read(&mut self.chunk) {
            Ok(0) => Err(if during == "connecting" {
                io_error(io::ErrorKind::UnexpectedEof.into(), during, tls)
            } else {
                Error::new(CLOSED, "the server closed the connection")
            }),
            Ok(n) => {
                self.inbuf.extend_from_slice(&self.chunk[..n]);
                Ok(())
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(()),
            Err(e) => Err(io_error(e, during, tls)),
        }
    }

    /// Read the next reply or challenge, answering pings on the way.
    fn next_incoming(&mut self) -> Result<Incoming, Error> {
        loop {
            match ws::decode(&mut self.inbuf, false, self.opts.max_message) {
                Err(ws::FrameError::Protocol(why)) => {
                    return Err(Error::new(code::INVALID_MESSAGE, why));
                }
                Err(ws::FrameError::TooBig(n)) => {
                    return Err(Error::new(
                        code::TOO_LARGE,
                        format!("a reply of {n} bytes exceeds the limit"),
                    ));
                }
                Ok(None) => self.fill("waiting for a reply")?,
                Ok(Some(f)) => {
                    let payload = self.inbuf[f.payload.clone()].to_vec();
                    self.inbuf.drain(..f.len);
                    match f.op {
                        op::PING => {
                            let mask = (self.next_rand() as u32).to_ne_bytes();
                            ws::encode(&mut self.wbuf, op::PONG, &payload, Some(mask));
                            self.flush()?;
                        }
                        op::PONG => {}
                        op::CLOSE => {
                            let code = ws::close_code(&payload).unwrap_or(close::NORMAL);
                            let reason = String::from_utf8_lossy(payload.get(2..).unwrap_or(&[]))
                                .to_string();
                            return Err(Error::new(
                                CLOSED,
                                format!("the server closed the connection ({code}) {reason}")
                                    .trim(),
                            ));
                        }
                        op::TEXT => {
                            if let Some(i) = parse_message(&payload)? {
                                return Ok(i);
                            }
                        }
                        _ => {
                            return Err(Error::new(
                                code::INVALID_MESSAGE,
                                "the server sent a binary frame",
                            ));
                        }
                    }
                }
            }
        }
    }

    /// Queue a request without waiting for its reply. Requests are sent
    /// when [`Client::recv`] or [`Client::request`] runs, or on
    /// [`Client::send_now`].
    pub fn send(&mut self, req: &Outgoing<'_>) {
        self.msgbuf.clear();
        msg::write_request(
            &mut self.msgbuf,
            req.topic,
            req.id,
            req.ignore,
            req.content.map(|c| c.get().as_bytes()),
        );
        let _ = self.write_message();
    }

    /// Send queued requests now.
    pub fn send_now(&mut self) -> Result<(), Error> {
        if self.wbuf.is_empty() {
            Ok(())
        } else {
            self.flush()
        }
    }

    /// The next reply, in the order replies arrive.
    pub fn recv(&mut self) -> Result<Reply, Error> {
        self.send_now()?;
        if let Some(r) = self.waiting.pop_front() {
            return Ok(r);
        }
        loop {
            match self.next_incoming()? {
                Incoming::Reply(r) => return Ok(r),
                // Asked for a secret we don't have: the server will abort.
                Incoming::Challenge(n) => self.answer(&n)?,
            }
        }
    }

    /// Send a request with a generated id and wait for its reply. Replies
    /// to other requests that arrive first are kept for [`Client::recv`].
    pub fn request<T: Serialize + ?Sized>(
        &mut self,
        topic: &str,
        content: Option<&T>,
    ) -> Result<Reply, Error> {
        self.request_ignoring(topic, &[], content)
    }

    /// [`Client::request`] with warning codes to ignore.
    ///
    /// A client that follows the primary (the options'
    /// `reconnect_timeout`) whose connection ended, or whose last request
    /// got `not_primary`, first connects again to whichever place serves
    /// as the primary, waiting up to `reconnect_timeout` (then
    /// `no_primary`). The request that was in flight isn't sent again.
    pub fn request_ignoring<T: Serialize + ?Sized>(
        &mut self,
        topic: &str,
        ignore: &[&str],
        content: Option<&T>,
    ) -> Result<Reply, Error> {
        if self.broken {
            self.reconnect()?;
        }
        let r = self.request_once(topic, ignore, content);
        if self.opts.reconnect_timeout.is_some() {
            match &r {
                Ok(reply) if reply.error.iter().any(|i| i.code == code::NOT_PRIMARY) => {
                    self.broken = true
                }
                Err(e)
                    if e.code != code::TIMEOUT
                        && e.code != code::INVALID_CONTENT
                        && e.code != code::TOO_LARGE =>
                {
                    self.broken = true
                }
                _ => {}
            }
        }
        r
    }

    /// Connect again, to whichever place serves as the primary now, with
    /// an epoch at least the last one seen.
    fn reconnect(&mut self) -> Result<(), Error> {
        let limit = self.opts.reconnect_timeout.unwrap_or_default();
        let deadline = Instant::now() + limit;
        let mut opts = self.opts.clone();
        opts.min_epoch = opts
            .min_epoch
            .max(self.node.as_ref().map_or(0, |n| n.epoch));
        loop {
            match Client::connect(opts.clone()) {
                Ok(mut c) => {
                    c.ids = std::mem::take(&mut self.ids);
                    let old = std::mem::replace(self, c);
                    old.close();
                    return Ok(());
                }
                Err(e) if Instant::now() >= deadline => {
                    return Err(Error::new(
                        code::NO_PRIMARY,
                        format!("reconnecting for {limit:?}: {}", e.message),
                    ));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
    }

    fn request_once<T: Serialize + ?Sized>(
        &mut self,
        topic: &str,
        ignore: &[&str],
        content: Option<&T>,
    ) -> Result<Reply, Error> {
        let raw = match content {
            Some(c) => Some(serde_json::value::to_raw_value(c).map_err(|e| {
                Error::new(
                    code::INVALID_CONTENT,
                    format!("the content isn't JSON: {e}"),
                )
            })?),
            None => None,
        };
        let id = self.ids.next(topic);
        self.send(&Outgoing {
            topic,
            id: Some(&id),
            ignore,
            content: raw.as_deref(),
        });
        self.send_now()?;
        if let Some(i) = self
            .waiting
            .iter()
            .position(|r| r.id.as_deref() == Some(id.as_str()))
        {
            return Ok(self.waiting.remove(i).expect("found"));
        }
        loop {
            match self.next_incoming()? {
                Incoming::Reply(r) if r.id.as_deref() == Some(id.as_str()) => return Ok(r),
                Incoming::Reply(r) => self.waiting.push_back(r),
                Incoming::Challenge(n) => self.answer(&n)?,
            }
        }
    }

    /// Ask for the service's `status` ([`super::status`]). A reply that
    /// isn't `ok` fails with its first issue's code (`unknown_topic` when
    /// the service doesn't offer `status`); content without a valid
    /// `level` fails with `invalid_status`.
    pub fn status(&mut self) -> Result<super::status::ServiceStatus, Error> {
        let reply = self.request::<()>(super::status::TOPIC, None)?;
        if reply.status != Status::Ok {
            return Err(match reply.error.first() {
                Some(i) => Error::new(&i.code, i.message.clone()),
                None => Error::new(code::HANDLER_FAILED, "the status request failed"),
            });
        }
        super::status::ServiceStatus::parse(reply.content_raw().map(|r| r.get()))
            .map_err(|e| Error::new(code::INVALID_STATUS, e))
    }

    /// Take the connection apart, for [`super::shared::SharedClient`].
    pub(crate) fn into_parts(self) -> Parts {
        let (sock, tls) = match self.stream {
            Stream::Plain(s) => (s, None),
            Stream::Tls(s) => {
                let s = *s;
                (s.sock.0, Some(s.conn))
            }
        };
        Parts {
            sock,
            tls,
            inbuf: self.inbuf,
            waiting: self.waiting,
            ids: self.ids,
            rng: self.rng,
            opts: self.opts,
            challenged: self.challenged,
            node: self.node,
        }
    }

    /// Close the connection politely.
    pub fn close(mut self) {
        let mask = (self.next_rand() as u32).to_ne_bytes();
        ws::encode(
            &mut self.wbuf,
            op::CLOSE,
            &ws::close_payload(close::NORMAL, ""),
            Some(mask),
        );
        let _ = self.flush();
    }
}

/// Read one text message from the server: a reply or a challenge, or the
/// error an abort carries.
pub(crate) fn parse_message(payload: &[u8]) -> Result<Option<Incoming>, Error> {
    let env =
        msg::parse(payload).map_err(|e| Error::new(code::INVALID_MESSAGE, format!("{e:?}")))?;
    match &*env.kind {
        kind::REPLY => {
            let status = env
                .status
                .as_deref()
                .and_then(Status::parse)
                .ok_or_else(|| {
                    Error::new(code::INVALID_MESSAGE, "a reply without a valid status")
                })?;
            let error: Vec<Issue> = match env.error {
                Some(raw) => serde_json::from_str(raw.get()).map_err(|e| {
                    Error::new(code::INVALID_MESSAGE, format!("a reply's error list: {e}"))
                })?,
                None => Vec::new(),
            };
            Ok(Some(Incoming::Reply(Reply {
                topic: env.topic.map(|t| t.into_owned()),
                id: env.id.map(|t| t.into_owned()),
                status,
                error,
                content: env.content.map(|c| c.to_owned()),
            })))
        }
        kind::CHALLENGE => Ok(Some(Incoming::Challenge(
            env.nonce.unwrap_or_default().into_owned(),
        ))),
        kind::ABORT => {
            let reasons: Vec<AbortReason> = env
                .abort
                .and_then(|a| serde_json::from_str(a.get()).ok())
                .unwrap_or_default();
            let first = reasons.into_iter().next().unwrap_or(AbortReason {
                code: CLOSED.into(),
                message: "the server aborted the connection".into(),
            });
            Err(Error {
                code: first.code,
                message: first.message,
            })
        }
        other => Err(Error::new(
            code::INVALID_MESSAGE,
            format!("the server sent a '{other}' message"),
        )),
    }
}

/// A connected client's parts: the socket, the TLS state, input not yet
/// read, and replies received while connecting.
pub(crate) struct Parts {
    pub(crate) sock: TcpStream,
    pub(crate) tls: Option<rustls::ClientConnection>,
    pub(crate) inbuf: Vec<u8>,
    pub(crate) waiting: VecDeque<Reply>,
    pub(crate) ids: IdGen,
    pub(crate) rng: u64,
    pub(crate) opts: ClientOptions,
    pub(crate) challenged: bool,
    pub(crate) node: Option<super::node::NodeInfo>,
}
