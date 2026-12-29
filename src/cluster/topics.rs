//! The monitor's cluster topics on the wire: between [`machine`](super::machine)'s types
//! and RMP requests and replies.
//!
//! Every topic, its content, and its replies are in the rata book's
//! reference, "The monitor's RMP topics" and "Messages between monitors".

use serde_json::value::RawValue;

use super::machine::{
    Abort, Answer, Claim, Commit, FailoverRequest, Issue, IssueLevel, PromoteRequest, Propose,
    Request,
};
use super::state::NodeState;
use crate::rmp::client;
use crate::rmp::msg::{self, Level, Status};
use crate::rmp::server::{self, Reply};

/// Topics between monitors, on the cluster port only.
pub const PEER_TOPICS: &[&str] = &[
    "cluster_claim",
    "failover_request",
    "failover_propose",
    "failover_commit",
    "failover_abort",
    "promote_request",
    "role_notice",
];

/// Topics the CLI and services send their own monitor, on the cluster
/// port only (they change something).
pub const CONTROL_TOPICS: &[&str] = &[
    "node_start",
    "node_stop",
    "node_failover",
    "node_promote",
    "node_ack",
    "node_fail",
];

/// Read-only topics, on both of the monitor's ports.
pub const READ_TOPICS: &[&str] = &["node_state", "node_wait", "cluster_status"];

fn parse<T: serde::de::DeserializeOwned>(content: Option<&RawValue>) -> Result<T, Reply> {
    let text = content.map_or("null", |c| c.get());
    serde_json::from_str(text).map_err(|e| Reply::error(msg::code::INVALID_CONTENT, e.to_string()))
}

/// A request between monitors, from its topic and content.
pub fn request(topic: &str, content: Option<&RawValue>) -> Result<Request, Reply> {
    Ok(match topic {
        "node_state" => Request::NodeState,
        "cluster_claim" => Request::Claim(parse::<Claim>(content)?),
        "failover_request" => Request::FailoverRequest(parse::<FailoverRequest>(content)?),
        "failover_propose" => Request::Propose(parse::<Propose>(content)?),
        "failover_commit" => Request::Commit(parse::<Commit>(content)?),
        "failover_abort" => Request::Abort(parse::<Abort>(content)?),
        "promote_request" => Request::PromoteRequest(parse::<PromoteRequest>(content)?),
        "role_notice" => Request::RoleNotice(Box::new(parse::<NodeState>(content)?)),
        other => {
            return Err(Reply::error(
                msg::code::UNKNOWN_TOPIC,
                format!("no topic {other}"),
            ));
        }
    })
}

/// The content of a request to send.
pub fn content(req: &Request) -> Option<Box<RawValue>> {
    let v = match req {
        Request::NodeState => return None,
        Request::Claim(c) => serde_json::to_string(c),
        Request::FailoverRequest(c) => serde_json::to_string(c),
        Request::Propose(c) => serde_json::to_string(c),
        Request::Commit(c) => serde_json::to_string(c),
        Request::Abort(c) => serde_json::to_string(c),
        Request::PromoteRequest(c) => serde_json::to_string(c),
        Request::RoleNotice(doc) => serde_json::to_string(doc.as_ref()),
    }
    .expect("serializable");
    Some(RawValue::from_string(v).expect("valid JSON"))
}

fn to_rmp_issue(i: &Issue) -> msg::Issue {
    let level = match i.level {
        IssueLevel::Warn => Level::Warn,
        IssueLevel::Error => Level::Error,
    };
    msg::Issue {
        level,
        code: i.code.clone(),
        message: i.message.clone(),
        detail: i.detail.clone(),
    }
}

/// A machine's answer as an RMP reply.
pub fn reply(a: &Answer) -> Reply {
    match a {
        Answer::Ok(v) => Reply::json(v),
        Answer::Warn(v) | Answer::Error(v) => Reply::issues(v.iter().map(to_rmp_issue).collect()),
    }
}

/// An RMP reply as a machine's answer.
pub fn answer(r: &client::Reply) -> Answer {
    let issues = || -> Vec<Issue> {
        r.error
            .iter()
            .map(|i| Issue {
                level: match i.level {
                    Level::Warn => IssueLevel::Warn,
                    Level::Error => IssueLevel::Error,
                },
                code: i.code.clone(),
                message: i.message.clone(),
                detail: i.detail.clone(),
            })
            .collect()
    };
    match r.status {
        Status::Ok => Answer::Ok(r.content().unwrap_or(serde_json::Value::Null)),
        Status::Warn => Answer::Warn(issues()),
        Status::Error => Answer::Error(issues()),
    }
}

/// An answer as the JSON a reply carries: its content, or the issues.
pub fn answer_json(a: &Answer) -> serde_json::Value {
    match a {
        Answer::Ok(v) => v.clone(),
        Answer::Warn(v) | Answer::Error(v) => serde_json::to_value(v).expect("serializable"),
    }
}

/// `server::Reply` from issues, for handlers outside the machine.
pub fn error(code: &str, message: impl Into<String>) -> server::Reply {
    Reply::error(code, message)
}
