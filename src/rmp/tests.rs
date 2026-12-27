//! End-to-end tests: a server and clients in one process, over loopback.

use super::auth;
use super::client::{Client, ClientOptions, Outgoing};
use super::msg::{self, Level, Status, code};
use super::server::{self, Reply, ServerHandle, ServerOptions, Topics};
use super::ws::{self, close, op};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde_json::json;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

fn local() -> Vec<SocketAddr> {
    vec!["127.0.0.1:0".parse().unwrap()]
}

/// Topics used by most tests.
fn topics() -> Topics {
    let mut t = Topics::new();
    t.add("echo", |req| match req.content_raw() {
        Some(c) => Reply::raw(c.get().as_bytes().to_vec()),
        None => Reply::ok(),
    })
    .unwrap();
    t.add("add", |req| {
        #[derive(serde::Deserialize)]
        struct Args {
            a: i64,
            b: i64,
        }
        match req.content::<Args>() {
            Ok(x) => Reply::json(&(x.a + x.b)),
            Err(r) => r,
        }
    })
    .unwrap();
    t.add("history", |req| {
        let days: i64 = match req.content() {
            Ok(d) => d,
            Err(r) => return r,
        };
        let mut checks = req.checks();
        if days < 0 {
            checks.error(code::INVALID_CONTENT, "days must not be negative");
        }
        if days.abs() > 90 {
            checks.warn(
                "large_range",
                format!("range spans {} days; the soft limit is 90", days.abs()),
            );
        }
        if days.abs() > 300 {
            checks.warn("large_result", "too many samples");
        }
        if let Err(r) = checks.finish() {
            return r;
        }
        Reply::json(&json!({ "days": days }))
    })
    .unwrap();
    t.add("boom", |_| panic!("handler bug")).unwrap();
    t.add_slow("sleep", |req| {
        let ms: u64 = req.content().unwrap_or(0);
        std::thread::sleep(Duration::from_millis(ms));
        Reply::json(&ms)
    })
    .unwrap();
    t
}

fn start(f: impl FnOnce(&mut ServerOptions)) -> ServerHandle {
    let mut o = ServerOptions {
        service: "TEST".into(),
        listen: local(),
        ..ServerOptions::default()
    };
    f(&mut o);
    server::start(o, topics()).unwrap()
}

fn opts(s: &ServerHandle) -> ClientOptions {
    let mut o = ClientOptions::new("127.0.0.1", s.local_addrs()[0].port());
    o.request_timeout = Duration::from_secs(10);
    o
}

fn connect(s: &ServerHandle) -> Client {
    Client::connect(opts(s)).unwrap()
}

#[test]
fn built_in_and_custom_topics() {
    let s = start(|_| {});
    let mut c = connect(&s);

    let r = c.request("ping", None::<&()>).unwrap();
    assert_eq!(r.status, Status::Ok);
    assert_eq!(r.topic.as_deref(), Some("ping"));
    assert!(r.content_raw().is_none());

    let info: serde_json::Value = c.request("info", None::<&()>).unwrap().content().unwrap();
    assert_eq!(info["service"], "TEST");
    assert_eq!(info["max_message"], 1 << 20);
    assert_eq!(
        info["topics"],
        json!(["add", "boom", "echo", "history", "info", "ping", "sleep"])
    );
    assert!(info.get("secret").is_none());

    let r = c.request("add", Some(&json!({"a": 2, "b": 3}))).unwrap();
    assert_eq!(r.content::<i64>().unwrap(), 5);

    let r = c.request("add", Some(&json!({"a": "x"}))).unwrap();
    assert_eq!(r.status, Status::Error);
    assert_eq!(r.error[0].code, code::INVALID_CONTENT);

    let r = c.request("stats", None::<&()>).unwrap();
    assert_eq!(r.status, Status::Error);
    assert_eq!(r.topic.as_deref(), Some("stats"));
    assert_eq!(r.error[0].code, code::UNKNOWN_TOPIC);

    let r = c.request("boom", None::<&()>).unwrap();
    assert_eq!(r.error[0].code, code::HANDLER_FAILED);
    // The connection survives a failed handler.
    assert_eq!(c.request("ping", None::<&()>).unwrap().status, Status::Ok);
}

#[test]
fn ids_are_optional_and_copied() {
    let s = start(|_| {});
    let mut c = connect(&s);
    let content = serde_json::value::to_raw_value(&json!({"x": [1, "two"]})).unwrap();
    c.send(&Outgoing {
        topic: "echo",
        id: None,
        ignore: &[],
        content: Some(&content),
    });
    c.send(&Outgoing {
        topic: "ping",
        id: Some("my id \"7\""),
        ignore: &[],
        content: None,
    });
    let a = c.recv().unwrap();
    assert_eq!(a.id, None);
    assert_eq!(a.content_raw().unwrap().get(), r#"{"x":[1,"two"]}"#);
    let b = c.recv().unwrap();
    assert_eq!(b.id.as_deref(), Some("my id \"7\""));
    // Generated ids have the documented shape.
    let r = c.request("ping", None::<&()>).unwrap();
    let id = r.id.unwrap();
    assert!(super::id::Id::split(&id).is_some(), "{id}");
}

#[test]
fn warnings_stop_a_request_until_ignored() {
    let s = start(|_| {});
    let mut c = connect(&s);

    let r = c.request("history", Some(&354)).unwrap();
    assert_eq!(r.status, Status::Warn);
    assert!(r.content_raw().is_none());
    let codes: Vec<&str> = r.error.iter().map(|i| i.code.as_str()).collect();
    assert_eq!(codes, ["large_range", "large_result"]);
    assert!(r.error.iter().all(|i| i.level == Level::Warn));

    // Ignoring one leaves the other.
    let r = c
        .request_ignoring("history", &["large_range"], Some(&354))
        .unwrap();
    assert_eq!(r.status, Status::Warn);
    assert_eq!(r.error.len(), 1);
    assert_eq!(r.error[0].code, "large_result");

    let r = c
        .request_ignoring("history", &["large_range", "large_result"], Some(&354))
        .unwrap();
    assert_eq!(r.status, Status::Ok);
    assert_eq!(r.content::<serde_json::Value>().unwrap()["days"], 354);

    // Errors can't be ignored, and come first with the warnings left.
    let r = c
        .request_ignoring("history", &[code::INVALID_CONTENT], Some(&-100))
        .unwrap();
    assert_eq!(r.status, Status::Error);
    assert_eq!(r.error[0].level, Level::Error);
    assert_eq!(r.error[1].code, "large_range");
}

#[test]
fn slow_handlers_reply_out_of_order_and_respect_max_inflight() {
    let s = start(|o| o.max_inflight = 2);
    let mut c = connect(&s);
    let raw = |v: u64| serde_json::value::to_raw_value(&v).unwrap();
    let (slow, quick) = (raw(600), raw(100));
    c.send(&Outgoing {
        topic: "sleep",
        id: Some("slow"),
        ignore: &[],
        content: Some(&slow),
    });
    c.send(&Outgoing {
        topic: "sleep",
        id: Some("quick"),
        ignore: &[],
        content: Some(&quick),
    });
    c.send(&Outgoing {
        topic: "sleep",
        id: Some("third"),
        ignore: &[],
        content: Some(&quick),
    });
    c.send(&Outgoing {
        topic: "ping",
        id: Some("ping"),
        ignore: &[],
        content: None,
    });
    let mut order = Vec::new();
    for _ in 0..4 {
        let r = c.recv().unwrap();
        order.push((r.id.unwrap(), r.status));
    }
    // ping is answered on the network thread at once; the third sleep is
    // refused (two already waiting); the quick one overtakes the slow one.
    assert_eq!(order[0], ("third".to_string(), Status::Error));
    let pos = |id: &str| order.iter().position(|(i, _)| i == id).unwrap();
    assert!(pos("ping") < pos("slow"));
    assert!(pos("quick") < pos("slow"));
    assert_eq!(order[pos("slow")].1, Status::Ok);
}

#[test]
fn busy_is_reported_with_its_code() {
    let s = start(|o| o.max_inflight = 1);
    let mut c = connect(&s);
    let raw = serde_json::value::to_raw_value(&200u64).unwrap();
    c.send(&Outgoing {
        topic: "sleep",
        id: Some("1"),
        ignore: &[],
        content: Some(&raw),
    });
    c.send(&Outgoing {
        topic: "sleep",
        id: Some("2"),
        ignore: &[],
        content: Some(&raw),
    });
    let first = c.recv().unwrap();
    assert_eq!(first.id.as_deref(), Some("2"));
    assert_eq!(first.error[0].code, code::BUSY);
    assert_eq!(c.recv().unwrap().status, Status::Ok);
}

fn with_secret(text: &str) -> auth::Secret {
    auth::Secret::new("test.secret", text).unwrap()
}

#[test]
fn secrets_are_proved_not_sent() {
    let secret = auth::new_secret();
    let s = start(|o| o.secrets = vec![with_secret(&secret)]);

    let mut o = opts(&s);
    o.secret = Some(secret.clone());
    let mut c = Client::connect(o).unwrap();
    assert!(c.challenged());
    assert_eq!(c.request("ping", None::<&()>).unwrap().status, Status::Ok);

    let mut o = opts(&s);
    o.secret = Some(auth::new_secret());
    let err = Client::connect(o)
        .and_then(|mut c| c.request("ping", None::<&()>))
        .unwrap_err();
    assert_eq!(err.code, code::AUTH_INVALID);

    let err = connect(&s).request("ping", None::<&()>).unwrap_err();
    assert_eq!(err.code, code::AUTH_REQUIRED);

    // A client with a secret also works with a service that wants none.
    let open = start(|_| {});
    let mut o = opts(&open);
    o.secret = Some(secret);
    let mut c = Client::connect(o).unwrap();
    assert!(!c.challenged());
    assert_eq!(c.request("ping", None::<&()>).unwrap().status, Status::Ok);
}

struct Cert {
    server: Arc<rustls::ServerConfig>,
    trust: Arc<rustls::ClientConfig>,
}

fn cert() -> Cert {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let ck = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let der = CertificateDer::from(ck.cert.der().to_vec());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der()));
    let server = rustls::ServerConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![der.clone()], key)
        .unwrap();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(der).unwrap();
    let trust = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    Cert {
        server: Arc::new(server),
        trust: Arc::new(trust),
    }
}

#[test]
fn tls() {
    let ours = cert();
    let s = start(|o| o.tls = Some(ours.server.clone()));
    let port = s.local_addrs()[0].port();

    let mut o = ClientOptions::new("localhost", port);
    o.tls = Some(ours.trust.clone());
    let mut c = Client::connect(o).unwrap();
    assert_eq!(
        c.request("add", Some(&json!({"a": 1, "b": 1})))
            .unwrap()
            .content::<i64>()
            .unwrap(),
        2
    );
    // Large replies cross several TLS records.
    let big = "x".repeat(200_000);
    let r = c.request("echo", Some(&big)).unwrap();
    assert_eq!(r.content::<String>().unwrap(), big);

    // Plain is allowed from this machine.
    let mut c = Client::connect(ClientOptions::new("127.0.0.1", port)).unwrap();
    assert_eq!(c.request("ping", None::<&()>).unwrap().status, Status::Ok);

    // A certificate that doesn't name the host.
    let mut o = ClientOptions::new("127.0.0.1", port);
    o.tls = Some(ours.trust.clone());
    assert_eq!(Client::connect(o).err().unwrap().code, code::CERT_NAME);

    // A certificate from an authority the client doesn't trust.
    let mut o = ClientOptions::new("localhost", port);
    o.tls = Some(cert().trust);
    assert_eq!(Client::connect(o).err().unwrap().code, code::UNTRUSTED_CERT);

    // TLS to a server without TLS.
    let plain = start(|_| {});
    let mut o = ClientOptions::new("localhost", plain.local_addrs()[0].port());
    o.tls = Some(ours.trust.clone());
    assert_eq!(Client::connect(o).err().unwrap().code, code::TLS_MISMATCH);
}

#[test]
fn stopping_the_server_aborts_clients() {
    let s = start(|_| {});
    let mut c = connect(&s);
    assert_eq!(c.request("ping", None::<&()>).unwrap().status, Status::Ok);
    s.stop();
    let err = c.recv().unwrap_err();
    assert_eq!(err.code, code::SHUTDOWN);
    assert_eq!(err.message, "TEST is stopping");
}

#[test]
fn topic_registration_rules() {
    let mut t = Topics::new();
    assert!(t.add("info", |_| Reply::ok()).is_err());
    assert!(t.add("a.b", |_| Reply::ok()).is_err());
    t.add("x", |_| Reply::ok()).unwrap();
    assert!(t.add_slow("x", |_| Reply::ok()).is_err());
    let o = ServerOptions {
        listen: local(),
        workers: 0,
        ..ServerOptions::default()
    };
    let mut slow = Topics::new();
    slow.add_slow("s", |_| Reply::ok()).unwrap();
    assert!(server::start(o, slow).is_err());
}

#[test]
fn deferred_topics_reply_later_from_any_thread() {
    use std::sync::mpsc;
    // Deferred requests go to a thread of the test's, which answers them in
    // the order it is told to, as an event loop would.
    let (tx, rx) = mpsc::channel::<(String, server::Deferred)>();
    let tx = std::sync::Mutex::new(tx);
    let mut t = Topics::new();
    t.add_deferred("later", move |req, d| {
        assert_eq!(d.topic(), "later");
        let content = req
            .content_raw()
            .map(|c| c.get().to_string())
            .unwrap_or_default();
        tx.lock().unwrap().send((content, d)).unwrap();
    })
    .unwrap();
    t.add_deferred("now", |req, d| {
        // Answered at once, on the network thread.
        let echo = req.content_raw().map(|c| c.get().as_bytes().to_vec());
        d.reply(echo.map_or_else(Reply::ok, Reply::raw));
    })
    .unwrap();
    t.add_deferred("dropped", |_, d| drop(d)).unwrap();
    t.add_deferred("conn", |req, d| d.reply(Reply::json(&req.connection())))
        .unwrap();
    t.add_deferred("panics", |_, _| panic!("handler bug"))
        .unwrap();
    assert!(t.add("later", |_| Reply::ok()).is_err());
    let o = ServerOptions {
        listen: local(),
        max_inflight: 4, // the three held and the one that releases them
        ..ServerOptions::default()
    };
    let s = server::start(o, t).unwrap();
    let answerer = std::thread::spawn(move || {
        let mut held = Vec::new();
        while let Ok((content, d)) = rx.recv() {
            if content == "\"hold\"" {
                held.push(d);
            } else if content == "\"release\"" {
                d.reply(Reply::json(&held.len()));
                for h in held.drain(..) {
                    h.reply(Reply::json(&"released"));
                }
            } else {
                d.reply(Reply::raw(content.into_bytes()));
            }
        }
    });
    let mut c = connect(&s);
    let r = c.request("now", Some(&json!({"a": 1}))).unwrap();
    assert_eq!(r.content::<serde_json::Value>().unwrap(), json!({"a": 1}));
    let r = c.request("later", Some(&5)).unwrap();
    assert_eq!(r.content::<i64>().unwrap(), 5);
    for topic in ["dropped", "panics"] {
        let r = c.request(topic, None::<&()>).unwrap();
        assert_eq!(r.error[0].code, code::HANDLER_FAILED, "{topic}");
    }
    let r = c.request("dropped", None::<&()>).unwrap();
    assert_eq!(r.error[0].message, "the 'dropped' handler never replied");
    let mine: u64 = c.request("conn", None::<&()>).unwrap().content().unwrap();
    let mut other = connect(&s);
    let theirs: u64 = other
        .request("conn", None::<&()>)
        .unwrap()
        .content()
        .unwrap();
    assert_ne!(mine, theirs);
    other.close();

    // Held requests wait while others are answered meanwhile (counting
    // toward max_inflight is tested below).
    let hold = json!("hold");
    for id in ["h1", "h2", "h3"] {
        c.send(&Outgoing {
            topic: "later",
            id: Some(id),
            ignore: &[],
            content: Some(&serde_json::value::to_raw_value(&hold).unwrap()),
        });
    }
    c.send_now().unwrap();
    let r = c.request("ping", None::<&()>).unwrap();
    assert_eq!(r.status, Status::Ok);
    let r = c.request("later", Some(&"release")).unwrap();
    assert_eq!(r.content::<usize>().unwrap(), 3);
    let mut ids: Vec<String> = (0..3).map(|_| c.recv().unwrap().id.unwrap()).collect();
    ids.sort();
    assert_eq!(ids, ["h1", "h2", "h3"]);
    s.stop();
    // Held replies to a stopped server are dropped, not sent.
    drop(c);
    answerer.join().unwrap();
}

/// Requests to a deferred topic that the test holds and answers.
fn holding_server(
    max_inflight: usize,
) -> (ServerHandle, std::sync::mpsc::Receiver<server::Deferred>) {
    let (tx, rx) = std::sync::mpsc::channel::<server::Deferred>();
    let tx = std::sync::Mutex::new(tx);
    let mut t = Topics::new();
    t.add_deferred("hold", move |_, d| tx.lock().unwrap().send(d).unwrap())
        .unwrap();
    let o = ServerOptions {
        listen: local(),
        max_inflight,
        ..ServerOptions::default()
    };
    (server::start(o, t).unwrap(), rx)
}

fn send_hold(c: &mut Client, id: &str) {
    c.send(&Outgoing {
        topic: "hold",
        id: Some(id),
        ignore: &[],
        content: None,
    });
    c.send_now().unwrap();
}

#[test]
fn deferred_requests_count_toward_max_inflight() {
    let (s, held) = holding_server(2);
    let next = || held.recv_timeout(Duration::from_secs(10)).unwrap();
    let none_handed_out = || {
        assert!(held.recv_timeout(Duration::from_millis(100)).is_err());
    };
    let mut c = connect(&s);
    // Two are handed out; the third is busy at once, without reaching the
    // handler; built-in topics still go.
    for id in ["h1", "h2", "h3"] {
        send_hold(&mut c, id);
    }
    c.send(&Outgoing {
        topic: "ping",
        id: Some("p"),
        ignore: &[],
        content: None,
    });
    let (h1, h2) = (next(), next());
    assert_eq!((h1.id(), h2.id()), (Some("h1"), Some("h2")));
    let r = c.recv().unwrap();
    assert_eq!(r.id.as_deref(), Some("h3"));
    assert_eq!(r.error[0].code, code::BUSY);
    assert_eq!(r.error[0].message, "2 requests already waiting");
    assert_eq!(c.recv().unwrap().id.as_deref(), Some("p"));
    none_handed_out();

    // Per connection: another client's requests have their own count.
    let mut other = connect(&s);
    send_hold(&mut other, "o1");
    let o1 = next();
    assert_eq!(o1.id(), Some("o1"));
    o1.reply(Reply::json(&"theirs"));
    assert_eq!(other.recv().unwrap().content::<String>().unwrap(), "theirs");
    other.close();

    // An answer frees its place.
    h1.reply(Reply::json(&1));
    assert_eq!(c.recv().unwrap().id.as_deref(), Some("h1"));
    send_hold(&mut c, "h4");
    let h4 = next();
    assert_eq!(h4.id(), Some("h4"));

    // So does dropping the Deferred (which answers handler_failed).
    drop(h2);
    let r = c.recv().unwrap();
    assert_eq!(
        (r.id.as_deref(), r.error[0].code.as_str()),
        (Some("h2"), code::HANDLER_FAILED)
    );
    send_hold(&mut c, "h5");
    let h5 = next();
    send_hold(&mut c, "h6");
    let r = c.recv().unwrap();
    assert_eq!(
        (r.id.as_deref(), r.error[0].code.as_str()),
        (Some("h6"), code::BUSY)
    );
    none_handed_out();
    h4.reply(Reply::ok());
    h5.reply(Reply::ok());
    let mut ids: Vec<String> = (0..2).map(|_| c.recv().unwrap().id.unwrap()).collect();
    ids.sort();
    assert_eq!(ids, ["h4", "h5"]);

    // Under the limit, a pipelined burst is all answered.
    for i in 0..2 {
        send_hold(&mut c, &format!("b{i}"));
    }
    for d in [next(), next()] {
        d.reply(Reply::ok());
    }
    for _ in 0..2 {
        assert_eq!(c.recv().unwrap().status, Status::Ok);
    }
    c.close();
}

// ---------------------------------------------------------------- raw frames

/// A client that speaks raw WebSocket, to send what the library won't.
struct Raw {
    s: TcpStream,
    buf: Vec<u8>,
}

impl Raw {
    fn open(server: &ServerHandle) -> Raw {
        let s = TcpStream::connect(server.local_addrs()[0]).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut r = Raw { s, buf: Vec::new() };
        r.s.write_all(&ws::request("localhost", "dGhlIHNhbXBsZSBub25jZQ=="))
            .unwrap();
        let end = loop {
            if let Some(e) = ws::head_end(&r.buf) {
                break e;
            }
            r.fill();
        };
        assert!(r.buf.starts_with(b"HTTP/1.1 101"));
        r.buf.drain(..end);
        r
    }

    fn fill(&mut self) -> usize {
        let mut chunk = [0u8; 65536];
        let n = self.s.read(&mut chunk).unwrap_or(0);
        self.buf.extend_from_slice(&chunk[..n]);
        n
    }

    fn send(&mut self, opcode: u8, payload: &[u8]) {
        let mut f = Vec::new();
        ws::encode(&mut f, opcode, payload, Some([9, 8, 7, 6]));
        self.s.write_all(&f).unwrap();
    }

    /// The next frame: (opcode, payload); `None` when the server closed.
    fn frame(&mut self) -> Option<(u8, Vec<u8>)> {
        loop {
            if let Some(f) = ws::decode(&mut self.buf, false, 1 << 24).unwrap() {
                let p = self.buf[f.payload.clone()].to_vec();
                self.buf.drain(..f.len);
                return Some((f.op, p));
            }
            if self.fill() == 0 {
                return None;
            }
        }
    }

    fn text(&mut self) -> serde_json::Value {
        let (o, p) = self.frame().unwrap();
        assert_eq!(o, op::TEXT, "{}", String::from_utf8_lossy(&p));
        serde_json::from_slice(&p).unwrap()
    }

    fn close_code(&mut self) -> u16 {
        loop {
            match self.frame() {
                Some((op::CLOSE, p)) => return ws::close_code(&p).unwrap(),
                Some(_) => {}
                None => panic!("closed without a close frame"),
            }
        }
    }
}

#[test]
fn protocol_errors_abort_with_the_documented_codes() {
    let s = start(|o| o.max_message = 1000);

    let mut r = Raw::open(&s);
    r.send(op::TEXT, b"{\"type\":");
    assert_eq!(r.text()["abort"][0]["code"], code::INVALID_JSON);
    assert_eq!(r.close_code(), close::INVALID_DATA);

    let mut r = Raw::open(&s);
    r.send(op::TEXT, br#"{"type":"reply","status":"ok"}"#);
    assert_eq!(r.text()["abort"][0]["code"], code::UNKNOWN_TYPE);

    let mut r = Raw::open(&s);
    r.send(op::TEXT, &vec![b' '; 2000]);
    assert_eq!(r.text()["abort"][0]["code"], code::TOO_LARGE);
    assert_eq!(r.close_code(), close::TOO_BIG);

    let mut r = Raw::open(&s);
    r.send(op::BINARY, b"x");
    assert_eq!(r.close_code(), close::UNSUPPORTED);

    // A request without a topic gets a reply, not an abort.
    let mut r = Raw::open(&s);
    r.send(op::TEXT, br#"{"type":"request","id":"9"}"#);
    let v = r.text();
    assert_eq!(v["type"], "reply");
    assert_eq!(v["id"], "9");
    assert!(v.get("topic").is_none());
    assert_eq!(v["error"][0]["code"], code::INVALID_MESSAGE);
    r.send(op::TEXT, br#"{"type":"request","topic":7}"#);
    assert_eq!(r.text()["error"][0]["code"], code::INVALID_MESSAGE);

    // Pings are answered; the hand-typed request works.
    r.send(op::PING, b"hi");
    assert_eq!(r.frame(), Some((op::PONG, b"hi".to_vec())));
    r.send(op::TEXT, br#"{"type":"request","topic":"ping"}"#);
    assert_eq!(
        r.text(),
        json!({"type": "reply", "topic": "ping", "status": "ok"})
    );

    // A client's close is echoed.
    r.send(op::CLOSE, &ws::close_payload(close::NORMAL, ""));
    assert_eq!(r.close_code(), close::NORMAL);
}

#[test]
fn a_challenge_must_be_answered_in_time() {
    let secret = auth::new_secret();
    let s = start(|o| {
        o.secrets = vec![with_secret(&secret)];
        o.handshake_timeout = Duration::from_millis(300);
    });
    let mut r = Raw::open(&s);
    let ch = r.text();
    assert_eq!(ch["type"], "challenge");
    assert_eq!(r.close_code(), close::HANDSHAKE_TIMEOUT);

    // The proof is checked against the nonce sent.
    let mut r = Raw::open(&s);
    let nonce = r.text()["nonce"].as_str().unwrap().to_string();
    let mut m = Vec::new();
    msg::write_response(&mut m, &auth::proof(&secret, &nonce));
    r.send(op::TEXT, &m);
    r.send(op::TEXT, br#"{"type":"request","topic":"ping"}"#);
    assert_eq!(r.text()["status"], "ok");
}

#[test]
fn closed_connections_are_reported() {
    let s = start(|_| {});
    let mut r = Raw::open(&s);
    r.send(op::TEXT, br#"{"type":"request","topic":"ping"}"#);
    assert_eq!(r.text()["status"], "ok");
    drop(s);
    assert_eq!(r.text()["abort"][0]["code"], code::SHUTDOWN);
    let err = Client::connect(ClientOptions::new(
        "127.0.0.1",
        r.s.peer_addr().unwrap().port(),
    ))
    .err()
    .unwrap();
    assert_eq!(err.code, code::CONNECT_FAILED);
}

#[test]
fn certificates_from_pki_work_with_tls() {
    use super::pki::{self, Action, Force};
    use super::setup::{self, Trust};
    let tmp = tempfile::tempdir().unwrap();
    let (private, public) = (tmp.path().join("private"), tmp.path().join("public"));
    std::fs::create_dir_all(&private).unwrap();
    std::fs::create_dir_all(&public).unwrap();
    let names = vec!["127.0.0.1".to_string(), "localhost".to_string()];

    let o = pki::ensure(&private, &public, &names, "test", Force::default()).unwrap();
    assert_eq!((o.ca, o.host), (Action::Created, Action::Created));
    let o = pki::ensure(&private, &public, &names, "test", Force::default()).unwrap();
    assert_eq!((o.ca, o.host), (Action::Kept, Action::Kept));
    let more = vec![
        "10.9.8.7".to_string(),
        "127.0.0.1".to_string(),
        "localhost".to_string(),
    ];
    let o = pki::ensure(&private, &public, &more, "test", Force::default()).unwrap();
    assert_eq!(o.host, Action::Renewed("names: +10.9.8.7".into()));
    assert_eq!(pki::host_meta(&private).unwrap().names, more);

    // A client trusting the generated ca.crt accepts the issued certificate.
    let s = start(|o| o.tls = Some(setup::server_tls(&private).unwrap()));
    let port = s.local_addrs()[0].port();
    for host in ["localhost", "127.0.0.1"] {
        let mut o = ClientOptions::new(host, port);
        o.tls = Some(setup::client_tls(Trust::File(&public.join(pki::CA_CRT))).unwrap());
        let mut c = Client::connect(o).unwrap();
        assert_eq!(c.request("ping", None::<&()>).unwrap().status, Status::Ok);
    }
    // The default trust (OS store plus own CA) accepts it too.
    let mut o = ClientOptions::new("localhost", port);
    o.tls = Some(setup::client_tls(Trust::Default(&public)).unwrap());
    assert!(Client::connect(o).is_ok());

    // A new CA: certificates under the old one are no longer trusted.
    let old_ca = public.join("old.crt");
    std::fs::copy(public.join(pki::CA_CRT), &old_ca).unwrap();
    let o = pki::ensure(
        &private,
        &public,
        &more,
        "test",
        Force {
            ca: true,
            host: false,
        },
    )
    .unwrap();
    assert!(matches!(o.ca, Action::Renewed(_)));
    assert_eq!(o.host, Action::Renewed("new CA".into()));
    let s2 = start(|o| o.tls = Some(setup::server_tls(&private).unwrap()));
    let mut o = ClientOptions::new("localhost", s2.local_addrs()[0].port());
    o.tls = Some(setup::client_tls(Trust::File(&old_ca)).unwrap());
    assert_eq!(Client::connect(o).err().unwrap().code, code::UNTRUSTED_CERT);

    // Keys are written for the owner only.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(private.join(pki::CA_KEY))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn new_secrets_apply_from_the_next_connection() {
    use super::server::Reloader;
    use std::sync::atomic::{AtomicBool, Ordering};
    let secret = auth::new_secret();
    let changed = Arc::new(AtomicBool::new(false));
    let flag = changed.clone();
    let text = secret.clone();
    let s = start(move |o| {
        o.reload = Some(Reloader(Arc::new(move || {
            flag.swap(false, Ordering::SeqCst)
                .then(|| (None, vec![with_secret(&text)]))
        })))
    });
    // No secrets yet: anyone may ask.
    let mut before = connect(&s);
    assert_eq!(
        before.request("ping", None::<&()>).unwrap().status,
        Status::Ok
    );
    // After a change, new connections need the secret; the open one keeps
    // working.
    changed.store(true, Ordering::SeqCst);
    assert_eq!(
        connect(&s).request("ping", None::<&()>).unwrap_err().code,
        code::AUTH_REQUIRED
    );
    let mut o = opts(&s);
    o.secret = Some(secret);
    assert_eq!(
        Client::connect(o)
            .unwrap()
            .request("ping", None::<&()>)
            .unwrap()
            .status,
        Status::Ok
    );
    assert_eq!(
        before.request("ping", None::<&()>).unwrap().status,
        Status::Ok
    );
}

#[test]
fn scheduling_options() {
    let opts = |cpu: Vec<usize>, realtime: u8| ServerOptions {
        listen: vec!["127.0.0.1:0".parse().unwrap()],
        cpu,
        realtime,
        ..ServerOptions::default()
    };
    let pinned = server::start(opts(vec![0], 0), Topics::new());
    let rt = server::start(opts(Vec::new(), 10), Topics::new());
    if cfg!(target_os = "linux") {
        // Pinning to CPU 0 always works; a real-time priority needs a
        // privilege CI may not have, and then says so.
        let h = pinned.unwrap();
        let mut c = connect(&h);
        assert_eq!(c.request("ping", None::<&()>).unwrap().status, Status::Ok);
        if let Err(e) = rt {
            assert!(e.to_string().contains("real-time priority 10"), "{e}");
        }
        let bad = server::start(opts(vec![100_000], 0), Topics::new())
            .err()
            .unwrap();
        assert!(bad.to_string().contains("CPU 100000"), "{bad}");
    } else {
        for r in [pinned.err(), rt.err()] {
            let e = r.expect("must fail off Linux");
            assert_eq!(e.kind(), std::io::ErrorKind::Unsupported);
            assert!(e.to_string().contains("only on Linux"), "{e}");
        }
    }
}

#[test]
fn status_topic_helper() {
    use super::status::{self as st, Answer, Level as StatusLevel, ServiceStatus};
    use std::sync::atomic::{AtomicU32, Ordering};

    let calls = Arc::new(AtomicU32::new(0));
    let counted = calls.clone();
    let mut t = Topics::new();
    t.add_status(move || {
        let n = counted.fetch_add(1, Ordering::SeqCst) + 1;
        ServiceStatus::warn("feed behind").field("calls", n)
    })
    .unwrap();
    // One status topic only.
    assert!(t.add_status(|| ServiceStatus::ok("again")).is_err());
    assert!(t.add("status", |_| Reply::ok()).is_err());
    let o = ServerOptions {
        service: "STATUSY".into(),
        listen: local(),
        ..ServerOptions::default()
    };
    let s = server::start(o, t).unwrap();
    let mut c = connect(&s);
    let got = c.status().unwrap();
    assert_eq!(got.level, StatusLevel::Warn);
    assert_eq!(got.summary, "feed behind");
    assert_eq!(got.fields["calls"], 1);
    // The raw reply is ok, with the object as content.
    let r = c.request::<()>("status", None).unwrap();
    assert_eq!(r.status, Status::Ok);
    let v: serde_json::Value = r.content().unwrap();
    assert_eq!(
        v,
        json!({"level": "warn", "summary": "feed behind", "calls": 2})
    );
    let info: serde_json::Value = c.request::<()>("info", None).unwrap().content().unwrap();
    assert_eq!(info["topics"], json!(["info", "ping", "status"]));
    drop(c);
    assert!(matches!(st::ask(opts(&s)), Answer::Status(x) if x.level == StatusLevel::Warn));

    // A slow status handler works the same way.
    let mut t = Topics::new();
    t.add_status_slow(|| {
        std::thread::sleep(Duration::from_millis(20));
        ServiceStatus::ok("fine")
    })
    .unwrap();
    let o = ServerOptions {
        service: "SLOWSTATUS".into(),
        listen: local(),
        ..ServerOptions::default()
    };
    let slow = server::start(o, t).unwrap();
    assert_eq!(connect(&slow).status().unwrap(), ServiceStatus::ok("fine"));

    // A service without status, and one whose status breaks the convention.
    let plain = start(|_| {});
    let e = connect(&plain).status().unwrap_err();
    assert_eq!(e.code, code::UNKNOWN_TOPIC);
    assert_eq!(st::ask(opts(&plain)), Answer::NotOffered);
    let mut t = Topics::new();
    t.add("status", |_| Reply::json(&json!({"summary": "no level"})))
        .unwrap();
    let o = ServerOptions {
        service: "BADSTATUS".into(),
        listen: local(),
        ..ServerOptions::default()
    };
    let bad = server::start(o, t).unwrap();
    let e = connect(&bad).status().unwrap_err();
    assert_eq!(e.code, code::INVALID_STATUS);
    assert!(matches!(st::ask(opts(&bad)), Answer::Failed(why) if why.contains("no level")));
    let mut t = Topics::new();
    t.add("status", |_| {
        Reply::error("db_down", "the database is down")
    })
    .unwrap();
    let o = ServerOptions {
        service: "FAILSTATUS".into(),
        listen: local(),
        ..ServerOptions::default()
    };
    let failing = server::start(o, t).unwrap();
    assert_eq!(connect(&failing).status().unwrap_err().code, "db_down");

    // Nobody listening.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut o = ClientOptions::new("127.0.0.1", port);
    o.connect_timeout = Duration::from_secs(2);
    assert!(matches!(st::ask(o), Answer::Failed(why) if why.contains("does not answer on RMP")));
}

#[test]
fn issues_with_detail() {
    let mut t = Topics::new();
    t.add("find", |req| {
        let name: String = req.content().unwrap_or_default();
        Reply::error_with_detail("not_found", format!("no {name}"), json!({"name": name}))
    })
    .unwrap();
    t.add("check", |req| {
        let mut checks = req.checks();
        checks
            .warn_with_detail("big", "a big change", json!({"pct": 33}))
            .push(msg::Issue::warn("odd", "an odd change"));
        if req.ignored("big") && req.ignored("odd") {
            checks.error_with_detail("locked", "it is locked", [1, 2]);
        }
        match checks.finish() {
            Ok(()) => Reply::ok(),
            Err(r) => r,
        }
    })
    .unwrap();
    let o = ServerOptions {
        service: "DETAIL".into(),
        listen: local(),
        ..ServerOptions::default()
    };
    let s = server::start(o, t).unwrap();
    let mut c = connect(&s);
    let r = c.request("find", Some("x")).unwrap();
    assert_eq!(r.status, Status::Error);
    assert_eq!(r.error[0].code, "not_found");
    assert_eq!(r.error[0].detail, Some(json!({"name": "x"})));
    let r = c.request::<()>("check", None).unwrap();
    assert_eq!(r.status, Status::Warn);
    assert_eq!(r.error.len(), 2);
    assert_eq!(r.error[0].detail, Some(json!({"pct": 33})));
    assert_eq!(r.error[1].detail, None);
    let r = c.request_ignoring::<()>("check", &["big"], None).unwrap();
    assert_eq!((r.status, r.error.len()), (Status::Warn, 1));
    let r = c
        .request_ignoring::<()>("check", &["big", "odd"], None)
        .unwrap();
    assert_eq!(r.status, Status::Error);
    assert_eq!(r.error[0].level, Level::Error);
    assert_eq!(r.error[0].detail, Some(json!([1, 2])));
}

#[test]
fn options_by_service_name() {
    use crate::env::Rata;

    let tmp = tempfile::tempdir().unwrap();
    let rata = Rata::from_path(tmp.path().canonicalize().unwrap()).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let (private, _) = super::keys::paths(&rata);
    std::fs::create_dir_all(&private).unwrap();
    let secret = auth::new_secret();
    std::fs::write(private.join("named.secret"), format!("{secret}\n")).unwrap();
    std::fs::create_dir_all(rata.cfg_dir()).unwrap();
    std::fs::write(
        rata.config_path(),
        format!(
            "[[service]]\nname = \"NAMED\"\nstart = \"named\"\nport = {port}\n\
             cert = false\nsecret = \"named.secret\"\n\n\
             [[service]]\nname = \"PLAIN\"\nstart = \"plain\"\n\n\
             [[service]]\nname = \"FAR\"\nhost = \"far.example.com\"\nport = 7000\ncert = false\n"
        ),
    )
    .unwrap();

    // The server's options, by name (case-insensitively, as rata matches).
    let o = ServerOptions::for_service_in(&rata, "named").unwrap();
    assert_eq!(o.service, "NAMED");
    assert_eq!(o.server, ServerOptions::default().server);
    assert!(o.tls.is_none());
    assert_eq!(o.secrets.len(), 1);
    assert!(o.listen.iter().all(|a| a.port() == port));
    let o = ServerOptions {
        server: "named-test 1.0".into(),
        ..ServerOptions::for_service_in(&rata, "NAMED").unwrap()
    };
    let s = server::start(o, topics()).unwrap();

    // The client's, and a connection that proves the secret.
    let co = ClientOptions::for_service_in(&rata, "NAMED").unwrap();
    assert_eq!((co.host.as_str(), co.port), ("localhost", port));
    assert_eq!(co.secret.as_deref(), Some(secret.as_str()));
    assert!(co.tls.is_none());
    let mut c = Client::connect_service_in(&rata, "NAMED").unwrap();
    assert!(c.challenged());
    let info: serde_json::Value = c.request::<()>("info", None).unwrap().content().unwrap();
    assert_eq!(info["server"], "named-test 1.0");
    assert_eq!(info["service"], "NAMED");
    c.close();
    s.stop();

    let far = ClientOptions::for_service_in(&rata, "FAR").unwrap();
    assert_eq!((far.host.as_str(), far.port), ("far.example.com", 7000));

    // Every failure is invalid_argument, with what is wrong.
    let fails = [
        ServerOptions::for_service_in(&rata, "NOPE").unwrap_err(),
        ServerOptions::for_service_in(&rata, "PLAIN").unwrap_err(),
        ServerOptions::for_service_in(&rata, "FAR").unwrap_err(),
        ClientOptions::for_service_in(&rata, "NOPE").unwrap_err(),
        ClientOptions::for_service_in(&rata, "PLAIN").unwrap_err(),
        Client::connect_service_in(&rata, "NOPE").err().unwrap(),
    ];
    for e in &fails {
        assert_eq!(e.code, code::INVALID_ARGUMENT, "{e}");
    }
    assert!(fails[0].message.contains("NOPE"), "{}", fails[0]);
    assert!(fails[1].message.contains("no port"), "{}", fails[1]);
    assert!(fails[4].message.contains("no port"), "{}", fails[4]);
    std::fs::remove_file(rata.config_path()).unwrap();
    let e = ClientOptions::for_service_in(&rata, "NAMED").unwrap_err();
    assert_eq!(e.code, code::INVALID_ARGUMENT, "{e}");
}

#[test]
fn client_options_debug_hides_the_secret() {
    let mut o = ClientOptions::new("h", 1);
    let secret = auth::new_secret();
    o.secret = Some(secret.clone());
    let shown = format!("{o:?}");
    assert!(shown.contains("host: \"h\""), "{shown}");
    assert!(!shown.contains(&secret), "{shown}");
}

// ---------------------------------------------------------------- SharedClient

use super::shared::SharedClient;

fn raw(v: serde_json::Value) -> Box<serde_json::value::RawValue> {
    serde_json::value::to_raw_value(&v).unwrap()
}

#[test]
fn shared_client_many_threads_each_get_their_reply() {
    let s = start(|o| o.workers = 16);
    let c = SharedClient::connect(opts(&s)).unwrap();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..20u64)
            .map(|i| {
                let c = &c;
                scope.spawn(move || {
                    // The first sent is answered last.
                    let ms = (20 - i) * 10;
                    let r = c.request("sleep", &[], Some(&raw(json!(ms)))).unwrap();
                    assert_eq!(r.content::<u64>().unwrap(), ms);
                    let r = c.request("echo", &[], Some(&raw(json!(i)))).unwrap();
                    assert_eq!(r.content::<u64>().unwrap(), i);
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
    });
    // Warnings and ignore work as with Client.
    let r = c.request("history", &[], Some(&raw(json!(100)))).unwrap();
    assert_eq!(r.status, Status::Warn);
    let r = c
        .request("history", &["large_range"], Some(&raw(json!(100))))
        .unwrap();
    assert_eq!(r.status, Status::Ok);
    c.close();
    assert_eq!(c.request("ping", &[], None).unwrap_err().code, "closed");
}

#[test]
fn shared_client_callbacks_cancel_and_unclaimed_replies() {
    let s = start(|_| {});
    let c = SharedClient::connect(opts(&s)).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let t = tx.clone();
    c.request_then("sleep", &[], Some(&raw(json!(200))), move |r| {
        t.send(("slow", r)).unwrap();
    })
    .unwrap();
    let t = tx.clone();
    c.request_then("echo", &[], Some(&raw(json!("fast"))), move |r| {
        t.send(("fast", r)).unwrap();
    })
    .unwrap();
    let (first, r) = rx.recv().unwrap();
    assert_eq!(
        (first, r.unwrap().content::<String>().unwrap()),
        ("fast", "fast".into())
    );
    assert_eq!(rx.recv().unwrap().0, "slow");

    // A cancelled request's reply is dropped: neither its function nor recv sees it.
    let t = tx.clone();
    let id = c
        .request_then("sleep", &[], Some(&raw(json!(100))), move |r| {
            t.send(("cancelled", r)).unwrap();
        })
        .unwrap();
    assert!(c.cancel(&id));
    assert!(!c.cancel(&id));
    std::thread::sleep(Duration::from_millis(300));
    assert!(rx.try_recv().is_err());
    assert_eq!(
        c.recv_timeout(Duration::from_millis(50)).unwrap_err().code,
        code::TIMEOUT
    );

    // Replies to send go to recv, in the order they arrive.
    let slow = raw(json!(150));
    c.send(&Outgoing {
        topic: "sleep",
        id: Some("a"),
        ignore: &[],
        content: Some(&slow),
    })
    .unwrap();
    c.send(&Outgoing {
        topic: "echo",
        id: Some("b"),
        ignore: &[],
        content: None,
    })
    .unwrap();
    assert_eq!(c.recv().unwrap().id.as_deref(), Some("b"));
    assert_eq!(c.recv().unwrap().id.as_deref(), Some("a"));

    // Or to a function, which also hears of the end.
    let (utx, urx) = std::sync::mpsc::channel();
    c.on_unclaimed(move |r| utx.send(r.map(|r| r.id).map_err(|e| e.code)).unwrap());
    c.send(&Outgoing {
        topic: "ping",
        id: Some("p"),
        ignore: &[],
        content: None,
    })
    .unwrap();
    assert_eq!(urx.recv().unwrap(), Ok(Some("p".into())));
    // A request that times out leaves the connection usable.
    let err = c
        .request_timeout(
            "sleep",
            &[],
            Some(&raw(json!(300))),
            Duration::from_millis(50),
        )
        .unwrap_err();
    assert_eq!(err.code, code::TIMEOUT);
    assert_eq!(c.request("ping", &[], None).unwrap().status, Status::Ok);
    s.stop();
    assert_eq!(urx.recv().unwrap(), Err(code::SHUTDOWN.to_string()));
}

#[test]
fn shared_client_end_fails_every_waiter() {
    let s = start(|o| o.workers = 8);
    let c = SharedClient::connect(opts(&s)).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    for _ in 0..5 {
        let t = tx.clone();
        c.request_then("sleep", &[], Some(&raw(json!(2000))), move |r| {
            t.send(r.map(|_| ()).map_err(|e| e.code)).unwrap();
        })
        .unwrap();
    }
    std::thread::sleep(Duration::from_millis(100));
    // Stopping waits for the handlers; the clients hear the abort first.
    let stopper = std::thread::spawn(move || s.stop());
    let ends: Vec<_> = (0..5).map(|_| rx.recv().unwrap().unwrap_err()).collect();
    assert!(ends.iter().all(|e| e == code::SHUTDOWN), "{ends:?}");
    assert_eq!(
        c.request("ping", &[], None).unwrap_err().code,
        code::SHUTDOWN
    );
    assert_eq!(c.recv().unwrap_err().code, code::SHUTDOWN);
    assert!(c.is_closed());
    stopper.join().unwrap();

    // Closing fails the waiters with `closed`.
    let s = start(|_| {});
    let c = SharedClient::connect(opts(&s)).unwrap();
    let t = tx.clone();
    c.request_then("sleep", &[], Some(&raw(json!(1000))), move |r| {
        t.send(r.map(|_| ()).map_err(|e| e.code)).unwrap();
    })
    .unwrap();
    c.close();
    assert_eq!(rx.recv().unwrap(), Err("closed".to_string()));
    c.close(); // again: nothing to do
}

#[test]
fn shared_client_tls_and_secret() {
    let ours = cert();
    let secret = auth::new_secret();
    let s = start(|o| {
        o.tls = Some(ours.server.clone());
        o.secrets = vec![with_secret(&secret)];
        o.workers = 4;
    });
    let mut o = ClientOptions::new("localhost", s.local_addrs()[0].port());
    o.tls = Some(ours.trust.clone());
    o.secret = Some(secret);
    let c = SharedClient::connect(o).unwrap();
    assert!(c.challenged());
    let big = "x".repeat(200_000);
    std::thread::scope(|scope| {
        for i in 0..8u64 {
            let (c, big) = (&c, &big);
            scope.spawn(move || {
                let r = c.request("echo", &[], Some(&raw(json!(big)))).unwrap();
                assert_eq!(r.content::<String>().unwrap().len(), big.len());
                let r = c.request("sleep", &[], Some(&raw(json!(i * 10)))).unwrap();
                assert_eq!(r.content::<u64>().unwrap(), i * 10);
            });
        }
    });
    let st = c.status().unwrap_err();
    assert_eq!(st.code, code::UNKNOWN_TOPIC);
}

/// A server that upgrades one connection, then never reads from it: the
/// client's send buffer fills. Dropping the returned sender lets it go.
fn silent_server() -> (
    u16,
    std::sync::mpsc::Sender<()>,
    std::thread::JoinHandle<()>,
) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let t = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut head = Vec::new();
        let mut b = [0u8; 1024];
        let end = loop {
            if let Some(e) = ws::head_end(&head) {
                break e;
            }
            let n = s.read(&mut b).unwrap();
            head.extend_from_slice(&b[..n]);
        };
        s.write_all(&ws::accept(&head[..end]).unwrap()).unwrap();
        let _ = rx.recv();
    });
    (port, tx, t)
}

#[test]
fn shared_client_never_blocks_on_a_full_send_buffer() {
    use std::time::Instant;
    let (port, release, server) = silent_server();
    let mut o = ClientOptions::new("127.0.0.1", port);
    // Also the time a write may make no progress before the connection ends.
    o.request_timeout = Duration::from_secs(2);
    let c = SharedClient::connect(o).unwrap();
    let big = raw(json!("x".repeat(1 << 20)));
    let (tx, rx) = std::sync::mpsc::channel();
    let started = Instant::now();
    // Far more than the socket buffers hold: every call only queues.
    for _ in 0..32 {
        let tx = tx.clone();
        c.request_then("echo", &[], Some(&big), move |r| {
            tx.send(r.map(|_| ()).unwrap_err()).unwrap();
        })
        .unwrap();
    }
    c.send(&Outgoing {
        topic: "echo",
        id: None,
        ignore: &[],
        content: Some(&big),
    })
    .unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    // A request's own time limit holds while it waits to be written.
    let started = Instant::now();
    let e = c
        .request_timeout("ping", &[], None, Duration::from_millis(200))
        .unwrap_err();
    assert_eq!(e.code, code::TIMEOUT);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );

    // A write that makes no progress for request_timeout ends the
    // connection: every waiting request fails with that one error, and
    // so does every later call.
    let ends: Vec<_> = (0..32)
        .map(|_| rx.recv_timeout(Duration::from_secs(10)).unwrap())
        .collect();
    assert_eq!(ends[0].code, code::TIMEOUT);
    assert!(ends[0].message.contains("sending"), "{}", ends[0].message);
    assert!(ends.iter().all(|e| *e == ends[0]), "{ends:?}");
    assert_eq!(c.request("ping", &[], None).unwrap_err(), ends[0]);
    assert_eq!(c.recv().unwrap_err(), ends[0]);
    let started = Instant::now();
    c.close();
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    drop(release);
    server.join().unwrap();
}

#[test]
fn shared_client_close_waits_a_bounded_time_for_the_queue() {
    use std::time::Instant;
    let (port, release, server) = silent_server();
    let mut o = ClientOptions::new("127.0.0.1", port);
    // Longer than close's 2 seconds. (Even where closing the socket
    // doesn't stop a blocked write, this ends it.)
    o.request_timeout = Duration::from_secs(6);
    let c = SharedClient::connect(o).unwrap();
    let big = raw(json!("x".repeat(1 << 20)));
    for _ in 0..32 {
        c.send(&Outgoing {
            topic: "echo",
            id: None,
            ignore: &[],
            content: Some(&big),
        })
        .unwrap();
    }
    // The server takes nothing: close gives up after its 2 seconds,
    // without waiting for the write timeout.
    let started = Instant::now();
    c.close();
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(1500) && took < Duration::from_secs(10),
        "{took:?}"
    );
    assert_eq!(c.request("ping", &[], None).unwrap_err().code, "closed");
    drop(release);
    server.join().unwrap();
}

#[test]
fn shared_client_keeps_each_threads_order_and_close_flushes() {
    for tls in [false, true] {
        let ours = cert();
        let counted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut t = topics();
        let n = counted.clone();
        t.add("count", move |_| {
            n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Reply::ok()
        })
        .unwrap();
        let o = ServerOptions {
            listen: local(),
            tls: tls.then(|| ours.server.clone()),
            ..ServerOptions::default()
        };
        let s = server::start(o, t).unwrap();
        let mut o = ClientOptions::new("localhost", s.local_addrs()[0].port());
        o.tls = tls.then(|| ours.trust.clone());
        let c = SharedClient::connect(o).unwrap();
        const THREADS: u64 = 8;
        const EACH: u64 = 300;
        std::thread::scope(|scope| {
            for t in 0..THREADS {
                let c = &c;
                scope.spawn(move || {
                    for i in 0..EACH {
                        let content = raw(
                            json!({"t": t, "i": i, "pad": "y".repeat((i % 7) as usize * 1000)}),
                        );
                        c.send(&Outgoing {
                            topic: "echo",
                            id: None,
                            ignore: &[],
                            content: Some(&content),
                        })
                        .unwrap();
                    }
                });
            }
        });
        // The server answers in the order it reads: each thread's requests
        // arrived in the order that thread sent them.
        let mut next = vec![0u64; THREADS as usize];
        for _ in 0..THREADS * EACH {
            let v: serde_json::Value = c.recv().unwrap().content().unwrap();
            let (t, i) = (v["t"].as_u64().unwrap() as usize, v["i"].as_u64().unwrap());
            assert_eq!(i, next[t], "tls {tls}: thread {t}");
            next[t] += 1;
        }
        // What was queued before close goes out before the close.
        for _ in 0..1000 {
            c.send(&Outgoing {
                topic: "count",
                id: None,
                ignore: &[],
                content: None,
            })
            .unwrap();
        }
        c.close();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while counted.load(std::sync::atomic::Ordering::SeqCst) < 1000 {
            assert!(
                std::time::Instant::now() < deadline,
                "tls {tls}: {counted:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        s.stop();
    }
}

#[test]
fn shared_client_close_is_quick_and_works_from_a_reply_function() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::time::Instant;
    for tls in [false, true] {
        let ours = cert();
        let counted = Arc::new(AtomicUsize::new(0));
        let mut t = topics();
        let n = counted.clone();
        t.add("count", move |_| {
            n.fetch_add(1, SeqCst);
            Reply::ok()
        })
        .unwrap();
        let o = ServerOptions {
            listen: local(),
            tls: tls.then(|| ours.server.clone()),
            ..ServerOptions::default()
        };
        let s = server::start(o, t).unwrap();
        let connect = || {
            let mut o = ClientOptions::new("localhost", s.local_addrs()[0].port());
            o.tls = tls.then(|| ours.trust.clone());
            SharedClient::connect(o).unwrap()
        };

        // The server answers the close and closes its side at once, so
        // closing takes far less than its 2 seconds.
        let c = connect();
        assert_eq!(c.request("ping", &[], None).unwrap().status, Status::Ok);
        let started = Instant::now();
        c.close();
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "tls {tls}: {:?}",
            started.elapsed()
        );

        // Closing from a reply's function, on the client's own thread:
        // what was queued before still goes out, and the thread finishes
        // the close by itself.
        let c = Arc::new(connect());
        let (tx, rx) = std::sync::mpsc::channel();
        let inside = c.clone();
        c.request_then("echo", &[], Some(&raw(json!(1))), move |r| {
            for _ in 0..10 {
                inside
                    .send(&Outgoing {
                        topic: "count",
                        id: None,
                        ignore: &[],
                        content: None,
                    })
                    .unwrap();
            }
            inside.close();
            let later = inside.request_then("ping", &[], None, |_| {});
            tx.send((r.is_ok(), later.unwrap_err().code)).unwrap();
        })
        .unwrap();
        let got = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(got, (true, "closed".to_string()), "tls {tls}");
        let deadline = Instant::now() + Duration::from_secs(5);
        while counted.load(SeqCst) < 10 {
            assert!(Instant::now() < deadline, "tls {tls}: {counted:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
        let started = Instant::now();
        c.close();
        assert!(c.is_closed());
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "tls {tls}: {:?}",
            started.elapsed()
        );
        s.stop();
    }
}

#[test]
fn shared_client_answers_pings_and_hears_the_servers_close() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut input = Vec::new();
        let mut b = [0u8; 1024];
        let end = loop {
            if let Some(e) = ws::head_end(&input) {
                break e;
            }
            let n = s.read(&mut b).unwrap();
            input.extend_from_slice(&b[..n]);
        };
        s.write_all(&ws::accept(&input[..end]).unwrap()).unwrap();
        input.drain(..end);
        let next_frame = |s: &mut TcpStream, input: &mut Vec<u8>| loop {
            if let Some(f) = ws::decode(input, true, 1 << 20).unwrap() {
                let frame = (f.op, input[f.payload].to_vec());
                input.drain(..f.len);
                break frame;
            }
            let mut b = [0u8; 1024];
            let n = s.read(&mut b).unwrap();
            assert!(n > 0, "the client closed");
            input.extend_from_slice(&b[..n]);
        };
        // The request first, so the client is waiting for a reply.
        assert_eq!(next_frame(&mut s, &mut input).0, op::TEXT);
        let mut out = Vec::new();
        ws::encode(&mut out, op::PING, b"hi", None);
        s.write_all(&out).unwrap();
        // The client answers with a pong, masked.
        let pong = next_frame(&mut s, &mut input);
        out.clear();
        ws::encode(&mut out, op::CLOSE, &ws::close_payload(1001, "bye"), None);
        s.write_all(&out).unwrap();
        pong
    });
    let c = SharedClient::connect(ClientOptions::new("127.0.0.1", port)).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    c.request_then("sleep", &[], Some(&raw(json!(10_000))), move |r| {
        tx.send(r.unwrap_err()).unwrap();
    })
    .unwrap();
    assert_eq!(server.join().unwrap(), (op::PONG, b"hi".to_vec()));
    let e = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(e.code, "closed");
    assert!(
        e.message.contains("1001") && e.message.contains("bye"),
        "{e}"
    );
    assert!(c.is_closed());
}
