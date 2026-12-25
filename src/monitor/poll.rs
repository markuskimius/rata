//! The `service.status` check: before each sample, the monitor asks every
//! local service that serves RMP (it has a port), other than itself, for
//! its `status`, and judges the service by the `level` it answers with.
//!
//! The requests run on their own threads while the sample is taken, so a
//! slow service delays the evaluation by at most the timeout. A service
//! that doesn't offer `status` (`unknown_topic`) isn't judged; one that
//! can't be reached, or whose answer has no `level`, is an error.
//! RATA_CRON's status is the jobs' levels, which the job checks already
//! report, so the built-in check leaves it out; a `[[check]]` that names
//! it still covers it.

use std::collections::HashMap;
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

use super::check::{Level, ServiceFact};
use super::jobs::Fact;
use super::{is_monitor, runs_program};
use crate::config::Config;
use crate::env::Rata;
use crate::rmp::client::{Client, ClientOptions, Error as RmpError};
use crate::rmp::msg::Status;

/// The program of RATA_CRON, which the built-in check leaves out.
const CRON: &str = "rata-cron";

/// The longest a request may take, connecting included.
const MAX_WAIT: Duration = Duration::from_secs(5);

/// The requests of one sample, under way.
pub(super) struct Poll {
    asks: Vec<(String, bool, JoinHandle<Option<Fact>>)>,
}

/// Asks services for their `status`, keeping each service's connection
/// options (building TLS reads the system's trust store, which is slow)
/// until `service.toml`, `work/private`, or `work/public` changes.
#[derive(Default)]
pub(super) struct Poller {
    stamp: Vec<Option<SystemTime>>,
    options: HashMap<String, Result<ClientOptions, String>>,
}

impl Poller {
    /// Ask every local service with a port, other than the monitor, for
    /// its `status`. Each request gets at most `wait` (and at most 5 s).
    pub(super) fn start(&mut self, rata: &Rata, config: &Config, wait: Duration) -> Poll {
        let (private, public) = crate::rmp::keys::paths(rata);
        let stamp: Vec<Option<SystemTime>> = [rata.cfg_dir().join("service.toml"), private, public]
            .iter()
            .map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
            .collect();
        if stamp != self.stamp {
            self.options.clear();
            self.stamp = stamp;
        }
        let wait = wait.min(MAX_WAIT);
        let asks = config
            .services
            .iter()
            .filter(|s| s.port.is_some() && !is_monitor(rata, s))
            .map(|s| {
                let opts = self
                    .options
                    .entry(s.name.clone())
                    .or_insert_with(|| crate::rmp::setup::client_options(rata, config, &s.name))
                    .clone();
                ask_on_thread(s.name.clone(), !runs_program(rata, s, CRON), opts, wait)
            })
            .collect();
        Poll { asks }
    }
}

fn ask_on_thread(
    name: String,
    builtin: bool,
    opts: Result<ClientOptions, String>,
    wait: Duration,
) -> (String, bool, JoinHandle<Option<Fact>>) {
    let who = name.clone();
    let handle = thread::spawn(move || {
        let mut opts = match opts {
            Ok(o) => o,
            Err(e) => return Some(error(&who, &format!("cannot ask for status: {e}"))),
        };
        opts.connect_timeout = wait;
        opts.request_timeout = wait;
        ask(&who, Client::connect(opts))
    });
    (name, builtin, handle)
}

impl Poll {
    /// Wait for the answers.
    pub(super) fn finish(self) -> Vec<ServiceFact> {
        self.asks
            .into_iter()
            .filter_map(|(service, builtin, h)| {
                let fact = h.join().ok().flatten()?;
                Some(ServiceFact {
                    service,
                    fact,
                    builtin,
                })
            })
            .collect()
    }
}

fn error(name: &str, why: &str) -> Fact {
    Fact {
        level: Level::Error,
        value: None,
        threshold: None,
        text: format!("{name} {why}"),
    }
}

/// Request `status` and judge the answer; `None` when the service doesn't
/// offer it.
fn ask(name: &str, client: Result<Client, RmpError>) -> Option<Fact> {
    let mut c = match client {
        Ok(c) => c,
        Err(e) => return Some(error(name, &format!("does not answer on RMP: {e}"))),
    };
    let reply = c.request::<()>("status", None);
    c.close();
    let reply = match reply {
        Ok(r) => r,
        Err(e) => return Some(error(name, &format!("does not answer status: {e}"))),
    };
    if reply.status != Status::Ok {
        if reply
            .error
            .iter()
            .any(|i| i.code == crate::rmp::msg::code::UNKNOWN_TOPIC)
        {
            return None;
        }
        let why = reply
            .error
            .first()
            .map_or_else(String::new, |i| format!(": {} ({})", i.message, i.code));
        return Some(error(name, &format!("status request failed{why}")));
    }
    Some(judge(name, reply.content_raw().map(|r| r.get())))
}

/// The fact for a `status` reply's content.
pub(crate) fn judge(name: &str, content: Option<&str>) -> Fact {
    #[derive(serde::Deserialize)]
    struct Head {
        level: Option<String>,
        summary: Option<String>,
    }
    let head: Option<Head> = content.and_then(|c| serde_json::from_str(c).ok());
    let Some(head) = head else {
        return error(name, "status reply is not a JSON object");
    };
    let Some(level) = head.level.as_deref().and_then(Level::parse) else {
        return error(name, "status reply has no level (ok, warn, or error)");
    };
    let summary = head
        .summary
        .map(|s| s.lines().next().unwrap_or_default().trim().to_string())
        .filter(|s| !s.is_empty());
    let text = match (level, summary) {
        (Level::Ok, _) => format!("{name} status ok"),
        (l, Some(s)) => format!("{name} {}: {s}", l.as_str()),
        (l, None) => format!("{name} status {}", l.as_str()),
    };
    Fact {
        level,
        value: Some(match level {
            Level::Ok => 0.0,
            Level::Warn => 1.0,
            Level::Error => 2.0,
        }),
        threshold: None,
        text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn judging() {
        let f = judge("WEB", Some(r#"{"level":"ok","summary":"3 jobs"}"#));
        assert_eq!((f.level, f.text.as_str()), (Level::Ok, "WEB status ok"));
        let f = judge(
            "WEB",
            Some(r#"{"summary":"db down\nmore","level":"error"}"#),
        );
        assert_eq!(
            (f.level, f.text.as_str()),
            (Level::Error, "WEB error: db down")
        );
        let f = judge("WEB", Some(r#"{"level":"warn"}"#));
        assert_eq!((f.level, f.text.as_str()), (Level::Warn, "WEB status warn"));
        let f = judge("WEB", Some(r#"{"level":"bad"}"#));
        assert_eq!(f.level, Level::Error);
        assert!(f.text.contains("no level"));
        let f = judge("WEB", Some("[1]"));
        assert!(f.text.contains("not a JSON object"));
        assert_eq!(judge("WEB", None).level, Level::Error);
    }
}
