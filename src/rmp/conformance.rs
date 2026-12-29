//! The RMP conformance suite: scripted exchanges every server must pass,
//! and the server that clients are tested against.
//!
//! The scripts are in `dev/conformance/cases/*.json`; their format and the
//! topics a server under test must offer are in `dev/conformance/README.md`.
//! [`run`] plays them against any server over TCP, so implementations in
//! other languages are tested by the same code (`rmp conformance`).

use super::auth;
use super::server::{self, Reply, ServerHandle, ServerOptions, Topics};
use super::ws::{self, op};
use serde::Deserialize;
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

/// The secret the conformance server accepts (the test vector in
/// `docs/reference/rmp-protocol.md`).
pub const SECRET: &str = "rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

/// The conformance server's `max_message`.
pub const MAX_MESSAGE: usize = 65536;
/// The conformance server's `max_inflight`.
pub const MAX_INFLIGHT: usize = 4;
/// The conformance server's handshake timeout.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(2);

/// The case files (`dev/conformance/cases/*.json`): name and text.
pub const CASE_FILES: [(&str, &str); 4] = [
    (
        "requests.json",
        include_str!("../../dev/conformance/cases/requests.json"),
    ),
    (
        "errors.json",
        include_str!("../../dev/conformance/cases/errors.json"),
    ),
    (
        "framing.json",
        include_str!("../../dev/conformance/cases/framing.json"),
    ),
    (
        "auth.json",
        include_str!("../../dev/conformance/cases/auth.json"),
    ),
];

/// How long any one expectation may wait.
const WAIT: Duration = Duration::from_secs(10);

/// One scripted exchange.
#[derive(Deserialize, Debug, Clone)]
pub struct Case {
    /// A unique name.
    pub name: String,
    /// What it checks.
    pub description: String,
    /// `open` (no secret) or `secret` (the conformance secret required).
    pub server: String,
    /// A custom upgrade to check, instead of steps.
    #[serde(default)]
    pub upgrade: Option<Upgrade>,
    /// What to send and expect, in order.
    #[serde(default)]
    pub steps: Vec<Value>,
}

/// A custom upgrade request and the HTTP status it must get.
#[derive(Deserialize, Debug, Clone)]
pub struct Upgrade {
    /// The subprotocol to offer; `null` offers none.
    #[serde(default = "default_subprotocol")]
    pub subprotocol: Option<String>,
    /// Send a plain HTTP request instead of an upgrade.
    #[serde(default)]
    pub plain_http: bool,
    /// Header lines to add to the upgrade request, such as
    /// `"Rmp-Node-Want: primary"`.
    #[serde(default)]
    pub headers: Vec<String>,
    /// The HTTP status expected.
    pub expect_status: u16,
}

fn default_subprotocol() -> Option<String> {
    Some(super::msg::SUBPROTOCOL.to_string())
}

/// Every case, from the embedded scripts.
pub fn cases() -> Vec<Case> {
    let mut all = Vec::new();
    for (file, text) in CASE_FILES {
        let cs: Vec<Case> = serde_json::from_str(text).unwrap_or_else(|e| panic!("{file}: {e}"));
        all.extend(cs);
    }
    all
}

/// Where the servers under test listen.
#[derive(Debug, Clone, Copy)]
pub struct Target {
    /// The server that accepts no secret.
    pub open: SocketAddr,
    /// The server that requires the conformance secret, if tested.
    pub secret: Option<SocketAddr>,
}

/// The result of one case.
#[derive(Debug)]
pub struct Outcome {
    /// The case's name.
    pub name: String,
    /// `None` if skipped, else whether it passed (with why not).
    pub result: Option<Result<(), String>>,
}

/// Run every case (or those whose name contains `filter`) against `target`.
pub fn run(target: Target, filter: Option<&str>) -> Vec<Outcome> {
    cases()
        .into_iter()
        .filter(|c| filter.is_none_or(|f| c.name.contains(f)))
        .map(|c| {
            let addr = if c.server == "secret" {
                target.secret
            } else {
                Some(target.open)
            };
            Outcome {
                name: c.name.clone(),
                result: addr.map(|a| run_case(&c, a)),
            }
        })
        .collect()
}

// ---------------------------------------------------------------- matching

/// Whether `actual` matches `pattern`: objects match when every key of the
/// pattern matches (`"$absent"` requires the key to be missing), arrays
/// element by element, `"$any"` anything, `"$string"` any string,
/// `"$string22"` a string of 22 characters, `"$array"` any array, and
/// anything else only itself.
pub fn matches(pattern: &Value, actual: Option<&Value>) -> Result<(), String> {
    match (pattern, actual) {
        (Value::String(s), a) if s == "$absent" => match a {
            None => Ok(()),
            Some(v) => Err(format!("expected nothing, got {v}")),
        },
        (_, None) => Err(format!("missing (expected {pattern})")),
        (Value::String(s), Some(_)) if s == "$any" => Ok(()),
        (Value::String(s), Some(Value::String(_))) if s == "$string" => Ok(()),
        (Value::String(s), Some(Value::String(v))) if s == "$string22" => {
            if v.chars().count() == 22 {
                Ok(())
            } else {
                Err(format!("expected 22 characters, got {v:?}"))
            }
        }
        (Value::String(s), Some(Value::Array(_))) if s == "$array" => Ok(()),
        (Value::Object(p), Some(Value::Object(a))) => {
            for (k, pv) in p {
                matches(pv, a.get(k)).map_err(|e| format!("{k}: {e}"))?;
            }
            Ok(())
        }
        (Value::Array(p), Some(Value::Array(a))) => {
            if p.len() != a.len() {
                return Err(format!(
                    "expected {} entries, got {}: {}",
                    p.len(),
                    a.len(),
                    Value::Array(a.clone())
                ));
            }
            for (i, (pv, av)) in p.iter().zip(a).enumerate() {
                matches(pv, Some(av)).map_err(|e| format!("[{i}]: {e}"))?;
            }
            Ok(())
        }
        (p, Some(a)) if p == a => Ok(()),
        (p, Some(a)) => Err(format!("expected {p}, got {a}")),
    }
}

// ---------------------------------------------------------------- the wire

struct Conn {
    s: TcpStream,
    buf: Vec<u8>,
    nonce: Option<String>,
}

impl Conn {
    fn open(addr: SocketAddr) -> Result<Conn, String> {
        let s =
            TcpStream::connect_timeout(&addr, WAIT).map_err(|e| format!("connect {addr}: {e}"))?;
        let _ = s.set_nodelay(true);
        s.set_read_timeout(Some(WAIT)).map_err(|e| e.to_string())?;
        Ok(Conn {
            s,
            buf: Vec::new(),
            nonce: None,
        })
    }

    fn fill(&mut self) -> Result<usize, String> {
        let mut chunk = [0u8; 65536];
        match self.s.read(&mut chunk) {
            Ok(n) => {
                self.buf.extend_from_slice(&chunk[..n]);
                Ok(n)
            }
            Err(e) => Err(format!("reading: {e}")),
        }
    }

    /// Send a request head; return the response's status and leave what
    /// follows in the buffer.
    fn http(&mut self, request: &[u8]) -> Result<u16, String> {
        self.s.write_all(request).map_err(|e| e.to_string())?;
        let end = loop {
            if let Some(e) = ws::head_end(&self.buf) {
                break e;
            }
            if self.fill()? == 0 {
                return Err("the server closed the connection during the upgrade".into());
            }
        };
        let head = String::from_utf8_lossy(&self.buf[..end]).to_string();
        self.buf.drain(..end);
        head.split_whitespace()
            .nth(1)
            .and_then(|c| c.parse().ok())
            .ok_or_else(|| format!("bad response: {head}"))
    }

    fn upgrade(&mut self) -> Result<(), String> {
        let key = "dGhlIHNhbXBsZSBub25jZQ==";
        match self.http(&ws::request("localhost", key))? {
            101 => Ok(()),
            n => Err(format!("upgrade refused with HTTP {n}")),
        }
    }

    fn send_frame(
        &mut self,
        opcode: u8,
        payload: &[u8],
        fin: bool,
        mask: bool,
    ) -> Result<(), String> {
        let mut f = Vec::new();
        ws::encode(
            &mut f,
            opcode,
            payload,
            mask.then_some([0x5a, 0x17, 0xc3, 0x09]),
        );
        if !fin {
            f[0] &= 0x7f;
        }
        self.s.write_all(&f).map_err(|e| format!("sending: {e}"))
    }

    /// The next frame, as (opcode, payload); `None` at end of stream.
    fn frame(&mut self) -> Result<Option<(u8, Vec<u8>)>, String> {
        loop {
            match ws::decode(&mut self.buf, false, 1 << 26) {
                Ok(Some(f)) => {
                    let p = self.buf[f.payload.clone()].to_vec();
                    self.buf.drain(..f.len);
                    return Ok(Some((f.op, p)));
                }
                Ok(None) => {}
                Err(e) => return Err(format!("bad frame from the server: {e:?}")),
            }
            if self.fill()? == 0 {
                return Ok(None);
            }
        }
    }

    /// The next message (skipping pings, which a server may send any time).
    fn message(&mut self) -> Result<Value, String> {
        loop {
            match self.frame()? {
                None => return Err("the connection closed".into()),
                Some((op::TEXT, p)) => {
                    let v: Value = serde_json::from_slice(&p)
                        .map_err(|e| format!("not JSON from the server: {e}"))?;
                    if v.get("type").and_then(Value::as_str) == Some("challenge") {
                        self.nonce = v.get("nonce").and_then(Value::as_str).map(str::to_string);
                    }
                    return Ok(v);
                }
                Some((op::PING, _)) => {}
                Some((op::CLOSE, p)) => {
                    return Err(format!(
                        "the server closed the connection ({:?})",
                        ws::close_code(&p)
                    ));
                }
                Some((o, _)) => return Err(format!("unexpected frame opcode {o}")),
            }
        }
    }
}

fn step(c: &mut Conn, s: &Value) -> Result<(), String> {
    let obj = s.as_object().ok_or("a step must be an object")?;
    let (kind, arg) = obj.iter().next().ok_or("an empty step")?;
    match kind.as_str() {
        "send" => c.send_frame(op::TEXT, arg.to_string().as_bytes(), true, true),
        "send_text" => c.send_frame(
            op::TEXT,
            arg.as_str().ok_or("send_text takes a string")?.as_bytes(),
            true,
            true,
        ),
        "send_text_repeat" => {
            let text = arg["text"].as_str().ok_or("send_text_repeat needs text")?;
            let n = arg["count"]
                .as_u64()
                .ok_or("send_text_repeat needs count")? as usize;
            c.send_frame(op::TEXT, text.repeat(n).as_bytes(), true, true)
        }
        "send_frame" => {
            let opcode = arg["opcode"].as_u64().ok_or("send_frame needs opcode")? as u8;
            let mut payload = match arg.get("close_code").and_then(Value::as_u64) {
                Some(code) => (code as u16).to_be_bytes().to_vec(),
                None => Vec::new(),
            };
            payload.extend_from_slice(
                arg.get("payload")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .as_bytes(),
            );
            let fin = arg.get("fin").and_then(Value::as_bool).unwrap_or(true);
            let mask = arg.get("mask").and_then(Value::as_bool).unwrap_or(true);
            c.send_frame(opcode, &payload, fin, mask)
        }
        "send_response" => {
            let nonce = c.nonce.clone().ok_or("no challenge to respond to")?;
            let proof = if arg == "wrong" {
                auth::proof(&auth::new_secret(), &nonce)
            } else {
                auth::proof(SECRET, &nonce)
            };
            let mut m = Vec::new();
            super::msg::write_response(&mut m, &proof);
            c.send_frame(op::TEXT, &m, true, true)
        }
        "expect" => {
            let got = c.message()?;
            matches(arg, Some(&got)).map_err(|e| format!("{e}\n    in {got}"))
        }
        "expect_any_order" => {
            let mut want: Vec<&Value> = arg
                .as_array()
                .ok_or("expect_any_order takes a list")?
                .iter()
                .collect();
            while !want.is_empty() {
                let got = c.message()?;
                match want.iter().position(|p| matches(p, Some(&got)).is_ok()) {
                    Some(i) => {
                        want.remove(i);
                    }
                    None => return Err(format!("unexpected message {got}")),
                }
            }
            Ok(())
        }
        "expect_pong" => loop {
            match c.frame()? {
                Some((op::PONG, p)) if p == arg.as_str().unwrap_or("").as_bytes() => return Ok(()),
                Some((op::PONG, p)) => {
                    return Err(format!("pong carries {:?}", String::from_utf8_lossy(&p)));
                }
                Some((op::PING, _)) => {}
                other => return Err(format!("expected a pong, got {other:?}")),
            }
        },
        "expect_close" => {
            let want = arg.as_u64().ok_or("expect_close takes a code")? as u16;
            loop {
                match c.frame()? {
                    Some((op::CLOSE, p)) => {
                        let got = ws::close_code(&p);
                        return if got == Some(want) {
                            Ok(())
                        } else {
                            Err(format!("expected close {want}, got {got:?}"))
                        };
                    }
                    Some((op::PING, _)) => {}
                    Some((op::TEXT, p)) => {
                        return Err(format!(
                            "expected close {want}, got {}",
                            String::from_utf8_lossy(&p)
                        ));
                    }
                    None => {
                        return Err(format!(
                            "expected close {want}, but the connection just ended"
                        ));
                    }
                    Some((o, _)) => return Err(format!("expected close {want}, got opcode {o}")),
                }
            }
        }
        other => Err(format!("unknown step {other}")),
    }
}

/// Run one case against the server at `addr`.
pub fn run_case(case: &Case, addr: SocketAddr) -> Result<(), String> {
    let mut c = Conn::open(addr)?;
    if let Some(u) = &case.upgrade {
        let req = if u.plain_http {
            b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n".to_vec()
        } else {
            let mut r = String::from_utf8(ws::request("localhost", "dGhlIHNhbXBsZSBub25jZQ=="))
                .expect("ASCII");
            r = r.replace("Sec-WebSocket-Protocol: rmp.1+json\r\n", "");
            if let Some(p) = &u.subprotocol {
                r = r.replace(
                    "\r\n\r\n",
                    &format!("\r\nSec-WebSocket-Protocol: {p}\r\n\r\n"),
                );
            }
            for h in &u.headers {
                r = r.replace("\r\n\r\n", &format!("\r\n{h}\r\n\r\n"));
            }
            r.into_bytes()
        };
        let got = c.http(&req)?;
        return if got == u.expect_status {
            Ok(())
        } else {
            Err(format!("expected HTTP {}, got {got}", u.expect_status))
        };
    }
    c.upgrade()?;
    let started = Instant::now();
    for (i, s) in case.steps.iter().enumerate() {
        step(&mut c, s).map_err(|e| format!("step {} ({s}): {e}", i + 1))?;
        if started.elapsed() > WAIT * 3 {
            return Err("took too long".into());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- server

/// The topics every server under test must offer (see
/// `dev/conformance/README.md`).
pub fn topics() -> Topics {
    let mut t = Topics::new();
    t.add("echo", |req| match req.content_raw() {
        Some(c) => Reply::raw(c.get().as_bytes().to_vec()),
        None => Reply::ok(),
    })
    .expect("valid topic");
    t.add("warn", |req| {
        let mut checks = req.checks();
        if req.content::<String>().ok().as_deref() == Some("error") {
            checks.error("e1", "error one");
        }
        checks.warn("w1", "warning one");
        match checks.finish() {
            Ok(()) => Reply::json(&"done"),
            Err(r) => r,
        }
    })
    .expect("valid topic");
    t.add_slow("slow", |req| {
        let ms: u64 = req.content().unwrap_or(0);
        std::thread::sleep(Duration::from_millis(ms.min(10_000)));
        Reply::json(&ms)
    })
    .expect("valid topic");
    t.add("fail", |_| panic!("the fail topic always fails"))
        .expect("valid topic");
    t
}

/// Options for a conformance server on `addr`, with the conformance secret
/// if `secret`.
pub fn server_options(addr: SocketAddr, secret: bool) -> ServerOptions {
    ServerOptions {
        service: if secret {
            "CONFORMANCE_SECRET"
        } else {
            "CONFORMANCE"
        }
        .into(),
        server: format!("rata {} (conformance)", env!("CARGO_PKG_VERSION")),
        listen: vec![addr],
        secrets: if secret {
            vec![auth::Secret::new("conformance.secret", SECRET).expect("valid")]
        } else {
            Vec::new()
        },
        max_message: MAX_MESSAGE,
        max_inflight: MAX_INFLIGHT,
        handshake_timeout: HANDSHAKE_TIMEOUT,
        ..ServerOptions::default()
    }
}

/// The `status` the open conformance server answers, for testing clients'
/// status helpers. It is not a conformance topic: servers under test need
/// not offer it.
pub fn client_test_status() -> super::status::ServiceStatus {
    super::status::ServiceStatus::warn("conformance server status").field("answer", 42)
}

/// Start the conformance servers: one open on `open`, one requiring the
/// conformance secret on `secret`. The open one also answers `status`
/// ([`client_test_status`]).
pub fn serve(
    open: SocketAddr,
    secret: SocketAddr,
) -> std::io::Result<(ServerHandle, ServerHandle)> {
    let mut t = topics();
    t.add_status(client_test_status).expect("valid topic");
    let a = server::start(server_options(open, false), t)?;
    let b = server::start(server_options(secret, true), topics())?;
    Ok((a, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_server_passes_every_case() {
        let local: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let (open, secret) = serve(local, local).unwrap();
        let target = Target {
            open: open.local_addrs()[0],
            secret: Some(secret.local_addrs()[0]),
        };
        let failed: Vec<String> = run(target, None)
            .into_iter()
            .filter_map(|o| match o.result {
                Some(Ok(())) => None,
                Some(Err(e)) => Some(format!("{}: {e}", o.name)),
                None => Some(format!("{}: skipped", o.name)),
            })
            .collect();
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    #[test]
    fn a_wrong_expectation_fails() {
        let local: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let (open, _secret) = serve(local, local).unwrap();
        let mut case = cases()
            .into_iter()
            .find(|c| c.name == "unknown_topic")
            .unwrap();
        case.steps[1] = serde_json::json!({"expect": {"type": "reply", "status": "ok"}});
        let err = run_case(&case, open.local_addrs()[0]).unwrap_err();
        assert!(
            err.contains("status: expected \"ok\", got \"error\""),
            "{err}"
        );
        let mut case = cases()
            .into_iter()
            .find(|c| c.name == "invalid_json")
            .unwrap();
        case.steps[2] = serde_json::json!({"expect_close": 1000});
        assert!(
            run_case(&case, open.local_addrs()[0])
                .unwrap_err()
                .contains("expected close 1000, got Some(1007)")
        );
    }

    #[test]
    fn case_names_are_unique() {
        let mut names: Vec<String> = cases().into_iter().map(|c| c.name).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n);
        assert!(n >= 30, "{n}");
    }

    #[test]
    fn matching_rules() {
        use serde_json::json;
        let v = json!({"a": 1, "b": "x", "c": [1, {"d": true}]});
        assert!(matches(&json!({"a": 1}), Some(&v)).is_ok());
        assert!(
            matches(
                &json!({"z": "$absent", "b": "$string", "c": [1, {"d": "$any"}]}),
                Some(&v)
            )
            .is_ok()
        );
        assert!(matches(&json!({"a": 2}), Some(&v)).is_err());
        assert!(matches(&json!({"a": "$absent"}), Some(&v)).is_err());
        assert!(matches(&json!({"c": [1]}), Some(&v)).is_err());
        assert!(matches(&json!("$string22"), Some(&json!("ZGVmZ2hpamtsbW5vcHFycw"))).is_ok());
    }
}
