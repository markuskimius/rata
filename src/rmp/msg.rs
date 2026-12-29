//! RMP messages: parsing the envelope and writing each message type.
//!
//! See `docs/reference/rmp-protocol.md`. Parsing reads the envelope fields and keeps `content`
//! (and the issue lists) as raw JSON, parsed only when asked for. Writing
//! goes straight into a byte buffer, fields in the documented order.

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::borrow::Cow;

/// The WebSocket subprotocol for RMP version 1 with JSON encoding.
pub const SUBPROTOCOL: &str = "rmp.1+json";

/// The default RMP port.
pub const DEFAULT_PORT: u16 = 7767;

/// The longest topic name or id, in bytes.
pub const MAX_NAME: usize = 128;

/// Message types.
pub mod kind {
    /// Server to client: prove you hold a secret.
    pub const CHALLENGE: &str = "challenge";
    /// Client to server: the proof.
    pub const RESPONSE: &str = "response";
    /// Client to server: ask for something on a topic.
    pub const REQUEST: &str = "request";
    /// Server to client: the answer to a request.
    pub const REPLY: &str = "reply";
    /// Server to client: a fatal problem; the connection closes next.
    pub const ABORT: &str = "abort";
}

/// The built-in error codes (`docs/reference/rmp-protocol.md`, "Error codes").
pub mod code {
    /// A required field is missing or has the wrong type.
    pub const INVALID_MESSAGE: &str = "invalid_message";
    /// The service has no such topic.
    pub const UNKNOWN_TOPIC: &str = "unknown_topic";
    /// `content` doesn't fit the topic.
    pub const INVALID_CONTENT: &str = "invalid_content";
    /// Too many requests are waiting on the connection.
    pub const BUSY: &str = "busy";
    /// The handler failed unexpectedly.
    pub const HANDLER_FAILED: &str = "handler_failed";
    /// The service requires a secret and no response was sent.
    pub const AUTH_REQUIRED: &str = "auth_required";
    /// The response matches no secret.
    pub const AUTH_INVALID: &str = "auth_invalid";
    /// A frame isn't valid JSON.
    pub const INVALID_JSON: &str = "invalid_json";
    /// A message has an unknown `type`.
    pub const UNKNOWN_TYPE: &str = "unknown_type";
    /// A message is larger than `max_message`.
    pub const TOO_LARGE: &str = "too_large";
    /// The service is stopping.
    pub const SHUTDOWN: &str = "shutdown";
    /// In a cluster: the topic is served only on the PRIMARY node, and
    /// this node isn't it; or the node left PRIMARY (an `abort`).
    pub const NOT_PRIMARY: &str = "not_primary";
    /// Client library, in a cluster: no node serves the service as the
    /// primary.
    pub const NO_PRIMARY: &str = "no_primary";
    /// Client library: the connection couldn't be made.
    pub const CONNECT_FAILED: &str = "connect_failed";
    /// Client library: the server's certificate isn't trusted.
    pub const UNTRUSTED_CERT: &str = "untrusted_cert";
    /// Client library: the certificate doesn't name the host.
    pub const CERT_NAME: &str = "cert_name";
    /// Client library: no reply in time.
    pub const TIMEOUT: &str = "timeout";
    /// Client library: one end uses TLS and the other doesn't.
    pub const TLS_MISMATCH: &str = "tls_mismatch";
    /// Client library: a `status` reply's content has no valid `level`.
    pub const INVALID_STATUS: &str = "invalid_status";
    /// Library: a bad argument or setting, such as a service that isn't
    /// configured or a `.secret` file that can't be read.
    pub const INVALID_ARGUMENT: &str = "invalid_argument";
}

/// The envelope of any message. Strings are borrowed from the buffer when
/// they have no escapes.
#[derive(Deserialize, Debug)]
pub struct Envelope<'a> {
    /// The message type.
    #[serde(rename = "type", borrow)]
    pub kind: Cow<'a, str>,
    /// `request`, `reply`: the topic.
    #[serde(borrow, default)]
    pub topic: Option<Cow<'a, str>>,
    /// `request`, `reply`: the client's id.
    #[serde(borrow, default)]
    pub id: Option<Cow<'a, str>>,
    /// `request`: warning codes to ignore.
    #[serde(borrow, default)]
    pub ignore: Option<Vec<Cow<'a, str>>>,
    /// `reply`: `ok`, `warn`, or `error`.
    #[serde(borrow, default)]
    pub status: Option<Cow<'a, str>>,
    /// `challenge`: the nonce.
    #[serde(borrow, default)]
    pub nonce: Option<Cow<'a, str>>,
    /// `response`: the proof.
    #[serde(borrow, default)]
    pub proof: Option<Cow<'a, str>>,
    /// `reply`: the issues.
    #[serde(borrow, default)]
    pub error: Option<&'a RawValue>,
    /// `abort`: the reasons.
    #[serde(borrow, default)]
    pub abort: Option<&'a RawValue>,
    /// The payload, unparsed.
    #[serde(borrow, default)]
    pub content: Option<&'a RawValue>,
}

/// Why a frame couldn't be read as a message.
#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    /// Not JSON at all.
    Json(String),
    /// JSON, but not an object with a string `type`, or a field of the
    /// wrong type. Carries what could still be read, for the error reply.
    Shape {
        /// The `type`, if it was a string.
        kind: Option<String>,
        /// The `topic`, if it was a string.
        topic: Option<String>,
        /// The `id`, if it was a string.
        id: Option<String>,
        /// What was wrong.
        message: String,
    },
}

/// Parse a message's envelope.
pub fn parse(bytes: &[u8]) -> Result<Envelope<'_>, ParseError> {
    match serde_json::from_slice::<Envelope>(bytes) {
        Ok(env) => Ok(env),
        Err(e) if e.is_syntax() || e.is_eof() => Err(ParseError::Json(e.to_string())),
        Err(e) => {
            // Valid JSON with a field of the wrong type: recover what we can.
            let v: serde_json::Value =
                serde_json::from_slice(bytes).map_err(|e| ParseError::Json(e.to_string()))?;
            let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
            Err(ParseError::Shape {
                kind: s("type"),
                topic: s("topic"),
                id: s("id"),
                message: e.to_string(),
            })
        }
    }
}

/// Whether `s` is a valid topic name: letters, digits, and `_`, 1 to 128
/// bytes.
pub fn valid_topic(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_NAME
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// A reply's `status`, and an issue's `level`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Carried out.
    Ok,
    /// Not carried out because of warnings; may be resubmitted with `ignore`.
    Warn,
    /// Not carried out.
    Error,
}

impl Status {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Warn => "warn",
            Status::Error => "error",
        }
    }

    /// Parse a wire name.
    pub fn parse(s: &str) -> Option<Status> {
        match s {
            "ok" => Some(Status::Ok),
            "warn" => Some(Status::Warn),
            "error" => Some(Status::Error),
            _ => None,
        }
    }
}

impl std::fmt::Display for Status {
    /// The wire name (honoring width and alignment, as in `{:<5}`).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(self.as_str())
    }
}

/// An issue's level: only `warn` or `error`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Can be ignored with `ignore`.
    Warn,
    /// Can't be ignored.
    Error,
}

impl Level {
    /// The wire name: `warn` or `error`.
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Warn => "warn",
            Level::Error => "error",
        }
    }

    /// Parse a wire name.
    pub fn parse(s: &str) -> Option<Level> {
        match s {
            "warn" => Some(Level::Warn),
            "error" => Some(Level::Error),
            _ => None,
        }
    }
}

impl std::fmt::Display for Level {
    /// The wire name (honoring width and alignment, as in `{:<5}`).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(self.as_str())
    }
}

impl From<Level> for Status {
    /// The reply status an issue at this level gives.
    fn from(l: Level) -> Status {
        match l {
            Level::Warn => Status::Warn,
            Level::Error => Status::Error,
        }
    }
}

/// One entry of a reply's `error` list.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Issue {
    /// `warn` or `error`.
    pub level: Level,
    /// A stable identifier.
    pub code: String,
    /// A description for people.
    pub message: String,
    /// More information.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<serde_json::Value>,
}

impl Issue {
    /// An issue without detail.
    pub fn new(level: Level, code: impl Into<String>, message: impl Into<String>) -> Issue {
        Issue {
            level,
            code: code.into(),
            message: message.into(),
            detail: None,
        }
    }

    /// An `error`-level issue.
    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Issue {
        Issue::new(Level::Error, code, message)
    }

    /// A `warn`-level issue.
    pub fn warn(code: impl Into<String>, message: impl Into<String>) -> Issue {
        Issue::new(Level::Warn, code, message)
    }

    /// The issue with `detail`: more information, as any JSON value, such
    /// as `Issue::error("unknown_symbol", "no price").with_detail(json!({"symbol": "XYZ"}))`.
    /// A value that isn't serializable becomes `null`.
    pub fn with_detail(mut self, detail: impl Serialize) -> Issue {
        self.detail = Some(serde_json::to_value(detail).unwrap_or(serde_json::Value::Null));
        self
    }
}

/// One entry of an `abort`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AbortReason {
    /// A stable identifier.
    pub code: String,
    /// A description for people.
    pub message: String,
}

// ---------------------------------------------------------------- writing

/// Append `s` as a JSON string.
pub fn write_str(out: &mut Vec<u8>, s: &str) {
    if s.bytes().all(|b| b >= 0x20 && b != b'"' && b != b'\\') {
        out.push(b'"');
        out.extend_from_slice(s.as_bytes());
        out.push(b'"');
    } else {
        serde_json::to_writer(&mut *out, s).expect("writing to a Vec cannot fail");
    }
}

fn field(out: &mut Vec<u8>, name: &str) {
    out.extend_from_slice(b",\"");
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(b"\":");
}

fn start(out: &mut Vec<u8>, kind: &str) {
    out.extend_from_slice(b"{\"type\":\"");
    out.extend_from_slice(kind.as_bytes());
    out.push(b'"');
}

/// `{"type":"challenge","nonce":…}`
pub fn write_challenge(out: &mut Vec<u8>, nonce: &str) {
    start(out, kind::CHALLENGE);
    field(out, "nonce");
    write_str(out, nonce);
    out.push(b'}');
}

/// `{"type":"response","proof":…}`
pub fn write_response(out: &mut Vec<u8>, proof: &str) {
    start(out, kind::RESPONSE);
    field(out, "proof");
    write_str(out, proof);
    out.push(b'}');
}

/// A request. `content` must be valid JSON.
pub fn write_request(
    out: &mut Vec<u8>,
    topic: &str,
    id: Option<&str>,
    ignore: &[&str],
    content: Option<&[u8]>,
) {
    start(out, kind::REQUEST);
    field(out, "topic");
    write_str(out, topic);
    if let Some(id) = id {
        field(out, "id");
        write_str(out, id);
    }
    if !ignore.is_empty() {
        field(out, "ignore");
        out.push(b'[');
        for (i, c) in ignore.iter().enumerate() {
            if i > 0 {
                out.push(b',');
            }
            write_str(out, c);
        }
        out.push(b']');
    }
    if let Some(c) = content {
        field(out, "content");
        out.extend_from_slice(c);
    }
    out.push(b'}');
}

fn reply_head(out: &mut Vec<u8>, topic: Option<&str>, id: Option<&str>, status: Status) {
    start(out, kind::REPLY);
    if let Some(t) = topic {
        field(out, "topic");
        write_str(out, t);
    }
    if let Some(id) = id {
        field(out, "id");
        write_str(out, id);
    }
    field(out, "status");
    out.push(b'"');
    out.extend_from_slice(status.as_str().as_bytes());
    out.push(b'"');
}

/// An `ok` reply. `content` must be valid JSON.
pub fn write_reply_ok(
    out: &mut Vec<u8>,
    topic: Option<&str>,
    id: Option<&str>,
    content: Option<&[u8]>,
) {
    reply_head(out, topic, id, Status::Ok);
    if let Some(c) = content {
        field(out, "content");
        out.extend_from_slice(c);
    }
    out.push(b'}');
}

/// A `warn` or `error` reply. Its status is the worst level among
/// `issues`, which must not be empty; errors are listed first.
pub fn write_reply_issues(
    out: &mut Vec<u8>,
    topic: Option<&str>,
    id: Option<&str>,
    issues: &[Issue],
) {
    debug_assert!(!issues.is_empty());
    let status = if issues.iter().any(|i| i.level == Level::Error) {
        Status::Error
    } else {
        Status::Warn
    };
    reply_head(out, topic, id, status);
    field(out, "error");
    let mut sorted: Vec<&Issue> = issues.iter().collect();
    sorted.sort_by_key(|i| std::cmp::Reverse(i.level));
    serde_json::to_writer(&mut *out, &sorted).expect("writing to a Vec cannot fail");
    out.push(b'}');
}

/// `{"type":"abort","abort":[{code,message}]}`
pub fn write_abort(out: &mut Vec<u8>, code: &str, message: &str) {
    start(out, kind::ABORT);
    field(out, "abort");
    out.extend_from_slice(b"[{\"code\":");
    write_str(out, code);
    out.extend_from_slice(b",\"message\":");
    write_str(out, message);
    out.extend_from_slice(b"}]}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(f: impl FnOnce(&mut Vec<u8>)) -> String {
        let mut v = Vec::new();
        f(&mut v);
        String::from_utf8(v).unwrap()
    }

    #[test]
    fn writes_documented_shapes() {
        assert_eq!(
            s(|o| write_challenge(o, "abc")),
            r#"{"type":"challenge","nonce":"abc"}"#
        );
        assert_eq!(
            s(|o| write_response(o, "p")),
            r#"{"type":"response","proof":"p"}"#
        );
        assert_eq!(
            s(|o| write_request(
                o,
                "status",
                Some("MAST00000001A"),
                &[],
                Some(br#"{"host":false}"#)
            )),
            r#"{"type":"request","topic":"status","id":"MAST00000001A","content":{"host":false}}"#
        );
        assert_eq!(
            s(|o| write_request(o, "history", None, &["large_range", "large_result"], None)),
            r#"{"type":"request","topic":"history","ignore":["large_range","large_result"]}"#
        );
        assert_eq!(
            s(|o| write_reply_ok(o, Some("ping"), None, None)),
            r#"{"type":"reply","topic":"ping","status":"ok"}"#
        );
        assert_eq!(
            s(|o| write_abort(o, "auth_invalid", "no secret matches the response")),
            r#"{"type":"abort","abort":[{"code":"auth_invalid","message":"no secret matches the response"}]}"#
        );
    }

    #[test]
    fn issues_set_status_and_put_errors_first() {
        let warn = Issue::new(Level::Warn, "large_range", "range spans 354 days");
        let err = Issue::error("invalid_content", "'to' is before 'from'");
        assert_eq!(
            s(|o| write_reply_issues(o, Some("history"), Some("x"), std::slice::from_ref(&warn))),
            r#"{"type":"reply","topic":"history","id":"x","status":"warn","error":[{"level":"warn","code":"large_range","message":"range spans 354 days"}]}"#
        );
        let out = s(|o| write_reply_issues(o, Some("history"), None, &[warn, err]));
        assert!(
            out.starts_with(
                r#"{"type":"reply","topic":"history","status":"error","error":[{"level":"error""#
            ),
            "{out}"
        );
    }

    #[test]
    fn strings_are_escaped_when_needed() {
        assert_eq!(s(|o| write_str(o, "a\"b\\c\n")), r#""a\"b\\c\n""#);
        assert_eq!(s(|o| write_str(o, "plain")), r#""plain""#);
    }

    #[test]
    fn parses_envelopes() {
        let env = parse(
            br#"{"id":"1","topic":"status","type":"request","extra":5,"content":{"a":[1,2]}}"#,
        )
        .unwrap();
        assert_eq!(env.kind, "request");
        assert_eq!(env.topic.as_deref(), Some("status"));
        assert_eq!(env.id.as_deref(), Some("1"));
        assert_eq!(env.content.unwrap().get(), r#"{"a":[1,2]}"#);
        assert!(matches!(parse(b"{\"type\":"), Err(ParseError::Json(_))));
        match parse(br#"{"type":"request","topic":5,"id":"7"}"#) {
            Err(ParseError::Shape {
                kind, topic, id, ..
            }) => {
                assert_eq!(kind.as_deref(), Some("request"));
                assert_eq!(topic, None);
                assert_eq!(id.as_deref(), Some("7"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn levels_and_statuses() {
        for (l, name) in [(Level::Warn, "warn"), (Level::Error, "error")] {
            assert_eq!(l.as_str(), name);
            assert_eq!(l.to_string(), name);
            assert_eq!(format!("{l:>5}").len(), 5);
            assert_eq!(Level::parse(name), Some(l));
            assert_eq!(Status::from(l).as_str(), name);
        }
        assert_eq!(Level::parse("ok"), None);
        for (st, name) in [
            (Status::Ok, "ok"),
            (Status::Warn, "warn"),
            (Status::Error, "error"),
        ] {
            assert_eq!(st.to_string(), name);
            assert_eq!(format!("{st:<5}|").trim_end_matches('|').trim_end(), name);
            assert_eq!(Status::parse(name), Some(st));
        }
    }

    #[test]
    fn issues_with_detail() {
        let i = Issue::warn("big_move", "moves 33%").with_detail(serde_json::json!({"pct": 33}));
        assert_eq!(i.level, Level::Warn);
        assert_eq!(i.detail, Some(serde_json::json!({"pct": 33})));
        assert_eq!(
            s(|o| write_reply_issues(o, None, None, &[i])),
            r#"{"type":"reply","status":"warn","error":[{"level":"warn","code":"big_move","message":"moves 33%","detail":{"pct":33}}]}"#
        );
        assert_eq!(Issue::error("e", "m").detail, None);
    }

    #[test]
    fn topic_names() {
        assert!(valid_topic("status"));
        assert!(valid_topic("place_order2"));
        for bad in ["", "a.b", "a-b", "ä", &"x".repeat(129)] {
            assert!(!valid_topic(bad), "{bad}");
        }
    }
}
