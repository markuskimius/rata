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
use crate::rmp::client::ClientOptions;
use crate::rmp::status::{self, Answer, Level as StatusLevel, ServiceStatus};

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
                    .or_insert_with(|| {
                        crate::rmp::setup::client_options(rata, config, &s.name)
                            .map(ClientOptions::local_only)
                    })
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
        match status::ask(opts) {
            Answer::Status(s) => Some(judge(&who, &s)),
            Answer::NotOffered => None,
            Answer::Failed(why) => Some(error(&who, &why)),
        }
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

/// The fact for a service's status.
pub(crate) fn judge(name: &str, s: &ServiceStatus) -> Fact {
    let text = match (s.level, s.summary.is_empty()) {
        (StatusLevel::Ok, _) => format!("{name} status ok"),
        (l, false) => format!("{name} {l}: {}", s.summary),
        (l, true) => format!("{name} status {l}"),
    };
    let (level, value) = match s.level {
        StatusLevel::Ok => (Level::Ok, 0.0),
        StatusLevel::Warn => (Level::Warn, 1.0),
        StatusLevel::Error => (Level::Error, 2.0),
    };
    Fact {
        level,
        value: Some(value),
        threshold: None,
        text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn judging() {
        let f = judge("WEB", &ServiceStatus::ok("3 jobs"));
        assert_eq!((f.level, f.text.as_str()), (Level::Ok, "WEB status ok"));
        let f = judge("WEB", &ServiceStatus::error("db down"));
        assert_eq!(
            (f.level, f.text.as_str()),
            (Level::Error, "WEB error: db down")
        );
        assert_eq!(f.value, Some(2.0));
        let f = judge("WEB", &ServiceStatus::warn(""));
        assert_eq!((f.level, f.text.as_str()), (Level::Warn, "WEB status warn"));
    }
}
