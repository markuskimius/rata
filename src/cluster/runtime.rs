//! The monitor's part in a cluster: it runs the node's [`Machine`] on a
//! thread of its own, serves the cluster port, talks to the other nodes'
//! monitors, and starts and stops the node's services as the machine
//! says.
//!
//! A standalone install (no `[[node]]`) has no machine: `rata start` and
//! `rata stop` save its state, and the monitor only serves it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use super::config::ClusterConfig;
use super::machine::{
    Action, Answer, Begin, Command, Event, Issue, IssueLevel, Machine, Now, PeerInfo, ReqId,
    Request, Saved, Setup, Token, rank_of,
};
use super::map::ClusterMap;
use super::state::{NodeState, Phase, Role, Services, State};
use super::topics;
use crate::config::{Config, Service, StateMode};
use crate::env::Rata;
use crate::error::{Error, Result};
use crate::rmp::client::ClientOptions;
use crate::rmp::server::{self, Deferred, Reply, ServerHandle, Topics};
use crate::rmp::shared::SharedClient;

/// How long a `node_wait` waits before answering with the current state.
pub const WAIT_LIMIT: Duration = Duration::from_secs(30);

/// How often the machine is given the time.
const TICK: Duration = Duration::from_millis(250);

/// Time allowed for a request to a peer, other than the long ones.
const PEER_TIMEOUT: Duration = Duration::from_secs(5);

fn log(msg: &str) {
    let time = crate::datetime::RataTime::now();
    let _ = writeln!(std::io::stderr().lock(), "{time} {msg}");
}

fn now_of(start: Instant) -> Now {
    Now {
        ms: start.elapsed().as_millis() as u64,
        wall: crate::datetime::RataTime::now().to_string(),
    }
}

/// What the runtime thread hears.
enum Ev {
    Request {
        deferred: Deferred,
        request: Request,
        ignore: Vec<String>,
    },
    Command {
        deferred: Deferred,
        cmd: Command,
    },
    Wait {
        deferred: Deferred,
        after: u64,
        service: String,
    },
    Ack {
        deferred: Deferred,
        ack: Ack,
    },
    ClusterStatus {
        deferred: Deferred,
    },
    PeerReply {
        id: ReqId,
        answer: Option<Answer>,
    },
    StatusFetched {
        node: String,
        doc: Option<Value>,
    },
    ServicesDone {
        stop: bool,
        ok: bool,
        message: String,
    },
    HookDone {
        service: String,
        seq: u64,
        ok: bool,
    },
    Fail {
        reason: String,
    },
    Stop,
}

/// `node_ack`'s content.
#[derive(Debug, Clone, Deserialize)]
pub struct Ack {
    /// The service acknowledging.
    pub service: String,
    /// The state it acknowledges.
    pub seq: u64,
    /// Whether it is ready.
    #[serde(default = "yes")]
    pub ok: bool,
    /// Why not.
    #[serde(default)]
    pub message: String,
    /// Its warnings (readiness to take over).
    #[serde(default)]
    pub warnings: Vec<AckWarning>,
}

/// A warning in `node_ack`.
#[derive(Debug, Clone, Deserialize)]
pub struct AckWarning {
    /// Its code.
    pub code: String,
    /// For people.
    #[serde(default)]
    pub message: String,
    /// More information.
    #[serde(default)]
    pub detail: Option<Value>,
}

fn yes() -> bool {
    true
}

/// The services the node's monitor manages, and a cached copy of the
/// state document.
struct Shared {
    doc: Mutex<NodeState>,
    /// The monitor's `status` document, which the cluster port serves
    /// too (the monitor's RMP server keeps it up to date).
    status: Arc<Mutex<Arc<[u8]>>>,
    /// The node's state for this monitor's own RMP server
    /// ([`crate::rmp::node`]).
    view: Arc<crate::rmp::node::NodeView>,
    /// When the node entered its current state.
    entered: Mutex<(State, Instant)>,
}

/// The node's part of the monitor: a running cluster node, or a
/// standalone install's state.
pub struct Node {
    tx: Sender<Ev>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    server: Option<ServerHandle>,
    /// Whether this is a cluster node (else standalone).
    pub cluster: bool,
}

fn json_of(doc: &NodeState) -> Value {
    doc.to_json()
}

impl Node {
    /// Start the node's part. In a cluster, this serves the cluster port
    /// and starts negotiating with the peers when told to start.
    pub fn start(rata: &Rata, config: &Config, interval: Duration) -> Result<Node> {
        let cc = ClusterConfig::load(rata)?;
        let map = ClusterMap::load(&rata.cfg_dir());
        let (tx, rx) = mpsc::channel();
        match (cc, map) {
            (Some(cc), Some(map)) if cc.is_cluster() && !map.this_node.is_empty() => {
                Self::start_cluster(rata, config, interval, cc, map, tx, rx)
            }
            _ => Ok(Self::start_standalone(rata, tx, rx)),
        }
    }

    fn start_standalone(rata: &Rata, tx: Sender<Ev>, rx: Receiver<Ev>) -> Node {
        let doc = super::standalone_doc(rata);
        let shared = Arc::new(Shared {
            entered: Mutex::new((doc.state, Instant::now())),
            doc: Mutex::new(doc),
            status: Arc::new(Mutex::new(Arc::from(&b"null"[..]))),
            view: crate::rmp::node::NodeView::new(),
        });
        let (r, sh) = (rata.clone(), shared.clone());
        let thread = thread::Builder::new()
            .name("node".into())
            .spawn(move || standalone_loop(&r, &sh, &rx))
            .expect("a thread");
        Node {
            tx,
            shared,
            thread: Some(thread),
            server: None,
            cluster: false,
        }
    }

    fn start_cluster(
        rata: &Rata,
        config: &Config,
        interval: Duration,
        cc: ClusterConfig,
        map: ClusterMap,
        tx: Sender<Ev>,
        rx: Receiver<Ev>,
    ) -> Result<Node> {
        let me = cc
            .node(&map.this_node)
            .ok_or_else(|| {
                Error::Install(format!(
                    "cluster.json names {} but cluster.toml has no such node",
                    map.this_node
                ))
            })?
            .clone();
        let index = cc.nodes.iter().position(|n| n.name == me.name).unwrap_or(0);
        let setup = Setup {
            cluster: cc.name.clone(),
            node: me.name.clone(),
            host: me.host.clone(),
            default_role: me.default_role,
            rank: rank_of(me.default_role, index),
            peers: cc
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.name != me.name)
                .map(|(i, n)| PeerInfo {
                    name: n.name.clone(),
                    rank: rank_of(n.default_role, i),
                    default_role: n.default_role,
                })
                .collect(),
            prestart_timeout_ms: cc.prestart_timeout.map(|d| d.as_millis() as u64),
            transition_timeout_ms: cc.transition_timeout.as_millis() as u64,
            failover_cooldown_ms: cc.failover_cooldown.as_millis() as u64,
            poll_ms: cc.peer_interval.unwrap_or(interval).as_millis() as u64,
        };
        let start = Instant::now();
        let now = now_of(start);
        let (saved, begin) = begin_from(rata, config);
        log(&format!(
            "cluster {}: node {} ({}), {}",
            cc.name,
            me.name,
            me.default_role,
            match &begin {
                Begin::Stopped => "stopped".to_string(),
                Begin::Failed(r) => format!("FAILED: {r}"),
                Begin::Resume => format!(
                    "resuming {} after the monitor restarted",
                    saved.state.map_or("STOPPED", |s| s.as_str())
                ),
            }
        ));
        // The state the history and the hooks last heard of: only a change
        // from it is a new state.
        let last_state = saved.state.or(Some(State::Stopped));
        let machine = Machine::new(setup, saved, begin, &now);
        let shared = Arc::new(Shared {
            doc: Mutex::new(machine.state().clone()),
            entered: Mutex::new((machine.state().state, Instant::now())),
            status: Arc::new(Mutex::new(Arc::from(&b"null"[..]))),
            view: crate::rmp::node::NodeView::new(),
        });

        // The cluster port.
        let (private, public) = crate::rmp::keys::paths(rata);
        let port = cc.cluster_port_of(&me);
        let monitor = config
            .services
            .iter()
            .find(|s| crate::monitor::is_monitor(rata, s));
        let hosts: Vec<String> =
            monitor.map_or(config.host.clone(), |s| config.listen_hosts(s).to_vec());
        let opts = server::ServerOptions {
            service: monitor.map_or("RATA_MONITOR".to_string(), |s| s.name.clone()),
            server: format!("rata-monitor {}", env!("CARGO_PKG_VERSION")),
            listen: crate::rmp::setup::listen_addrs(&hosts, port).map_err(Error::Rmp)?,
            tls: match &me.cert {
                Some(crate::config::CertSetting::Off) => None,
                _ => Some(crate::rmp::setup::server_tls(&private).map_err(Error::Rmp)?),
            },
            secrets: crate::rmp::setup::server_secrets(cc.secret.as_ref(), &private)
                .map_err(Error::Rmp)?,
            max_inflight: 1024,
            ..Default::default()
        };
        let mut t = Topics::new();
        add_read_topics(&mut t, &shared, &tx).map_err(Error::Rmp)?;
        let st = shared.status.clone();
        t.add("status", move |_| {
            let bytes = st
                .lock()
                .map(|d| d.clone())
                .unwrap_or_else(|p| p.into_inner().clone());
            Reply::shared(bytes)
        })
        .map_err(Error::Rmp)?;
        add_control_topics(&mut t, &tx).map_err(Error::Rmp)?;
        for topic in topics::PEER_TOPICS {
            let tx = tx.clone();
            t.add_deferred(topic, move |req, d| {
                match topics::request(req.topic(), req.content_raw()) {
                    Ok(request) => {
                        let _ = tx.send(Ev::Request {
                            deferred: d,
                            request,
                            ignore: req.ignored_codes().to_vec(),
                        });
                    }
                    Err(reply) => d.reply(reply),
                }
            })
            .map_err(Error::Rmp)?;
        }
        let server = server::start(opts, t)
            .map_err(|e| Error::Rmp(format!("the cluster port {port}: {e}")))?;
        log(&format!(
            "serving the cluster port on {}",
            server
                .local_addrs()
                .iter()
                .map(|a| a.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));

        // A worker per peer.
        let secret =
            crate::rmp::setup::client_secret(cc.secret.as_ref(), &private).map_err(Error::Rmp)?;
        let mut peers = HashMap::new();
        for n in cc.nodes.iter().filter(|n| n.name != me.name) {
            let mut o = ClientOptions::new(&n.host, cc.cluster_port_of(n));
            o.tls =
                crate::rmp::setup::client_tls_for(n.cert.as_ref(), &public).map_err(Error::Rmp)?;
            o.secret = secret.clone();
            o.connect_timeout = Duration::from_secs(3);
            o.request_timeout = PEER_TIMEOUT;
            let (ptx, prx) = mpsc::channel();
            let (name, etx) = (n.name.clone(), tx.clone());
            thread::Builder::new()
                .name(format!("peer-{name}"))
                .spawn(move || peer_worker(&name, o, &prx, &etx))
                .expect("a thread");
            peers.insert(n.name.clone(), ptx);
        }

        let rt = Rt {
            rata: rata.clone(),
            start,
            machine,
            tokens: HashMap::new(),
            next_token: 1,
            waits: Vec::new(),
            peers,
            tx: tx.clone(),
            ready: None,
            statuses: BTreeMap::new(),
            next_status: Instant::now(),
            status_every: cc.peer_interval.unwrap_or(interval),
            transition: cc.transition_timeout,
            shared: shared.clone(),
            last_state,
        };
        let thread = thread::Builder::new()
            .name("node".into())
            .spawn(move || rt.run(&rx))
            .expect("a thread");
        Ok(Node {
            tx,
            shared,
            thread: Some(thread),
            server: Some(server),
            cluster: true,
        })
    }

    /// The node's state, for the monitor's RMP server to follow.
    pub fn view(&self) -> Arc<crate::rmp::node::NodeView> {
        self.shared.view.clone()
    }

    /// Where the monitor keeps its `status` document, which the cluster
    /// port serves too.
    pub fn status_slot(&self) -> Arc<Mutex<Arc<[u8]>>> {
        self.shared.status.clone()
    }

    /// The node's state document now.
    pub fn state(&self) -> NodeState {
        self.shared
            .doc
            .lock()
            .map(|d| d.clone())
            .unwrap_or_else(|p| p.into_inner().clone())
    }

    /// The node is failing (a `failover = true` check at error): the
    /// primary fails over, any other node fails.
    pub fn fail(&self, reason: String) {
        if self.cluster {
            let _ = self.tx.send(Ev::Fail { reason });
        }
    }

    /// The cluster facts the monitor's checks judge: each peer's
    /// reachability, whether the cluster has one primary, and this node's
    /// state. None for a standalone install.
    pub fn facts(&self, transition: Duration) -> Vec<crate::monitor::check::NodeFact> {
        use crate::monitor::check::{Level, Metric, NodeFact};
        use crate::monitor::jobs::Fact;
        if !self.cluster {
            return Vec::new();
        }
        let doc = self.state();
        let fact = |level: Level, text: String| Fact {
            level,
            value: Some(match level {
                Level::Ok => 0.0,
                Level::Warn => 1.0,
                Level::Error => 2.0,
            }),
            threshold: None,
            text,
        };
        let mut out = Vec::new();
        for (name, p) in &doc.peers {
            let f = if p.reachable {
                fact(Level::Ok, format!("node {name} reachable"))
            } else {
                fact(
                    Level::Warn,
                    match &p.last_answer {
                        Some(t) => format!(
                            "node {name} unreachable (last answer {})",
                            // To the second: the message goes into alerts.
                            t.parse::<crate::datetime::RataTime>().map_or_else(
                                |_| t.clone(),
                                |r| r.datetime().strftime("%Y-%m-%d %H:%M:%S").to_string()
                            )
                        ),
                        None => format!("node {name} unreachable"),
                    },
                )
            };
            out.push(NodeFact {
                metric: Metric::ClusterPeer,
                item: name.clone(),
                fact: f,
            });
        }
        let holding = |s: State| {
            matches!(
                s,
                State::StartingPrimary | State::Primary | State::StoppingPrimary
            )
        };
        let mut primaries: Vec<String> = Vec::new();
        if holding(doc.state) {
            primaries.push(doc.node.clone());
        }
        for (name, p) in &doc.peers {
            if p.reachable && p.state.is_some_and(holding) {
                primaries.push(name.clone());
            }
        }
        let unreachable = doc.peers.values().any(|p| !p.reachable);
        let f = match primaries.len() {
            1 => fact(
                Level::Ok,
                format!("cluster {} primary {}", doc.cluster, primaries[0]),
            ),
            0 if unreachable => fact(
                Level::Warn,
                format!("cluster {}: no reachable node is PRIMARY", doc.cluster),
            ),
            0 => fact(
                Level::Error,
                format!("cluster {} has no primary", doc.cluster),
            ),
            _ => fact(
                Level::Error,
                format!(
                    "cluster {} has two primaries: {}",
                    doc.cluster,
                    primaries.join(", ")
                ),
            ),
        };
        out.push(NodeFact {
            metric: Metric::ClusterPrimary,
            item: doc.cluster.clone(),
            fact: f,
        });
        let (st, since) = self
            .shared
            .entered
            .lock()
            .map(|e| *e)
            .unwrap_or((doc.state, Instant::now()));
        let long = st == doc.state && since.elapsed() > transition * 2;
        let f = match doc.state.phase() {
            Phase::Failed => fact(
                Level::Error,
                format!("node {} is FAILED: {}", doc.node, doc.reason),
            ),
            Phase::Prestarting | Phase::Starting if long => fact(
                Level::Warn,
                format!(
                    "node {} has been {} for {}s",
                    doc.node,
                    doc.state,
                    since.elapsed().as_secs()
                ),
            ),
            _ => fact(Level::Ok, format!("node {} is {}", doc.node, doc.state)),
        };
        out.push(NodeFact {
            metric: Metric::NodeStatus,
            item: doc.node.clone(),
            fact: f,
        });
        out
    }

    /// Add the read-only topics (`node_state`, `node_wait`,
    /// `cluster_status`) to the monitor's normal port.
    pub fn add_topics(&self, t: &mut Topics) -> std::result::Result<(), String> {
        add_read_topics(t, &self.shared, &self.tx)
    }

    /// Stop the node's thread (not its services).
    pub fn stop(mut self) {
        let _ = self.tx.send(Ev::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let Some(s) = self.server.take() {
            s.stop();
        }
    }
}

fn add_read_topics(
    t: &mut Topics,
    shared: &Arc<Shared>,
    tx: &Sender<Ev>,
) -> std::result::Result<(), String> {
    let sh = shared.clone();
    t.add("node_state", move |_| {
        let doc = sh.doc.lock().map(|d| json_of(&d)).unwrap_or(Value::Null);
        Reply::json(&doc)
    })?;
    let wtx = tx.clone();
    t.add_deferred("node_wait", move |req, d| {
        #[derive(Deserialize, Default)]
        struct W {
            #[serde(default)]
            after: u64,
            #[serde(default)]
            service: String,
        }
        let w: W = req.content().unwrap_or_default();
        let _ = wtx.send(Ev::Wait {
            deferred: d,
            after: w.after,
            service: w.service,
        });
    })?;
    let ctx = tx.clone();
    t.add_deferred("cluster_status", move |_, d| {
        let _ = ctx.send(Ev::ClusterStatus { deferred: d });
    })?;
    Ok(())
}

fn add_control_topics(t: &mut Topics, tx: &Sender<Ev>) -> std::result::Result<(), String> {
    #[derive(Deserialize, Default)]
    struct C {
        #[serde(default)]
        role: Option<Role>,
        #[serde(default)]
        force: bool,
        #[serde(default)]
        failover: bool,
        #[serde(default)]
        reason: Option<String>,
        #[serde(default)]
        by: String,
        #[serde(default)]
        service: String,
    }
    for topic in [
        "node_start",
        "node_stop",
        "node_failover",
        "node_promote",
        "node_fail",
    ] {
        let tx = tx.clone();
        t.add_deferred(topic, move |req, d| {
            let c: C = match req.content() {
                Ok(c) => c,
                Err(r) => return d.reply(r),
            };
            let cmd = match req.topic() {
                "node_start" => Command::Start {
                    role: c.role,
                    force: c.force,
                    by: c.by,
                },
                "node_stop" => Command::Stop {
                    failover: c.failover,
                    by: c.by,
                },
                "node_failover" => Command::Failover {
                    force: c.force,
                    reason: c.reason,
                    by: c.by,
                },
                "node_promote" => Command::Promote {
                    force: c.force,
                    by: c.by,
                },
                _ => Command::Fail {
                    reason: match (c.service.is_empty(), c.reason) {
                        (false, Some(r)) => format!("{}: {r}", c.service),
                        (true, Some(r)) => r,
                        (false, None) => format!("{} reported a failure", c.service),
                        (true, None) => "a failure was reported".into(),
                    },
                },
            };
            let _ = tx.send(Ev::Command { deferred: d, cmd });
        })?;
    }
    let atx = tx.clone();
    t.add_deferred("node_ack", move |req, d| match req.content::<Ack>() {
        Ok(ack) => {
            let _ = atx.send(Ev::Ack { deferred: d, ack });
        }
        Err(r) => d.reply(r),
    })?;
    Ok(())
}

/// How the machine begins, from the saved state and the run records.
fn begin_from(rata: &Rata, config: &Config) -> (Saved, Begin) {
    let saved: Saved = fs::read_to_string(super::state_path(rata))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let table = crate::process::scan();
    let live = config
        .services
        .iter()
        .filter(|s| !crate::monitor::is_monitor(rata, s))
        .filter(|s| !(s.explicit_stop && s.run_in.is_none()))
        .any(|s| crate::runrec::read(rata, &s.name).is_some_and(|r| r.live(&table)));
    let begin = match saved.state {
        Some(st)
            if matches!(
                st.phase(),
                Phase::Starting | Phase::Settled | Phase::Stopping
            ) =>
        {
            if live {
                Begin::Resume
            } else {
                Begin::Failed(format!(
                    "the last run ended without a clean stop (it was {st})"
                ))
            }
        }
        Some(State::Failed) => Begin::Failed(if saved.reason.is_empty() {
            "the last run failed".into()
        } else {
            saved.reason.clone()
        }),
        _ => Begin::Stopped,
    };
    (saved, begin)
}

#[derive(Debug)]
enum ReadyKind {
    Start,
    Readiness(String),
}

#[derive(Debug)]
struct ReadyWait {
    kind: ReadyKind,
    since_seq: u64,
    need: BTreeSet<String>,
    warnings: Vec<Issue>,
    failed: Option<String>,
    deadline: Instant,
}

struct Waiter {
    deferred: Deferred,
    after: u64,
    service: String,
    until: Instant,
}

struct PeerJob {
    id: ReqId,
    topic: String,
    content: Option<Box<serde_json::value::RawValue>>,
    timeout: Duration,
    status: bool,
    /// A poll or a notice: skipped while connecting is backing off.
    background: bool,
}

/// Talks to one peer: connects as needed, sends each request, and hands
/// the answers to the runtime. A request that fails on a connection that
/// just ended is sent once more on a new one.
fn peer_worker(name: &str, opts: ClientOptions, rx: &Receiver<PeerJob>, tx: &Sender<Ev>) {
    let mut client: Option<Arc<SharedClient>> = None;
    let mut retry_at = Instant::now();
    while let Ok(job) = rx.recv() {
        if client.as_ref().is_some_and(|c| c.is_closed()) {
            client = None;
        }
        // Polls back off after a failed connect; anything else always tries.
        if client.is_none() && (!job.background || Instant::now() >= retry_at) {
            match SharedClient::connect(opts.clone()) {
                Ok(c) => client = Some(Arc::new(c)),
                Err(_) => retry_at = Instant::now() + Duration::from_secs(1),
            }
        }
        let Some(c) = client.clone() else {
            send_result(tx, name, &job, None);
            continue;
        };
        let (tx, name, opts) = (tx.clone(), name.to_string(), opts.clone());
        thread::spawn(move || {
            let mut r = c.request_timeout(&job.topic, &[], job.content.as_deref(), job.timeout);
            if let Err(e) = &r
                && e.code != crate::rmp::msg::code::TIMEOUT
                && let Ok(fresh) = SharedClient::connect(opts)
            {
                r = fresh.request_timeout(&job.topic, &[], job.content.as_deref(), job.timeout);
                fresh.close();
            }
            let answer = r.ok().map(|r| topics::answer(&r));
            send_result(&tx, &name, &job, answer);
        });
    }
}

fn send_result(tx: &Sender<Ev>, name: &str, job: &PeerJob, answer: Option<Answer>) {
    let ev = if job.status {
        Ev::StatusFetched {
            node: name.to_string(),
            doc: match answer {
                Some(Answer::Ok(v)) => Some(v),
                _ => None,
            },
        }
    } else {
        Ev::PeerReply { id: job.id, answer }
    };
    let _ = tx.send(ev);
}

/// The runtime thread's state.
struct Rt {
    rata: Rata,
    start: Instant,
    machine: Machine,
    tokens: HashMap<Token, Deferred>,
    next_token: Token,
    waits: Vec<Waiter>,
    peers: HashMap<String, Sender<PeerJob>>,
    tx: Sender<Ev>,
    ready: Option<ReadyWait>,
    statuses: BTreeMap<String, (Value, String, bool)>,
    next_status: Instant,
    status_every: Duration,
    transition: Duration,
    shared: Arc<Shared>,
    last_state: Option<State>,
}

impl Rt {
    fn run(mut self, rx: &Receiver<Ev>) {
        let resume = self.machine.resume_actions();
        if self.machine.begun_changed() {
            // FAILED after a crash, or STOPPED after an interrupted start:
            // save it, so nothing reads the old state from state.json, and
            // record it.
            self.changed();
        } else {
            self.publish();
        }
        self.carry_out(resume);
        loop {
            match rx.recv_timeout(TICK) {
                Ok(Ev::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(ev) => self.event(ev),
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.feed(Event::Tick);
            self.tick();
        }
    }

    fn feed(&mut self, ev: Event) {
        let now = now_of(self.start);
        let actions = self.machine.handle(&now, ev);
        self.carry_out(actions);
        // The document may have changed without a new state (what this
        // node knows of its peers).
        self.publish();
    }

    fn token(&mut self, d: Deferred) -> Token {
        let t = self.next_token;
        self.next_token += 1;
        self.tokens.insert(t, d);
        t
    }

    fn event(&mut self, ev: Ev) {
        match ev {
            Ev::Request {
                deferred,
                request,
                ignore,
            } => {
                let token = self.token(deferred);
                self.feed(Event::Request {
                    token,
                    request,
                    ignore,
                });
            }
            Ev::Command { deferred, cmd } => {
                let token = self.token(deferred);
                self.feed(Event::Command(token, cmd));
            }
            Ev::Wait {
                deferred,
                after,
                service,
            } => {
                let seq = self.machine.state().seq;
                if after == 0 || seq > after {
                    let doc = self.wait_doc(&service);
                    deferred.reply(Reply::json(&doc));
                } else {
                    self.waits.push(Waiter {
                        deferred,
                        after,
                        service,
                        until: Instant::now() + WAIT_LIMIT,
                    });
                }
            }
            Ev::Ack { deferred, ack } => {
                let reply = self.ack(&ack);
                deferred.reply(reply);
            }
            Ev::ClusterStatus { deferred } => {
                let doc = self.cluster_status();
                deferred.reply(Reply::json(&doc));
            }
            Ev::PeerReply { id, answer } => match answer {
                Some(a) => self.feed(Event::Reply(id, a)),
                None => self.feed(Event::Unreachable(id)),
            },
            Ev::StatusFetched { node, doc } => {
                let wall = crate::datetime::RataTime::now().to_string();
                match doc {
                    Some(d) => {
                        self.statuses.insert(node, (d, wall, true));
                    }
                    None => {
                        if let Some(e) = self.statuses.get_mut(&node) {
                            e.2 = false;
                        } else {
                            self.statuses
                                .insert(node, (Value::Null, String::new(), false));
                        }
                    }
                }
            }
            Ev::ServicesDone { stop, ok, message } => {
                if stop {
                    self.feed(Event::ServicesStopped);
                } else if !ok {
                    self.ready = None;
                    self.feed(Event::ServicesReady { ok: false, message });
                } else {
                    self.begin_ready_wait(ReadyKind::Start);
                }
            }
            Ev::HookDone { service, seq, ok } => {
                let ack = Ack {
                    service,
                    seq,
                    ok,
                    message: if ok {
                        String::new()
                    } else {
                        "its on_state command failed".into()
                    },
                    warnings: Vec::new(),
                };
                let _ = self.ack(&ack);
            }
            Ev::Fail { reason } => {
                // Nobody waits for the answer.
                let token = self.next_token;
                self.next_token += 1;
                self.feed(Event::Command(token, Command::Fail { reason }));
            }
            Ev::Stop => {}
        }
    }

    /// The state document a `node_wait` answer carries.
    fn wait_doc(&self, service: &str) -> Value {
        let mut doc = json_of(self.machine.state());
        let mode = self.service(service).map_or(StateMode::None, |s| s.state);
        doc["ack"] = json!(mode == StateMode::Ack);
        doc["deadline_ms"] = json!(self.transition.as_millis() as u64);
        doc
    }

    fn service(&self, name: &str) -> Option<Service> {
        Config::load(&self.rata)
            .ok()?
            .services
            .into_iter()
            .find(|s| s.name == name)
    }

    fn ack_services(&self, role: Option<Role>) -> BTreeSet<String> {
        Config::load(&self.rata)
            .map(|c| {
                c.services
                    .into_iter()
                    .filter(|s| s.state == StateMode::Ack && s.runs_in(role))
                    .filter(|s| !crate::monitor::is_monitor(&self.rata, s))
                    .map(|s| s.name)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn begin_ready_wait(&mut self, kind: ReadyKind) {
        let role = self.machine.state().state.role();
        let need = self.ack_services(role);
        let since_seq = self.machine.state().seq;
        self.ready = Some(ReadyWait {
            kind,
            since_seq,
            need,
            warnings: Vec::new(),
            failed: None,
            deadline: Instant::now() + self.transition,
        });
        self.check_ready(false);
    }

    fn ack(&mut self, ack: &Ack) -> Reply {
        let Some(w) = self.ready.as_mut() else {
            return Reply::ok();
        };
        if ack.seq < w.since_seq {
            return Reply::error(
                "stale_seq",
                format!(
                    "seq {} is no longer current (now {})",
                    ack.seq,
                    self.machine.state().seq
                ),
            );
        }
        w.need.remove(&ack.service);
        if !ack.ok {
            w.failed = Some(format!(
                "{}: {}",
                ack.service,
                if ack.message.is_empty() {
                    "not ready"
                } else {
                    &ack.message
                }
            ));
        }
        for x in &ack.warnings {
            w.warnings.push(Issue {
                level: IssueLevel::Warn,
                code: x.code.clone(),
                message: format!("{}: {}", ack.service, x.message),
                detail: x.detail.clone(),
            });
        }
        self.check_ready(false);
        Reply::ok()
    }

    fn check_ready(&mut self, timed_out: bool) {
        let done = self
            .ready
            .as_ref()
            .is_some_and(|w| w.need.is_empty() || w.failed.is_some() || timed_out);
        if !done {
            return;
        }
        let w = self.ready.take().expect("checked");
        if timed_out && !w.need.is_empty() {
            log(&format!(
                "{} did not acknowledge within {}s; going on",
                w.need.iter().cloned().collect::<Vec<_>>().join(", "),
                self.transition.as_secs()
            ));
        }
        match w.kind {
            ReadyKind::Start => self.feed(Event::ServicesReady {
                ok: w.failed.is_none(),
                message: w.failed.unwrap_or_default(),
            }),
            ReadyKind::Readiness(txn) => {
                let not_ready = w.failed.clone().or_else(|| {
                    (timed_out && !w.need.is_empty()).then(|| {
                        format!(
                            "{} did not confirm it is ready within {}s",
                            w.need.iter().cloned().collect::<Vec<_>>().join(", "),
                            self.transition.as_secs()
                        )
                    })
                });
                self.feed(Event::Readiness {
                    txn,
                    ok: not_ready.is_none(),
                    warnings: w.warnings,
                    message: not_ready.unwrap_or_default(),
                });
            }
        }
    }

    fn carry_out(&mut self, actions: Vec<Action>) {
        for a in actions {
            match a {
                Action::Send {
                    id,
                    to,
                    request,
                    background,
                } => {
                    let timeout = match &request {
                        Request::FailoverRequest(_) => {
                            self.transition * 4 + Duration::from_secs(10)
                        }
                        Request::Propose(_) => self.transition * 2 + Duration::from_secs(5),
                        _ => PEER_TIMEOUT,
                    };
                    let job = PeerJob {
                        id,
                        topic: request.topic().to_string(),
                        content: topics::content(&request),
                        timeout,
                        status: false,
                        background,
                    };
                    let sent = self.peers.get(&to).is_some_and(|p| p.send(job).is_ok());
                    if !sent {
                        self.feed(Event::Unreachable(id));
                    }
                }
                Action::Respond(token, answer) => {
                    if let Some(d) = self.tokens.remove(&token) {
                        d.reply(topics::reply(&answer));
                    }
                }
                Action::StartServices(role) => self.services(Op::Start(role)),
                Action::ChangeServices { from, to } => self.services(Op::Change(from, to)),
                Action::StopServices => self.services(Op::Stop),
                Action::AskReadiness(txn) => {
                    self.begin_ready_wait(ReadyKind::Readiness(txn));
                }
                Action::Changed => self.changed(),
                Action::Alert { error, message } => {
                    log(&format!(
                        "{}: {message}",
                        if error { "ERROR" } else { "WARN" }
                    ));
                }
            }
        }
    }

    fn services(&mut self, op: Op) {
        let (rata, tx) = (self.rata.clone(), self.tx.clone());
        thread::spawn(move || {
            let stop = matches!(op, Op::Stop);
            let (ok, message) = run_services(&rata, op);
            let _ = tx.send(Ev::ServicesDone { stop, ok, message });
        });
    }

    fn publish(&mut self) {
        let doc = self.machine.state().clone();
        if let Ok(mut e) = self.shared.entered.lock()
            && e.0 != doc.state
        {
            *e = (doc.state, Instant::now());
        }
        self.shared.view.set(Some(super::follow::info_of(&doc)));
        if let Ok(mut d) = self.shared.doc.lock() {
            *d = doc;
        }
    }

    fn changed(&mut self) {
        self.publish();
        let doc = self.machine.state().clone();
        save(&self.rata, &self.machine.saved(), &doc);
        let new_state = self.last_state != Some(doc.state);
        if new_state {
            history(&self.rata, &doc);
            log(&format!("{} is {}: {}", doc.node, doc.state, doc.reason));
            self.hooks(&doc);
            self.last_state = Some(doc.state);
        }
        // Answer every wait that this change passes.
        let seq = doc.seq;
        let waits = std::mem::take(&mut self.waits);
        for w in waits {
            if seq > w.after {
                let d = self.wait_doc(&w.service);
                w.deferred.reply(Reply::json(&d));
            } else {
                self.waits.push(w);
            }
        }
    }

    /// Run every service's `on_state` command, without a shell.
    fn hooks(&self, doc: &NodeState) {
        let Ok(cfg) = Config::load(&self.rata) else {
            return;
        };
        for s in cfg.services.iter().filter(|s| s.on_state.is_some()) {
            let Some(cmd) = s.on_state_command(&self.rata) else {
                continue;
            };
            let env = node_env(doc);
            let (tx, name, seq, rata) =
                (self.tx.clone(), s.name.clone(), doc.seq, self.rata.clone());
            let ack = s.state == StateMode::Ack;
            thread::spawn(move || {
                let mut c = std::process::Command::new(cmd.program());
                c.args(&cmd.args()[1..])
                    .current_dir(rata.root())
                    .envs(env)
                    .stdin(std::process::Stdio::null());
                let ok = match c.status() {
                    Ok(st) => st.success(),
                    Err(e) => {
                        log(&format!("{name}: on_state: {e}"));
                        false
                    }
                };
                if !ok {
                    log(&format!("{name}: on_state exited with an error"));
                }
                if ack {
                    let _ = tx.send(Ev::HookDone {
                        service: name,
                        seq,
                        ok,
                    });
                }
            });
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        if self.ready.as_ref().is_some_and(|w| now >= w.deadline) {
            self.check_ready(true);
        }
        let waits = std::mem::take(&mut self.waits);
        for w in waits {
            if now >= w.until {
                let d = self.wait_doc(&w.service);
                w.deferred.reply(Reply::json(&d));
            } else {
                self.waits.push(w);
            }
        }
        if now >= self.next_status {
            self.next_status = now + self.status_every;
            // The primary's and the secondary's whole status.
            let wanted: Vec<String> = self
                .machine
                .peer_states()
                .filter(|(_, s, _)| {
                    s.is_some_and(|s| matches!(s.role, Some(Role::Primary | Role::Secondary)))
                })
                .map(|(n, _, _)| n.to_string())
                .collect();
            for n in wanted {
                if let Some(p) = self.peers.get(&n) {
                    let _ = p.send(PeerJob {
                        id: 0,
                        topic: "status".into(),
                        content: None,
                        timeout: PEER_TIMEOUT,
                        status: true,
                        background: true,
                    });
                }
            }
        }
    }

    fn cluster_status(&self) -> Value {
        let mut out = serde_json::Map::new();
        let me = self.machine.state();
        for role in [Role::Primary, Role::Secondary] {
            // This node first: it holds a slot as surely as any peer.
            if me.role == Some(role) {
                let status = self
                    .shared
                    .status
                    .lock()
                    .map(|d| d.clone())
                    .unwrap_or_else(|p| p.into_inner().clone());
                let status = serde_json::from_slice(&status).unwrap_or(Value::Null);
                out.insert(
                    role.as_str().to_string(),
                    json!({
                        "node": me.node,
                        "reachable": true,
                        "as_of": crate::datetime::RataTime::now().to_string(),
                        "state": me.to_json(),
                        "status": status,
                    }),
                );
                continue;
            }
            let holder = self
                .machine
                .peer_states()
                .find(|(_, s, _)| s.is_some_and(|s| s.role == Some(role)))
                .map(|(n, s, reachable)| (n.to_string(), s.cloned(), reachable));
            let v = match holder {
                None => Value::Null,
                Some((n, state, reachable)) => {
                    let (status, as_of, fresh) = self.statuses.get(&n).cloned().unwrap_or((
                        Value::Null,
                        String::new(),
                        false,
                    ));
                    json!({
                        "node": n,
                        "reachable": reachable && fresh,
                        "as_of": as_of,
                        "state": state.map(|s| s.to_json()),
                        "status": status,
                    })
                }
            };
            out.insert(role.as_str().to_string(), v);
        }
        Value::Object(out)
    }
}

/// What to do with the node's services.
#[derive(Debug, Clone, Copy)]
enum Op {
    Start(Role),
    Change(Role, Role),
    Stop,
}

/// Start, change, or stop the node's services, holding the rata lock.
fn run_services(rata: &Rata, op: Op) -> (bool, String) {
    let lock = match crate::lock::Lock::acquire(rata, crate::lock::Lock::wait_limit()) {
        Ok(l) => l,
        Err(e) => return (false, e.to_string()),
    };
    let cfg = match Config::load(rata) {
        Ok(c) => c,
        Err(e) => return (false, e.to_string()),
    };
    let mine: Vec<&Service> = cfg
        .services
        .iter()
        .filter(|s| !crate::monitor::is_monitor(rata, s))
        .collect();
    let (stop, start): (Vec<&Service>, Vec<&Service>) = match op {
        Op::Start(role) => (
            Vec::new(),
            mine.iter()
                .copied()
                .filter(|s| !s.explicit_start && s.runs_in(Some(role)))
                .collect(),
        ),
        Op::Change(from, to) => (
            mine.iter()
                .copied()
                .filter(|s| s.run_in.is_some() && s.runs_in(Some(from)) && !s.runs_in(Some(to)))
                .collect(),
            mine.iter()
                .copied()
                .filter(|s| {
                    !s.explicit_start
                        && s.run_in.is_some()
                        && s.runs_in(Some(to))
                        && !s.runs_in(Some(from))
                })
                .collect(),
        ),
        Op::Stop => (
            mine.iter()
                .copied()
                .filter(|s| !(s.explicit_stop && s.run_in.is_none()))
                .collect(),
            Vec::new(),
        ),
    };
    let mut problems = Vec::new();
    // Jobs whose run_in leaves out the new role stop, as `rata job stop`
    // would stop them.
    #[cfg(feature = "cron")]
    {
        let role = match op {
            Op::Start(r) | Op::Change(_, r) => Some(r),
            Op::Stop => None,
        };
        if let Ok(cron) = crate::cron::CronConfig::load(rata) {
            for job in cron.jobs.iter().filter(|j| !j.runs_in(role)) {
                let st = crate::monitor::jobs::read(rata, &job.name);
                if st.as_ref().is_some_and(|s| s.running().is_some()) {
                    let out = crate::cron::control::stop(rata, job);
                    log(&format!("job {}: {out:?}", job.name));
                }
            }
        }
    }
    for r in crate::service::stop(rata, &stop, None, |_| {}) {
        if !r.ok() {
            problems.push(format!("{} couldn't be stopped", r.name));
        }
        log(&format!("{}: {:?}", r.name, r.outcome));
    }
    match crate::service::start_in_role(rata, &start) {
        Ok(reports) => {
            for r in reports {
                if !r.ok() {
                    problems.push(format!("{} failed to start: {:?}", r.name, r.outcome));
                }
                log(&format!("{}: {:?}", r.name, r.outcome));
            }
        }
        Err(e) => problems.push(e.to_string()),
    }
    drop(lock);
    (problems.is_empty(), problems.join("; "))
}

/// The variables an `on_state` command gets.
pub fn node_env(doc: &NodeState) -> Vec<(String, String)> {
    vec![
        ("RATA_NODE_STATE".into(), doc.state.as_str().into()),
        (
            "RATA_NODE_PREVIOUS".into(),
            doc.previous.map_or("", |s| s.as_str()).into(),
        ),
        (
            "RATA_NODE_ROLE".into(),
            doc.role.map_or("", |r| r.as_str()).into(),
        ),
        ("RATA_NODE_WRITABLE".into(), doc.writable.to_string()),
        ("RATA_NODE_EPOCH".into(), doc.epoch.to_string()),
        ("RATA_NODE_REASON".into(), doc.reason.clone()),
        ("RATA_CLUSTER".into(), doc.cluster.clone()),
        ("RATA_NODE".into(), doc.node.clone()),
    ]
}

/// Save the state: `work/cluster/state.json` holds what the machine saves
/// and the document.
pub fn save(rata: &Rata, saved: &Saved, doc: &NodeState) {
    let mut v = serde_json::to_value(saved).expect("serializable");
    v["doc"] = doc.to_json();
    let path = super::state_path(rata);
    let Some(dir) = path.parent() else { return };
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let tmp = dir.join(".state.json.tmp");
    let text = serde_json::to_string_pretty(&v).expect("JSON") + "\n";
    let ok = fs::File::create(&tmp)
        .and_then(|mut f| {
            f.write_all(text.as_bytes())?;
            f.sync_all()
        })
        .and_then(|()| fs::rename(&tmp, &path));
    if let Err(e) = ok {
        log(&format!("cannot save {}: {e}", path.display()));
    }
}

/// The columns of the history, `work/monitor/node_YYYYMMDD.csv`, a row
/// per change of state.
pub const HISTORY_HEADER: &[&str] = &[
    "time", "node", "state", "previous", "role", "epoch", "reason",
];

/// Add a row to the node's history, `work/monitor/node_YYYYMMDD.csv`.
pub fn history(rata: &Rata, doc: &NodeState) {
    let now = crate::datetime::RataTime::now();
    let date = now.datetime().date();
    let dir = rata.monitor_dir();
    let path: PathBuf = dir.join(format!(
        "node_{:04}{:02}{:02}.csv",
        date.year(),
        date.month(),
        date.day()
    ));
    let _ = fs::create_dir_all(&dir);
    let new = !path.exists();
    let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    let field = |s: &str| {
        if s.contains([',', '"', '\n']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    if new {
        let _ = writeln!(f, "{}", HISTORY_HEADER.join(","));
    }
    let _ = writeln!(
        f,
        "{},{},{},{},{},{},{}",
        now,
        field(&doc.node),
        doc.state,
        doc.previous.map_or("", |s| s.as_str()),
        doc.role.map_or("", |r| r.as_str()),
        doc.epoch,
        field(&doc.reason)
    );
}

/// A standalone install: serve the state `rata start` and `rata stop`
/// save, and answer `node_wait`s when it changes.
fn standalone_loop(rata: &Rata, shared: &Arc<Shared>, rx: &Receiver<Ev>) {
    let mut waits: Vec<Waiter> = Vec::new();
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(Ev::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(Ev::Wait {
                deferred,
                after,
                service,
            }) => waits.push(Waiter {
                deferred,
                after,
                service,
                until: Instant::now() + WAIT_LIMIT,
            }),
            Ok(Ev::ClusterStatus { deferred }) => {
                deferred.reply(Reply::json(&json!({"primary": null, "secondary": null})))
            }
            Ok(Ev::Command { deferred, .. }) | Ok(Ev::Ack { deferred, .. }) => {
                deferred.reply(Reply::error(
                    "not_primary",
                    "a standalone install (no cluster.toml) is managed by rata start and rata stop",
                ))
            }
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
        }
        let doc = super::standalone_doc(rata);
        if let Ok(mut e) = shared.entered.lock()
            && e.0 != doc.state
        {
            *e = (doc.state, Instant::now());
        }
        if let Ok(mut d) = shared.doc.lock() {
            *d = doc.clone();
        }
        let now = Instant::now();
        let ws = std::mem::take(&mut waits);
        for w in ws {
            if w.after == 0 || doc.seq > w.after || now >= w.until {
                let _ = &w.service;
                w.deferred.reply(Reply::json(&doc.to_json()));
            } else {
                waits.push(w);
            }
        }
    }
}

/// The services of a standalone install's node, for `run_in`: whether the
/// node's saved state leaves them out.
pub fn standalone_services_role(state: State) -> Option<Role> {
    match state.phase() {
        Phase::Starting | Phase::Settled | Phase::Stopping => state.role(),
        _ => None,
    }
}

#[allow(dead_code)]
fn services_of(doc: &NodeState) -> Services {
    doc.services
}
