//! From an install's configuration to running servers and clients: TLS
//! from `work/private` and `work/public`, secrets, and listen addresses.

use super::auth::{self, Secret};
use super::client::ClientOptions;
use super::server::{Reloader, ServerOptions};
use super::sock::Tuning;
use super::{keys, pki};
use crate::config::{CertSetting, Config, RmpSettings, SecretSetting, Service};
use crate::env::Rata;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::path::Path;
use std::sync::{Arc, Mutex};

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

fn certs_from(path: &Path) -> Result<Vec<CertificateDer<'static>>, String> {
    let text = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let certs: Vec<_> = CertificateDer::pem_slice_iter(&text)
        .collect::<Result<_, _>>()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if certs.is_empty() {
        return Err(format!("{}: no certificate in the file", path.display()));
    }
    Ok(certs)
}

/// TLS for a server, from this install's `host.key` and `host.crt` in
/// `private`.
pub fn server_tls(private: &Path) -> Result<Arc<rustls::ServerConfig>, String> {
    server_tls_files(&private.join(pki::HOST_CRT), &private.join(pki::HOST_KEY))
}

/// TLS for a server, from a PEM certificate chain and a PEM private key.
pub fn server_tls_files(cert: &Path, key_path: &Path) -> Result<Arc<rustls::ServerConfig>, String> {
    let certs = certs_from(cert)?;
    let key = PrivateKeyDer::from_pem_file(key_path)
        .map_err(|e| format!("{}: {e}", key_path.display()))?;
    let cfg = rustls::ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| format!("{} and {}: {e}", cert.display(), key_path.display()))?;
    Ok(Arc::new(cfg))
}

/// TLS for a server, from a PEM certificate chain and a PEM private key
/// in memory (`what` names them in errors).
pub fn server_tls_pem(
    cert: &[u8],
    key: &[u8],
    what: &str,
) -> Result<Arc<rustls::ServerConfig>, String> {
    let certs: Vec<_> = CertificateDer::pem_slice_iter(cert)
        .collect::<Result<_, _>>()
        .map_err(|e| format!("{what}: the certificate: {e}"))?;
    if certs.is_empty() {
        return Err(format!("{what}: no certificate in the PEM text"));
    }
    let key = PrivateKeyDer::from_pem_slice(key).map_err(|e| format!("{what}: the key: {e}"))?;
    let cfg = rustls::ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| format!("{what}: {e}"))?;
    Ok(Arc::new(cfg))
}

/// Which authorities a client trusts.
pub enum Trust<'a> {
    /// Only the authority certificates in this file.
    File(&'a Path),
    /// The operating system's trust store and this install's own authority
    /// (`ca.crt` in `public`, if it exists).
    Default(&'a Path),
}

/// TLS for a client.
pub fn client_tls(trust: Trust<'_>) -> Result<Arc<rustls::ClientConfig>, String> {
    let mut roots = rustls::RootCertStore::empty();
    match trust {
        Trust::File(path) => {
            for c in certs_from(path)? {
                roots
                    .add(c)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        Trust::Default(public) => {
            let native = rustls_native_certs::load_native_certs();
            for c in native.certs {
                let _ = roots.add(c);
            }
            let own = public.join(pki::CA_CRT);
            if own.is_file() {
                for c in certs_from(&own)? {
                    roots
                        .add(c)
                        .map_err(|e| format!("{}: {e}", own.display()))?;
                }
            }
        }
    }
    let cfg = rustls::ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

/// The client TLS for a service's `cert` setting: `None` means no TLS.
pub fn client_tls_for(
    cert: Option<&CertSetting>,
    public: &Path,
) -> Result<Option<Arc<rustls::ClientConfig>>, String> {
    match cert {
        Some(CertSetting::Off) => Ok(None),
        Some(CertSetting::File(f)) => client_tls(Trust::File(&public.join(f))).map(Some),
        None => client_tls(Trust::Default(public)).map(Some),
    }
}

/// The `.secret` files in `private` that match `patterns`, sorted.
pub fn secret_files(private: &Path, patterns: &[String]) -> Result<Vec<String>, String> {
    let globs: Vec<crate::glob::Glob> = patterns
        .iter()
        .map(|p| crate::glob::Glob::new(p))
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(private) {
        for e in entries.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.ends_with(".secret") && globs.iter().any(|g| g.matches(&n)) {
                out.push(n);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The secrets a server accepts, from its `secret` setting.
pub fn server_secrets(
    setting: Option<&SecretSetting>,
    private: &Path,
) -> Result<Vec<Secret>, String> {
    let Some(SecretSetting::Files(patterns)) = setting else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for f in secret_files(private, patterns)? {
        let text = fs::read_to_string(private.join(&f)).map_err(|e| format!("{f}: {e}"))?;
        out.extend(auth::parse_secrets(&f, &text)?);
    }
    Ok(out)
}

/// The secret a client presents: the first one in the single file its
/// `secret` setting matches, or none.
pub fn client_secret(
    setting: Option<&SecretSetting>,
    private: &Path,
) -> Result<Option<String>, String> {
    let Some(SecretSetting::Files(patterns)) = setting else {
        return Ok(None);
    };
    let files = secret_files(private, patterns)?;
    match files.as_slice() {
        [] => Ok(None),
        [f] => {
            let text = fs::read_to_string(private.join(f)).map_err(|e| format!("{f}: {e}"))?;
            Ok(Some(
                auth::parse_secrets(f, &text)?.remove(0).text().to_string(),
            ))
        }
        many => Err(format!(
            "secret matches {} files ({}); a remote service needs at most one",
            many.len(),
            many.join(", ")
        )),
    }
}

/// The socket addresses to listen on for `hosts` and `port`. `localhost`
/// means `127.0.0.1` and `::1`, without a lookup; other names are looked
/// up. The loopback addresses are always included.
pub fn listen_addrs(hosts: &[String], port: u16) -> Result<Vec<SocketAddr>, String> {
    let loop4 = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let loop6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
    let mut ips: Vec<IpAddr> = Vec::new();
    for h in hosts {
        if h.eq_ignore_ascii_case("localhost") {
            ips.extend([loop4, loop6]);
        } else if let Ok(ip) = h.trim_matches(['[', ']']).parse::<IpAddr>() {
            ips.push(ip);
        } else {
            let found = (h.as_str(), port)
                .to_socket_addrs()
                .map_err(|e| format!("host {h}: {e}"))?;
            ips.extend(found.map(|a| a.ip()));
        }
    }
    // Loopback is always included, unless a wildcard already covers it.
    for lo in [loop4, loop6] {
        let covered = ips
            .iter()
            .any(|ip| *ip == lo || (ip.is_unspecified() && ip.is_ipv4() == lo.is_ipv4()));
        if !covered {
            ips.push(lo);
        }
    }
    let mut out: Vec<SocketAddr> = Vec::new();
    for ip in ips {
        let a = SocketAddr::new(ip, port);
        if !out.contains(&a) {
            out.push(a);
        }
    }
    Ok(out)
}

/// TCP settings from a service's effective RMP settings.
pub fn tuning(eff: &RmpSettings) -> Tuning {
    let d = Tuning::default();
    let nonzero = |v: Option<std::time::Duration>, dflt| match v {
        Some(x) if x.is_zero() => None,
        Some(x) => Some(x),
        None => dflt,
    };
    Tuning {
        nodelay: eff.nodelay.unwrap_or(d.nodelay),
        quickack: eff.quickack.unwrap_or(d.quickack),
        keepalive: nonzero(eff.keepalive, d.keepalive),
        user_timeout: nonzero(eff.user_timeout, d.user_timeout),
        send_buffer: eff.send_buffer.map(|n| n as usize),
        recv_buffer: eff.recv_buffer.map(|n| n as usize),
        dscp: eff.dscp,
    }
}

/// Options for serving a local service over RMP, from the configuration.
/// `server` names the program and its version, for `info`.
pub fn server_options(
    rata: &Rata,
    cfg: &Config,
    svc: &Service,
    server: &str,
) -> Result<ServerOptions, String> {
    let port = svc
        .port
        .ok_or_else(|| format!("service \"{}\" has no port", svc.name))?;
    let eff = cfg.rmp_for_service(svc);
    let (private, _) = keys::paths(rata);
    let d = ServerOptions::default();
    Ok(ServerOptions {
        service: svc.name.clone(),
        server: server.to_string(),
        listen: listen_addrs(cfg.listen_hosts(svc), port)?,
        tls: match eff.cert {
            Some(CertSetting::Off) => None,
            _ => Some(server_tls(&private)?),
        },
        secrets: server_secrets(eff.secret.as_ref(), &private)?,
        max_message: eff.max_message.map_or(d.max_message, |n| n as usize),
        max_inflight: eff.max_inflight.map_or(d.max_inflight, |n| n as usize),
        handshake_timeout: eff.handshake_timeout.unwrap_or(d.handshake_timeout),
        ping: eff.ping.unwrap_or(d.ping),
        busy_poll: eff.busy_poll.unwrap_or(d.busy_poll),
        workers: eff.workers.map_or(d.workers, |n| n as usize),
        cpu: eff
            .cpu
            .as_ref()
            .map_or(d.cpu, |c| c.iter().map(|&n| usize::from(n)).collect()),
        realtime: eff.realtime.unwrap_or(d.realtime),
        lock_memory: eff.lock_memory.unwrap_or(d.lock_memory),
        tuning: tuning(&eff),
        reload: Some(reloader(
            private,
            public_of(rata),
            eff.cert.clone(),
            eff.secret.clone(),
        )),
        node: None,
        close_on_role_change: svc.close_on_role_change,
    })
}

/// In a cluster install, have the server follow this node's state
/// ([`ServerOptions::node`]): a thread waits on the local monitor for
/// every change. Waits up to 2 seconds for the first state. Outside a
/// cluster (or without the `cluster` feature), changes nothing.
pub fn follow_node(rata: &Rata, opts: &mut ServerOptions) {
    #[cfg(feature = "cluster")]
    if opts.node.is_none() {
        opts.node = crate::cluster::follow::follow(rata);
    }
    #[cfg(not(feature = "cluster"))]
    let _ = (rata, opts);
}

fn public_of(rata: &Rata) -> std::path::PathBuf {
    keys::paths(rata).1
}

/// A [`Reloader`] that rereads TLS and secrets when `work/private` or
/// `work/public` changed (by modification time) since it last looked.
fn reloader(
    private: std::path::PathBuf,
    public: std::path::PathBuf,
    cert: Option<CertSetting>,
    secret: Option<SecretSetting>,
) -> Reloader {
    let stamp = move |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    let seen = Mutex::new((stamp(&private), stamp(&public)));
    Reloader(Arc::new(move || {
        let now = (stamp(&private), stamp(&public));
        let mut last = seen.lock().ok()?;
        if *last == now {
            return None;
        }
        let tls = match cert {
            Some(CertSetting::Off) => None,
            _ => Some(server_tls(&private).ok()?),
        };
        let secrets = server_secrets(secret.as_ref(), &private).ok()?;
        *last = now;
        Some((tls, secrets))
    }))
}

fn invalid(e: impl std::fmt::Display) -> super::Error {
    super::Error::new(super::msg::code::INVALID_ARGUMENT, e.to_string())
}

/// The rata install `$RATA` names; `invalid_argument` if it doesn't.
pub(crate) fn rata_from_env() -> Result<Rata, super::Error> {
    Rata::from_env().map_err(invalid)
}

/// [`client_options`] for the service `name` in `rata`, reading its
/// configuration, with errors as `invalid_argument`
/// ([`ClientOptions::for_service`]).
pub fn client_options_for(rata: &Rata, name: &str) -> Result<ClientOptions, super::Error> {
    let cfg = Config::load(rata).map_err(invalid)?;
    client_options(rata, &cfg, name).map_err(invalid)
}

/// [`server_options`] for the local service `name` in `rata`, reading its
/// configuration, with the default `server` name and errors as
/// `invalid_argument` ([`ServerOptions::for_service`]).
pub fn server_options_for(rata: &Rata, name: &str) -> Result<ServerOptions, super::Error> {
    let cfg = Config::load(rata).map_err(invalid)?;
    let svc = cfg.lookup(name).map_err(invalid)?;
    let mut o =
        server_options(rata, &cfg, svc, &ServerOptions::default().server).map_err(invalid)?;
    follow_node(rata, &mut o);
    Ok(o)
}

/// Options for connecting to a service by name: a remote service, or a
/// local one that serves RMP (reached over loopback).
pub fn client_options(rata: &Rata, cfg: &Config, name: &str) -> Result<ClientOptions, String> {
    let (mut o, cert) = client_settings(rata, cfg, name)?;
    o.tls = client_tls_for(cert.as_ref(), &public_of(rata))?;
    Ok(o)
}

/// [`client_options`] without building TLS, which loads the operating
/// system's trust store (a library may cache it): the options with `tls`
/// unset, and the service's `cert` setting, which says what TLS to use
/// ([`client_tls_for`], with `work/public`).
pub fn client_settings(
    rata: &Rata,
    cfg: &Config,
    name: &str,
) -> Result<(ClientOptions, Option<CertSetting>), String> {
    let (private, _) = keys::paths(rata);
    let (host, port, eff) = if let Some(r) = cfg.remote(name) {
        (r.host.clone(), r.port, cfg.rmp_for(&r.rmp))
    } else {
        let svc = cfg.lookup(name).map_err(|e| match e {
            // Say which services a client can reach: local ones with a
            // port, and remote ones.
            crate::Error::UnknownService { name, .. } => {
                let mut rmp: Vec<&str> = cfg
                    .services
                    .iter()
                    .filter(|s| s.port.is_some())
                    .map(|s| s.name.as_str())
                    .collect();
                rmp.extend(cfg.remotes.iter().map(|r| r.name.as_str()));
                let list = if rmp.is_empty() {
                    "none".to_string()
                } else {
                    rmp.join(", ")
                };
                format!("unknown service \"{name}\" (RMP services: {list})")
            }
            e => e.to_string(),
        })?;
        let port = svc.port.ok_or_else(|| {
            format!(
                "service \"{}\" doesn't serve RMP (it has no port)",
                svc.name
            )
        })?;
        // A local service's secret setting lists what it accepts; a client
        // on the same install presents the first of those files.
        // Loopback is always among a local service's listen addresses.
        ("localhost".to_string(), port, cfg.rmp_for_service(svc))
    };
    let mut o = ClientOptions::new(&host, port);
    o.secret = match (&eff.secret, cfg.remote(name)) {
        (Some(SecretSetting::Files(p)), None) => first_secret(&private, p)?,
        (s, _) => client_secret(s.as_ref(), &private)?,
    };
    if let Some(t) = eff.connect_timeout {
        o.connect_timeout = t;
    }
    if let Some(t) = eff.request_timeout {
        o.request_timeout = t;
    }
    if let Some(n) = eff.max_message {
        o.max_message = n as usize;
    }
    o.tuning = tuning(&eff);
    if let Some(w) = eff.want {
        o.want = Some(w);
    }
    match cfg.remote(name) {
        None => in_cluster(rata, cfg, name, &eff, &mut o),
        // A remote service with several hosts is a cluster's: its clients
        // follow the primary among them.
        Some(r) if r.places.len() > 1 => {
            o.alternates = r.places[1..].to_vec();
            let want = *o.want.get_or_insert(crate::config::Want::Primary);
            if want == crate::config::Want::Primary {
                o.reconnect_timeout = Some(eff.reconnect_timeout.unwrap_or(DEFAULT_RECONNECT));
            }
        }
        Some(_) => {}
    }
    Ok((o, eff.cert))
}

/// A local service by name in a cluster: where its copies are (this
/// node's first), which one the client wants, and whether it follows the
/// primary.
fn in_cluster(rata: &Rata, cfg: &Config, name: &str, eff: &RmpSettings, o: &mut ClientOptions) {
    let Some(map) = crate::cluster::map::ClusterMap::load(&rata.cfg_dir()) else {
        return;
    };
    if !map.is_cluster() {
        return;
    }
    let Ok(svc) = cfg.lookup(name) else {
        return;
    };
    // A service that moves with the role is wanted on the primary; one
    // that runs on every node, here.
    let want = eff.want.unwrap_or(if svc.run_in.is_some() {
        crate::config::Want::Primary
    } else {
        crate::config::Want::Local
    });
    o.want = Some(want);
    if want == crate::config::Want::Local {
        return;
    }
    let mut others: Vec<(&String, &crate::cluster::map::NodeEntry)> = map
        .nodes
        .iter()
        .filter(|(n, e)| **n != map.this_node && e.services.contains_key(&svc.name))
        .collect();
    others.sort_by_key(|(n, e)| (e.default_role, (*n).clone()));
    o.alternates = others
        .into_iter()
        .map(|(_, e)| (e.host.clone(), e.services[&svc.name]))
        .collect();
    if want == crate::config::Want::Primary {
        o.reconnect_timeout = Some(eff.reconnect_timeout.unwrap_or(DEFAULT_RECONNECT));
    }
}

/// How long new requests wait while a client reconnects to the primary,
/// unless `reconnect_timeout` says.
pub const DEFAULT_RECONNECT: std::time::Duration = std::time::Duration::from_secs(30);

/// The first secret of the first file matching `patterns`.
fn first_secret(private: &Path, patterns: &[String]) -> Result<Option<String>, String> {
    match secret_files(private, patterns)?.first() {
        None => Ok(None),
        Some(f) => {
            let text = fs::read_to_string(private.join(f)).map_err(|e| format!("{f}: {e}"))?;
            Ok(Some(
                auth::parse_secrets(f, &text)?.remove(0).text().to_string(),
            ))
        }
    }
}

/// `work/cfg/rmp.json`: every service that speaks RMP (local ones with a
/// port, and remote ones) with its settings resolved, for the RMP libraries
/// in other languages, which then need no TOML parser. It names secret
/// files in `work/private` but holds no secret. `secrets` lists the secret
/// files `work/private` holds.
pub fn compile(rata: &Rata, cfg: &Config, secrets: &[String]) -> Result<serde_json::Value, String> {
    use serde_json::json;
    let matching = |patterns: &[String]| -> Result<Vec<String>, String> {
        let globs: Vec<crate::glob::Glob> = patterns
            .iter()
            .map(|p| crate::glob::Glob::new(p))
            .collect::<Result<_, _>>()?;
        Ok(secrets
            .iter()
            .filter(|n| globs.iter().any(|g| g.matches(n)))
            .cloned()
            .collect())
    };
    let ms = |d: Option<std::time::Duration>| d.map(|d| d.as_millis() as u64);
    let tls_of = |c: &Option<CertSetting>| match c {
        Some(CertSetting::Off) => (json!("off"), serde_json::Value::Null),
        Some(CertSetting::File(f)) => (json!("file"), json!(f)),
        None => (json!("default"), serde_json::Value::Null),
    };
    let tuning_json = |eff: &RmpSettings| {
        let t = tuning(eff);
        json!({
            "nodelay": t.nodelay, "quickack": t.quickack,
            "keepalive_ms": ms(t.keepalive), "user_timeout_ms": ms(t.user_timeout),
            "send_buffer": t.send_buffer, "recv_buffer": t.recv_buffer, "dscp": t.dscp,
        })
    };
    let client_d = ClientOptions::new("localhost", 1);
    let server_d = ServerOptions::default();
    let mut services = serde_json::Map::new();
    for svc in cfg.services.iter().filter(|s| s.port.is_some()) {
        let eff = cfg.rmp_for_service(svc);
        let port = svc.port.expect("filtered");
        let accepted = match &eff.secret {
            Some(SecretSetting::Files(p)) => {
                matching(p).map_err(|e| format!("service \"{}\": {e}", svc.name))?
            }
            _ => Vec::new(),
        };
        let (tls, cert) = tls_of(&eff.cert);
        let listen: Vec<String> = listen_addrs(cfg.listen_hosts(svc), port)?
            .iter()
            .map(|a| a.to_string())
            .collect();
        services.insert(
            svc.name.clone(),
            json!({
                "remote": false,
                "connect": {
                    "host": "localhost", "port": port, "tls": tls, "cert": cert,
                    "secret": accepted.first(),
                    "connect_timeout_ms": client_d.connect_timeout.as_millis() as u64,
                    "request_timeout_ms": client_d.request_timeout.as_millis() as u64,
                    "max_message": eff.max_message.unwrap_or(server_d.max_message as u64),
                },
                "serve": {
                    "listen": listen,
                    "tls": !matches!(eff.cert, Some(CertSetting::Off)),
                    "secrets": accepted,
                    "max_message": eff.max_message.unwrap_or(server_d.max_message as u64),
                    "max_inflight": eff.max_inflight.map_or(server_d.max_inflight as u64, u64::from),
                    "handshake_timeout_ms": ms(eff.handshake_timeout).unwrap_or(server_d.handshake_timeout.as_millis() as u64),
                    "ping_ms": ms(eff.ping).unwrap_or(server_d.ping.as_millis() as u64),
                    "busy_poll": eff.busy_poll.unwrap_or(false),
                    "workers": eff.workers.map_or(server_d.workers as u64, u64::from),
                    "cpu": eff.cpu.clone().unwrap_or_default(),
                    "realtime": eff.realtime.unwrap_or(0),
                    "lock_memory": eff.lock_memory.unwrap_or(false),
                },
                "tuning": tuning_json(&eff),
            }),
        );
    }
    for r in &cfg.remotes {
        let eff = cfg.rmp_for(&r.rmp);
        let secret = match &eff.secret {
            Some(SecretSetting::Files(p)) => {
                let m = matching(p).map_err(|e| format!("service \"{}\": {e}", r.name))?;
                if m.len() > 1 {
                    return Err(format!(
                        "service \"{}\": secret matches {} files",
                        r.name,
                        m.len()
                    ));
                }
                m.into_iter().next()
            }
            _ => None,
        };
        let (tls, cert) = tls_of(&eff.cert);
        services.insert(
            r.name.clone(),
            json!({
                "remote": true,
                "connect": {
                    "host": r.host, "port": r.port, "tls": tls, "cert": cert, "secret": secret,
                    "connect_timeout_ms": ms(eff.connect_timeout).unwrap_or(client_d.connect_timeout.as_millis() as u64),
                    "request_timeout_ms": ms(eff.request_timeout).unwrap_or(client_d.request_timeout.as_millis() as u64),
                    "max_message": eff.max_message.unwrap_or(client_d.max_message as u64),
                    "alternates": r.places[1..].iter().map(|(h, p)| json!([h, p])).collect::<Vec<_>>(),
                    "want": eff.want.map(|w| w.as_str()).or((r.places.len() > 1).then_some("primary")),
                },
                "tuning": tuning_json(&eff),
            }),
        );
    }
    let (private, public) = keys::paths(rata);
    Ok(json!({
        "version": 1,
        "root": rata.root_str(),
        "private": private.to_string_lossy(),
        "public": public.to_string_lossy(),
        "services": services,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listen_addresses() {
        let a = listen_addrs(&["localhost".into()], 7767).unwrap();
        assert_eq!(
            a,
            [
                "127.0.0.1:7767".parse().unwrap(),
                "[::1]:7767".parse().unwrap()
            ]
        );
        let a = listen_addrs(&["0.0.0.0".into(), "::".into()], 1).unwrap();
        assert_eq!(a, ["0.0.0.0:1".parse().unwrap(), "[::]:1".parse().unwrap()]);
        let a = listen_addrs(&["10.0.0.5".into()], 1).unwrap();
        assert_eq!(a.len(), 3);
        assert!(a.contains(&"127.0.0.1:1".parse().unwrap()));
    }

    /// A top-level `cert` file is for remote services: clients on this
    /// install reach a local service trusting this install's authority.
    #[test]
    fn a_top_level_cert_file_is_only_for_remote_services() {
        let tmp = tempfile::tempdir().unwrap();
        let rata = Rata::from_path(tmp.path().canonicalize().unwrap()).unwrap();
        let cfg = Config::parse(
            "cert = \"prod2.crt\"\n\n\
             [[service]]\nname = \"API\"\nstart = \"api\"\nport = 7770\n\n\
             [[service]]\nname = \"FEED\"\nhost = \"feed.example.com\"\nport = 7790\n",
            Path::new("service.toml"),
        )
        .unwrap();
        let (_, cert) = client_settings(&rata, &cfg, "API").unwrap();
        assert_eq!(cert, None);
        let (_, cert) = client_settings(&rata, &cfg, "FEED").unwrap();
        assert_eq!(cert, Some(CertSetting::File("prod2.crt".into())));
        let doc = compile(&rata, &cfg, &[]).unwrap();
        assert_eq!(doc["services"]["API"]["connect"]["tls"], "default");
        assert_eq!(doc["services"]["FEED"]["connect"]["tls"], "file");
    }

    #[test]
    fn an_unknown_name_lists_the_rmp_services() {
        let tmp = tempfile::tempdir().unwrap();
        let rata = Rata::from_path(tmp.path().canonicalize().unwrap()).unwrap();
        let cfg = Config::parse(
            "[[service]]\nname = \"API\"\nstart = \"api\"\nport = 7770\n\n\
             [[service]]\nname = \"WORKER\"\nstart = \"worker\"\n\n\
             [[service]]\nname = \"FEED\"\nhost = \"feed.example.com\"\nport = 7790\n",
            Path::new("service.toml"),
        )
        .unwrap();
        // Local services with a port, then remote ones; not WORKER (no port).
        assert_eq!(
            client_options(&rata, &cfg, "NOPE").unwrap_err(),
            "unknown service \"NOPE\" (RMP services: API, FEED)"
        );
        assert!(
            client_options(&rata, &cfg, "WORKER")
                .unwrap_err()
                .contains("doesn't serve RMP")
        );
        let empty = Config::parse("", Path::new("service.toml")).unwrap();
        assert_eq!(
            client_options(&rata, &empty, "NOPE").unwrap_err(),
            "unknown service \"NOPE\" (RMP services: none)"
        );
    }

    #[test]
    fn secrets_from_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (auth::new_secret(), auth::new_secret());
        fs::write(tmp.path().join("a.secret"), format!("{a}\n")).unwrap();
        fs::write(tmp.path().join("b.secret"), format!("{b}\n")).unwrap();
        let all = SecretSetting::Files(vec!["*.secret".into()]);
        assert_eq!(server_secrets(Some(&all), tmp.path()).unwrap().len(), 2);
        assert!(
            server_secrets(Some(&SecretSetting::Off), tmp.path())
                .unwrap()
                .is_empty()
        );
        assert!(server_secrets(None, tmp.path()).unwrap().is_empty());
        let one = SecretSetting::Files(vec!["b.secret".into()]);
        assert_eq!(client_secret(Some(&one), tmp.path()).unwrap(), Some(b));
        assert!(
            client_secret(Some(&all), tmp.path())
                .unwrap_err()
                .contains("at most one")
        );
        let none = SecretSetting::Files(vec!["c.secret".into()]);
        assert_eq!(client_secret(Some(&none), tmp.path()).unwrap(), None);
    }

    #[test]
    fn server_tls_from_pem_text() {
        let ck = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let (cert, key) = (ck.cert.pem(), ck.signing_key.serialize_pem());
        assert!(server_tls_pem(cert.as_bytes(), key.as_bytes(), "x").is_ok());
        let e = server_tls_pem(b"", key.as_bytes(), "the options").unwrap_err();
        assert_eq!(e, "the options: no certificate in the PEM text");
        assert!(
            server_tls_pem(cert.as_bytes(), b"nope", "x")
                .unwrap_err()
                .starts_with("x: the key: ")
        );
    }
}
