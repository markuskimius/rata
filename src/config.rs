//! The service configuration file, `$RATA/work/cfg/service.toml`.
//!
//! ```toml
//! version = 1                                  # optional; only 1 is accepted
//!
//! [[service]]
//! name           = "WEB_API"                     # required
//! description    = "Web API Server"              # optional
//! start          = "${RATA}/bin/api --port 8080" # required; string or array
//! psline         = "..."                         # optional; defaults to start
//! stop_timeout   = 10                            # optional; seconds; default 10
//! explicit_start = false                         # optional; see Service
//! explicit_stop  = false                         # optional; see Service
//! port           = 7767                          # optional; serve RMP here
//!
//! [[service]]                                  # no start: a remote service,
//! name = "PROD2_MONITOR"                       # reached over RMP
//! host = "prod2.example.com"
//! port = 7767
//! ```
//!
//! RMP settings ([`RmpSettings`]) may also appear before the first
//! `[[service]]`, as defaults for every service.
//!
//! Service names are case-sensitive in the file. On the command line they
//! match case-insensitively when only one service matches (see
//! [`Config::service`]).

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::de::{self, Deserializer, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use toml::Spanned;

use crate::cmdline::CommandLine;
use crate::env::Rata;
use crate::error::{Error, Result};

/// The only config format version this release understands.
pub const CONFIG_VERSION: i64 = 1;

/// Seconds `stop` waits for a graceful exit before force-killing.
pub const DEFAULT_STOP_TIMEOUT: u64 = 10;

/// Largest allowed `stop_timeout`, in seconds.
pub const MAX_STOP_TIMEOUT: u64 = 3600;

/// Longest allowed service name.
pub const MAX_NAME_LEN: usize = 64;

/// The base port of a node without a `cluster.toml` or a `base_port`.
/// With it, today's ports are `"+67"` (the monitor), `"+68"` (the
/// scheduler), and `"+69"` (the cluster port).
pub const DEFAULT_BASE_PORT: u16 = 7700;

/// A port as written in a config: absolute, or relative to the node's base
/// port (`"+70"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PortSpec {
    /// A port number.
    Absolute(u16),
    /// The node's base port plus this.
    Offset(u16),
}

impl PortSpec {
    /// Parse a TOML port value: a number from 1 to 65535, or a string
    /// `"+N"`.
    pub fn from_toml(v: &toml::Value) -> std::result::Result<PortSpec, String> {
        match v {
            toml::Value::Integer(i) => match u16::try_from(*i) {
                Ok(n) if n > 0 => Ok(PortSpec::Absolute(n)),
                _ => Err(format!("port must be from 1 to 65535 (got {i})")),
            },
            toml::Value::String(s) => match s.strip_prefix('+').map(str::parse::<u16>) {
                Some(Ok(n)) => Ok(PortSpec::Offset(n)),
                _ => Err(format!(
                    "port must be a number, or \"+N\" for the base port plus N (got \"{s}\")"
                )),
            },
            _ => Err("port must be a number, or \"+N\" for the base port plus N".into()),
        }
    }

    /// The port, for a node whose base port is `base`.
    pub fn resolve(self, base: u16) -> std::result::Result<u16, String> {
        match self {
            PortSpec::Absolute(n) => Ok(n),
            PortSpec::Offset(n) => match base.checked_add(n) {
                Some(p) if p > 0 => Ok(p),
                _ => Err(format!(
                    "base port {base} + {n} is past 65535; use a smaller offset or base_port"
                )),
            },
        }
    }

    /// The offset, if the port is relative.
    pub fn offset(self) -> Option<u16> {
        match self {
            PortSpec::Absolute(_) => None,
            PortSpec::Offset(n) => Some(n),
        }
    }
}

/// The base ports relative ports are resolved against: this node's, and
/// each named node's (for a remote service that names its `node`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasePorts {
    /// This node's base port.
    pub this: u16,
    /// Every node of the cluster, by name.
    pub nodes: HashMap<String, u16>,
}

impl Default for BasePorts {
    fn default() -> Self {
        BasePorts {
            this: DEFAULT_BASE_PORT,
            nodes: HashMap::new(),
        }
    }
}

/// A command as written in the config: a string to split, or an argument array.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum CommandSpec {
    /// A string, split into arguments with the platform's rules.
    Line(String),
    /// An argument array, used as-is.
    Args(Vec<String>),
}

impl<'de> Deserialize<'de> for CommandSpec {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = CommandSpec;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a string or an array of strings")
            }
            fn visit_str<E: de::Error>(self, s: &str) -> std::result::Result<CommandSpec, E> {
                Ok(CommandSpec::Line(s.to_string()))
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<CommandSpec, A::Error> {
                let mut args = Vec::new();
                while let Some(a) = seq.next_element::<String>()? {
                    args.push(a);
                }
                Ok(CommandSpec::Args(args))
            }
        }
        d.deserialize_any(V)
    }
}

/// How a service takes part in the node's state changes (`state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StateMode {
    /// It isn't told (the default).
    #[default]
    None,
    /// It is told, and nothing waits for it.
    Notify,
    /// It is told, and the monitor waits for it to acknowledge (`node_ack`,
    /// or its `on_state` command exiting 0).
    Ack,
}

impl StateMode {
    /// `none`, `notify`, or `ack`.
    pub fn as_str(self) -> &'static str {
        match self {
            StateMode::None => "none",
            StateMode::Notify => "notify",
            StateMode::Ack => "ack",
        }
    }
}

/// One configured service.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Service {
    /// Identifier: ASCII letters, digits, and `_`; not starting with a digit.
    pub name: String,
    /// Short human-readable name.
    pub description: Option<String>,
    /// Command run by `rata start`.
    pub start: CommandSpec,
    /// Command line that identifies the running process; defaults to `start`.
    pub psline: Option<CommandSpec>,
    /// Per-service graceful stop timeout, in seconds.
    pub stop_timeout: Option<u64>,
    /// Bare `start` and `restart` skip this service; it starts only when
    /// named or with `--all`.
    pub explicit_start: bool,
    /// Bare `stop` and `restart` skip this service; it stops only when named
    /// or with `--all`.
    pub explicit_stop: bool,
    /// The RMP port the service listens on, if it serves RMP (resolved:
    /// a relative port is this node's base port plus `port_offset`).
    pub port: Option<u16>,
    /// The offset, if the port was given as `"+N"`.
    pub port_offset: Option<u16>,
    /// Addresses to listen on, overriding the top-level `host`.
    pub host: Option<Vec<String>>,
    /// The service's own RMP settings (see [`Config::rmp_for`] for the
    /// effective ones).
    pub rmp: RmpSettings,
    /// The roles the service runs in; `None`: every state, as without a
    /// cluster.
    pub run_in: Option<Vec<crate::cluster::Role>>,
    /// A command run (without a shell) on every change of the node's
    /// state.
    pub on_state: Option<CommandSpec>,
    /// How the service takes part in the node's state changes.
    pub state: StateMode,
    /// Close the connections of clients that want the primary when the
    /// node leaves PRIMARY and this service keeps running (default true).
    pub close_on_role_change: bool,
}

/// A service on another machine (or another rata install), reached over
/// RMP: a `[[service]]` without `start`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Remote {
    /// Identifier, unique among local and remote services.
    pub name: String,
    /// Short human-readable name.
    pub description: Option<String>,
    /// Host name or address to connect to.
    pub host: String,
    /// Port to connect to (resolved, as for a local service).
    pub port: u16,
    /// The offset, if the port was given as `"+N"`.
    pub port_offset: Option<u16>,
    /// The cluster node the service runs on, if the entry names one.
    pub node: Option<String>,
    /// Every place the service may be, `host` and `port` first: with
    /// `host = [...]`, a service in a cluster whose clients follow its
    /// primary among them.
    pub places: Vec<(String, u16)>,
    /// The entry's own RMP settings.
    pub rmp: RmpSettings,
}

/// A remote `host` entry: `HOST`, or `HOST:PORT` (`[V6]:PORT` for an
/// IPv6 address with a port; a bare IPv6 address has no port).
fn place_of(entry: &str, port: u16) -> std::result::Result<(String, u16), String> {
    let split = if let Some(rest) = entry.strip_prefix('[') {
        rest.split_once("]:").map(|(h, p)| (h.to_string(), p))
    } else if entry.matches(':').count() == 1 {
        entry.split_once(':').map(|(h, p)| (h.to_string(), p))
    } else {
        None
    };
    match split {
        None => Ok((entry.trim_matches(['[', ']']).to_string(), port)),
        Some((h, p)) => {
            let n: u16 = p
                .parse()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| format!("'{entry}': the port must be 1 to 65535"))?;
            Ok((h, n))
        }
    }
}

/// What a service's `cert` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CertSetting {
    /// `cert = false`: no TLS.
    Off,
    /// `cert = "name.crt"`: trust only this authority certificate in
    /// `work/public`.
    File(String),
}

/// What a service's `secret` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretSetting {
    /// `secret = false`: none.
    Off,
    /// File names or globs in `work/private`, such as `"*.secret"`.
    Files(Vec<String>),
}

/// RMP settings of a service or, at the top of the file, the defaults for
/// every service. `None` means not set here. See `docs/reference/rmp-protocol.md`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RmpSettings {
    /// Which authority to trust for the service, or no TLS.
    pub cert: Option<CertSetting>,
    /// Secrets accepted (local) or presented (remote).
    pub secret: Option<SecretSetting>,
    /// The largest message, in bytes.
    pub max_message: Option<u64>,
    /// Requests that may wait per connection (local only).
    pub max_inflight: Option<u32>,
    /// Time allowed for the upgrade and the challenge response (local only).
    pub handshake_timeout: Option<Duration>,
    /// Time allowed to connect (remote only).
    pub connect_timeout: Option<Duration>,
    /// Time to wait for a reply (remote only).
    pub request_timeout: Option<Duration>,
    /// WebSocket ping interval when idle; zero turns it off.
    pub ping: Option<Duration>,
    /// TCP keepalive idle time; zero turns it off.
    pub keepalive: Option<Duration>,
    /// Linux `TCP_USER_TIMEOUT`; zero leaves the system default.
    pub user_timeout: Option<Duration>,
    /// `TCP_NODELAY`.
    pub nodelay: Option<bool>,
    /// Linux `TCP_QUICKACK`.
    pub quickack: Option<bool>,
    /// Socket send buffer size, in bytes.
    pub send_buffer: Option<u64>,
    /// Socket receive buffer size, in bytes.
    pub recv_buffer: Option<u64>,
    /// DSCP traffic class, 0 to 63.
    pub dscp: Option<u8>,
    /// Spin instead of sleeping while waiting for the network.
    pub busy_poll: Option<bool>,
    /// Worker threads for slow handlers (local only).
    pub workers: Option<u32>,
    /// CPUs for the network threads, in order (local only; Linux).
    pub cpu: Option<Vec<u16>>,
    /// `SCHED_FIFO` priority of the network thread, 1 to 99; 0 for normal
    /// scheduling (local only; Linux).
    pub realtime: Option<u8>,
    /// Lock the service's memory (local only; Linux).
    pub lock_memory: Option<bool>,
    /// In a cluster: which node's copy of the service a client wants.
    pub want: Option<Want>,
    /// In a cluster: how long a client's new requests wait while it
    /// reconnects to the primary.
    pub reconnect_timeout: Option<Duration>,
}

/// Which node's copy of a service a client wants, in a cluster
/// (`Rmp-Node-Want`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Want {
    /// The copy on the PRIMARY node, followed across failovers (the
    /// default in a cluster).
    Primary,
    /// The copy on the node the client connects to, whatever its state.
    Local,
    /// Any copy that is running.
    Any,
}

impl Want {
    /// `primary`, `local`, or `any`.
    pub fn as_str(self) -> &'static str {
        match self {
            Want::Primary => "primary",
            Want::Local => "local",
            Want::Any => "any",
        }
    }

    /// Parse `primary`, `local`, or `any` (any case).
    pub fn parse(s: &str) -> Option<Want> {
        match s.trim().to_ascii_lowercase().as_str() {
            "primary" => Some(Want::Primary),
            "local" => Some(Want::Local),
            "any" => Some(Want::Any),
            _ => None,
        }
    }
}

macro_rules! each_setting {
    ($m:ident) => {
        $m!(
            cert,
            secret,
            max_message,
            max_inflight,
            handshake_timeout,
            connect_timeout,
            request_timeout,
            ping,
            keepalive,
            user_timeout,
            nodelay,
            quickack,
            send_buffer,
            recv_buffer,
            dscp,
            busy_poll,
            workers,
            cpu,
            realtime,
            lock_memory,
            want,
            reconnect_timeout
        )
    };
}

impl RmpSettings {
    /// These settings, with any left unset taken from `base`.
    pub fn over(&self, base: &RmpSettings) -> RmpSettings {
        macro_rules! merge {
            ($($f:ident),*) => {
                RmpSettings { $($f: self.$f.clone().or_else(|| base.$f.clone()),)* }
            };
        }
        each_setting!(merge)
    }

    /// The names of the settings that are set.
    pub fn set_names(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        macro_rules! names {
            ($($f:ident),*) => {
                $(if self.$f.is_some() { v.push(stringify!($f)); })*
            };
        }
        each_setting!(names);
        v
    }
}

/// Settings only a service that rata runs can use.
const LOCAL_ONLY: [&str; 6] = [
    "max_inflight",
    "handshake_timeout",
    "workers",
    "cpu",
    "realtime",
    "lock_memory",
];
/// Settings only a remote service can use.
const REMOTE_ONLY: [&str; 2] = ["connect_timeout", "request_timeout"];

impl Service {
    /// The command line used to find this service's processes.
    pub fn match_spec(&self) -> &CommandSpec {
        self.psline.as_ref().unwrap_or(&self.start)
    }

    /// The `start` command, split and expanded.
    pub fn start_command(&self, rata: &Rata) -> CommandLine {
        CommandLine::from_spec(&self.start, rata.root_str())
            .expect("validated when the config was loaded")
    }

    /// The command line processes must match, split and expanded.
    pub fn match_command(&self, rata: &Rata) -> CommandLine {
        CommandLine::from_spec(self.match_spec(), rata.root_str())
            .expect("validated when the config was loaded")
    }

    /// Whether the service runs when the node holds `role` (`None`: the
    /// node is STOPPED or FAILED, where only services without a `run_in`
    /// can run, and only `explicit_stop` ones keep running).
    pub fn runs_in(&self, role: Option<crate::cluster::Role>) -> bool {
        match (&self.run_in, role) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(roles), Some(r)) => roles.contains(&r),
        }
    }

    /// The `on_state` command, split and expanded.
    pub fn on_state_command(&self, rata: &Rata) -> Option<CommandLine> {
        self.on_state.as_ref().map(|c| {
            CommandLine::from_spec(c, rata.root_str())
                .expect("validated when the config was loaded")
        })
    }

    /// The graceful stop timeout from the config, or the default.
    pub fn stop_timeout(&self) -> Duration {
        Duration::from_secs(self.stop_timeout.unwrap_or(DEFAULT_STOP_TIMEOUT))
    }
}

/// A loaded and validated `service.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Where the config was read from.
    pub path: PathBuf,
    /// Config format version.
    pub version: i64,
    /// Services rata runs, in file order.
    pub services: Vec<Service>,
    /// Remote services (no `start`), in file order.
    pub remotes: Vec<Remote>,
    /// Addresses RMP services listen on (top-level `host`); default
    /// `localhost`.
    pub host: Vec<String>,
    /// Top-level RMP settings: defaults for every service.
    pub rmp: RmpSettings,
    /// Extra names and addresses for this install's server certificate.
    pub cert_names: Vec<String>,
    /// Interfaces (globs) whose addresses stay out of the certificate.
    pub cert_exclude: Vec<String>,
}

/// The default RMP listen address.
pub const DEFAULT_HOST: &str = "localhost";

/// Declare a raw TOML table that also takes every RMP setting, kept as
/// TOML values and checked by [`parse_settings`].
macro_rules! with_settings {
    ($(#[$m:meta])* struct $name:ident { $($(#[$fm:meta])* $f:ident : $t:ty,)* }) => {
        $(#[$m])*
        struct $name {
            $($(#[$fm])* $f: $t,)*
            cert: Option<Spanned<toml::Value>>,
            secret: Option<Spanned<toml::Value>>,
            max_message: Option<Spanned<toml::Value>>,
            max_inflight: Option<Spanned<toml::Value>>,
            handshake_timeout: Option<Spanned<toml::Value>>,
            connect_timeout: Option<Spanned<toml::Value>>,
            request_timeout: Option<Spanned<toml::Value>>,
            ping: Option<Spanned<toml::Value>>,
            keepalive: Option<Spanned<toml::Value>>,
            user_timeout: Option<Spanned<toml::Value>>,
            nodelay: Option<Spanned<toml::Value>>,
            quickack: Option<Spanned<toml::Value>>,
            send_buffer: Option<Spanned<toml::Value>>,
            recv_buffer: Option<Spanned<toml::Value>>,
            dscp: Option<Spanned<toml::Value>>,
            busy_poll: Option<Spanned<toml::Value>>,
            workers: Option<Spanned<toml::Value>>,
            cpu: Option<Spanned<toml::Value>>,
            realtime: Option<Spanned<toml::Value>>,
            lock_memory: Option<Spanned<toml::Value>>,
            want: Option<Spanned<toml::Value>>,
            reconnect_timeout: Option<Spanned<toml::Value>>,
        }

        impl $name {
            fn settings(&self) -> Vec<(&'static str, &Spanned<toml::Value>)> {
                [
                    ("cert", &self.cert),
                    ("secret", &self.secret),
                    ("max_message", &self.max_message),
                    ("max_inflight", &self.max_inflight),
                    ("handshake_timeout", &self.handshake_timeout),
                    ("connect_timeout", &self.connect_timeout),
                    ("request_timeout", &self.request_timeout),
                    ("ping", &self.ping),
                    ("keepalive", &self.keepalive),
                    ("user_timeout", &self.user_timeout),
                    ("nodelay", &self.nodelay),
                    ("quickack", &self.quickack),
                    ("send_buffer", &self.send_buffer),
                    ("recv_buffer", &self.recv_buffer),
                    ("dscp", &self.dscp),
                    ("busy_poll", &self.busy_poll),
                    ("workers", &self.workers),
                    ("cpu", &self.cpu),
                    ("realtime", &self.realtime),
                    ("lock_memory", &self.lock_memory),
                    ("want", &self.want),
                    ("reconnect_timeout", &self.reconnect_timeout),
                ]
                .into_iter()
                .filter_map(|(n, v)| v.as_ref().map(|v| (n, v)))
                .collect()
            }
        }
    };
}

with_settings! {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RawConfig {
        version: Option<Spanned<i64>>,
        host: Option<Spanned<toml::Value>>,
        cert_names: Option<Spanned<Vec<String>>>,
        cert_exclude: Option<Spanned<Vec<String>>>,
        #[serde(default)]
        service: Vec<RawService>,
    }
}

with_settings! {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RawService {
        name: Spanned<String>,
        description: Option<Spanned<String>>,
        start: Option<Spanned<CommandSpec>>,
        psline: Option<Spanned<CommandSpec>>,
        stop_timeout: Option<Spanned<i64>>,
        explicit_start: Option<Spanned<bool>>,
        explicit_stop: Option<Spanned<bool>>,
        host: Option<Spanned<toml::Value>>,
        port: Option<Spanned<toml::Value>>,
        node: Option<Spanned<String>>,
        run_in: Option<Spanned<Vec<String>>>,
        on_state: Option<Spanned<CommandSpec>>,
        state: Option<Spanned<String>>,
        close_on_role_change: Option<Spanned<bool>>,
    }
}

/// Where settings appear, for the checks that depend on it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Top,
    Local,
    Remote,
}

/// Parse a size: a whole number of bytes, or a number with `B`, `KB`, `MB`,
/// or `GB` (units of 1024), such as `"1MB"`.
pub fn parse_size(s: &str) -> std::result::Result<u64, String> {
    let t = s.trim();
    let end = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    let (num, unit) = t.split_at(end);
    let bad = || format!("'{s}' is not a size such as \"64KB\" or \"1MB\"");
    let n: u64 = num.parse().map_err(|_| bad())?;
    let mult: u64 = match unit.trim().to_ascii_uppercase().as_str() {
        "" | "B" => 1,
        "KB" => 1 << 10,
        "MB" => 1 << 20,
        "GB" => 1 << 30,
        _ => return Err(bad()),
    };
    n.checked_mul(mult).ok_or_else(bad)
}

/// Parse a duration: a whole number and a unit, `s`, `m`, `h`, or `d`
/// (`30s`, `2m`, `1h`). These are elapsed times, unlike `rata archive`'s
/// calendar ages.
pub fn parse_duration(s: &str) -> std::result::Result<Duration, String> {
    let t = s.trim();
    let end = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    let (num, unit) = t.split_at(end);
    let bad = || format!("'{s}' is not a duration such as \"30s\", \"2m\", \"1h\", or \"1d\"");
    let n: u64 = num.parse().map_err(|_| bad())?;
    let secs = match unit.trim() {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86400,
        _ => return Err(bad()),
    };
    n.checked_mul(secs).map(Duration::from_secs).ok_or_else(bad)
}

fn file_name_ok(n: &str, ext: &str) -> bool {
    n.len() > ext.len() && n.ends_with(ext) && !n.contains(['/', '\\'])
}

/// Check one setting's value.
fn setting_value(
    settings: &mut RmpSettings,
    name: &str,
    v: &toml::Value,
) -> std::result::Result<(), String> {
    use toml::Value as V;
    let dur = |v: &V| match v {
        V::String(s) => parse_duration(s),
        _ => Err("expected a duration such as \"30s\"".to_string()),
    };
    let size = |v: &V| -> std::result::Result<u64, String> {
        let n = match v {
            V::Integer(i) if *i > 0 => *i as u64,
            V::String(s) => parse_size(s)?,
            _ => return Err("expected a size such as \"1MB\"".into()),
        };
        if n == 0 {
            Err("must be more than 0".into())
        } else {
            Ok(n)
        }
    };
    let flag = |v: &V| {
        v.as_bool()
            .ok_or_else(|| "expected true or false".to_string())
    };
    let int = |v: &V, lo: i64, hi: i64| match v.as_integer() {
        Some(i) if (lo..=hi).contains(&i) => Ok(i),
        _ => Err(format!("expected a whole number from {lo} to {hi}")),
    };
    match name {
        "cert" => {
            settings.cert = Some(match v {
                V::Boolean(false) => CertSetting::Off,
                V::Boolean(true) => {
                    return Err("TLS is on by default; give a certificate file such as \"prod2.crt\", or false".into());
                }
                V::String(f) if file_name_ok(f, ".crt") => CertSetting::File(f.clone()),
                _ => {
                    return Err(
                        "expected a file name ending in .crt (in work/public), or false".into(),
                    );
                }
            })
        }
        "secret" => {
            let files: Vec<String> =
                match v {
                    V::Boolean(false) => {
                        settings.secret = Some(SecretSetting::Off);
                        return Ok(());
                    }
                    V::String(f) => vec![f.clone()],
                    V::Array(a) if !a.is_empty() => a
                        .iter()
                        .map(|x| {
                            x.as_str()
                                .map(str::to_string)
                                .ok_or_else(|| "expected strings".to_string())
                        })
                        .collect::<std::result::Result<_, _>>()?,
                    _ => return Err(
                        "expected a file name or glob ending in .secret, a list of them, or false"
                            .into(),
                    ),
                };
            if let Some(bad) = files.iter().find(|f| !file_name_ok(f, ".secret")) {
                return Err(format!(
                    "'{bad}' must be a file name or glob ending in .secret (in work/private)"
                ));
            }
            settings.secret = Some(SecretSetting::Files(files));
        }
        "max_message" => settings.max_message = Some(size(v)?),
        "send_buffer" => settings.send_buffer = Some(size(v)?),
        "recv_buffer" => settings.recv_buffer = Some(size(v)?),
        "max_inflight" => settings.max_inflight = Some(int(v, 1, 1 << 20)? as u32),
        "workers" => settings.workers = Some(int(v, 0, 1024)? as u32),
        "dscp" => settings.dscp = Some(int(v, 0, 63)? as u8),
        "handshake_timeout" => settings.handshake_timeout = Some(dur(v)?),
        "connect_timeout" => settings.connect_timeout = Some(dur(v)?),
        "request_timeout" => settings.request_timeout = Some(dur(v)?),
        "ping" => settings.ping = Some(dur(v)?),
        "keepalive" => settings.keepalive = Some(dur(v)?),
        "user_timeout" => settings.user_timeout = Some(dur(v)?),
        "nodelay" => settings.nodelay = Some(flag(v)?),
        "quickack" => settings.quickack = Some(flag(v)?),
        "busy_poll" => settings.busy_poll = Some(flag(v)?),
        "lock_memory" => settings.lock_memory = Some(flag(v)?),
        "reconnect_timeout" => settings.reconnect_timeout = Some(dur(v)?),
        "want" => {
            settings.want = Some(
                v.as_str()
                    .and_then(Want::parse)
                    .ok_or_else(|| "expected \"primary\", \"local\", or \"any\"".to_string())?,
            )
        }
        "realtime" => {
            settings.realtime = Some(match v {
                V::Boolean(false) => 0,
                V::Integer(_) => int(v, 1, 99)? as u8,
                _ => return Err("expected a priority from 1 to 99, or false".into()),
            })
        }
        "cpu" => {
            let one = |x: &toml::Value| -> std::result::Result<u16, String> {
                int(x, 0, 1023).map(|n| n as u16)
            };
            settings.cpu = Some(match v {
                V::Integer(_) => vec![one(v)?],
                V::Array(a) if !a.is_empty() => {
                    a.iter().map(one).collect::<std::result::Result<_, _>>()?
                }
                _ => return Err("expected a CPU number, or a list of them".into()),
            })
        }
        _ => unreachable!("unknown setting {name}"),
    }
    for (field, d) in [
        ("handshake_timeout", settings.handshake_timeout),
        ("connect_timeout", settings.connect_timeout),
        ("request_timeout", settings.request_timeout),
    ] {
        if field == name && d == Some(Duration::ZERO) {
            return Err("must be more than 0s".into());
        }
    }
    Ok(())
}

/// A `host` value: one address or name, or a list.
fn host_value(v: &toml::Value) -> std::result::Result<Vec<String>, String> {
    let list: Vec<String> = match v {
        toml::Value::String(s) => vec![s.clone()],
        toml::Value::Array(a) if !a.is_empty() => a
            .iter()
            .map(|x| {
                x.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| "expected strings".to_string())
            })
            .collect::<std::result::Result<_, _>>()?,
        _ => return Err("expected a host name or address, or a list of them".into()),
    };
    if list
        .iter()
        .any(|h| h.trim().is_empty() || h.contains(char::is_whitespace))
    {
        return Err("a host can't be empty or contain spaces".into());
    }
    Ok(list)
}

impl Config {
    /// Load `$RATA/work/cfg/service.toml`.
    pub fn load(rata: &Rata) -> Result<Config> {
        Self::load_from(&rata.config_path())
    }

    /// Load a config file from an explicit path. Relative ports are
    /// resolved with the base ports in `cluster.json` next to it, if there
    /// is one.
    pub fn load_from(path: &Path) -> Result<Config> {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(Error::ConfigNotFound(path.to_path_buf()));
            }
            Err(e) => {
                return Err(Error::ConfigRead {
                    path: path.to_path_buf(),
                    source: e,
                });
            }
        };
        let bases = path
            .parent()
            .and_then(crate::cluster::map::ClusterMap::load)
            .map(|m| m.bases())
            .unwrap_or_default();
        Self::parse_with(&text, path, &bases)
    }

    /// Parse and validate config text, with the default base port. `path`
    /// is used in error messages.
    pub fn parse(text: &str, path: &Path) -> Result<Config> {
        Self::parse_with(text, path, &BasePorts::default())
    }

    /// Parse and validate config text; relative ports (`"+70"`) are
    /// resolved against `bases`.
    pub fn parse_with(text: &str, path: &Path, bases: &BasePorts) -> Result<Config> {
        let raw: RawConfig = toml::from_str(text).map_err(|e| Error::ConfigParse {
            path: path.to_path_buf(),
            message: e.to_string().trim_end().to_string(),
        })?;
        let invalid = |span: Range<usize>, message: String| {
            let (line, column) = line_col(text, span.start);
            Error::ConfigInvalid {
                path: path.to_path_buf(),
                line,
                column,
                message,
            }
        };

        let version = match raw.version {
            Some(v) if *v.get_ref() != CONFIG_VERSION => {
                return Err(invalid(
                    v.span(),
                    format!(
                        "unsupported config version {} (expected {CONFIG_VERSION})",
                        v.get_ref()
                    ),
                ));
            }
            _ => CONFIG_VERSION,
        };

        // Settings: check each value, and where it may appear.
        let parse_settings = |items: Vec<(&'static str, &Spanned<toml::Value>)>,
                              scope: Scope,
                              svc: &str|
         -> Result<RmpSettings> {
            let mut out = RmpSettings::default();
            for (field, v) in items {
                let who = if svc.is_empty() {
                    String::new()
                } else {
                    format!("service \"{svc}\": ")
                };
                if scope == Scope::Remote && LOCAL_ONLY.contains(&field) {
                    return Err(invalid(
                        v.span(),
                        format!(
                            "{who}{field} is only for services rata runs (this one has no start)"
                        ),
                    ));
                }
                if scope == Scope::Local && REMOTE_ONLY.contains(&field) {
                    return Err(invalid(
                        v.span(),
                        format!("{who}{field} is only for remote services (ones without start)"),
                    ));
                }
                setting_value(&mut out, field, v.get_ref())
                    .map_err(|e| invalid(v.span(), format!("{who}{field}: {e}")))?;
                // A service rata runs always serves this install's own
                // certificate, so a file to trust would only mislead
                // clients on this install into trusting another authority.
                if scope == Scope::Local
                    && let Some(CertSetting::File(f)) = &out.cert
                {
                    return Err(invalid(
                        v.span(),
                        format!(
                            "{who}cert = \"{f}\" is only for remote services (ones without start): \
                             a service rata runs always uses this install's own certificate. \
                             Remove the line, or set cert = false to turn TLS off"
                        ),
                    ));
                }
            }
            Ok(out)
        };

        let top = parse_settings(raw.settings(), Scope::Top, "")?;
        let host = match &raw.host {
            Some(h) => {
                host_value(h.get_ref()).map_err(|e| invalid(h.span(), format!("host: {e}")))?
            }
            None => vec![DEFAULT_HOST.to_string()],
        };

        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut ports: HashMap<u16, String> = HashMap::new();
        let mut services = Vec::with_capacity(raw.service.len());
        let mut remotes = Vec::new();
        for s in &raw.service {
            let name = s.name.get_ref();
            if let Err(msg) = validate_name(name) {
                return Err(invalid(s.name.span(), msg));
            }
            if let Some(first) = seen.get(name) {
                return Err(invalid(
                    s.name.span(),
                    format!("duplicate service name \"{name}\" (first defined on line {first})"),
                ));
            }
            seen.insert(name.clone(), line_col(text, s.name.span().start).0);

            if let Some(d) = &s.description
                && d.get_ref().contains(['\n', '\r'])
            {
                return Err(invalid(
                    d.span(),
                    format!("service \"{name}\": description must be a single line"),
                ));
            }
            let spec = match &s.port {
                None => None,
                Some(p) => Some(
                    PortSpec::from_toml(p.get_ref())
                        .map_err(|e| invalid(p.span(), format!("service \"{name}\": {e}")))?,
                ),
            };
            let node = s.node.as_ref().map(|n| n.get_ref().clone());
            let base = match (&s.start, &s.node) {
                (None, Some(n)) => match bases.nodes.get(n.get_ref()) {
                    Some(b) => *b,
                    None if spec.and_then(PortSpec::offset).is_some() => {
                        return Err(invalid(
                            n.span(),
                            format!(
                                "service \"{name}\": node \"{}\" is not in cluster.toml",
                                n.get_ref()
                            ),
                        ));
                    }
                    None => bases.this,
                },
                (None, None) if spec.and_then(PortSpec::offset).is_some() => {
                    let p = s.port.as_ref().expect("a port");
                    return Err(invalid(
                        p.span(),
                        format!(
                            "service \"{name}\": a remote service with a relative port must name its node (node = \"NAME\")"
                        ),
                    ));
                }
                (Some(_), Some(n)) => {
                    return Err(invalid(
                        n.span(),
                        format!(
                            "service \"{name}\": node is only for remote services (ones without start)"
                        ),
                    ));
                }
                _ => bases.this,
            };
            let port = match (spec, &s.port) {
                (Some(sp), Some(p)) => Some(
                    sp.resolve(base)
                        .map_err(|e| invalid(p.span(), format!("service \"{name}\": {e}")))?,
                ),
                _ => None,
            };
            let port_offset = spec.and_then(PortSpec::offset);
            let svc_host = match &s.host {
                None => None,
                Some(h) => Some(
                    host_value(h.get_ref())
                        .map_err(|e| invalid(h.span(), format!("service \"{name}\": host: {e}")))?,
                ),
            };

            let Some(start) = &s.start else {
                // A remote service.
                let Some(h) = &s.host else {
                    return Err(invalid(
                        s.name.span(),
                        format!(
                            "service \"{name}\" has no start; a remote service also needs host (and port)"
                        ),
                    ));
                };
                let host = svc_host.expect("parsed above");
                let Some(port) = port else {
                    return Err(invalid(
                        s.name.span(),
                        format!(
                            "service \"{name}\" has no start; a remote service also needs port"
                        ),
                    ));
                };
                let process_only: [(&str, Option<Range<usize>>); 8] = [
                    ("psline", s.psline.as_ref().map(|x| x.span())),
                    ("stop_timeout", s.stop_timeout.as_ref().map(|x| x.span())),
                    (
                        "explicit_start",
                        s.explicit_start.as_ref().map(|x| x.span()),
                    ),
                    ("explicit_stop", s.explicit_stop.as_ref().map(|x| x.span())),
                    ("run_in", s.run_in.as_ref().map(|x| x.span())),
                    ("on_state", s.on_state.as_ref().map(|x| x.span())),
                    ("state", s.state.as_ref().map(|x| x.span())),
                    (
                        "close_on_role_change",
                        s.close_on_role_change.as_ref().map(|x| x.span()),
                    ),
                ];
                if let Some((field, Some(span))) =
                    process_only.into_iter().find(|(_, sp)| sp.is_some())
                {
                    return Err(invalid(
                        span,
                        format!(
                            "service \"{name}\": {field} is only for services rata runs (this one has no start)"
                        ),
                    ));
                }
                let rmp = parse_settings(s.settings(), Scope::Remote, name)?;
                let places = host
                    .iter()
                    .map(|e| place_of(e, port))
                    .collect::<std::result::Result<Vec<_>, _>>()
                    .map_err(|e| invalid(h.span(), format!("service \"{name}\": host: {e}")))?;
                let (first_host, first_port) = places[0].clone();
                remotes.push(Remote {
                    name: name.clone(),
                    description: s.description.as_ref().map(|d| d.get_ref().clone()),
                    host: first_host,
                    port: first_port,
                    port_offset,
                    node,
                    places,
                    rmp,
                });
                continue;
            };

            for (field, spec) in [("start", Some(start)), ("psline", s.psline.as_ref())] {
                let Some(spec) = spec else { continue };
                // Validate with a placeholder root; only the shape matters here.
                if let Err(msg) = CommandLine::from_spec(spec.get_ref(), "/") {
                    return Err(invalid(
                        spec.span(),
                        format!("service \"{name}\": {field}: {msg}"),
                    ));
                }
            }
            let stop_timeout = match &s.stop_timeout {
                None => None,
                Some(t) => {
                    let secs = *t.get_ref();
                    if !(1..=MAX_STOP_TIMEOUT as i64).contains(&secs) {
                        return Err(invalid(
                            t.span(),
                            format!(
                                "service \"{name}\": stop_timeout must be between 1 and {MAX_STOP_TIMEOUT} seconds (got {secs})"
                            ),
                        ));
                    }
                    Some(secs as u64)
                }
            };
            let rmp = parse_settings(s.settings(), Scope::Local, name)?;
            let run_in = match &s.run_in {
                None => None,
                Some(v) => {
                    let mut roles = Vec::new();
                    for r in v.get_ref() {
                        let role = crate::cluster::Role::parse(r).ok_or_else(|| {
                            invalid(
                                v.span(),
                                format!(
                                    "service \"{name}\": run_in takes \"primary\", \"secondary\", and \"tertiary\" (got \"{r}\")"
                                ),
                            )
                        })?;
                        if roles.contains(&role) {
                            return Err(invalid(
                                v.span(),
                                format!("service \"{name}\": run_in names {r} twice"),
                            ));
                        }
                        roles.push(role);
                    }
                    if roles.is_empty() {
                        return Err(invalid(
                            v.span(),
                            format!(
                                "service \"{name}\": run_in needs at least one role (leave it out to run in every state)"
                            ),
                        ));
                    }
                    Some(roles)
                }
            };
            if let Some(cmd) = &s.on_state
                && let Err(msg) = CommandLine::from_spec(cmd.get_ref(), "/")
            {
                return Err(invalid(
                    cmd.span(),
                    format!("service \"{name}\": on_state: {msg}"),
                ));
            }
            let state = match &s.state {
                None => StateMode::None,
                Some(v) => match v.get_ref().as_str() {
                    "none" => StateMode::None,
                    "notify" => StateMode::Notify,
                    "ack" => StateMode::Ack,
                    other => {
                        return Err(invalid(
                            v.span(),
                            format!(
                                "service \"{name}\": state must be \"none\", \"notify\", or \"ack\" (got \"{other}\")"
                            ),
                        ));
                    }
                },
            };
            if port.is_none() {
                let first = s
                    .host
                    .as_ref()
                    .map(|h| ("host", h.span()))
                    .or_else(|| s.settings().first().map(|(f, v)| (*f, v.span())));
                if let Some((field, span)) = first {
                    return Err(invalid(
                        span,
                        format!(
                            "service \"{name}\": {field} needs port (the port this service serves RMP on)"
                        ),
                    ));
                }
            }
            if let (Some(n), Some(p)) = (port, &s.port) {
                if let Some(other) = ports.get(&n) {
                    return Err(invalid(
                        p.span(),
                        format!("service \"{name}\": port {n} is already used by {other}"),
                    ));
                }
                ports.insert(n, name.clone());
            }
            services.push(Service {
                name: name.clone(),
                description: s.description.as_ref().map(|d| d.get_ref().clone()),
                start: start.get_ref().clone(),
                psline: s.psline.as_ref().map(|p| p.get_ref().clone()),
                stop_timeout,
                explicit_start: s.explicit_start.as_ref().is_some_and(|b| *b.get_ref()),
                explicit_stop: s.explicit_stop.as_ref().is_some_and(|b| *b.get_ref()),
                port,
                port_offset,
                host: svc_host,
                rmp,
                run_in,
                on_state: s.on_state.as_ref().map(|c| c.get_ref().clone()),
                state,
                close_on_role_change: s.close_on_role_change.as_ref().is_none_or(|b| *b.get_ref()),
            });
        }
        Ok(Config {
            path: path.to_path_buf(),
            version,
            services,
            remotes,
            host,
            rmp: top,
            cert_names: raw.cert_names.map(Spanned::into_inner).unwrap_or_default(),
            cert_exclude: raw
                .cert_exclude
                .map(Spanned::into_inner)
                .unwrap_or_default(),
        })
    }

    /// A service's effective RMP settings: its own, then the top-level
    /// defaults. For a local service, use [`Config::rmp_for_service`].
    pub fn rmp_for(&self, own: &RmpSettings) -> RmpSettings {
        own.over(&self.rmp)
    }

    /// A local service's effective RMP settings: [`Config::rmp_for`],
    /// except that a top-level `cert` file, a default for remote services,
    /// doesn't apply: a local service always serves this install's own
    /// certificate, so its `cert` is only ever `false` or unset.
    pub fn rmp_for_service(&self, svc: &Service) -> RmpSettings {
        let mut eff = self.rmp_for(&svc.rmp);
        if matches!(eff.cert, Some(CertSetting::File(_))) {
            eff.cert = None;
        }
        eff
    }

    /// The addresses a local service listens on: its own `host`, or the
    /// top-level one.
    pub fn listen_hosts<'a>(&'a self, svc: &'a Service) -> &'a [String] {
        svc.host.as_deref().unwrap_or(&self.host)
    }

    /// A remote service by name (exact, or the only case-insensitive match).
    pub fn remote(&self, name: &str) -> Option<&Remote> {
        self.remotes.iter().find(|r| r.name == name).or_else(|| {
            let mut m = self
                .remotes
                .iter()
                .filter(|r| r.name.eq_ignore_ascii_case(name));
            match (m.next(), m.next()) {
                (Some(r), None) => Some(r),
                _ => None,
            }
        })
    }

    /// Look up a service by name: an exact match, or else the only service
    /// whose name matches ignoring ASCII case.
    pub fn service(&self, name: &str) -> Option<&Service> {
        self.lookup(name).ok()
    }

    /// Like [`Config::service`], with an error that says what went wrong.
    pub fn lookup(&self, name: &str) -> Result<&Service> {
        if let Some(s) = self.services.iter().find(|s| s.name == name) {
            return Ok(s);
        }
        let folded: Vec<&Service> = self
            .services
            .iter()
            .filter(|s| s.name.eq_ignore_ascii_case(name))
            .collect();
        match folded.as_slice() {
            [one] => Ok(one),
            [] if self.remote(name).is_some() => Err(Error::RemoteService(
                self.remote(name)
                    .map(|r| r.name.clone())
                    .unwrap_or_default(),
            )),
            [] => Err(Error::UnknownService {
                name: name.to_string(),
                configured: self.services.iter().map(|s| s.name.clone()).collect(),
            }),
            many => Err(Error::AmbiguousService {
                name: name.to_string(),
                matches: many.iter().map(|s| s.name.clone()).collect(),
            }),
        }
    }

    /// The services named in `names`, in config order. An empty list selects
    /// every service. Unknown names are an error.
    pub fn select(&self, names: &[String]) -> Result<Vec<&Service>> {
        if names.is_empty() {
            return Ok(self.services.iter().collect());
        }
        let mut chosen = Vec::with_capacity(names.len());
        for n in names {
            chosen.push(self.lookup(n)?.name.as_str());
        }
        Ok(self
            .services
            .iter()
            .filter(|s| chosen.contains(&s.name.as_str()))
            .collect())
    }

    /// The services a `start`, `stop`, or `restart` acts on, and the ones it
    /// skips.
    ///
    /// Named services are always included. With no names, every service is
    /// included except those whose `explicit_start` / `explicit_stop` flag
    /// applies to `action`, unless `all` is set.
    pub fn select_for(&self, action: Action, names: &[String], all: bool) -> Result<Selection<'_>> {
        let candidates = self.select(names)?;
        if !names.is_empty() || all {
            return Ok(Selection {
                services: candidates,
                skipped: Vec::new(),
            });
        }
        let mut sel = Selection {
            services: Vec::new(),
            skipped: Vec::new(),
        };
        for svc in candidates {
            match action.skip_reason(svc) {
                Some(reason) => sel.skipped.push(Skipped {
                    service: svc,
                    reason,
                }),
                None => sel.services.push(svc),
            }
        }
        Ok(sel)
    }
}

/// A command that changes services.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// `rata start`
    Start,
    /// `rata stop`
    Stop,
    /// `rata restart`
    Restart,
}

impl Action {
    /// The command name, for messages.
    pub fn name(self) -> &'static str {
        match self {
            Action::Start => "start",
            Action::Stop => "stop",
            Action::Restart => "restart",
        }
    }

    /// The flag that makes a bare command skip `svc`, if any.
    pub fn skip_reason(self, svc: &Service) -> Option<SkipReason> {
        let start = svc.explicit_start && matches!(self, Action::Start | Action::Restart);
        let stop = svc.explicit_stop && matches!(self, Action::Stop | Action::Restart);
        if stop {
            Some(SkipReason::ExplicitStop)
        } else if start {
            Some(SkipReason::ExplicitStart)
        } else {
            None
        }
    }
}

/// Why a bare command skipped a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// The service sets `explicit_start = true`.
    ExplicitStart,
    /// The service sets `explicit_stop = true`.
    ExplicitStop,
}

impl SkipReason {
    /// The config field, e.g. `explicit_stop`.
    pub fn field(self) -> &'static str {
        match self {
            SkipReason::ExplicitStart => "explicit_start",
            SkipReason::ExplicitStop => "explicit_stop",
        }
    }
}

/// A service that a bare command skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Skipped<'a> {
    /// The service.
    pub service: &'a Service,
    /// Which flag caused the skip.
    pub reason: SkipReason,
}

/// The result of [`Config::select_for`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection<'a> {
    /// Services to act on, in config order.
    pub services: Vec<&'a Service>,
    /// Services skipped because of `explicit_start` / `explicit_stop`, in
    /// config order.
    pub skipped: Vec<Skipped<'a>>,
}

/// Check that `name` is a valid service identifier.
pub fn validate_name(name: &str) -> std::result::Result<(), String> {
    let mut chars = name.chars();
    let ok_first = matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_');
    let ok_rest = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !ok_first || !ok_rest {
        return Err(format!(
            "invalid service name \"{name}\": use letters, digits, and _, not starting with a digit"
        ));
    }
    if name.len() > MAX_NAME_LEN {
        return Err(format!(
            "invalid service name \"{name}\": longer than {MAX_NAME_LEN} characters"
        ));
    }
    Ok(())
}

/// Convert a byte offset into a 1-based (line, column) pair.
pub(crate) fn line_col(text: &str, offset: usize) -> (usize, usize) {
    let before = &text[..offset.min(text.len())];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (line, column)
}
