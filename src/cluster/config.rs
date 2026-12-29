//! `work/cfg/cluster.toml`: the cluster, its nodes, and their settings.
//!
//! ```toml
//! version   = 1                  # optional; only 1 is accepted
//! name      = "PRICES"           # the cluster's name; required with [[node]]
//! this_node = "NY1"              # which [[node]] this install is
//! port      = "+69"              # the cluster port (default "+69")
//! secret    = "cluster.secret"   # secrets in work/private, required to talk to it
//! base_port = 7700               # default base port of every node
//! prestart_timeout   = "2m"      # or "none"
//! peer_interval      = "30s"     # default: the monitor's interval
//! transition_timeout = "30s"
//! failover_cooldown  = "10m"
//!
//! [[node]]
//! name         = "NY1"
//! host         = "ny1.example.com"
//! default_role = "primary"       # default "primary"
//! base_port    = 7800            # optional; overrides the top-level one
//! port         = 7869            # optional; overrides the cluster port
//! cert         = "ny1.crt"       # optional; the authority to trust for it
//! ```
//!
//! Without a `[[node]]`, the install is standalone: it is always the
//! primary. A file with only `base_port` sets a standalone install's base
//! port.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use toml::Spanned;

use super::state::Role;
use crate::config::{
    CertSetting, DEFAULT_BASE_PORT, PortSpec, SecretSetting, line_col, parse_duration,
    validate_name,
};
use crate::env::Rata;
use crate::error::{Error, Result};

/// The file's name in `work/cfg`.
pub const FILE: &str = "cluster.toml";

/// The cluster port, relative to each node's base port, by default.
pub const DEFAULT_PORT_OFFSET: u16 = 69;

/// The default `prestart_timeout`.
pub const DEFAULT_PRESTART_TIMEOUT: Duration = Duration::from_secs(120);

/// The default `transition_timeout`.
pub const DEFAULT_TRANSITION_TIMEOUT: Duration = Duration::from_secs(30);

/// The default `failover_cooldown`.
pub const DEFAULT_FAILOVER_COOLDOWN: Duration = Duration::from_secs(600);

/// One node of the cluster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeConfig {
    /// The node's name.
    pub name: String,
    /// The host the other nodes reach it at.
    pub host: String,
    /// Its own base port, overriding the cluster's.
    pub base_port: Option<u16>,
    /// Its own cluster port, overriding the cluster's.
    pub port: Option<PortSpec>,
    /// The role it starts in when `rata start` gives none.
    pub default_role: Role,
    /// The authority other nodes trust for it (`cert = false`: no TLS).
    pub cert: Option<CertSetting>,
}

/// A loaded and validated `cluster.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClusterConfig {
    /// Where it was read from.
    pub path: PathBuf,
    /// The cluster's name; empty for a standalone install.
    pub name: String,
    /// Which node this install is, if the file says (`this_node`).
    pub node: Option<String>,
    /// The cluster port, for every node that doesn't set its own.
    pub port: PortSpec,
    /// Secrets the cluster port requires (and peers present).
    pub secret: Option<SecretSetting>,
    /// The base port of every node that doesn't set its own.
    pub base_port: u16,
    /// The longest a node stays in PRESTARTING_*; `None` waits forever.
    pub prestart_timeout: Option<Duration>,
    /// How often the monitor polls its peers (default: its interval).
    pub peer_interval: Option<Duration>,
    /// The longest wait for services to get ready or acknowledge.
    pub transition_timeout: Duration,
    /// No automatic failover within this time of the last one.
    pub failover_cooldown: Duration,
    /// The nodes, in file order (the order breaks ties of rank).
    pub nodes: Vec<NodeConfig>,
}

impl Default for ClusterConfig {
    /// A standalone install's settings.
    fn default() -> Self {
        ClusterConfig {
            path: PathBuf::new(),
            name: String::new(),
            node: None,
            port: PortSpec::Offset(DEFAULT_PORT_OFFSET),
            secret: None,
            base_port: DEFAULT_BASE_PORT,
            prestart_timeout: Some(DEFAULT_PRESTART_TIMEOUT),
            peer_interval: None,
            transition_timeout: DEFAULT_TRANSITION_TIMEOUT,
            failover_cooldown: DEFAULT_FAILOVER_COOLDOWN,
            nodes: Vec::new(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTop {
    version: Option<Spanned<i64>>,
    name: Option<Spanned<String>>,
    this_node: Option<Spanned<String>>,
    port: Option<Spanned<toml::Value>>,
    secret: Option<Spanned<toml::Value>>,
    base_port: Option<Spanned<i64>>,
    prestart_timeout: Option<Spanned<String>>,
    peer_interval: Option<Spanned<String>>,
    transition_timeout: Option<Spanned<String>>,
    failover_cooldown: Option<Spanned<String>>,
    #[serde(default)]
    node: Vec<RawNode>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNode {
    name: Spanned<String>,
    host: Option<Spanned<String>>,
    base_port: Option<Spanned<i64>>,
    port: Option<Spanned<toml::Value>>,
    default_role: Option<Spanned<String>>,
    cert: Option<Spanned<toml::Value>>,
}

impl ClusterConfig {
    /// Load `$RATA/work/cfg/cluster.toml`; `None` if there is none.
    pub fn load(rata: &Rata) -> Result<Option<ClusterConfig>> {
        Self::load_from(&rata.cfg_dir().join(FILE))
    }

    /// Load a `cluster.toml`; `None` if the file doesn't exist.
    pub fn load_from(path: &Path) -> Result<Option<ClusterConfig>> {
        match fs::read_to_string(path) {
            Ok(t) => Self::parse(&t, path).map(Some),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Error::ConfigRead {
                path: path.to_path_buf(),
                source: e,
            }),
        }
    }

    /// Parse and validate the text of a `cluster.toml`.
    pub fn parse(text: &str, path: &Path) -> Result<ClusterConfig> {
        let raw: RawTop = toml::from_str(text).map_err(|e| Error::ConfigParse {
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
        if let Some(v) = &raw.version
            && *v.get_ref() != 1
        {
            return Err(invalid(
                v.span(),
                format!("unsupported version {} (expected 1)", v.get_ref()),
            ));
        }
        let mut cfg = ClusterConfig {
            path: path.to_path_buf(),
            ..ClusterConfig::default()
        };
        let base = |v: &Spanned<i64>, what: &str| -> Result<u16> {
            match u16::try_from(*v.get_ref()) {
                Ok(n) if n > 0 => Ok(n),
                _ => Err(invalid(
                    v.span(),
                    format!("{what} must be from 1 to 65535 (got {})", v.get_ref()),
                )),
            }
        };
        if let Some(b) = &raw.base_port {
            cfg.base_port = base(b, "base_port")?;
        }
        if let Some(p) = &raw.port {
            cfg.port = PortSpec::from_toml(p.get_ref()).map_err(|e| invalid(p.span(), e))?;
        }
        if let Some(s) = &raw.secret {
            cfg.secret = Some(secret_value(s.get_ref()).map_err(|e| invalid(s.span(), e))?);
        }
        let dur = |v: &Spanned<String>, what: &str| -> Result<Duration> {
            parse_duration(v.get_ref()).map_err(|e| invalid(v.span(), format!("{what}: {e}")))
        };
        if let Some(t) = &raw.prestart_timeout {
            cfg.prestart_timeout = if t.get_ref() == "none" {
                None
            } else {
                Some(dur(t, "prestart_timeout")?)
            };
        }
        if let Some(t) = &raw.peer_interval {
            let d = dur(t, "peer_interval")?;
            if !(Duration::from_secs(1)..=Duration::from_secs(3600)).contains(&d) {
                return Err(invalid(
                    t.span(),
                    "peer_interval must be from 1s to 1h".into(),
                ));
            }
            cfg.peer_interval = Some(d);
        }
        if let Some(t) = &raw.transition_timeout {
            let d = dur(t, "transition_timeout")?;
            if d.is_zero() {
                return Err(invalid(
                    t.span(),
                    "transition_timeout must be more than 0s".into(),
                ));
            }
            cfg.transition_timeout = d;
        }
        if let Some(t) = &raw.failover_cooldown {
            cfg.failover_cooldown = dur(t, "failover_cooldown")?;
        }

        let this_node = raw.this_node;
        let mut seen: HashMap<String, usize> = HashMap::new();
        for rn in raw.node {
            let name = rn.name.get_ref().clone();
            validate_name(&name)
                .map_err(|e| invalid(rn.name.span(), e.replace("service name", "node name")))?;
            if let Some(first) = seen.get(&name) {
                return Err(invalid(
                    rn.name.span(),
                    format!("duplicate node name \"{name}\" (first defined on line {first})"),
                ));
            }
            seen.insert(name.clone(), line_col(text, rn.name.span().start).0);
            let Some(host) = rn.host else {
                return Err(invalid(
                    rn.name.span(),
                    format!("node \"{name}\" needs host (where the other nodes reach it)"),
                ));
            };
            if host.get_ref().trim().is_empty() || host.get_ref().contains(char::is_whitespace) {
                return Err(invalid(
                    host.span(),
                    format!("node \"{name}\": host can't be empty or contain spaces"),
                ));
            }
            let default_role = match &rn.default_role {
                None => Role::Primary,
                Some(r) => Role::parse(r.get_ref()).ok_or_else(|| {
                    invalid(
                        r.span(),
                        format!(
                            "node \"{name}\": default_role must be \"primary\", \"secondary\", or \"tertiary\" (got \"{}\")",
                            r.get_ref()
                        ),
                    )
                })?,
            };
            let base_port = rn
                .base_port
                .as_ref()
                .map(|b| base(b, &format!("node \"{name}\": base_port")))
                .transpose()?;
            let port = rn
                .port
                .as_ref()
                .map(|p| {
                    PortSpec::from_toml(p.get_ref())
                        .map_err(|e| invalid(p.span(), format!("node \"{name}\": {e}")))
                })
                .transpose()?;
            let cert = rn
                .cert
                .as_ref()
                .map(|c| {
                    cert_value(c.get_ref())
                        .map_err(|e| invalid(c.span(), format!("node \"{name}\": cert: {e}")))
                })
                .transpose()?;
            cfg.nodes.push(NodeConfig {
                name,
                host: host.into_inner(),
                base_port,
                port,
                default_role,
                cert,
            });
        }
        if let Some(n) = this_node {
            if !cfg.nodes.is_empty() && !cfg.nodes.iter().any(|x| &x.name == n.get_ref()) {
                return Err(invalid(
                    n.span(),
                    format!(
                        "this_node = \"{}\" is not one of the [[node]] entries ({})",
                        n.get_ref(),
                        cfg.nodes
                            .iter()
                            .map(|x| x.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
            cfg.node = Some(n.into_inner());
        }
        match &raw.name {
            Some(n) => {
                validate_name(n.get_ref())
                    .map_err(|e| invalid(n.span(), e.replace("service name", "cluster name")))?;
                cfg.name = n.get_ref().clone();
            }
            None if !cfg.nodes.is_empty() => {
                return Err(Error::ConfigInvalid {
                    path: path.to_path_buf(),
                    line: 1,
                    column: 1,
                    message: "a cluster with [[node]] entries needs name".into(),
                });
            }
            None => {}
        }
        for n in &cfg.nodes {
            let base = n.base_port.unwrap_or(cfg.base_port);
            n.port
                .unwrap_or(cfg.port)
                .resolve(base)
                .map_err(|e| Error::ConfigInvalid {
                    path: path.to_path_buf(),
                    line: 1,
                    column: 1,
                    message: format!("node \"{}\": cluster port: {e}", n.name),
                })?;
        }
        Ok(cfg)
    }

    /// Whether this is a cluster (it has `[[node]]` entries).
    pub fn is_cluster(&self) -> bool {
        !self.nodes.is_empty()
    }

    /// A node by name.
    pub fn node(&self, name: &str) -> Option<&NodeConfig> {
        self.nodes.iter().find(|n| n.name == name)
    }

    /// A node's base port.
    pub fn base_port_of(&self, node: &NodeConfig) -> u16 {
        node.base_port.unwrap_or(self.base_port)
    }

    /// A node's cluster port.
    pub fn cluster_port_of(&self, node: &NodeConfig) -> u16 {
        node.port
            .unwrap_or(self.port)
            .resolve(self.base_port_of(node))
            .expect("checked when the file was parsed")
    }

    /// A node's rank: lower is better. Default role first, then the order
    /// of the file.
    pub fn rank(&self, name: &str) -> (u8, usize) {
        self.nodes
            .iter()
            .enumerate()
            .find(|(_, n)| n.name == name)
            .map(|(i, n)| (n.default_role.order(), i))
            .unwrap_or((u8::MAX, usize::MAX))
    }

    /// Which node this install is: the one `this_node` names, or else the only
    /// one whose host is one of `own` (this machine's names and
    /// addresses, compared ignoring case).
    pub fn this_node(&self, own: &[String]) -> std::result::Result<&NodeConfig, String> {
        if let Some(n) = &self.node {
            return self
                .node(n)
                .ok_or_else(|| format!("this_node = \"{n}\" is not one of the [[node]] entries"));
        }
        let found: Vec<&NodeConfig> = self
            .nodes
            .iter()
            .filter(|n| own.iter().any(|o| o.eq_ignore_ascii_case(&n.host)))
            .collect();
        match found.as_slice() {
            [one] => Ok(one),
            [] => Err(format!(
                "none of the [[node]] hosts is this machine ({}); set this_node = \"NAME\" in cluster.toml",
                own.join(", ")
            )),
            many => Err(format!(
                "more than one [[node]] is this machine ({}); set this_node = \"NAME\" in cluster.toml",
                many.iter()
                    .map(|n| n.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }
}

fn secret_value(v: &toml::Value) -> std::result::Result<SecretSetting, String> {
    let files: Vec<String> = match v {
        toml::Value::Boolean(false) => return Ok(SecretSetting::Off),
        toml::Value::String(s) => vec![s.clone()],
        toml::Value::Array(a) if !a.is_empty() => a
            .iter()
            .map(|x| {
                x.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| "expected strings".to_string())
            })
            .collect::<std::result::Result<_, _>>()?,
        _ => {
            return Err(
                "expected a file name or glob ending in .secret, a list of them, or false".into(),
            );
        }
    };
    if let Some(bad) = files
        .iter()
        .find(|f| f.len() <= 7 || !f.ends_with(".secret") || f.contains(['/', '\\']))
    {
        return Err(format!(
            "'{bad}' must be a file name or glob ending in .secret (in work/private)"
        ));
    }
    Ok(SecretSetting::Files(files))
}

fn cert_value(v: &toml::Value) -> std::result::Result<CertSetting, String> {
    match v {
        toml::Value::Boolean(false) => Ok(CertSetting::Off),
        toml::Value::String(f)
            if f.len() > 4 && f.ends_with(".crt") && !f.contains(['/', '\\']) =>
        {
            Ok(CertSetting::File(f.clone()))
        }
        _ => Err("expected a file name ending in .crt (in work/public), or false".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(t: &str) -> Result<ClusterConfig> {
        ClusterConfig::parse(t, Path::new("cluster.toml"))
    }

    const THREE: &str = r#"
name = "PRICES"
secret = "cluster.secret"
prestart_timeout = "none"

[[node]]
name = "NY1"
host = "ny1.example.com"

[[node]]
name = "NY2"
host = "ny2.example.com"
default_role = "secondary"

[[node]]
name = "NJ1"
host = "nj1.example.com"
default_role = "tertiary"
base_port = 7800
port = 7999
cert = "nj1.crt"
"#;

    #[test]
    fn a_cluster() {
        let c = parse(THREE).unwrap();
        assert!(c.is_cluster());
        assert_eq!(c.name, "PRICES");
        assert_eq!(c.nodes.len(), 3);
        assert_eq!(c.nodes[0].default_role, Role::Primary);
        assert_eq!(c.prestart_timeout, None);
        assert_eq!(c.cluster_port_of(&c.nodes[0]), 7769);
        assert_eq!(c.base_port_of(&c.nodes[2]), 7800);
        assert_eq!(c.cluster_port_of(&c.nodes[2]), 7999);
        assert!(c.rank("NY1") < c.rank("NY2"));
        assert!(c.rank("NY2") < c.rank("NJ1"));
        assert_eq!(
            c.this_node(&["NY2.example.com".into()]).unwrap().name,
            "NY2"
        );
        assert!(c.this_node(&["other".into()]).is_err());
    }

    #[test]
    fn standalone_files() {
        let c = parse("base_port = 7800\n").unwrap();
        assert!(!c.is_cluster());
        assert_eq!(c.base_port, 7800);
        let c = parse("this_node = \"NY1\"\n").unwrap();
        assert_eq!(c.node.as_deref(), Some("NY1"));
    }

    #[test]
    fn errors_say_where() {
        let e = parse("name = \"X\"\n[[node]]\nname = \"A\"\n").unwrap_err();
        assert!(e.to_string().contains("needs host"), "{e}");
        let e = parse("[[node]]\nname = \"A\"\nhost = \"a\"\n").unwrap_err();
        assert!(e.to_string().contains("needs name"), "{e}");
        let e =
            parse("name = \"X\"\n[[node]]\nname = \"A\"\nhost = \"a\"\ndefault_role = \"boss\"\n")
                .unwrap_err();
        assert!(e.to_string().contains(":5:"), "{e}");
        let e = parse("bogus = 1\n").unwrap_err();
        assert!(e.to_string().contains("bogus"), "{e}");
        let e = parse("port = \"70\"\n").unwrap_err();
        assert!(e.to_string().contains("+N"), "{e}");
        let e = parse("base_port = 65500\nname = \"X\"\n[[node]]\nname = \"A\"\nhost = \"a\"\n")
            .unwrap_err();
        assert!(e.to_string().contains("past 65535"), "{e}");
    }
}
