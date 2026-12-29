//! The `status` topic: a rata convention, not a built-in topic (see
//! `docs/reference/rmp-protocol.md`, "The `status` topic"). A service that offers it returns
//! an object with `level` (`ok`, `warn`, or `error`: how it judges its own
//! health) and `summary` (one line for people), next to fields of its own.
//!
//! A server answers it with [`Topics::add_status`](super::server::Topics::add_status):
//!
//! ```no_run
//! use rata::rmp::server::Topics;
//! use rata::rmp::status::ServiceStatus;
//!
//! let mut topics = Topics::new();
//! topics
//!     .add_status(|| ServiceStatus::warn("price feed 4s behind").field("lag_ms", 4120))
//!     .unwrap();
//! ```
//!
//! and a client asks with [`Client::status`](super::client::Client::status).

use serde::Serialize;
use serde_json::{Map, Value};

/// The topic's name.
pub const TOPIC: &str = "status";

/// How a service judges its own health.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Healthy.
    Ok,
    /// Working, but something needs attention.
    Warn,
    /// Not working as it should.
    Error,
}

impl Level {
    /// `ok`, `warn`, or `error`.
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Ok => "ok",
            Level::Warn => "warn",
            Level::Error => "error",
        }
    }

    /// Parse `ok`, `warn`, or `error`.
    pub fn parse(s: &str) -> Option<Level> {
        [Level::Ok, Level::Warn, Level::Error]
            .into_iter()
            .find(|l| l.as_str() == s)
    }
}

impl std::fmt::Display for Level {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A service's status: what its `status` topic returns.
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceStatus {
    /// How the service judges its own health.
    pub level: Level,
    /// One line for people.
    pub summary: String,
    /// The service's own fields (never `level` or `summary`).
    pub fields: Map<String, Value>,
}

impl ServiceStatus {
    /// A status at `level`. Line breaks in `summary` become spaces, since
    /// it is one line.
    pub fn new(level: Level, summary: impl Into<String>) -> ServiceStatus {
        let summary: String = summary.into();
        ServiceStatus {
            level,
            summary: one_line(&summary),
            fields: Map::new(),
        }
    }

    /// An `ok` status.
    pub fn ok(summary: impl Into<String>) -> ServiceStatus {
        ServiceStatus::new(Level::Ok, summary)
    }

    /// A `warn` status.
    pub fn warn(summary: impl Into<String>) -> ServiceStatus {
        ServiceStatus::new(Level::Warn, summary)
    }

    /// An `error` status.
    pub fn error(summary: impl Into<String>) -> ServiceStatus {
        ServiceStatus::new(Level::Error, summary)
    }

    /// Add a field of the service's own. A `level` or `summary` field is
    /// ignored (the status's own win); a value that isn't serializable
    /// becomes `null`.
    pub fn field(mut self, name: &str, value: impl Serialize) -> ServiceStatus {
        if name != "level" && name != "summary" {
            let v = serde_json::to_value(value).unwrap_or(Value::Null);
            self.fields.insert(name.to_string(), v);
        }
        self
    }

    /// The JSON object: `level`, `summary`, and the fields.
    pub fn to_json(&self) -> Value {
        let mut m = self.fields.clone();
        m.insert("level".into(), Value::from(self.level.as_str()));
        m.insert("summary".into(), Value::from(self.summary.clone()));
        Value::Object(m)
    }

    /// Read a `status` reply's content. It must be an object with a
    /// `level` of `ok`, `warn`, or `error`; a missing or non-string
    /// `summary` reads as empty. The error says what is wrong.
    pub fn parse(content: Option<&str>) -> Result<ServiceStatus, String> {
        let Some(text) = content else {
            return Err("the status reply has no content".into());
        };
        let Ok(Value::Object(mut m)) = serde_json::from_str::<Value>(text) else {
            return Err("the status reply is not a JSON object".into());
        };
        let level = m
            .remove("level")
            .and_then(|v| v.as_str().and_then(Level::parse))
            .ok_or("the status reply has no level (ok, warn, or error)")?;
        let summary = match m.remove("summary") {
            Some(Value::String(s)) => one_line(&s),
            _ => String::new(),
        };
        Ok(ServiceStatus {
            level,
            summary,
            fields: m,
        })
    }
}

/// What asking a service for its `status` found.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// It answered.
    Status(ServiceStatus),
    /// It doesn't offer `status` (`unknown_topic`).
    NotOffered,
    /// It couldn't be asked, or its answer wasn't a status: why.
    Failed(String),
}

/// Connect with `opts`, ask for `status`, and close.
pub fn ask(opts: super::client::ClientOptions) -> Answer {
    let mut c = match super::client::Client::connect(opts) {
        Ok(c) => c,
        Err(e) => return Answer::Failed(format!("does not answer on RMP: {e}")),
    };
    let got = c.status();
    c.close();
    match got {
        Ok(s) => Answer::Status(s),
        Err(e) if e.code == super::msg::code::UNKNOWN_TOPIC => Answer::NotOffered,
        Err(e) if e.code == super::msg::code::INVALID_STATUS => Answer::Failed(e.message),
        Err(e) => Answer::Failed(format!("does not answer status: {e}")),
    }
}

impl Answer {
    /// The answer as `rata status --json` shows it (`rmp_status`):
    /// `{"result": "answered", "level", "summary", "fields"}`, `{"result":
    /// "none"}` (no status topic), or `{"result": "failed", "message"}`.
    pub fn to_json(&self) -> Value {
        match self {
            Answer::Status(s) => serde_json::json!({
                "result": "answered",
                "level": s.level.as_str(),
                "summary": s.summary,
                "fields": s.fields,
            }),
            Answer::NotOffered => serde_json::json!({ "result": "none" }),
            Answer::Failed(why) => serde_json::json!({ "result": "failed", "message": why }),
        }
    }
}

/// How long [`ask_all`] waits for each service by default, as `rata status
/// -v` and `rata status --json` do.
pub const ASK_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Ask each of `names` (local or remote services of the install) for its
/// `status`, all at once, waiting at most `wait` to connect and for each
/// answer. A name the install can't reach is a [`Answer::Failed`].
pub fn ask_all(
    rata: &crate::env::Rata,
    config: &crate::config::Config,
    names: &[&str],
    wait: std::time::Duration,
) -> std::collections::BTreeMap<String, Answer> {
    let asks: Vec<_> = names
        .iter()
        .map(|&name| {
            let local = config.remote(name).is_none();
            let opts = super::setup::client_options(rata, config, name)
                .map(|o| if local { o.local_only() } else { o });
            let handle = std::thread::spawn(move || match opts {
                Ok(mut o) => {
                    o.connect_timeout = o.connect_timeout.min(wait);
                    o.request_timeout = o.request_timeout.min(wait);
                    ask(o)
                }
                Err(e) => Answer::Failed(format!("cannot ask for status: {e}")),
            });
            (name.to_string(), handle)
        })
        .collect();
    asks.into_iter()
        .map(|(name, h)| {
            let a = h
                .join()
                .unwrap_or_else(|_| Answer::Failed("asking for status failed".into()));
            (name, a)
        })
        .collect()
}

/// `s` on one line: line breaks and tabs become spaces, ends trimmed.
fn one_line(s: &str) -> String {
    s.split(['\n', '\r', '\t'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn building_and_reading() {
        let s = ServiceStatus::warn("feed\n  4s behind ")
            .field("lag_ms", 4120)
            .field("level", "ok")
            .field("summary", "ignored");
        assert_eq!(s.level, Level::Warn);
        assert_eq!(s.summary, "feed 4s behind");
        let v = s.to_json();
        assert_eq!(
            v,
            json!({"level": "warn", "summary": "feed 4s behind", "lag_ms": 4120})
        );
        let back = ServiceStatus::parse(Some(&v.to_string())).unwrap();
        assert_eq!(back, s);
        assert_eq!(
            ServiceStatus::ok("fine").to_json(),
            json!({"level": "ok", "summary": "fine"})
        );
        assert_eq!(ServiceStatus::error("down").level, Level::Error);
    }

    #[test]
    fn answers_as_json() {
        assert_eq!(
            Answer::Status(ServiceStatus::warn("slow").field("lag", 3)).to_json(),
            json!({"result": "answered", "level": "warn", "summary": "slow", "fields": {"lag": 3}})
        );
        assert_eq!(Answer::NotOffered.to_json(), json!({"result": "none"}));
        assert_eq!(
            Answer::Failed("does not answer on RMP: x".into()).to_json(),
            json!({"result": "failed", "message": "does not answer on RMP: x"})
        );
    }

    #[test]
    fn parse_errors() {
        let err = |c: Option<&str>| ServiceStatus::parse(c).unwrap_err();
        assert!(err(None).contains("no content"));
        assert!(err(Some("[1]")).contains("not a JSON object"));
        assert!(err(Some("{nope")).contains("not a JSON object"));
        assert!(err(Some(r#"{"summary":"x"}"#)).contains("no level"));
        assert!(err(Some(r#"{"level":"bad"}"#)).contains("no level"));
        assert!(err(Some(r#"{"level":2}"#)).contains("no level"));
        let s = ServiceStatus::parse(Some(r#"{"level":"ok","summary":7}"#)).unwrap();
        assert_eq!((s.level, s.summary.as_str()), (Level::Ok, ""));
        assert_eq!(Level::parse("warn"), Some(Level::Warn));
        assert_eq!(Level::Error.to_string(), "error");
        assert!(Level::Ok < Level::Warn && Level::Warn < Level::Error);
    }
}
