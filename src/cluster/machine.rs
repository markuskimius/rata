//! The node's state machine, as pure code: events in, actions out.
//!
//! The monitor feeds a [`Machine`] everything that happens (commands from
//! the CLI, requests and replies from peers, the services being ready or
//! stopped, the clock) and carries out the [`Action`]s it returns:
//! sending requests, answering, starting and stopping services. Nothing
//! here does I/O, so the simulation tests can drive many machines over a
//! network that drops, delays, and partitions.
//!
//! The rules are in the design appendix (`docs/design/cluster.md`).

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::state::{Grant, Handoff, NodeState, PeerSeen, Phase, Role, Services, State, Takeover};

/// How often a starting node asks the peers it couldn't reach again.
pub const RETRY_MS: u64 = 2_000;

/// A token for a request this machine must answer; the caller chooses it
/// and gets it back in [`Action::Respond`].
pub type Token = u64;

/// A request id for a request this machine sends; replies come back with
/// it.
pub type ReqId = u64;

/// The time, as the machine needs it.
#[derive(Debug, Clone)]
pub struct Now {
    /// A monotonic clock, in milliseconds.
    pub ms: u64,
    /// The wall clock, in the rata datetime format.
    pub wall: String,
}

/// A peer, as `cluster.toml` gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerInfo {
    /// Its name.
    pub name: String,
    /// Its rank (lower is better).
    pub rank: u32,
    /// Its default role.
    pub default_role: Role,
}

/// What the machine needs to know about its node and cluster.
#[derive(Debug, Clone)]
pub struct Setup {
    /// The cluster's name; empty for a standalone install.
    pub cluster: String,
    /// This node's name.
    pub node: String,
    /// This node's host.
    pub host: String,
    /// This node's default role.
    pub default_role: Role,
    /// This node's rank.
    pub rank: u32,
    /// The other nodes.
    pub peers: Vec<PeerInfo>,
    /// The longest a node stays in PRESTARTING_*, in ms; `None`: forever.
    pub prestart_timeout_ms: Option<u64>,
    /// The longest wait for services, in ms.
    pub transition_timeout_ms: u64,
    /// No automatic failover within this time of the last one, in ms.
    pub failover_cooldown_ms: u64,
    /// How often to poll the peers, in ms.
    pub poll_ms: u64,
}

impl Setup {
    /// Whether this is a standalone install (no peers, no cluster).
    pub fn standalone(&self) -> bool {
        self.cluster.is_empty()
    }
}

/// A rank as one number: the default role first, then the order of the
/// file. Lower is better.
pub fn rank_of(default_role: Role, index: usize) -> u32 {
    u32::from(default_role.order()) * 100_000 + index as u32
}

/// An issue in a reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    /// `warn` or `error`.
    pub level: IssueLevel,
    /// A stable code.
    pub code: String,
    /// For people.
    pub message: String,
    /// More information.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
}

/// An issue's level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IssueLevel {
    /// Can be overridden (`--force`, RMP's `ignore`).
    Warn,
    /// Can't.
    Error,
}

impl Issue {
    /// An error.
    pub fn error(code: &str, message: impl Into<String>) -> Issue {
        Issue {
            level: IssueLevel::Error,
            code: code.into(),
            message: message.into(),
            detail: None,
        }
    }

    /// A warning.
    pub fn warn(code: &str, message: impl Into<String>) -> Issue {
        Issue {
            level: IssueLevel::Warn,
            code: code.into(),
            message: message.into(),
            detail: None,
        }
    }

    /// With detail.
    pub fn with(mut self, detail: Value) -> Issue {
        self.detail = Some(detail);
        self
    }
}

/// A reply.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// Done; the content.
    Ok(Value),
    /// Not done, because of warnings.
    Warn(Vec<Issue>),
    /// Not done.
    Error(Vec<Issue>),
}

impl Answer {
    fn error(code: &str, message: impl Into<String>) -> Answer {
        Answer::Error(vec![Issue::error(code, message)])
    }

    /// The first issue's code, if any.
    pub fn code(&self) -> Option<&str> {
        match self {
            Answer::Ok(_) => None,
            Answer::Warn(v) | Answer::Error(v) => v.first().map(|i| i.code.as_str()),
        }
    }
}

/// `cluster_claim`'s content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    /// The claimant.
    pub node: String,
    /// The slot claimed.
    pub role: Role,
    /// The claimant's rank.
    pub rank: u32,
    /// The highest epoch the claimant knows.
    pub epoch: u64,
}

/// `failover_request`'s content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailoverRequest {
    /// The secondary asking.
    pub node: String,
    /// Go ahead despite the secondary's warnings.
    #[serde(default)]
    pub force: bool,
    /// Why, if the operator said.
    #[serde(default)]
    pub reason: Option<String>,
    /// Who asked.
    #[serde(default)]
    pub by: String,
}

/// `failover_propose`'s content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Propose {
    /// The attempt.
    pub txn: String,
    /// The primary.
    pub from: String,
    /// The primary's epoch.
    pub epoch: u64,
    /// Why.
    #[serde(default)]
    pub reason: String,
    /// Ignore the secondary's warnings.
    #[serde(default)]
    pub force: bool,
}

/// `failover_commit`'s content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
    /// The attempt.
    pub txn: String,
    /// The epoch the secondary takes over at.
    pub epoch: u64,
}

/// `failover_abort`'s content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Abort {
    /// The attempt.
    pub txn: String,
    /// Why.
    #[serde(default)]
    pub reason: String,
}

/// `promote_request`'s content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromoteRequest {
    /// The tertiary asking.
    pub node: String,
    /// The highest epoch it knows.
    pub epoch: u64,
    /// Who asked.
    #[serde(default)]
    pub by: String,
}

/// A request between monitors.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// `node_state`.
    NodeState,
    /// `cluster_claim`.
    Claim(Claim),
    /// `failover_request`.
    FailoverRequest(FailoverRequest),
    /// `failover_propose`.
    Propose(Propose),
    /// `failover_commit`.
    Commit(Commit),
    /// `failover_abort`.
    Abort(Abort),
    /// `promote_request`.
    PromoteRequest(PromoteRequest),
    /// `role_notice`.
    RoleNotice(Box<NodeState>),
}

impl Request {
    /// The topic it is sent on.
    pub fn topic(&self) -> &'static str {
        match self {
            Request::NodeState => "node_state",
            Request::Claim(_) => "cluster_claim",
            Request::FailoverRequest(_) => "failover_request",
            Request::Propose(_) => "failover_propose",
            Request::Commit(_) => "failover_commit",
            Request::Abort(_) => "failover_abort",
            Request::PromoteRequest(_) => "promote_request",
            Request::RoleNotice(_) => "role_notice",
        }
    }
}

/// A command from this node's CLI or services.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `rata start [--primary|--secondary|--tertiary] [--force]`.
    Start {
        /// The role asked for; `None`: the default role.
        role: Option<Role>,
        /// Skip waiting for unreachable peers.
        force: bool,
        /// Who asked.
        by: String,
    },
    /// `rata stop [--failover]`.
    Stop {
        /// Hand PRIMARY over first.
        failover: bool,
        /// Who asked.
        by: String,
    },
    /// `rata failover [--force] [--reason TEXT]`.
    Failover {
        /// Go ahead despite a missing connection or warnings.
        force: bool,
        /// Why, if the operator said.
        reason: Option<String>,
        /// Who asked.
        by: String,
    },
    /// `rata promote [--force]`.
    Promote {
        /// Take the slot without a grant when no primary is reachable.
        force: bool,
        /// Who asked.
        by: String,
    },
    /// The node is failing: a `failover = true` check at error, or a
    /// service's `node_fail`.
    Fail {
        /// Why.
        reason: String,
    },
}

/// Something that happened.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A command, to be answered with `token`.
    Command(Token, Command),
    /// A request from a peer, to be answered with `token`.
    Request {
        /// The answer's token.
        token: Token,
        /// The request.
        request: Request,
        /// Warning codes the sender ignores (RMP's `ignore`).
        ignore: Vec<String>,
    },
    /// The answer to a request this machine sent.
    Reply(ReqId, Answer),
    /// A request this machine sent couldn't be delivered, or its answer
    /// didn't come.
    Unreachable(ReqId),
    /// The services asked for by [`Action::StartServices`] or
    /// [`Action::ChangeServices`] are ready (or failed to get ready).
    ServicesReady {
        /// Whether they all got ready.
        ok: bool,
        /// Why not.
        message: String,
    },
    /// The services asked to stop by [`Action::StopServices`] have stopped.
    ServicesStopped,
    /// The answer to [`Action::AskReadiness`].
    Readiness {
        /// The attempt asked about.
        txn: String,
        /// Whether the services are ready.
        ok: bool,
        /// Their warnings.
        warnings: Vec<Issue>,
        /// Why not, if not.
        message: String,
    },
    /// Time passed.
    Tick,
}

/// Something for the monitor to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Send a request to a peer; its answer comes back as
    /// [`Event::Reply`] or [`Event::Unreachable`] with `id`.
    Send {
        /// The request id.
        id: ReqId,
        /// The peer.
        to: String,
        /// The request.
        request: Request,
        /// A poll or a notice, which may be skipped while the peer can't
        /// be reached (anything else is always tried).
        background: bool,
    },
    /// Answer a command or a request.
    Respond(Token, Answer),
    /// Start the services that run in `role` (the node was stopped).
    StartServices(Role),
    /// The node changes role while running: stop the services that run in
    /// `from` but not `to`, then start the ones that run in `to` but not
    /// `from`.
    ChangeServices {
        /// The old role.
        from: Role,
        /// The new one.
        to: Role,
    },
    /// Stop every service but the `explicit_stop` ones.
    StopServices,
    /// Ask the `ack` services whether they are ready to take over.
    AskReadiness(String),
    /// The state document changed: save it, record the change, and wake
    /// whatever waits for it.
    Changed,
    /// Something an operator should hear about.
    Alert {
        /// `true` for an error, `false` for a warning.
        error: bool,
        /// What happened.
        message: String,
    },
}

/// What the machine saves between runs (`work/cluster/state.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    /// The last state.
    pub state: Option<State>,
    /// Its reason.
    #[serde(default)]
    pub reason: String,
    /// The highest epoch known.
    #[serde(default)]
    pub epoch: u64,
    /// The epoch this node last held PRIMARY at.
    #[serde(default)]
    pub primary_epoch: Option<u64>,
    /// The last node known to hold PRIMARY.
    #[serde(default)]
    pub last_primary: Option<String>,
    /// The last handoff this node made.
    #[serde(default)]
    pub handoff: Option<Handoff>,
    /// The last takeover this node committed.
    #[serde(default)]
    pub committed: Option<String>,
    /// This run's start role.
    #[serde(default)]
    pub start_role: Option<Role>,
    /// The state change counter.
    #[serde(default)]
    pub seq: u64,
    /// Counters for failover and grant ids.
    #[serde(default)]
    pub counter: u64,
    /// When the node entered `state`, in the rata datetime format.
    #[serde(default)]
    pub since: Option<String>,
    /// The state before it.
    #[serde(default)]
    pub previous: Option<State>,
}

/// How a machine begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Begin {
    /// The node is stopped (a clean stop, or never started).
    Stopped,
    /// The last run failed (or ended without a clean stop): FAILED.
    Failed(String),
    /// Only the monitor restarted; the services kept running: resume the
    /// saved state.
    Resume,
}

#[derive(Debug, Clone)]
struct PeerView {
    state: Option<NodeState>,
    reachable: bool,
    last_answer: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClaimAns {
    Granted,
    Taken,
    Unreachable,
}

#[derive(Debug, Clone)]
struct Prestart {
    /// The slot being claimed now.
    target: Role,
    /// `--primary` or `--secondary`: no fallback.
    strict: bool,
    force: bool,
    /// A default secondary trying for primary first.
    probing: bool,
    deadline: Option<u64>,
    retry_at: u64,
    answers: HashMap<String, ClaimAns>,
    /// Who holds (or claims) the target, when a peer said.
    holder: Option<String>,
    token: Option<Token>,
    by: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CoordPhase {
    Proposing,
    Stopping,
    Committing,
}

#[derive(Debug, Clone)]
struct Coord {
    txn: String,
    to: String,
    requester: Option<Token>,
    force: bool,
    reason: String,
    phase: CoordPhase,
    /// End STOPPED (`rata stop --failover`) rather than FAILED.
    end_stopped: bool,
    /// An automatic failover: if it can't go ahead, stay PRIMARY.
    automatic: bool,
}

#[derive(Debug, Clone)]
struct Pending {
    txn: String,
    from: String,
    token: Option<Token>,
    force: bool,
    ignore: Vec<String>,
    ready: bool,
    deadline: u64,
    alerted: bool,
}

#[derive(Debug, Clone)]
struct Reservation {
    to: String,
    rank: u32,
    expires: u64,
    kind: Kind,
}

/// What a request this machine sent was for.
#[derive(Debug, Clone)]
enum Purpose {
    Poll,
    Notice,
    Claim(Role),
    Propose,
    Commit,
    /// A failover request on behalf of the CLI.
    ForwardFailover {
        token: Token,
        force: bool,
        reason: String,
    },
    /// A failover started on the secondary: asking every peer first.
    FailoverProbe,
    Promote(Token, bool),
    /// The secondary checking on a takeover whose commit didn't come.
    CheckTakeover,
}

/// Why a slot is reserved for a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Its `cluster_claim` was granted: it is starting.
    Claim,
    /// The primary granted it the secondary slot (`rata promote`).
    Grant,
}

#[derive(Debug, Clone)]
struct Probe {
    token: Token,
    force: bool,
    reason: String,
    waiting: usize,
    unreachable: Vec<String>,
}

/// A node's state machine.
#[derive(Debug, Clone)]
pub struct Machine {
    setup: Setup,
    ns: NodeState,
    peers: BTreeMap<String, PeerView>,
    next_id: ReqId,
    purposes: HashMap<ReqId, (String, Purpose)>,
    prestart: Option<Prestart>,
    reservations: HashMap<Role, Reservation>,
    coord: Option<Coord>,
    pending: Option<Pending>,
    probe: Option<Probe>,
    /// A `rata start` waiting for the node to settle.
    start_token: Option<Token>,
    /// A `rata stop` waiting for the services to stop.
    stop_token: Option<Token>,
    /// A `rata failover --force` (or a provably free slot) waiting for
    /// PRIMARY, or a `rata promote` waiting for SECONDARY.
    settle_token: Option<Token>,
    primary_epoch: Option<u64>,
    last_primary: Option<String>,
    committed: Option<String>,
    counter: u64,
    last_failover: Option<u64>,
    next_poll: u64,
    /// See [`Machine::begun_changed`].
    begun_changed: bool,
}

fn err(code: &str, message: impl Into<String>) -> Answer {
    Answer::error(code, message)
}

/// Whether a state, with its role, holds the role's slot: STARTING_X, X,
/// STOPPING_X (and FAILED while its services stop, see `NodeState::role`).
fn holds(ns: &NodeState, role: Role) -> bool {
    ns.role == Some(role) && role != Role::Tertiary
}

impl Machine {
    /// A machine for `setup`, from what it saved last time.
    ///
    /// A node that begins in its saved state (a resumed one, or one that
    /// was STOPPED or FAILED and still is) keeps its `since`, `previous`,
    /// and reason. One that begins in another (FAILED after a crash,
    /// STOPPED after an interrupted start) has changed state: see
    /// [`Machine::begun_changed`].
    pub fn new(setup: Setup, saved: Saved, begin: Begin, now: &Now) -> Machine {
        let (state, mut reason) = match &begin {
            Begin::Stopped => (State::Stopped, "not started".to_string()),
            Begin::Failed(r) => (State::Failed, r.clone()),
            Begin::Resume => (
                saved.state.unwrap_or(State::Stopped),
                if saved.reason.is_empty() {
                    "resumed after the monitor restarted".to_string()
                } else {
                    saved.reason.clone()
                },
            ),
        };
        // A resumed transitional state can't finish what it was doing;
        // settle it.
        let state = match (&begin, state) {
            (Begin::Resume, State::PrestartingPrimary | State::PrestartingSecondary) => {
                State::Stopped
            }
            (_, s) => s,
        };
        let kept = saved.state == Some(state);
        let (since, previous, seq) = if kept {
            if !saved.reason.is_empty() {
                reason = saved.reason.clone();
            }
            (
                saved.since.clone().unwrap_or_else(|| now.wall.clone()),
                saved.previous,
                saved.seq.max(1),
            )
        } else {
            if begin == Begin::Resume {
                reason = "the start was interrupted: the monitor restarted".into();
            }
            // A change of state, numbered as one; a new install's first
            // STOPPED is not.
            let seq = saved.seq + u64::from(saved.state.is_some());
            (now.wall.clone(), saved.state, seq.max(1))
        };
        let mut peers = BTreeMap::new();
        for p in &setup.peers {
            peers.insert(
                p.name.clone(),
                PeerView {
                    state: None,
                    reachable: false,
                    last_answer: None,
                },
            );
        }
        let mut m = Machine {
            ns: NodeState {
                cluster: setup.cluster.clone(),
                node: setup.node.clone(),
                host: setup.host.clone(),
                default_role: setup.default_role,
                start_role: if begin == Begin::Resume {
                    saved.start_role
                } else {
                    None
                },
                state,
                previous,
                phase: state.phase(),
                role: None,
                writable: state.writable(),
                epoch: saved.epoch,
                // At least 1: `node_wait` with `after` 0 is "the state now".
                seq,
                since,
                reason,
                services: Services::Stopped,
                takeover: None,
                grant: None,
                handoff: saved.handoff.clone(),
                peers: BTreeMap::new(),
            },
            setup,
            peers,
            next_id: 1,
            purposes: HashMap::new(),
            prestart: None,
            reservations: HashMap::new(),
            coord: None,
            pending: None,
            probe: None,
            start_token: None,
            stop_token: None,
            settle_token: None,
            primary_epoch: if begin == Begin::Resume {
                saved.primary_epoch
            } else {
                None
            },
            last_primary: saved.last_primary.clone(),
            committed: saved.committed.clone(),
            counter: saved.counter,
            last_failover: None,
            next_poll: now.ms,
            begun_changed: saved.state.is_some() && !kept,
        };
        m.ns.role = m.slot_for(state);
        m.ns.services = match state.phase() {
            Phase::Starting => Services::Starting,
            Phase::Settled | Phase::Stopping => Services::Running,
            _ => Services::Stopped,
        };
        m
    }

    /// Whether the machine began in another state than the saved one
    /// (FAILED after a crash, STOPPED after an interrupted start): a
    /// change the monitor records as any other (`state.json`, the
    /// history, the `on_state` hooks).
    pub fn begun_changed(&self) -> bool {
        self.begun_changed
    }

    /// What the monitor must do to finish a resumed transition: the
    /// services of a STARTING_* state are started again (starting is
    /// idempotent), those of a STOPPING_* or FAILED one stopped.
    pub fn resume_actions(&self) -> Vec<Action> {
        match self.ns.state.phase() {
            Phase::Starting => vec![Action::StartServices(
                self.ns.state.role().expect("a starting state has a role"),
            )],
            Phase::Stopping => vec![Action::StopServices],
            Phase::Failed if self.ns.services != Services::Stopped => vec![Action::StopServices],
            _ => Vec::new(),
        }
    }

    /// The state document.
    pub fn state(&self) -> &NodeState {
        &self.ns
    }

    /// What to save.
    pub fn saved(&self) -> Saved {
        Saved {
            state: Some(self.ns.state),
            reason: self.ns.reason.clone(),
            epoch: self.ns.epoch,
            primary_epoch: self.primary_epoch,
            last_primary: self.last_primary.clone(),
            handoff: self.ns.handoff.clone(),
            committed: self.committed.clone(),
            start_role: self.ns.start_role,
            seq: self.ns.seq,
            counter: self.counter,
            since: Some(self.ns.since.clone()),
            previous: self.ns.previous,
        }
    }

    /// The setup.
    pub fn setup(&self) -> &Setup {
        &self.setup
    }

    /// The last known state of each peer.
    pub fn peer_states(&self) -> impl Iterator<Item = (&str, Option<&NodeState>, bool)> {
        self.peers
            .iter()
            .map(|(n, v)| (n.as_str(), v.state.as_ref(), v.reachable))
    }

    fn slot_for(&self, state: State) -> Option<Role> {
        match state.phase() {
            Phase::Starting | Phase::Settled | Phase::Stopping => state.role(),
            _ => None,
        }
    }

    /// Handle one event.
    pub fn handle(&mut self, now: &Now, event: Event) -> Vec<Action> {
        let mut out = Vec::new();
        match event {
            Event::Command(token, cmd) => self.command(now, token, cmd, &mut out),
            Event::Request {
                token,
                request,
                ignore,
            } => self.request(now, token, request, ignore, &mut out),
            Event::Reply(id, answer) => self.reply(now, id, Some(answer), &mut out),
            Event::Unreachable(id) => self.reply(now, id, None, &mut out),
            Event::ServicesReady { ok, message } => self.services_ready(now, ok, message, &mut out),
            Event::ServicesStopped => self.services_stopped(now, &mut out),
            Event::Readiness {
                txn,
                ok,
                warnings,
                message,
            } => self.readiness(now, txn, ok, warnings, message, &mut out),
            Event::Tick => self.tick(now, &mut out),
        }
        // What this node knows of its peers, in its document, without a
        // new `seq` (no change of its own) or notices.
        self.ns.peers = self.peer_snapshot();
        out
    }

    fn peer_snapshot(&self) -> BTreeMap<String, PeerSeen> {
        self.peers
            .iter()
            .map(|(n, v)| {
                (
                    n.clone(),
                    PeerSeen {
                        state: v.state.as_ref().map(|s| s.state),
                        epoch: v.state.as_ref().map_or(0, |s| s.epoch),
                        last_answer: v.last_answer.clone(),
                        reachable: v.reachable,
                    },
                )
            })
            .collect()
    }

    // ------------------------------------------------------------ helpers

    fn send(&mut self, to: &str, request: Request, purpose: Purpose, out: &mut Vec<Action>) {
        let id = self.next_id;
        self.next_id += 1;
        let background = matches!(purpose, Purpose::Poll | Purpose::Notice);
        self.purposes.insert(id, (to.to_string(), purpose));
        out.push(Action::Send {
            id,
            to: to.to_string(),
            request,
            background,
        });
    }

    fn peer_names(&self) -> Vec<String> {
        self.setup.peers.iter().map(|p| p.name.clone()).collect()
    }

    fn peer_info(&self, name: &str) -> Option<&PeerInfo> {
        self.setup.peers.iter().find(|p| p.name == name)
    }

    /// Change state: bump `seq`, announce it to every peer.
    fn enter(&mut self, now: &Now, state: State, reason: impl Into<String>, out: &mut Vec<Action>) {
        let reason = reason.into();
        if self.ns.state != state {
            self.ns.previous = Some(self.ns.state);
        }
        self.ns.state = state;
        self.ns.phase = state.phase();
        self.ns.writable = state.writable();
        self.ns.since = now.wall.clone();
        self.ns.reason = reason;
        match state.phase() {
            Phase::Starting => {
                self.ns.role = state.role();
                self.ns.services = Services::Starting;
            }
            Phase::Settled => {
                self.ns.role = state.role();
                self.ns.services = Services::Running;
            }
            Phase::Stopping => {
                self.ns.role = state.role();
                self.ns.services = Services::Stopping;
            }
            Phase::Prestarting | Phase::Stopped => {
                self.ns.role = None;
                self.ns.services = Services::Stopped;
            }
            Phase::Failed => {
                // Keeps the last slot while its services stop.
                if self.ns.services == Services::Stopped {
                    self.ns.role = None;
                } else {
                    self.ns.services = Services::Stopping;
                }
            }
        }
        if state == State::StartingPrimary {
            self.ns.epoch += 1;
            self.primary_epoch = Some(self.ns.epoch);
            self.last_primary = Some(self.setup.node.clone());
            self.ns.handoff = None;
        }
        if self.ns.role != Some(Role::Primary) && state != State::Failed {
            self.primary_epoch = None;
        }
        self.changed(out);
    }

    /// The document changed without a new state (a field such as
    /// `takeover`): bump `seq` and announce it.
    fn changed(&mut self, out: &mut Vec<Action>) {
        self.ns.seq += 1;
        self.ns.peers = self.peer_snapshot();
        out.push(Action::Changed);
        if !self.setup.standalone() {
            let doc = Box::new(self.ns.clone());
            for p in self.peer_names() {
                self.send(&p, Request::RoleNotice(doc.clone()), Purpose::Notice, out);
            }
        }
    }

    fn fail(&mut self, now: &Now, reason: impl Into<String>, out: &mut Vec<Action>) {
        if self.ns.state == State::Failed {
            return;
        }
        let was_running = self.ns.services != Services::Stopped;
        if let Some(t) = self.prestart.take().and_then(|p| p.token) {
            self.start_token.get_or_insert(t);
        }
        if let Some(p) = self.pending.take()
            && let Some(t) = p.token
        {
            out.push(Action::Respond(t, err("not_ready", "the node is failing")));
        }
        self.enter(now, State::Failed, reason, out);
        if was_running {
            out.push(Action::StopServices);
        } else {
            self.ns.role = None;
        }
        let msg = format!("{} is FAILED: {}", self.setup.node, self.ns.reason);
        out.push(Action::Alert {
            error: true,
            message: msg.clone(),
        });
        for t in [self.start_token.take(), self.settle_token.take()]
            .into_iter()
            .flatten()
        {
            out.push(Action::Respond(t, err("not_ready", msg.clone())));
        }
    }

    /// The node holding `role`'s slot, among the peers this node knows.
    fn holder(&self, role: Role) -> Option<String> {
        self.peers
            .iter()
            .find(|(_, v)| v.state.as_ref().is_some_and(|s| holds(s, role)))
            .map(|(n, _)| n.clone())
    }

    fn ok_state(&self) -> Answer {
        Answer::Ok(self.ns.to_json())
    }

    fn new_txn(&mut self, kind: &str) -> String {
        self.counter += 1;
        format!(
            "{}-{}-{kind}{}",
            self.setup.node, self.ns.epoch, self.counter
        )
    }

    // ------------------------------------------------------------ peers

    /// Take in a peer's state document (from a reply or a notice).
    fn learn(&mut self, now: &Now, doc: NodeState, out: &mut Vec<Action>) {
        let name = doc.node.clone();
        if !self.peers.contains_key(&name) {
            return;
        }
        // A new epoch is news to this node's services and their clients
        // (it is in `Rmp-Node`): announced once the conflicts are settled
        // below, so a stale primary never announces PRIMARY at it.
        let seq_before = self.ns.seq;
        let raised = doc.epoch > self.ns.epoch;
        if raised {
            self.ns.epoch = doc.epoch;
        }
        if holds(&doc, Role::Primary) {
            self.last_primary = Some(name.clone());
        }
        // A reservation ends when its node moves on: a claimant once it
        // isn't starting any more (it holds the slot itself, or gave up), a
        // promoted node once it isn't a tertiary.
        let done: Vec<Role> = self
            .reservations
            .iter()
            .filter(|(_, r)| r.to == name)
            .filter(|(_, r)| match r.kind {
                Kind::Claim => doc.state.phase() != Phase::Prestarting,
                Kind::Grant => doc.state != State::Tertiary,
            })
            .map(|(role, _)| *role)
            .collect();
        for r in done {
            self.reservations.remove(&r);
            if self.ns.grant.as_ref().is_some_and(|g| g.to == name) {
                self.ns.grant = None;
                self.changed(out);
            }
        }
        let peer = doc.clone();
        if let Some(v) = self.peers.get_mut(&name) {
            v.state = Some(doc);
            v.reachable = true;
            v.last_answer = Some(now.wall.clone());
        }
        // A takeover whose commit didn't come: the old primary's handoff
        // says whether it was committed.
        if let Some(p) = &self.pending
            && p.from == name
            && let Some(h) = &peer.handoff
            && h.txn == p.txn
            && h.to == self.setup.node
        {
            let (txn, epoch) = (h.txn.clone(), h.epoch);
            self.take_over(now, &txn, epoch, out);
            return;
        }
        self.conflicts(now, &peer, out);
        if raised && self.ns.seq == seq_before {
            self.changed(out);
        }
    }

    /// A stale primary, or two secondaries: the lower epoch (or the worse
    /// rank) fails.
    fn conflicts(&mut self, now: &Now, peer: &NodeState, out: &mut Vec<Action>) {
        let me = &self.ns;
        if me.state == State::Failed {
            return;
        }
        if holds(me, Role::Primary)
            && let Some(mine) = self.primary_epoch
        {
            if peer.epoch > mine {
                let reason = format!(
                    "epoch {} is known ({} at {}); another node became primary after this one (epoch {mine})",
                    peer.epoch, peer.node, peer.state
                );
                self.fail(now, reason, out);
                return;
            }
            if holds(peer, Role::Primary)
                && peer.state != State::Failed
                && peer.epoch == mine
                && self.peer_rank(&peer.node) < self.setup.rank
            {
                let reason = format!(
                    "{} is also PRIMARY at epoch {mine} and ranks higher",
                    peer.node
                );
                self.fail(now, reason, out);
                return;
            }
        }
        if holds(me, Role::Secondary)
            && holds(peer, Role::Secondary)
            && peer.state != State::Failed
            && self.peer_rank(&peer.node) < self.setup.rank
        {
            let reason = format!("{} is also SECONDARY and ranks higher", peer.node);
            self.fail(now, reason, out);
        }
    }

    fn peer_rank(&self, name: &str) -> u32 {
        self.peer_info(name).map_or(u32::MAX, |p| p.rank)
    }

    fn unreachable(&mut self, name: &str) {
        if let Some(v) = self.peers.get_mut(name) {
            v.reachable = false;
        }
    }

    // ------------------------------------------------------------ commands

    fn command(&mut self, now: &Now, token: Token, cmd: Command, out: &mut Vec<Action>) {
        match cmd {
            Command::Start { role, force, by } => self.start(now, token, role, force, by, out),
            Command::Stop { failover, by } => self.stop(now, token, failover, by, out),
            Command::Failover { force, reason, by } => {
                self.failover_cmd(now, token, force, reason, by, out)
            }
            Command::Promote { force, by } => self.promote_cmd(now, token, force, by, out),
            Command::Fail { reason } => self.fail_cmd(now, token, reason, out),
        }
    }

    fn start(
        &mut self,
        now: &Now,
        token: Token,
        role: Option<Role>,
        force: bool,
        by: String,
        out: &mut Vec<Action>,
    ) {
        if let Some(p) = self.prestart.as_mut() {
            if force {
                p.force = true;
                if p.token.is_none() {
                    p.token = Some(token);
                } else {
                    out.push(Action::Respond(token, self_ok(&self.ns)));
                }
                self.evaluate(now, out);
            } else {
                out.push(Action::Respond(
                    token,
                    err(
                        "already_running",
                        format!("{} is {}", self.setup.node, self.ns.state),
                    ),
                ));
            }
            return;
        }
        if !matches!(self.ns.state, State::Stopped | State::Failed) {
            if role.is_none() && !force {
                // A plain `rata start` on a running node: nothing to do.
                out.push(Action::Respond(token, self.ok_state()));
            } else {
                out.push(Action::Respond(
                    token,
                    err(
                        "already_running",
                        format!(
                            "{} is {}; role options apply only to a stopped or failed node",
                            self.setup.node, self.ns.state
                        ),
                    ),
                ));
            }
            return;
        }
        if self.ns.services != Services::Stopped {
            out.push(Action::Respond(
                token,
                err(
                    "in_progress",
                    format!("{}'s services are still stopping", self.setup.node),
                ),
            ));
            return;
        }
        let who = if by.is_empty() {
            "rata start".to_string()
        } else {
            format!("rata start by {by}")
        };
        if self.setup.standalone() {
            if matches!(role, Some(Role::Secondary | Role::Tertiary)) {
                out.push(Action::Respond(
                    token,
                    err(
                        "not_primary",
                        "a standalone install (no cluster.toml) is always the primary",
                    ),
                ));
                return;
            }
            self.ns.start_role = role;
            self.start_token = Some(token);
            self.enter(now, State::StartingPrimary, format!("started ({who})"), out);
            out.push(Action::StartServices(Role::Primary));
            return;
        }
        let requested = role.unwrap_or(self.setup.default_role);
        self.ns.start_role = role;
        if requested == Role::Tertiary {
            self.start_token = Some(token);
            self.enter(
                now,
                State::StartingTertiary,
                format!("started ({who})"),
                out,
            );
            out.push(Action::StartServices(Role::Tertiary));
            return;
        }
        let strict = role.is_some();
        let probing = requested == Role::Secondary && !strict;
        self.prestart = Some(Prestart {
            target: if probing { Role::Primary } else { requested },
            strict,
            force,
            probing,
            deadline: self.setup.prestart_timeout_ms.map(|t| now.ms + t),
            retry_at: now.ms + RETRY_MS,
            answers: HashMap::new(),
            holder: None,
            token: Some(token),
            by: who.clone(),
        });
        let st = State::prestarting(requested).expect("primary or secondary");
        self.enter(now, st, format!("starting ({who})"), out);
        self.claim_all(out);
        self.evaluate(now, out);
    }

    fn claim_all(&mut self, out: &mut Vec<Action>) {
        let Some(p) = self.prestart.as_mut() else {
            return;
        };
        p.answers.clear();
        p.holder = None;
        let claim = Claim {
            node: self.setup.node.clone(),
            role: p.target,
            rank: self.setup.rank,
            epoch: self.ns.epoch,
        };
        let target = p.target;
        for peer in self.peer_names() {
            self.send(
                &peer,
                Request::Claim(claim.clone()),
                Purpose::Claim(target),
                out,
            );
        }
    }

    /// Decide what a starting node does with the answers so far.
    fn evaluate(&mut self, now: &Now, out: &mut Vec<Action>) {
        let Some(p) = self.prestart.clone() else {
            return;
        };
        // A slot this node granted to another claimant is taken.
        let reserved = self
            .reservations
            .get(&p.target)
            .filter(|r| r.expires > now.ms && r.to != self.setup.node)
            .map(|r| r.to.clone());
        let taken_by = p
            .holder
            .clone()
            .or(reserved)
            .or_else(|| self.holder(p.target));
        let all_answered = self
            .setup
            .peers
            .iter()
            .all(|x| p.answers.contains_key(&x.name));
        let required_granted = self
            .setup
            .peers
            .iter()
            .filter(|x| x.default_role != Role::Tertiary || p.target == Role::Secondary)
            .all(|x| p.answers.get(&x.name) == Some(&ClaimAns::Granted));
        let any_unreachable = p.answers.values().any(|a| *a == ClaimAns::Unreachable);
        let expired = p.deadline.is_some_and(|d| now.ms >= d);

        if let Some(holder) = taken_by {
            return self.slot_taken(now, &p, &holder, out);
        }
        match p.target {
            Role::Primary => {
                if all_answered && required_granted {
                    return self.claimed(now, Role::Primary, out);
                }
                if p.probing {
                    // A default secondary takes PRIMARY only on proof;
                    // otherwise it goes for SECONDARY at once.
                    if all_answered {
                        return self.retarget(now, Role::Secondary, out);
                    }
                    return;
                }
                if !all_answered && !expired {
                    return;
                }
                // Some peers can't be reached.
                let other_primary = self.ns.handoff.is_some()
                    || self
                        .last_primary
                        .as_ref()
                        .is_some_and(|n| n != &self.setup.node);
                let seen_primary = self.peers.values().any(|v| {
                    v.reachable
                        && v.state.as_ref().is_some_and(|s| {
                            s.peers.values().any(|ps| {
                                ps.state.is_some_and(|st| {
                                    matches!(
                                        st,
                                        State::StartingPrimary
                                            | State::Primary
                                            | State::StoppingPrimary
                                    )
                                })
                            })
                        })
                });
                if p.force || expired {
                    if seen_primary {
                        return self.slot_taken(now, &p, "a node another peer sees", out);
                    }
                    if other_primary && !p.force {
                        let last = self.last_primary.clone().unwrap_or_default();
                        let who = if last.is_empty() || last == self.setup.node {
                            self.ns
                                .handoff
                                .as_ref()
                                .map_or(String::new(), |h| h.to.clone())
                        } else {
                            last
                        };
                        return self.slot_taken(now, &p, &who, out);
                    }
                    if any_unreachable || expired {
                        let why = if p.force {
                            "--force: peers unreachable"
                        } else {
                            "prestart_timeout passed with no sign of another primary"
                        };
                        out.push(Action::Alert {
                            error: false,
                            message: format!(
                                "{} starting as PRIMARY without hearing from every peer ({why})",
                                self.setup.node
                            ),
                        });
                        return self.claimed(now, Role::Primary, out);
                    }
                }
                if now.ms >= p.retry_at {
                    self.retry_unreachable(now, out);
                }
            }
            Role::Secondary => {
                if all_answered || expired {
                    self.claimed(now, Role::Secondary, out);
                }
            }
            Role::Tertiary => {}
        }
    }

    fn retry_unreachable(&mut self, now: &Now, out: &mut Vec<Action>) {
        let Some(p) = self.prestart.as_mut() else {
            return;
        };
        p.retry_at = now.ms + RETRY_MS;
        let again: Vec<String> = p
            .answers
            .iter()
            .filter(|(_, a)| **a == ClaimAns::Unreachable)
            .map(|(n, _)| n.clone())
            .collect();
        let claim = Claim {
            node: self.setup.node.clone(),
            role: p.target,
            rank: self.setup.rank,
            epoch: self.ns.epoch,
        };
        let target = p.target;
        for n in again {
            if let Some(p) = self.prestart.as_mut() {
                p.answers.remove(&n);
            }
            self.send(
                &n,
                Request::Claim(claim.clone()),
                Purpose::Claim(target),
                out,
            );
        }
    }

    fn slot_taken(&mut self, now: &Now, p: &Prestart, holder: &str, out: &mut Vec<Action>) {
        let fallback = !p.strict && p.target == Role::Primary;
        if fallback {
            return self.retarget(now, Role::Secondary, out);
        }
        let reason = if p.strict {
            format!(
                "{} is taken by {holder} (started with --{})",
                p.target.upper(),
                p.target
            )
        } else {
            format!("PRIMARY and SECONDARY are both taken (SECONDARY by {holder})")
        };
        let token = self.prestart.as_mut().and_then(|x| x.token.take());
        self.prestart = None;
        self.fail(now, reason.clone(), out);
        if let Some(t) = token {
            out.push(Action::Respond(
                t,
                Answer::Error(vec![
                    Issue::error("role_taken", reason).with(json!({"holder": holder})),
                ]),
            ));
        }
    }

    fn retarget(&mut self, now: &Now, role: Role, out: &mut Vec<Action>) {
        if let Some(p) = self.prestart.as_mut() {
            p.target = role;
            p.probing = false;
        }
        self.claim_all(out);
        self.evaluate(now, out);
    }

    fn claimed(&mut self, now: &Now, role: Role, out: &mut Vec<Action>) {
        let Some(mut p) = self.prestart.take() else {
            return;
        };
        self.start_token = p.token.take();
        self.enter(now, role.starting(), format!("started ({})", p.by), out);
        out.push(Action::StartServices(role));
    }

    fn stop(&mut self, now: &Now, token: Token, failover: bool, by: String, out: &mut Vec<Action>) {
        let who = if by.is_empty() {
            "rata stop".to_string()
        } else {
            format!("rata stop by {by}")
        };
        match self.ns.state.phase() {
            Phase::Stopped | Phase::Failed => {
                out.push(Action::Respond(token, self.ok_state()));
                return;
            }
            Phase::Prestarting => {
                if let Some(t) = self.prestart.take().and_then(|p| p.token) {
                    out.push(Action::Respond(
                        t,
                        err("not_ready", "stopped while starting"),
                    ));
                }
                self.enter(now, State::Stopped, format!("stopped ({who})"), out);
                out.push(Action::Respond(token, self.ok_state()));
                return;
            }
            _ => {}
        }
        if failover && self.ns.state == State::Primary {
            let reason = format!("{who} --failover");
            return self.coordinate(now, Some(token), false, reason, true, false, out);
        }
        let role = self.ns.state.role().unwrap_or(Role::Tertiary);
        if let Some(p) = self.pending.take()
            && let Some(t) = p.token
        {
            out.push(Action::Respond(
                t,
                err("not_ready", "the secondary is stopping"),
            ));
        }
        self.stop_token = Some(token);
        self.enter(now, role.stopping(), format!("stopping ({who})"), out);
        out.push(Action::StopServices);
    }

    fn failover_cmd(
        &mut self,
        now: &Now,
        token: Token,
        force: bool,
        reason: Option<String>,
        by: String,
        out: &mut Vec<Action>,
    ) {
        let who = format!("rata failover on {}{}", self.setup.node, by_suffix(&by));
        let reason = match reason {
            Some(r) if !r.is_empty() => format!("{r} ({who})"),
            _ => who,
        };
        match self.ns.state {
            State::Primary => self.coordinate(now, Some(token), force, reason, false, false, out),
            State::Secondary => {
                if let Some(primary) = self.holder(Role::Primary) {
                    let req = FailoverRequest {
                        node: self.setup.node.clone(),
                        force,
                        reason: Some(reason.clone()),
                        by,
                    };
                    self.send(
                        &primary,
                        Request::FailoverRequest(req),
                        Purpose::ForwardFailover {
                            token,
                            force,
                            reason,
                        },
                        out,
                    );
                } else {
                    self.start_probe(now, token, force, reason, out);
                }
            }
            s => out.push(Action::Respond(
                token,
                err(
                    if s.role() == Some(Role::Tertiary) {
                        "not_secondary"
                    } else {
                        "not_primary"
                    },
                    format!(
                        "rata failover runs on the primary or the secondary; {} is {s}",
                        self.setup.node
                    ),
                ),
            )),
        }
    }

    /// No primary is known: ask every peer; the slot may be provably
    /// free (the last primary answers STOPPED or FAILED).
    fn start_probe(
        &mut self,
        now: &Now,
        token: Token,
        force: bool,
        reason: String,
        out: &mut Vec<Action>,
    ) {
        let peers = self.peer_names();
        self.probe = Some(Probe {
            token,
            force,
            reason,
            waiting: peers.len(),
            unreachable: Vec::new(),
        });
        for p in peers {
            self.send(&p, Request::NodeState, Purpose::FailoverProbe, out);
        }
        self.finish_probe(now, out);
    }

    fn finish_probe(&mut self, now: &Now, out: &mut Vec<Action>) {
        let Some(p) = self.probe.clone() else {
            return;
        };
        if p.waiting > 0 {
            return;
        }
        self.probe = None;
        if let Some(holder) = self.holder(Role::Primary) {
            // A primary answered after all: let it coordinate.
            let req = FailoverRequest {
                node: self.setup.node.clone(),
                force: p.force,
                reason: Some(p.reason.clone()),
                by: String::new(),
            };
            self.send(
                &holder,
                Request::FailoverRequest(req),
                Purpose::ForwardFailover {
                    token: p.token,
                    force: p.force,
                    reason: p.reason,
                },
                out,
            );
            return;
        }
        if !p.unreachable.is_empty() && !p.force {
            out.push(Action::Respond(
                p.token,
                Answer::Error(vec![
                    Issue::error(
                        "peer_unreachable",
                        format!(
                            "can't reach {}; if it is down, run: rata failover --force",
                            p.unreachable.join(", ")
                        ),
                    )
                    .with(json!({"unreachable": p.unreachable})),
                ]),
            ));
            return;
        }
        let why = if p.unreachable.is_empty() {
            format!("{} (no node holds PRIMARY)", p.reason)
        } else {
            format!(
                "{} (--force; {} unreachable)",
                p.reason,
                p.unreachable.join(", ")
            )
        };
        self.forced_takeover(now, p.token, why, out);
    }

    fn forced_takeover(&mut self, now: &Now, token: Token, reason: String, out: &mut Vec<Action>) {
        self.pending = None;
        self.ns.takeover = None;
        self.settle_token = Some(token);
        self.enter(now, State::StartingPrimary, reason, out);
        out.push(Action::ChangeServices {
            from: Role::Secondary,
            to: Role::Primary,
        });
    }

    /// The primary runs a failover to the secondary.
    #[allow(clippy::too_many_arguments)]
    fn coordinate(
        &mut self,
        now: &Now,
        requester: Option<Token>,
        force: bool,
        reason: String,
        end_stopped: bool,
        automatic: bool,
        out: &mut Vec<Action>,
    ) {
        let refuse = |out: &mut Vec<Action>, a: Answer| {
            if let Some(t) = requester {
                out.push(Action::Respond(t, a));
            }
        };
        if self.ns.state != State::Primary {
            return refuse(
                out,
                err(
                    "not_primary",
                    format!("{} is {}, not PRIMARY", self.setup.node, self.ns.state),
                ),
            );
        }
        if let Some(c) = &self.coord {
            return refuse(
                out,
                err(
                    "in_progress",
                    format!("failover {} is already running", c.txn),
                ),
            );
        }
        let Some(to) = self
            .peers
            .iter()
            .find(|(_, v)| {
                v.state
                    .as_ref()
                    .is_some_and(|s| s.state == State::Secondary)
            })
            .map(|(n, _)| n.clone())
        else {
            if force {
                // `rata failover --force` on the primary with no secondary
                // in reach: fail without a handoff.
                let why = format!("{reason} (--force; no reachable SECONDARY)");
                self.fail(now, why, out);
                if let Some(t) = requester {
                    out.push(Action::Respond(
                        t,
                        Answer::Ok(json!({"txn": null, "primary": null, "epoch": self.ns.epoch})),
                    ));
                }
                return;
            }
            return refuse(
                out,
                err(
                    "not_ready",
                    "no SECONDARY to take over (rata failover --force on the primary fails it without a handoff)",
                ),
            );
        };
        let txn = self.new_txn("");
        let propose = Propose {
            txn: txn.clone(),
            from: self.setup.node.clone(),
            epoch: self.ns.epoch,
            reason: reason.clone(),
            force,
        };
        self.coord = Some(Coord {
            txn,
            to: to.clone(),
            requester,
            force,
            reason,
            phase: CoordPhase::Proposing,
            end_stopped,
            automatic,
        });
        self.send(&to, Request::Propose(propose), Purpose::Propose, out);
    }

    fn promote_cmd(
        &mut self,
        now: &Now,
        token: Token,
        force: bool,
        by: String,
        out: &mut Vec<Action>,
    ) {
        if self.ns.state != State::Tertiary {
            out.push(Action::Respond(
                token,
                err(
                    "not_tertiary",
                    format!(
                        "rata promote makes a TERTIARY the SECONDARY; {} is {}",
                        self.setup.node, self.ns.state
                    ),
                ),
            ));
            return;
        }
        if let Some(sec) = self.holder(Role::Secondary) {
            out.push(Action::Respond(
                token,
                Answer::Error(vec![
                    Issue::error("role_taken", format!("{sec} holds SECONDARY"))
                        .with(json!({"holder": sec})),
                ]),
            ));
            return;
        }
        let Some(primary) = self.holder(Role::Primary) else {
            if force {
                return self.promoted(
                    now,
                    token,
                    None,
                    format!(
                        "rata promote --force on {}{}",
                        self.setup.node,
                        by_suffix(&by)
                    ),
                    out,
                );
            }
            out.push(Action::Respond(
                token,
                err(
                    "peer_unreachable",
                    "no primary is known; to take the slot anyway, run: rata promote --force",
                ),
            ));
            return;
        };
        let req = PromoteRequest {
            node: self.setup.node.clone(),
            epoch: self.ns.epoch,
            by,
        };
        self.send(
            &primary,
            Request::PromoteRequest(req),
            Purpose::Promote(token, force),
            out,
        );
    }

    fn promoted(
        &mut self,
        now: &Now,
        token: Token,
        grant: Option<Grant>,
        reason: String,
        out: &mut Vec<Action>,
    ) {
        if self.ns.state != State::Tertiary {
            out.push(Action::Respond(
                token,
                err(
                    "not_tertiary",
                    format!("{} is {}", self.setup.node, self.ns.state),
                ),
            ));
            return;
        }
        self.ns.grant = grant;
        self.settle_token = Some(token);
        self.enter(now, State::StartingSecondary, reason, out);
        out.push(Action::ChangeServices {
            from: Role::Tertiary,
            to: Role::Secondary,
        });
    }

    fn fail_cmd(&mut self, now: &Now, token: Token, reason: String, out: &mut Vec<Action>) {
        match self.ns.state {
            State::Primary => {
                let cooling = self
                    .last_failover
                    .is_some_and(|t| now.ms < t + self.setup.failover_cooldown_ms);
                if cooling {
                    out.push(Action::Alert {
                        error: true,
                        message: format!(
                            "{} is failing ({reason}) but failed over less than failover_cooldown ago; staying PRIMARY",
                            self.setup.node
                        ),
                    });
                    out.push(Action::Respond(
                        token,
                        Answer::Ok(json!({"action": "alert"})),
                    ));
                    return;
                }
                let before = out.len();
                self.coordinate(now, None, false, reason.clone(), false, true, out);
                let started = self.coord.is_some();
                if started {
                    let txn = self.coord.as_ref().map(|c| c.txn.clone());
                    out.push(Action::Respond(
                        token,
                        Answer::Ok(json!({"action": "failover", "txn": txn})),
                    ));
                } else {
                    out.truncate(before);
                    out.push(Action::Alert {
                        error: true,
                        message: format!(
                            "{} is failing ({reason}) but there is no SECONDARY to fail over to; staying PRIMARY",
                            self.setup.node
                        ),
                    });
                    out.push(Action::Respond(
                        token,
                        Answer::Ok(json!({"action": "alert"})),
                    ));
                }
            }
            s if s.phase() == Phase::Stopped || s.phase() == Phase::Failed => {
                out.push(Action::Respond(
                    token,
                    Answer::Ok(json!({"action": "none"})),
                ));
            }
            _ => {
                self.fail(now, reason, out);
                out.push(Action::Respond(
                    token,
                    Answer::Ok(json!({"action": "failed"})),
                ));
            }
        }
    }

    // ------------------------------------------------------------ requests

    fn request(
        &mut self,
        now: &Now,
        token: Token,
        request: Request,
        ignore: Vec<String>,
        out: &mut Vec<Action>,
    ) {
        match request {
            Request::NodeState => out.push(Action::Respond(token, self.ok_state())),
            Request::RoleNotice(doc) => {
                self.learn(now, *doc, out);
                out.push(Action::Respond(token, self.ok_state()));
            }
            Request::Claim(c) => {
                let a = self.on_claim(now, c);
                out.push(Action::Respond(token, a));
            }
            Request::FailoverRequest(r) => {
                if self.ns.state != State::Primary {
                    out.push(Action::Respond(
                        token,
                        err(
                            "not_primary",
                            format!("{} is {}, not PRIMARY", self.setup.node, self.ns.state),
                        ),
                    ));
                    return;
                }
                let reason = r
                    .reason
                    .unwrap_or_else(|| format!("rata failover on {}", r.node));
                self.coordinate(now, Some(token), r.force, reason, false, false, out);
            }
            Request::Propose(p) => self.on_propose(now, token, p, ignore, out),
            Request::Commit(c) => {
                let a = self.on_commit(now, &c, out);
                out.push(Action::Respond(token, a));
            }
            Request::Abort(a) => {
                let ans = match &self.pending {
                    Some(p) if p.txn == a.txn => {
                        let p = self.pending.take().expect("checked");
                        if let Some(t) = p.token {
                            out.push(Action::Respond(
                                t,
                                err("not_ready", "the failover was aborted"),
                            ));
                        }
                        self.ns.takeover = None;
                        self.changed(out);
                        Answer::Ok(json!({"txn": a.txn, "state": self.ns.state}))
                    }
                    _ => err("unknown_txn", format!("no pending takeover {}", a.txn)),
                };
                out.push(Action::Respond(token, ans));
            }
            Request::PromoteRequest(r) => {
                let a = self.on_promote(now, &r, out);
                out.push(Action::Respond(token, a));
            }
        }
    }

    fn on_claim(&mut self, now: &Now, c: Claim) -> Answer {
        if c.epoch > self.ns.epoch {
            self.ns.epoch = c.epoch;
        }
        let taken = |holder: &str, state: State| {
            Answer::Error(vec![
                Issue::error(
                    "role_taken",
                    format!("{holder} holds {} ({state})", c.role.upper()),
                )
                .with(json!({"holder": holder, "state": state, "epoch": self.ns.epoch})),
            ])
        };
        if holds(&self.ns, c.role) {
            return taken(&self.setup.node, self.ns.state);
        }
        if c.role == Role::Primary && self.pending.as_ref().is_some_and(|p| p.ready) {
            return taken(&self.setup.node, self.ns.state);
        }
        if let Some(p) = &self.prestart
            && p.target == c.role
            && self.setup.rank < c.rank
        {
            return Answer::Error(vec![
                Issue::error(
                    "role_taken",
                    format!(
                        "{} is claiming {} with a better rank",
                        self.setup.node,
                        c.role.upper()
                    ),
                )
                .with(json!({"holder": self.setup.node, "state": self.ns.state, "rank": self.setup.rank})),
            ]);
        }
        // A slot reserved for another claimant stays reserved, unless the
        // new claimant ranks higher (the two refuse each other directly).
        if let Some(r) = self.reservations.get(&c.role)
            && r.expires > now.ms
            && r.to != c.node
            && (r.kind == Kind::Grant || r.rank <= c.rank)
        {
            let state = State::prestarting(c.role).unwrap_or(State::StartingSecondary);
            return taken(&r.to.clone(), state);
        }
        if let Some(h) = self.holder(c.role)
            && h != c.node
        {
            let st = self.peers[&h]
                .state
                .as_ref()
                .map_or(State::Primary, |s| s.state);
            return taken(&h, st);
        }
        // Granted. A claimant's earlier claims (for another slot) end; a
        // worse-ranked node claiming the same slot gives up its own claim.
        self.reservations
            .retain(|_, r| !(r.to == c.node && r.kind == Kind::Claim));
        self.reservations.insert(
            c.role,
            Reservation {
                to: c.node.clone(),
                rank: c.rank,
                expires: now.ms + self.setup.transition_timeout_ms.max(RETRY_MS * 3),
                kind: Kind::Claim,
            },
        );
        if let Some(p) = self.prestart.as_mut()
            && p.target == c.role
        {
            p.holder = Some(c.node.clone());
        }
        self.ok_state()
    }

    fn on_propose(
        &mut self,
        now: &Now,
        token: Token,
        p: Propose,
        ignore: Vec<String>,
        out: &mut Vec<Action>,
    ) {
        if p.epoch < self.ns.epoch {
            out.push(Action::Respond(
                token,
                Answer::Error(vec![
                    Issue::error(
                        "stale_epoch",
                        format!(
                            "epoch {} is known; the proposal was made at {}",
                            self.ns.epoch, p.epoch
                        ),
                    )
                    .with(json!({"epoch": self.ns.epoch})),
                ]),
            ));
            return;
        }
        if self.ns.state != State::Secondary {
            out.push(Action::Respond(
                token,
                err(
                    "not_secondary",
                    format!("{} is {}", self.setup.node, self.ns.state),
                ),
            ));
            return;
        }
        if let Some(q) = &self.pending
            && q.txn != p.txn
            && q.deadline > now.ms
        {
            out.push(Action::Respond(
                token,
                err("in_progress", format!("takeover {} is pending", q.txn)),
            ));
            return;
        }
        if let Some(q) = self.pending.as_mut()
            && q.txn == p.txn
            && q.ready
        {
            out.push(Action::Respond(
                token,
                Answer::Ok(json!({"txn": p.txn, "takeover": "pending"})),
            ));
            return;
        }
        self.pending = Some(Pending {
            txn: p.txn.clone(),
            from: p.from.clone(),
            token: Some(token),
            force: p.force,
            ignore,
            ready: false,
            deadline: now.ms + self.setup.transition_timeout_ms * 3,
            alerted: false,
        });
        self.ns.takeover = Some(Takeover {
            txn: p.txn.clone(),
            from: p.from,
        });
        self.changed(out);
        out.push(Action::AskReadiness(p.txn));
    }

    fn readiness(
        &mut self,
        now: &Now,
        txn: String,
        ok: bool,
        warnings: Vec<Issue>,
        message: String,
        out: &mut Vec<Action>,
    ) {
        let Some(p) = self.pending.as_mut() else {
            return;
        };
        if p.txn != txn || p.ready {
            return;
        }
        let token = p.token.take();
        let left: Vec<Issue> = warnings
            .into_iter()
            .filter(|w| !p.force && !p.ignore.iter().any(|i| i == &w.code))
            .collect();
        let answer = if !ok {
            Answer::Error(vec![Issue::error("not_ready", message)])
        } else if !left.is_empty() {
            Answer::Warn(left)
        } else {
            p.ready = true;
            p.deadline = now.ms + self.setup.transition_timeout_ms * 3;
            Answer::Ok(json!({"txn": txn, "takeover": "pending"}))
        };
        if !matches!(answer, Answer::Ok(_)) {
            self.pending = None;
            self.ns.takeover = None;
            self.changed(out);
        }
        if let Some(t) = token {
            out.push(Action::Respond(t, answer));
        }
    }

    fn on_commit(&mut self, now: &Now, c: &Commit, out: &mut Vec<Action>) -> Answer {
        if self.committed.as_deref() == Some(c.txn.as_str()) {
            return Answer::Ok(
                json!({"txn": c.txn, "state": self.ns.state, "epoch": self.ns.epoch}),
            );
        }
        match &self.pending {
            Some(p) if p.txn == c.txn && p.ready => {
                self.take_over(now, &c.txn, c.epoch, out);
                Answer::Ok(json!({"txn": c.txn, "state": self.ns.state, "epoch": self.ns.epoch}))
            }
            Some(p) => err(
                "unknown_txn",
                format!("pending takeover is {}, not {}", p.txn, c.txn),
            ),
            None => err("unknown_txn", format!("no pending takeover {}", c.txn)),
        }
    }

    fn take_over(&mut self, now: &Now, txn: &str, epoch: u64, out: &mut Vec<Action>) {
        let Some(p) = self.pending.take() else {
            return;
        };
        self.committed = Some(txn.to_string());
        self.ns.takeover = None;
        // `enter` adds one to the epoch: take over at `epoch`.
        self.ns.epoch = self.ns.epoch.max(epoch.saturating_sub(1));
        self.enter(
            now,
            State::StartingPrimary,
            format!("took over from {} ({txn})", p.from),
            out,
        );
        out.push(Action::ChangeServices {
            from: Role::Secondary,
            to: Role::Primary,
        });
    }

    fn on_promote(&mut self, now: &Now, r: &PromoteRequest, out: &mut Vec<Action>) -> Answer {
        if self.ns.state != State::Primary {
            return err(
                "not_primary",
                format!("{} is {}, not PRIMARY", self.setup.node, self.ns.state),
            );
        }
        if let Some(h) = self.holder(Role::Secondary) {
            return Answer::Error(vec![
                Issue::error("role_taken", format!("{h} holds SECONDARY"))
                    .with(json!({"holder": h})),
            ]);
        }
        if let Some(res) = self.reservations.get(&Role::Secondary)
            && res.expires > now.ms
            && res.to != r.node
        {
            return err(
                "in_progress",
                format!("the secondary slot is reserved for {}", res.to),
            );
        }
        let id = self.new_txn("g");
        self.reservations.insert(
            Role::Secondary,
            Reservation {
                to: r.node.clone(),
                rank: self.peer_rank(&r.node),
                expires: now.ms + self.setup.transition_timeout_ms * 2,
                kind: Kind::Grant,
            },
        );
        self.ns.grant = Some(Grant {
            id: id.clone(),
            to: r.node.clone(),
        });
        self.changed(out);
        Answer::Ok(json!({"grant": id, "epoch": self.ns.epoch}))
    }

    // ------------------------------------------------------------ replies

    fn reply(&mut self, now: &Now, id: ReqId, answer: Option<Answer>, out: &mut Vec<Action>) {
        let Some((peer, purpose)) = self.purposes.remove(&id) else {
            return;
        };
        if answer.is_none() {
            self.unreachable(&peer);
        }
        // Any answer with a state document teaches us about the peer.
        let doc = match &answer {
            Some(Answer::Ok(v)) => serde_json::from_value::<NodeState>(v.clone()).ok(),
            _ => None,
        };
        match purpose {
            Purpose::Poll | Purpose::Notice => {
                if let Some(d) = doc {
                    self.learn(now, d, out);
                }
            }
            Purpose::Claim(role) => {
                let current = self.prestart.as_ref().is_some_and(|p| p.target == role);
                let ans = match &answer {
                    None => ClaimAns::Unreachable,
                    Some(Answer::Ok(_)) => ClaimAns::Granted,
                    Some(Answer::Error(v) | Answer::Warn(v)) => {
                        if let Some(p) = self.prestart.as_mut()
                            && current
                        {
                            let holder = v
                                .first()
                                .and_then(|i| i.detail.as_ref())
                                .and_then(|d| d.get("holder"))
                                .and_then(|h| h.as_str())
                                .map(str::to_string);
                            p.holder = Some(holder.unwrap_or_else(|| peer.clone()));
                        }
                        ClaimAns::Taken
                    }
                };
                if let Some(d) = doc {
                    self.learn(now, d, out);
                }
                if current && let Some(p) = self.prestart.as_mut() {
                    p.answers.insert(peer, ans);
                }
                self.evaluate(now, out);
            }
            Purpose::Propose => self.proposed(now, answer, out),
            Purpose::Commit => {
                if let Some(c) = self.coord.take() {
                    self.last_failover = Some(now.ms);
                    if let Some(t) = c.requester {
                        let epoch = self.ns.handoff.as_ref().map_or(self.ns.epoch + 1, |h| h.epoch);
                        out.push(Action::Respond(
                            t,
                            Answer::Ok(json!({"txn": c.txn, "primary": c.to, "epoch": epoch})),
                        ));
                    }
                }
            }
            Purpose::ForwardFailover {
                token,
                force,
                reason,
            } => match answer {
                Some(a) if a.code() == Some("not_primary") => {
                    // It isn't the primary any more: ask everyone.
                    self.start_probe(now, token, force, reason, out);
                }
                Some(a) => out.push(Action::Respond(token, a)),
                None if force => {
                    let why = format!("{reason} (--force; {peer} unreachable)");
                    self.forced_takeover(now, token, why, out);
                }
                None => out.push(Action::Respond(
                    token,
                    Answer::Error(vec![
                        Issue::error(
                            "peer_unreachable",
                            format!("can't reach {peer}; if it is down, run: rata failover --force"),
                        )
                        .with(json!({"unreachable": [peer]})),
                    ]),
                )),
            },
            Purpose::FailoverProbe => {
                if let Some(d) = doc {
                    self.learn(now, d, out);
                }
                if let Some(p) = self.probe.as_mut() {
                    p.waiting = p.waiting.saturating_sub(1);
                    if answer.is_none() {
                        p.unreachable.push(peer);
                    }
                }
                self.finish_probe(now, out);
            }
            Purpose::Promote(token, force) => match answer {
                Some(Answer::Ok(v)) => {
                    let id = v.get("grant").and_then(|g| g.as_str()).unwrap_or("").to_string();
                    let grant = Grant {
                        id: id.clone(),
                        to: self.setup.node.clone(),
                    };
                    self.promoted(now, token, Some(grant), format!("promoted ({id})"), out);
                }
                Some(a) => out.push(Action::Respond(token, a)),
                None if force => self.promoted(
                    now,
                    token,
                    None,
                    format!("rata promote --force on {} ({peer} unreachable)", self.setup.node),
                    out,
                ),
                None => out.push(Action::Respond(
                    token,
                    err(
                        "peer_unreachable",
                        format!("can't reach the primary ({peer}); to take the slot anyway, run: rata promote --force"),
                    ),
                )),
            },
            Purpose::CheckTakeover => {
                if let Some(d) = doc {
                    let still_primary = d.state == State::Primary;
                    self.learn(now, d, out);
                    if still_primary && self.pending.as_ref().is_some_and(|p| p.from == peer) {
                        // The old primary is still PRIMARY: the failover
                        // didn't happen.
                        self.pending = None;
                        self.ns.takeover = None;
                        self.changed(out);
                    }
                } else if answer.is_none()
                    && let Some(p) = self.pending.as_mut()
                    && !p.alerted
                {
                    p.alerted = true;
                    let (txn, from) = (p.txn.clone(), p.from.clone());
                    out.push(Action::Alert {
                        error: true,
                        message: format!(
                            "takeover {txn} is pending but {from} can't be reached to confirm it; if {from} is down, run: rata failover --force"
                        ),
                    });
                }
            }
        }
    }

    fn proposed(&mut self, now: &Now, answer: Option<Answer>, out: &mut Vec<Action>) {
        let Some(c) = self.coord.clone() else {
            return;
        };
        match answer {
            Some(Answer::Ok(_)) => {
                if let Some(cc) = self.coord.as_mut() {
                    cc.phase = CoordPhase::Stopping;
                }
                if c.end_stopped {
                    self.enter(
                        now,
                        State::StoppingPrimary,
                        format!("handing over to {}: {}", c.to, c.reason),
                        out,
                    );
                    out.push(Action::StopServices);
                } else {
                    let reason = format!("failover to {}: {}", c.to, c.reason);
                    self.enter(now, State::Failed, reason, out);
                    out.push(Action::StopServices);
                }
            }
            other => {
                self.coord = None;
                let answer = other.unwrap_or_else(|| {
                    self.unreachable(&c.to);
                    err(
                        "peer_unreachable",
                        format!(
                            "can't reach {}; nothing changed (to fail this node anyway, run: rata failover --force)",
                            c.to
                        ),
                    )
                });
                if c.force && answer.code() == Some("peer_unreachable") && !c.automatic {
                    self.fail(
                        now,
                        format!("{} (--force; {} unreachable)", c.reason, c.to),
                        out,
                    );
                    if let Some(t) = c.requester {
                        out.push(Action::Respond(
                            t,
                            Answer::Ok(
                                json!({"txn": null, "primary": null, "epoch": self.ns.epoch}),
                            ),
                        ));
                    }
                    return;
                }
                if c.automatic {
                    out.push(Action::Alert {
                        error: true,
                        message: format!(
                            "{} is failing ({}) but {} didn't take over: {}; staying PRIMARY",
                            self.setup.node,
                            c.reason,
                            c.to,
                            describe(&answer)
                        ),
                    });
                }
                if let Some(t) = c.requester {
                    out.push(Action::Respond(t, answer));
                }
            }
        }
    }

    // ------------------------------------------------------------ services

    fn services_ready(&mut self, now: &Now, ok: bool, message: String, out: &mut Vec<Action>) {
        let st = self.ns.state;
        if st.phase() != Phase::Starting {
            return;
        }
        if !ok {
            let why = format!(
                "{} failed to get ready: {message}",
                st.role().map_or("", Role::upper)
            );
            return self.fail(now, why, out);
        }
        let role = st.role().expect("a starting state has a role");
        let reason = self.ns.reason.clone();
        if role == Role::Secondary {
            self.ns.grant = None;
        }
        self.enter(now, role.settled(), reason, out);
        for t in [self.start_token.take(), self.settle_token.take()]
            .into_iter()
            .flatten()
        {
            out.push(Action::Respond(t, self.ok_state()));
        }
    }

    fn services_stopped(&mut self, now: &Now, out: &mut Vec<Action>) {
        if self.ns.services == Services::Stopped {
            return;
        }
        self.ns.services = Services::Stopped;
        // The coordinator commits only now: the old primary's services
        // have stopped.
        if let Some(c) = self.coord.clone()
            && c.phase == CoordPhase::Stopping
        {
            let epoch = self.ns.epoch + 1;
            self.ns.handoff = Some(Handoff {
                txn: c.txn.clone(),
                to: c.to.clone(),
                epoch,
            });
            self.last_primary = Some(c.to.clone());
            if let Some(cc) = self.coord.as_mut() {
                cc.phase = CoordPhase::Committing;
            }
            if c.end_stopped {
                let reason = self.ns.reason.clone();
                self.enter(now, State::Stopped, reason, out);
            } else {
                self.ns.role = None;
                self.changed(out);
            }
            self.send(
                &c.to,
                Request::Commit(Commit { txn: c.txn, epoch }),
                Purpose::Commit,
                out,
            );
            return;
        }
        match self.ns.state.phase() {
            Phase::Stopping => {
                let was_primary = self.ns.state == State::StoppingPrimary;
                let reason = self.ns.reason.replacen("stopping", "stopped", 1);
                self.enter(now, State::Stopped, reason, out);
                if was_primary {
                    out.push(Action::Alert {
                        error: false,
                        message: format!(
                            "the cluster {} now has no primary ({} was PRIMARY)",
                            self.setup.cluster, self.setup.node
                        ),
                    });
                }
                if let Some(t) = self.stop_token.take() {
                    let mut doc = self.ns.to_json();
                    if was_primary && !self.setup.standalone() {
                        doc["warning"] = json!(format!(
                            "the cluster {} now has no primary",
                            self.setup.cluster
                        ));
                        doc["hint"] = json!(match self.holder(Role::Secondary) {
                            Some(s) => format!(
                                "to make {s} the primary, run `rata failover` on {s}; to bring {} back, run `rata start`",
                                self.setup.node
                            ),
                            None => format!("to bring {} back, run `rata start`", self.setup.node),
                        });
                    }
                    out.push(Action::Respond(t, Answer::Ok(doc)));
                }
            }
            Phase::Failed => {
                self.ns.role = None;
                self.changed(out);
            }
            _ => self.changed(out),
        }
    }

    // ------------------------------------------------------------ time

    fn tick(&mut self, now: &Now, out: &mut Vec<Action>) {
        // Reservations expire.
        self.reservations.retain(|_, r| r.expires > now.ms);
        if let Some(g) = &self.ns.grant
            && self.ns.state == State::Primary
            && !self.reservations.contains_key(&Role::Secondary)
        {
            let _ = g;
            self.ns.grant = None;
            self.changed(out);
        }
        if self.prestart.is_some() {
            self.evaluate(now, out);
        }
        if let Some(p) = self.pending.as_mut()
            && p.ready
            && now.ms >= p.deadline
        {
            p.deadline = now.ms + self.setup.transition_timeout_ms;
            let from = p.from.clone();
            self.send(&from, Request::NodeState, Purpose::CheckTakeover, out);
        }
        if !self.setup.standalone() && now.ms >= self.next_poll {
            self.next_poll = now.ms + self.setup.poll_ms;
            for p in self.peer_names() {
                self.send(&p, Request::NodeState, Purpose::Poll, out);
            }
        }
    }
}

fn by_suffix(by: &str) -> String {
    if by.is_empty() {
        String::new()
    } else {
        format!(" by {by}")
    }
}

fn self_ok(ns: &NodeState) -> Answer {
    Answer::Ok(ns.to_json())
}

fn describe(a: &Answer) -> String {
    match a {
        Answer::Ok(_) => "ok".into(),
        Answer::Warn(v) | Answer::Error(v) => v
            .iter()
            .map(|i| format!("{}: {}", i.code, i.message))
            .collect::<Vec<_>>()
            .join("; "),
    }
}

#[cfg(test)]
#[path = "sim.rs"]
mod sim;
