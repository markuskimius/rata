//! Roles, node states, and the state document every node serves.
//!
//! A node is in one of thirteen [`State`]s. Each state belongs to a
//! [`Phase`], and may hold a **slot** (the primary or the secondary
//! role); [`NodeState`] is the document `node_state` returns, and what
//! services receive from `node_wait`.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

/// A node's role in its cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Does the work: the one writable node.
    Primary,
    /// Ready to take over from the primary.
    Secondary,
    /// A spare that can become the secondary.
    Tertiary,
}

impl Role {
    /// `primary`, `secondary`, or `tertiary`.
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Primary => "primary",
            Role::Secondary => "secondary",
            Role::Tertiary => "tertiary",
        }
    }

    /// `PRIMARY`, `SECONDARY`, or `TERTIARY`.
    pub fn upper(self) -> &'static str {
        match self {
            Role::Primary => "PRIMARY",
            Role::Secondary => "SECONDARY",
            Role::Tertiary => "TERTIARY",
        }
    }

    /// Parse `primary`, `secondary`, or `tertiary`.
    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "primary" => Some(Role::Primary),
            "secondary" => Some(Role::Secondary),
            "tertiary" => Some(Role::Tertiary),
            _ => None,
        }
    }

    /// Order for rank: primary before secondary before tertiary.
    pub fn order(self) -> u8 {
        match self {
            Role::Primary => 0,
            Role::Secondary => 1,
            Role::Tertiary => 2,
        }
    }

    /// The settled state of this role.
    pub fn settled(self) -> State {
        match self {
            Role::Primary => State::Primary,
            Role::Secondary => State::Secondary,
            Role::Tertiary => State::Tertiary,
        }
    }

    /// The starting state of this role.
    pub fn starting(self) -> State {
        match self {
            Role::Primary => State::StartingPrimary,
            Role::Secondary => State::StartingSecondary,
            Role::Tertiary => State::StartingTertiary,
        }
    }

    /// The stopping state of this role.
    pub fn stopping(self) -> State {
        match self {
            Role::Primary => State::StoppingPrimary,
            Role::Secondary => State::StoppingSecondary,
            Role::Tertiary => State::StoppingTertiary,
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A node's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum State {
    /// Not started. The monitor runs and answers its peers.
    Stopped,
    /// The monitor is negotiating to start for the primary role; the
    /// services are told nothing yet.
    PrestartingPrimary,
    /// The same, for the secondary role.
    PrestartingSecondary,
    /// Becoming the primary: the services get ready.
    StartingPrimary,
    /// Becoming the secondary.
    StartingSecondary,
    /// Becoming a tertiary.
    StartingTertiary,
    /// The primary: the one writable node.
    Primary,
    /// The secondary: ready to take over.
    Secondary,
    /// A tertiary: can be promoted to secondary.
    Tertiary,
    /// The primary is stopping.
    StoppingPrimary,
    /// The secondary is stopping.
    StoppingSecondary,
    /// A tertiary is stopping.
    StoppingTertiary,
    /// Stopped because the last run failed. The monitor keeps running.
    Failed,
}

/// Every state, in the order the book lists them.
pub const ALL_STATES: [State; 13] = [
    State::Stopped,
    State::PrestartingPrimary,
    State::PrestartingSecondary,
    State::StartingPrimary,
    State::StartingSecondary,
    State::StartingTertiary,
    State::Primary,
    State::Secondary,
    State::Tertiary,
    State::StoppingPrimary,
    State::StoppingSecondary,
    State::StoppingTertiary,
    State::Failed,
];

/// The coarse kind of a state, which services can rely on even for states
/// added later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// PRESTARTING_*.
    Prestarting,
    /// STARTING_*.
    Starting,
    /// PRIMARY, SECONDARY, TERTIARY.
    Settled,
    /// STOPPING_*.
    Stopping,
    /// STOPPED.
    Stopped,
    /// FAILED.
    Failed,
}

impl Phase {
    /// `prestarting`, `starting`, `settled`, `stopping`, `stopped`, or
    /// `failed`.
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Prestarting => "prestarting",
            Phase::Starting => "starting",
            Phase::Settled => "settled",
            Phase::Stopping => "stopping",
            Phase::Stopped => "stopped",
            Phase::Failed => "failed",
        }
    }
}

impl fmt::Display for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl State {
    /// The name, such as `STARTING_PRIMARY`.
    pub fn as_str(self) -> &'static str {
        match self {
            State::Stopped => "STOPPED",
            State::PrestartingPrimary => "PRESTARTING_PRIMARY",
            State::PrestartingSecondary => "PRESTARTING_SECONDARY",
            State::StartingPrimary => "STARTING_PRIMARY",
            State::StartingSecondary => "STARTING_SECONDARY",
            State::StartingTertiary => "STARTING_TERTIARY",
            State::Primary => "PRIMARY",
            State::Secondary => "SECONDARY",
            State::Tertiary => "TERTIARY",
            State::StoppingPrimary => "STOPPING_PRIMARY",
            State::StoppingSecondary => "STOPPING_SECONDARY",
            State::StoppingTertiary => "STOPPING_TERTIARY",
            State::Failed => "FAILED",
        }
    }

    /// Parse a state name.
    pub fn parse(s: &str) -> Option<State> {
        ALL_STATES.into_iter().find(|st| st.as_str() == s)
    }

    /// The state's phase.
    pub fn phase(self) -> Phase {
        match self {
            State::Stopped => Phase::Stopped,
            State::PrestartingPrimary | State::PrestartingSecondary => Phase::Prestarting,
            State::StartingPrimary | State::StartingSecondary | State::StartingTertiary => {
                Phase::Starting
            }
            State::Primary | State::Secondary | State::Tertiary => Phase::Settled,
            State::StoppingPrimary | State::StoppingSecondary | State::StoppingTertiary => {
                Phase::Stopping
            }
            State::Failed => Phase::Failed,
        }
    }

    /// The role this state is about: the role being started, held, or
    /// stopped (PRESTARTING_* names the role asked for). None for STOPPED
    /// and FAILED.
    pub fn role(self) -> Option<Role> {
        match self {
            State::PrestartingPrimary
            | State::StartingPrimary
            | State::Primary
            | State::StoppingPrimary => Some(Role::Primary),
            State::PrestartingSecondary
            | State::StartingSecondary
            | State::Secondary
            | State::StoppingSecondary => Some(Role::Secondary),
            State::StartingTertiary | State::Tertiary | State::StoppingTertiary => {
                Some(Role::Tertiary)
            }
            State::Stopped | State::Failed => None,
        }
    }

    /// Whether the node is writable: only in PRIMARY.
    pub fn writable(self) -> bool {
        self == State::Primary
    }

    /// Whether the node's role services run (or are starting) in this
    /// state: STARTING_*, the settled states, and STOPPING_*.
    pub fn running(self) -> bool {
        matches!(
            self.phase(),
            Phase::Starting | Phase::Settled | Phase::Stopping
        )
    }

    /// The state a role option or a default role starts from.
    pub fn prestarting(role: Role) -> Option<State> {
        match role {
            Role::Primary => Some(State::PrestartingPrimary),
            Role::Secondary => Some(State::PrestartingSecondary),
            Role::Tertiary => None,
        }
    }
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Where the node's services are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Services {
    /// Being started (or getting ready) for the state's role.
    Starting,
    /// Running.
    Running,
    /// Being stopped.
    Stopping,
    /// Stopped (only `explicit_stop` ones run).
    Stopped,
}

/// A failover the secondary agreed to, waiting for the commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Takeover {
    /// The failover attempt.
    pub txn: String,
    /// The primary handing over.
    pub from: String,
}

/// A promotion the primary granted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    /// The grant's id.
    pub id: String,
    /// The node it was granted to.
    pub to: String,
}

/// Set on a node that handed PRIMARY over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handoff {
    /// The failover attempt.
    pub txn: String,
    /// The node that took over.
    pub to: String,
    /// The epoch it took over at.
    pub epoch: u64,
}

/// What a node last heard from one of its peers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerSeen {
    /// The peer's last known state, if it ever answered.
    pub state: Option<State>,
    /// The peer's epoch at that time.
    pub epoch: u64,
    /// When it last answered, in the rata datetime format.
    pub last_answer: Option<String>,
    /// Whether it answered the last attempt.
    pub reachable: bool,
}

/// The state document: what `node_state` returns and `node_wait`
/// delivers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeState {
    /// The cluster's name; empty for a standalone install.
    pub cluster: String,
    /// This node's name.
    pub node: String,
    /// This node's host, as `cluster.toml` gives it.
    pub host: String,
    /// The configured default role.
    pub default_role: Role,
    /// The role given to `rata start` for this run, if any.
    pub start_role: Option<Role>,
    /// The current state.
    pub state: State,
    /// The state before this one.
    pub previous: Option<State>,
    /// The state's phase.
    pub phase: Phase,
    /// The slot this node holds now, if any. A FAILED node keeps its last
    /// slot until its services have stopped.
    pub role: Option<Role>,
    /// Whether the node is writable (PRIMARY only).
    pub writable: bool,
    /// The highest epoch this node knows.
    pub epoch: u64,
    /// Counts this node's state changes.
    pub seq: u64,
    /// When the state began, in the rata datetime format.
    pub since: String,
    /// Why the state changed.
    pub reason: String,
    /// Where the node's services are.
    pub services: Services,
    /// A failover this node agreed to take over, waiting for the commit.
    pub takeover: Option<Takeover>,
    /// A promotion this node (the primary) granted, or holds (the node
    /// being promoted).
    pub grant: Option<Grant>,
    /// Set on a node that handed PRIMARY over.
    pub handoff: Option<Handoff>,
    /// What this node last heard from each peer.
    #[serde(default)]
    pub peers: BTreeMap<String, PeerSeen>,
}

impl NodeState {
    /// The JSON document.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).expect("the state document is serializable")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for s in ALL_STATES {
            assert_eq!(State::parse(s.as_str()), Some(s));
            let json = serde_json::to_string(&s).unwrap();
            assert_eq!(json, format!("\"{}\"", s.as_str()));
        }
        assert_eq!(State::parse("NONE"), None);
    }

    #[test]
    fn phases_and_roles() {
        assert_eq!(State::PrestartingPrimary.phase(), Phase::Prestarting);
        assert_eq!(State::StartingTertiary.role(), Some(Role::Tertiary));
        assert_eq!(State::Failed.role(), None);
        assert!(State::Primary.writable());
        assert!(!State::StartingPrimary.writable());
        assert!(State::StoppingSecondary.running());
        assert!(!State::PrestartingSecondary.running());
        assert_eq!(State::prestarting(Role::Tertiary), None);
    }
}
