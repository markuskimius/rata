//! Simulation tests: several machines over a network that delays, drops,
//! and partitions, with crashes. The safety property: at no moment do two
//! nodes run their services as the primary, unless an operator forced it.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};

use super::*;

/// A small deterministic random number generator (xorshift).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

#[derive(Debug)]
enum Msg {
    Deliver {
        to: usize,
        from: usize,
        id: ReqId,
        request: Request,
    },
    Reply {
        to: usize,
        id: ReqId,
        answer: Option<Answer>,
    },
    Ready {
        node: usize,
        epoch_of_life: u64,
    },
    Stopped {
        node: usize,
        epoch_of_life: u64,
    },
    Readiness {
        node: usize,
        txn: String,
        epoch_of_life: u64,
    },
}

struct Node {
    machine: Option<Machine>,
    saved: Saved,
    /// Which role the node's services run as (from the moment they start
    /// until they have stopped).
    services: Option<Role>,
    /// Bumped when the node crashes, so its old timers are ignored.
    epoch_of_life: u64,
    /// Requests from peers waiting for an answer: token → (from, id).
    waiting: HashMap<Token, (usize, ReqId)>,
    /// Answers to commands: token → answer.
    answers: HashMap<Token, Answer>,
}

struct Sim {
    names: Vec<String>,
    roles: Vec<Role>,
    nodes: Vec<Node>,
    time: u64,
    seq: u64,
    queue: BinaryHeap<(Reverse<u64>, Reverse<u64>, usize)>,
    msgs: HashMap<usize, Msg>,
    next_msg: usize,
    cut: HashSet<(usize, usize)>,
    rng: Rng,
    next_token: Token,
    /// Set when an operator forced something: the safety check is off.
    forced: bool,
    prestart_timeout: Option<u64>,
    /// Drop this share of messages (percent).
    loss: u64,
    max_primaries: usize,
}

fn setup_for(names: &[String], roles: &[Role], i: usize, prestart: Option<u64>) -> Setup {
    Setup {
        cluster: "TEST".into(),
        node: names[i].clone(),
        host: format!("{}.example", names[i].to_lowercase()),
        default_role: roles[i],
        rank: rank_of(roles[i], i),
        peers: (0..names.len())
            .filter(|&j| j != i)
            .map(|j| PeerInfo {
                name: names[j].clone(),
                rank: rank_of(roles[j], j),
                default_role: roles[j],
            })
            .collect(),
        prestart_timeout_ms: prestart,
        transition_timeout_ms: 3_000,
        failover_cooldown_ms: 60_000,
        poll_ms: 1_000,
    }
}

impl Sim {
    fn new(roles: &[Role], seed: u64, prestart_timeout: Option<u64>) -> Sim {
        let names: Vec<String> = (0..roles.len())
            .map(|i| ["NY1", "NY2", "NJ1", "NJ2", "NJ3"][i].to_string())
            .collect();
        let mut sim = Sim {
            names: names.clone(),
            roles: roles.to_vec(),
            nodes: Vec::new(),
            time: 1_000,
            seq: 0,
            queue: BinaryHeap::new(),
            msgs: HashMap::new(),
            next_msg: 0,
            cut: HashSet::new(),
            rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            next_token: 1,
            forced: false,
            prestart_timeout,
            loss: 0,
            max_primaries: 0,
        };
        for i in 0..roles.len() {
            let m = Machine::new(
                setup_for(&names, roles, i, prestart_timeout),
                Saved::default(),
                Begin::Stopped,
                &sim.now(),
            );
            sim.nodes.push(Node {
                machine: Some(m),
                saved: Saved::default(),
                services: None,
                epoch_of_life: 0,
                waiting: HashMap::new(),
                answers: HashMap::new(),
            });
        }
        sim
    }

    fn now(&self) -> Now {
        Now {
            ms: self.time,
            wall: format!("t{}", self.time),
        }
    }

    fn i(&self, name: &str) -> usize {
        self.names.iter().position(|n| n == name).expect("a node")
    }

    fn state(&self, name: &str) -> State {
        self.nodes[self.i(name)]
            .machine
            .as_ref()
            .map_or(State::Stopped, |m| m.state().state)
    }

    fn doc(&self, name: &str) -> NodeState {
        self.nodes[self.i(name)]
            .machine
            .as_ref()
            .expect("up")
            .state()
            .clone()
    }

    fn linked(&self, a: usize, b: usize) -> bool {
        self.nodes[a].machine.is_some()
            && self.nodes[b].machine.is_some()
            && !self.cut.contains(&(a.min(b), a.max(b)))
    }

    fn schedule(&mut self, delay: u64, msg: Msg) {
        let id = self.next_msg;
        self.next_msg += 1;
        self.msgs.insert(id, msg);
        self.seq += 1;
        self.queue
            .push((Reverse(self.time + delay), Reverse(self.seq), id));
    }

    fn delay(&mut self) -> u64 {
        1 + self.rng.below(40)
    }

    /// Hand an event to a node and carry out its actions.
    fn feed(&mut self, i: usize, event: Event) {
        let now = self.now();
        let Some(m) = self.nodes[i].machine.as_mut() else {
            return;
        };
        let actions = m.handle(&now, event);
        let saved = m.saved();
        self.nodes[i].saved = saved;
        for a in actions {
            self.act(i, a);
        }
        self.check();
    }

    fn act(&mut self, i: usize, a: Action) {
        let epoch_of_life = self.nodes[i].epoch_of_life;
        match a {
            Action::Send {
                id, to, request, ..
            } => {
                let j = self.i(&to);
                let d = self.delay();
                if self.linked(i, j) && !self.rng.chance(self.loss) {
                    self.schedule(
                        d,
                        Msg::Deliver {
                            to: j,
                            from: i,
                            id,
                            request,
                        },
                    );
                } else {
                    self.schedule(
                        d + 20,
                        Msg::Reply {
                            to: i,
                            id,
                            answer: None,
                        },
                    );
                }
            }
            Action::Respond(token, answer) => {
                if let Some((from, id)) = self.nodes[i].waiting.remove(&token) {
                    let d = self.delay();
                    let answer = if self.linked(i, from) && !self.rng.chance(self.loss) {
                        Some(answer)
                    } else {
                        None
                    };
                    self.schedule(
                        d,
                        Msg::Reply {
                            to: from,
                            id,
                            answer,
                        },
                    );
                } else {
                    self.nodes[i].answers.insert(token, answer);
                }
            }
            Action::StartServices(role) => {
                self.nodes[i].services = Some(role);
                let d = 5 + self.rng.below(200);
                self.schedule(
                    d,
                    Msg::Ready {
                        node: i,
                        epoch_of_life,
                    },
                );
            }
            Action::ChangeServices { to, .. } => {
                self.nodes[i].services = Some(to);
                let d = 5 + self.rng.below(200);
                self.schedule(
                    d,
                    Msg::Ready {
                        node: i,
                        epoch_of_life,
                    },
                );
            }
            Action::StopServices => {
                let d = 5 + self.rng.below(300);
                self.schedule(
                    d,
                    Msg::Stopped {
                        node: i,
                        epoch_of_life,
                    },
                );
            }
            Action::AskReadiness(txn) => {
                let d = 5 + self.rng.below(100);
                self.schedule(
                    d,
                    Msg::Readiness {
                        node: i,
                        txn,
                        epoch_of_life,
                    },
                );
            }
            Action::Changed | Action::Alert { .. } => {}
        }
    }

    fn check(&mut self) {
        let primaries: Vec<&str> = self
            .nodes
            .iter()
            .zip(&self.names)
            .filter(|(n, _)| n.services == Some(Role::Primary))
            .map(|(_, name)| name.as_str())
            .collect();
        self.max_primaries = self.max_primaries.max(primaries.len());
        if !self.forced {
            assert!(
                primaries.len() <= 1,
                "two nodes run as primary at t={}: {primaries:?}; states: {:?}",
                self.time,
                self.states()
            );
        }
    }

    fn states(&self) -> BTreeMap<String, String> {
        self.names
            .iter()
            .zip(&self.nodes)
            .map(|(n, node)| {
                (
                    n.clone(),
                    node.machine.as_ref().map_or("DOWN".to_string(), |m| {
                        format!("{}@{}", m.state().state, m.state().epoch)
                    }),
                )
            })
            .collect()
    }

    /// Run the network for `ms`, ticking every node every 250 ms.
    fn run(&mut self, ms: u64) {
        let end = self.time + ms;
        let mut next_tick = self.time;
        loop {
            let next_msg = self.queue.peek().map(|(Reverse(t), _, _)| *t);
            let t = match next_msg {
                Some(t) if t <= next_tick => t,
                _ => next_tick,
            };
            if t > end {
                break;
            }
            self.time = t;
            if next_msg == Some(t) && t <= next_tick {
                let (_, _, id) = self.queue.pop().expect("peeked");
                let msg = self.msgs.remove(&id).expect("scheduled");
                self.deliver(msg);
            } else {
                for i in 0..self.nodes.len() {
                    self.feed(i, Event::Tick);
                }
                next_tick += 250;
            }
        }
        self.time = end;
    }

    fn deliver(&mut self, msg: Msg) {
        match msg {
            Msg::Deliver {
                to,
                from,
                id,
                request,
            } => {
                if self.nodes[to].machine.is_none() {
                    let d = self.delay();
                    self.schedule(
                        d,
                        Msg::Reply {
                            to: from,
                            id,
                            answer: None,
                        },
                    );
                    return;
                }
                let token = self.next_token;
                self.next_token += 1;
                self.nodes[to].waiting.insert(token, (from, id));
                self.feed(
                    to,
                    Event::Request {
                        token,
                        request,
                        ignore: Vec::new(),
                    },
                );
            }
            Msg::Reply { to, id, answer } => {
                let ev = match answer {
                    Some(a) => Event::Reply(id, a),
                    None => Event::Unreachable(id),
                };
                self.feed(to, ev);
            }
            Msg::Ready {
                node,
                epoch_of_life,
            } => {
                if self.nodes[node].epoch_of_life == epoch_of_life {
                    self.feed(
                        node,
                        Event::ServicesReady {
                            ok: true,
                            message: String::new(),
                        },
                    );
                }
            }
            Msg::Stopped {
                node,
                epoch_of_life,
            } => {
                if self.nodes[node].epoch_of_life == epoch_of_life {
                    self.nodes[node].services = None;
                    self.feed(node, Event::ServicesStopped);
                }
            }
            Msg::Readiness {
                node,
                txn,
                epoch_of_life,
            } => {
                if self.nodes[node].epoch_of_life == epoch_of_life {
                    self.feed(
                        node,
                        Event::Readiness {
                            txn,
                            ok: true,
                            warnings: Vec::new(),
                            message: String::new(),
                        },
                    );
                }
            }
        }
    }

    fn command(&mut self, name: &str, cmd: Command) -> Token {
        let i = self.i(name);
        let token = self.next_token;
        self.next_token += 1;
        self.feed(i, Event::Command(token, cmd));
        token
    }

    fn answer(&self, name: &str, token: Token) -> Option<&Answer> {
        self.nodes[self.i(name)].answers.get(&token)
    }

    fn start(&mut self, name: &str) -> Token {
        self.command(
            name,
            Command::Start {
                role: None,
                force: false,
                by: "test".into(),
            },
        )
    }

    fn crash(&mut self, i: usize) {
        self.nodes[i].machine = None;
        self.nodes[i].services = None;
        self.nodes[i].epoch_of_life += 1;
        self.nodes[i].waiting.clear();
    }

    fn restart(&mut self, i: usize) {
        if self.nodes[i].machine.is_some() {
            return;
        }
        let m = Machine::new(
            setup_for(&self.names, &self.roles, i, self.prestart_timeout),
            self.nodes[i].saved.clone(),
            Begin::Failed("ended without a clean stop".into()),
            &self.now(),
        );
        self.nodes[i].machine = Some(m);
    }

    fn cut_link(&mut self, a: usize, b: usize) {
        self.cut.insert((a.min(b), a.max(b)));
    }

    fn heal(&mut self) {
        self.cut.clear();
    }
}

const P: Role = Role::Primary;
const S: Role = Role::Secondary;
const T: Role = Role::Tertiary;

fn started() -> Sim {
    let mut sim = Sim::new(&[P, S, T], 1, None);
    sim.start("NY1");
    sim.run(2_000);
    sim.start("NY2");
    sim.start("NJ1");
    sim.run(3_000);
    sim
}

#[test]
fn a_cluster_starts_in_its_default_roles() {
    let sim = started();
    assert_eq!(sim.state("NY1"), State::Primary);
    assert_eq!(sim.state("NY2"), State::Secondary);
    assert_eq!(sim.state("NJ1"), State::Tertiary);
    assert_eq!(sim.doc("NY1").epoch, 1);
    assert_eq!(sim.doc("NY2").epoch, 1, "the others learn the epoch");
}

#[test]
fn nodes_started_together_agree() {
    for seed in 0..40 {
        let mut sim = Sim::new(&[P, S, T], seed, None);
        sim.start("NY2");
        sim.start("NY1");
        sim.start("NJ1");
        sim.run(5_000);
        assert_eq!(
            sim.state("NY1"),
            State::Primary,
            "seed {seed}: {:?}",
            sim.states()
        );
        assert_eq!(
            sim.state("NY2"),
            State::Secondary,
            "seed {seed}: {:?}",
            sim.states()
        );
    }
}

#[test]
fn a_default_secondary_alone_stays_secondary() {
    let mut sim = Sim::new(&[P, S], 3, Some(10_000));
    sim.crash(0);
    let t = sim.start("NY2");
    sim.run(20_000);
    assert_eq!(sim.state("NY2"), State::Secondary);
    assert!(matches!(sim.answer("NY2", t), Some(Answer::Ok(_))));
}

#[test]
fn a_default_primary_alone_waits_then_starts_after_the_timeout() {
    let mut sim = Sim::new(&[P, S], 4, Some(10_000));
    sim.crash(1);
    sim.start("NY1");
    sim.run(5_000);
    assert_eq!(sim.state("NY1"), State::PrestartingPrimary);
    sim.run(10_000);
    assert_eq!(sim.state("NY1"), State::Primary);
}

#[test]
fn without_a_timeout_a_primary_waits_for_its_peers() {
    let mut sim = Sim::new(&[P, S], 5, None);
    sim.crash(1);
    sim.start("NY1");
    sim.run(60_000);
    assert_eq!(sim.state("NY1"), State::PrestartingPrimary);
    sim.restart(1);
    sim.run(3_000);
    assert_eq!(sim.state("NY1"), State::Primary, "{:?}", sim.states());
    let t = sim.command(
        "NY1",
        Command::Start {
            role: Some(P),
            force: true,
            by: String::new(),
        },
    );
    assert!(matches!(sim.answer("NY1", t), Some(Answer::Error(_))));
}

#[test]
fn force_starts_a_waiting_primary() {
    let mut sim = Sim::new(&[P, S], 6, None);
    sim.crash(1);
    sim.start("NY1");
    sim.run(3_000);
    sim.command(
        "NY1",
        Command::Start {
            role: None,
            force: true,
            by: String::new(),
        },
    );
    sim.run(2_000);
    assert_eq!(sim.state("NY1"), State::Primary);
}

#[test]
fn failover_from_either_node() {
    for on in ["NY1", "NY2"] {
        let mut sim = started();
        let t = sim.command(
            on,
            Command::Failover {
                force: false,
                reason: Some("disk".into()),
                by: "mark".into(),
            },
        );
        sim.run(3_000);
        assert_eq!(
            sim.state("NY2"),
            State::Primary,
            "on {on}: {:?}",
            sim.states()
        );
        assert_eq!(sim.state("NY1"), State::Failed);
        let a = sim.answer(on, t).expect("answered");
        let Answer::Ok(v) = a else {
            panic!("on {on}: {a:?}")
        };
        assert_eq!(v["primary"], "NY2");
        assert_eq!(v["epoch"], 2);
        let h = sim.doc("NY1").handoff.expect("a handoff");
        assert_eq!((h.to.as_str(), h.epoch), ("NY2", 2));
        assert!(sim.doc("NY1").reason.contains("disk"));
        assert_eq!(sim.doc("NY2").epoch, 2);
    }
}

#[test]
fn a_failed_over_primary_restarts_as_secondary() {
    let mut sim = started();
    sim.command(
        "NY1",
        Command::Failover {
            force: false,
            reason: None,
            by: String::new(),
        },
    );
    sim.run(3_000);
    sim.start("NY1");
    sim.run(3_000);
    assert_eq!(sim.state("NY1"), State::Secondary, "{:?}", sim.states());
}

#[test]
fn promotion_fills_the_secondary_slot() {
    let mut sim = started();
    sim.command(
        "NY2",
        Command::Failover {
            force: false,
            reason: None,
            by: String::new(),
        },
    );
    sim.run(3_000);
    let t = sim.command(
        "NJ1",
        Command::Promote {
            force: false,
            by: String::new(),
        },
    );
    sim.run(3_000);
    assert_eq!(sim.state("NJ1"), State::Secondary, "{:?}", sim.states());
    assert!(matches!(sim.answer("NJ1", t), Some(Answer::Ok(_))));
    // A second promotion is refused: the slot is taken.
    let t = sim.command(
        "NJ1",
        Command::Promote {
            force: false,
            by: String::new(),
        },
    );
    assert!(matches!(sim.answer("NJ1", t), Some(Answer::Error(_))));
}

#[test]
fn promotion_is_refused_while_there_is_a_secondary() {
    let mut sim = started();
    let t = sim.command(
        "NJ1",
        Command::Promote {
            force: false,
            by: String::new(),
        },
    );
    sim.run(1_000);
    assert_eq!(
        sim.answer("NJ1", t).and_then(Answer::code),
        Some("role_taken")
    );
    assert_eq!(sim.state("NJ1"), State::Tertiary);
}

#[test]
fn stopping_the_primary_leaves_no_primary_until_a_failover() {
    let mut sim = started();
    let t = sim.command(
        "NY1",
        Command::Stop {
            failover: false,
            by: String::new(),
        },
    );
    sim.run(2_000);
    assert_eq!(sim.state("NY1"), State::Stopped);
    assert_eq!(sim.state("NY2"), State::Secondary);
    let Some(Answer::Ok(v)) = sim.answer("NY1", t) else {
        panic!()
    };
    assert!(v["warning"].as_str().unwrap().contains("no primary"));
    // The stopped primary answers, so no --force is needed.
    let t = sim.command(
        "NY2",
        Command::Failover {
            force: false,
            reason: None,
            by: String::new(),
        },
    );
    sim.run(2_000);
    assert_eq!(sim.state("NY2"), State::Primary, "{:?}", sim.states());
    assert!(matches!(sim.answer("NY2", t), Some(Answer::Ok(_))));
}

#[test]
fn stop_with_failover_hands_over_and_ends_stopped() {
    let mut sim = started();
    sim.command(
        "NY1",
        Command::Stop {
            failover: true,
            by: String::new(),
        },
    );
    sim.run(3_000);
    assert_eq!(sim.state("NY1"), State::Stopped);
    assert_eq!(sim.state("NY2"), State::Primary);
}

#[test]
fn failover_needs_force_when_the_primary_is_unreachable() {
    let mut sim = started();
    sim.cut_link(0, 1);
    sim.cut_link(1, 2);
    let t = sim.command(
        "NY2",
        Command::Failover {
            force: false,
            reason: None,
            by: String::new(),
        },
    );
    sim.run(2_000);
    assert_eq!(
        sim.answer("NY2", t).and_then(Answer::code),
        Some("peer_unreachable")
    );
    assert_eq!(sim.state("NY2"), State::Secondary);
    // Forced: two primaries until the partition heals; then the older one
    // fails.
    sim.forced = true;
    sim.command(
        "NY2",
        Command::Failover {
            force: true,
            reason: None,
            by: String::new(),
        },
    );
    sim.run(2_000);
    assert_eq!(sim.state("NY2"), State::Primary);
    assert_eq!(sim.state("NY1"), State::Primary);
    sim.heal();
    sim.run(5_000);
    assert_eq!(sim.state("NY1"), State::Failed, "{:?}", sim.states());
    assert_eq!(sim.state("NY2"), State::Primary);
}

#[test]
fn a_lost_commit_is_recovered_from_the_handoff() {
    let mut sim = started();
    sim.command(
        "NY1",
        Command::Failover {
            force: false,
            reason: None,
            by: String::new(),
        },
    );
    // Let the proposal through, then cut the link before the commit.
    sim.run(150);
    sim.cut_link(0, 1);
    sim.run(3_000);
    assert_eq!(sim.state("NY1"), State::Failed);
    sim.heal();
    sim.run(15_000);
    assert_eq!(sim.state("NY2"), State::Primary, "{:?}", sim.states());
}

#[test]
fn a_strict_start_fails_when_its_slot_is_taken() {
    let mut sim = started();
    sim.command(
        "NJ1",
        Command::Stop {
            failover: false,
            by: String::new(),
        },
    );
    sim.run(1_000);
    let t = sim.command(
        "NJ1",
        Command::Start {
            role: Some(P),
            force: false,
            by: String::new(),
        },
    );
    sim.run(2_000);
    assert_eq!(sim.state("NJ1"), State::Failed);
    assert_eq!(
        sim.answer("NJ1", t).and_then(Answer::code),
        Some("role_taken")
    );
}

#[test]
fn a_failing_primary_fails_over_by_itself() {
    let mut sim = started();
    sim.command(
        "NY1",
        Command::Fail {
            reason: "disk.used_pct at error".into(),
        },
    );
    sim.run(3_000);
    assert_eq!(sim.state("NY1"), State::Failed);
    assert_eq!(sim.state("NY2"), State::Primary);
}

#[test]
fn a_failing_secondary_fails() {
    let mut sim = started();
    sim.command(
        "NY2",
        Command::Fail {
            reason: "journal corrupt".into(),
        },
    );
    sim.run(1_000);
    assert_eq!(sim.state("NY2"), State::Failed);
    assert_eq!(sim.state("NY1"), State::Primary);
}

#[test]
fn a_standalone_node_is_primary() {
    let setup = Setup {
        cluster: String::new(),
        node: "mbp".into(),
        host: "mbp".into(),
        default_role: P,
        rank: 0,
        peers: Vec::new(),
        prestart_timeout_ms: None,
        transition_timeout_ms: 1_000,
        failover_cooldown_ms: 1_000,
        poll_ms: 1_000,
    };
    let now = Now {
        ms: 0,
        wall: "t0".into(),
    };
    let mut m = Machine::new(setup, Saved::default(), Begin::Stopped, &now);
    let a = m.handle(
        &now,
        Event::Command(
            1,
            Command::Start {
                role: None,
                force: false,
                by: String::new(),
            },
        ),
    );
    assert_eq!(m.state().state, State::StartingPrimary);
    assert!(a.contains(&Action::StartServices(P)));
    let a = m.handle(
        &now,
        Event::ServicesReady {
            ok: true,
            message: String::new(),
        },
    );
    assert_eq!(m.state().state, State::Primary);
    assert!(
        a.iter()
            .any(|x| matches!(x, Action::Respond(1, Answer::Ok(_))))
    );
    assert!(
        !a.iter().any(|x| matches!(x, Action::Send { .. })),
        "a standalone node has no peers"
    );
}

/// Random operations over a lossy, partitioned network with crashes: never
/// two primaries (no operator forces anything, and starting nodes wait for
/// their peers).
#[test]
fn random_runs_never_have_two_primaries() {
    for seed in 0..60 {
        let roles: &[Role] = if seed % 3 == 0 {
            &[P, S, T, T]
        } else {
            &[P, S, T]
        };
        let mut sim = Sim::new(roles, seed, None);
        sim.loss = seed % 7;
        for step in 0..120 {
            let n = sim.nodes.len() as u64;
            let i = sim.rng.below(n) as usize;
            let name = sim.names[i].clone();
            match sim.rng.below(14) {
                0..=2 => {
                    sim.start(&name);
                }
                3 => {
                    let failover = sim.rng.chance(50);
                    sim.command(
                        &name,
                        Command::Stop {
                            failover,
                            by: String::new(),
                        },
                    );
                }
                4 | 5 => {
                    sim.command(
                        &name,
                        Command::Failover {
                            force: false,
                            reason: None,
                            by: String::new(),
                        },
                    );
                }
                6 => {
                    sim.command(
                        &name,
                        Command::Promote {
                            force: false,
                            by: String::new(),
                        },
                    );
                }
                7 => {
                    sim.command(
                        &name,
                        Command::Fail {
                            reason: format!("step {step}"),
                        },
                    );
                }
                8 => {
                    let j = sim.rng.below(n) as usize;
                    if i != j {
                        sim.cut_link(i, j);
                    }
                }
                9 => sim.heal(),
                10 => sim.crash(i),
                11 => sim.restart(i),
                12 => {
                    let role = [P, S, T][sim.rng.below(3) as usize];
                    sim.command(
                        &name,
                        Command::Start {
                            role: Some(role),
                            force: false,
                            by: String::new(),
                        },
                    );
                }
                _ => {}
            }
            let ms = sim.rng.below(1_500);
            sim.run(ms);
        }
        // Heal everything: the cluster settles with at most one primary.
        sim.heal();
        for i in 0..sim.nodes.len() {
            sim.restart(i);
        }
        sim.run(20_000);
        let primaries = sim
            .names
            .clone()
            .into_iter()
            .filter(|n| sim.state(n) == State::Primary)
            .count();
        assert!(primaries <= 1, "seed {seed}: {:?}", sim.states());
    }
}

/// With `prestart_timeout`, and partitions, two primaries can happen (the
/// risk the design accepts), but once the network heals the epochs leave
/// one.
#[test]
fn after_a_heal_one_primary_is_left() {
    for seed in 0..30 {
        let mut sim = Sim::new(&[P, S, T], 100 + seed, Some(3_000));
        sim.forced = true;
        sim.cut_link(0, 1);
        sim.cut_link(0, 2);
        sim.start("NY2");
        sim.start("NJ1");
        sim.run(2_000);
        sim.command(
            "NY2",
            Command::Failover {
                force: true,
                reason: None,
                by: String::new(),
            },
        );
        sim.start("NY1");
        sim.run(8_000);
        sim.heal();
        sim.run(10_000);
        let primaries = sim
            .names
            .clone()
            .into_iter()
            .filter(|n| sim.state(n) == State::Primary)
            .count();
        assert_eq!(primaries, 1, "seed {seed}: {:?}", sim.states());
    }
}

/// What the machine saved, then a new machine from it, as a monitor that
/// restarts makes.
#[test]
fn a_restarted_monitor_keeps_the_record_of_its_state() {
    let names: Vec<String> = ["NY1", "NY2"].iter().map(|s| s.to_string()).collect();
    let at = |ms: u64| Now {
        ms,
        wall: format!("t{ms}"),
    };
    let saved = Saved {
        state: Some(State::Secondary),
        reason: "started (rata start by mark)".into(),
        epoch: 3,
        seq: 15,
        since: Some("t100".into()),
        previous: Some(State::StartingSecondary),
        ..Saved::default()
    };
    let setup = || setup_for(&names, &[P, S], 1, None);

    // Only the monitor restarted: the same state, since, previous, and
    // reason, and no change.
    let m = Machine::new(setup(), saved.clone(), Begin::Resume, &at(900));
    let ns = m.state();
    assert_eq!(
        (
            ns.state,
            ns.since.as_str(),
            ns.previous,
            ns.reason.as_str(),
            ns.seq
        ),
        (
            State::Secondary,
            "t100",
            Some(State::StartingSecondary),
            "started (rata start by mark)",
            15
        )
    );
    assert!(!m.begun_changed());
    // And it saves them for the next restart.
    let again = m.saved();
    assert_eq!(
        (again.since.as_deref(), again.previous),
        (Some("t100"), Some(State::StartingSecondary))
    );

    // A state.json from before these were saved: since is now.
    let old = Saved {
        since: None,
        previous: None,
        ..saved.clone()
    };
    let m = Machine::new(setup(), old, Begin::Resume, &at(900));
    assert_eq!(
        (m.state().since.as_str(), m.state().previous),
        ("t900", None)
    );

    // The node went down with its services: FAILED, a change from the
    // saved state, numbered and dated as one.
    let crash = Begin::Failed("the last run ended without a clean stop (it was SECONDARY)".into());
    let m = Machine::new(setup(), saved.clone(), crash, &at(900));
    let ns = m.state();
    assert_eq!(
        (ns.state, ns.since.as_str(), ns.previous, ns.seq),
        (State::Failed, "t900", Some(State::Secondary), 16)
    );
    assert!(ns.reason.contains("without a clean stop"), "{}", ns.reason);
    assert!(m.begun_changed());
    assert_eq!(m.saved().state, Some(State::Failed));

    // Still FAILED at the next restart: no change, the same record.
    let failed = m.saved();
    let m = Machine::new(
        setup(),
        failed,
        Begin::Failed("the last run failed".into()),
        &at(2000),
    );
    assert_eq!(
        (m.state().since.as_str(), m.state().seq, m.begun_changed()),
        ("t900", 16, false)
    );
    assert!(m.state().reason.contains("without a clean stop"));

    // A start the restart interrupted: STOPPED, a change.
    let starting = Saved {
        state: Some(State::PrestartingSecondary),
        ..saved.clone()
    };
    let m = Machine::new(setup(), starting, Begin::Resume, &at(900));
    assert_eq!(
        (m.state().state, m.state().previous, m.begun_changed()),
        (State::Stopped, Some(State::PrestartingSecondary), true)
    );
    assert!(
        m.state().reason.contains("interrupted"),
        "{}",
        m.state().reason
    );

    // A new install: STOPPED, not a change.
    let m = Machine::new(setup(), Saved::default(), Begin::Stopped, &at(900));
    assert_eq!(
        (m.state().state, m.state().seq, m.begun_changed()),
        (State::Stopped, 1, false)
    );
}
