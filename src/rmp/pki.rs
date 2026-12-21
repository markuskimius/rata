//! This install's certificate authority and server certificate.
//!
//! `rata install` keeps them in `work/private` (keys, the server
//! certificate, and a JSON record of each) and `work/public` (`ca.crt`, the
//! authority's certificate, which other hosts trust). The authority is
//! created once and never replaced automatically; the server certificate is
//! issued again when it is missing, when the host's names change, when less
//! than a third of its lifetime is left, or when the authority changed.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::net::IpAddr;
use std::path::Path;

/// The authority's private key, in `work/private`.
pub const CA_KEY: &str = "ca.key";
/// The authority's certificate, in `work/public`.
pub const CA_CRT: &str = "ca.crt";
/// The server's private key, in `work/private`.
pub const HOST_KEY: &str = "host.key";
/// The server's certificate, in `work/private`.
pub const HOST_CRT: &str = "host.crt";
/// rata's record of the authority, in `work/private`.
pub const CA_META: &str = "ca.json";
/// rata's record of the server certificate, in `work/private`.
pub const HOST_META: &str = "host.json";

/// File names rata generates; packages can't supply files with these names.
pub const RESERVED: [&str; 6] = [CA_KEY, CA_CRT, HOST_KEY, HOST_CRT, CA_META, HOST_META];

/// The authority's lifetime, in years.
pub const CA_YEARS: i16 = 20;
/// The server certificate's lifetime, in days.
pub const HOST_DAYS: i32 = 825;
/// Warn when the authority has less than this many days left.
pub const CA_WARN_DAYS: i32 = 365;

/// rata's record of its authority.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct CaMeta {
    /// The authority's name (its certificate's common name).
    pub name: String,
    /// When it was created (`YYYY-MM-DD`).
    pub created: String,
    /// When it expires (`YYYY-MM-DD`).
    pub expires: String,
    /// SHA-256 of its certificate, as colon-separated hex.
    pub fingerprint: String,
}

/// rata's record of its server certificate.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct HostMeta {
    /// The names and addresses in the certificate.
    pub names: Vec<String>,
    /// When it was issued (`YYYY-MM-DD`).
    pub issued: String,
    /// When it expires (`YYYY-MM-DD`).
    pub expires: String,
    /// The fingerprint of the authority that signed it.
    pub ca: String,
    /// SHA-256 of the certificate.
    pub fingerprint: String,
}

/// What [`ensure`] did to one of the two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// It was there and current.
    Kept,
    /// It was missing (or asked for) and was created.
    Created,
    /// It was replaced, for this reason.
    Renewed(String),
}

/// What [`ensure`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The authority.
    pub ca: Action,
    /// The server certificate.
    pub host: Action,
    /// Things to tell the user, such as an authority close to expiring.
    pub warnings: Vec<String>,
}

/// Replace what [`ensure`] would otherwise keep.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Force {
    /// A new authority (and so a new server certificate).
    pub ca: bool,
    /// A new server certificate.
    pub host: bool,
}

/// SHA-256 of `der`, as colon-separated upper-case hex.
pub fn fingerprint(der: &[u8]) -> String {
    let d = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, der);
    d.as_ref()
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// The DER of the first certificate in a PEM text.
pub fn pem_der(pem: &str) -> Option<Vec<u8>> {
    use rustls::pki_types::CertificateDer;
    use rustls::pki_types::pem::PemObject;
    CertificateDer::pem_slice_iter(pem.as_bytes())
        .next()?
        .ok()
        .map(|c| c.to_vec())
}

fn today() -> jiff::civil::Date {
    jiff::ZonedDateTime::now().date()
}

fn parse_date(s: &str) -> Option<jiff::civil::Date> {
    s.parse().ok()
}

/// rcgen's date type, from a jiff date.
macro_rules! rcgen_date {
    ($d:expr) => {{
        let d: jiff::civil::Date = $d;
        rcgen::date_time_ymd(i32::from(d.year()), d.month() as u8, d.day() as u8)
    }};
}

/// The host's own names and addresses, plus `extra`: the host name (and its
/// first label, if it has dots), `localhost`, the loopback addresses, and
/// every address on interfaces not matching `exclude`, except link-local
/// ones. Sorted, without duplicates.
pub fn detect_names(extra: &[String], exclude: &[String]) -> Vec<String> {
    let mut names = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    if let Some(h) = sysinfo::System::host_name().filter(|h| !h.is_empty()) {
        let h = h.to_ascii_lowercase();
        if let Some((short, _)) = h.split_once('.') {
            names.push(short.to_string());
        }
        names.push(h);
    }
    let nets = sysinfo::Networks::new_with_refreshed_list();
    for (iface, data) in &nets {
        if exclude
            .iter()
            .any(|g| crate::glob::Glob::new(g).is_ok_and(|g| g.matches(iface)))
        {
            continue;
        }
        for ip in data.ip_networks() {
            if link_local(&ip.addr) || ip.addr.is_unspecified() {
                continue;
            }
            names.push(ip.addr.to_string());
        }
    }
    names.extend(extra.iter().cloned());
    names.sort();
    names.dedup();
    names
}

fn link_local(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_link_local(),
        IpAddr::V6(v6) => (v6.segments()[0] & 0xffc0) == 0xfe80,
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

/// The authority's record, if there is one.
pub fn ca_meta(private: &Path) -> Option<CaMeta> {
    read_json(&private.join(CA_META))
}

/// The server certificate's record, if there is one.
pub fn host_meta(private: &Path) -> Option<HostMeta> {
    read_json(&private.join(HOST_META))
}

/// Write a file only its owner can read.
pub fn write_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        use std::io::Write;
        let mut f = opts.open(&tmp)?;
        f.write_all(contents)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

fn write_json<T: Serialize>(path: &Path, v: &T) -> io::Result<()> {
    write_private(
        path,
        serde_json::to_string_pretty(v)
            .expect("serializable")
            .as_bytes(),
    )
}

fn err(context: &str) -> impl FnOnce(io::Error) -> String + '_ {
    move |e| format!("{context}: {e}")
}

/// Make sure `private` (and `public`) hold a current authority and server
/// certificate for `names`. `label` names the authority, such as the host
/// name and the install's folder.
pub fn ensure(
    private: &Path,
    public: &Path,
    names: &[String],
    label: &str,
    force: Force,
) -> Result<Outcome, String> {
    let now = today();
    let mut warnings = Vec::new();

    // The authority.
    let have_ca = private.join(CA_KEY).is_file()
        && public.join(CA_CRT).is_file()
        && ca_meta(private).is_some();
    let ca_action = if have_ca && !force.ca {
        Action::Kept
    } else {
        let key = rcgen::KeyPair::generate().map_err(|e| format!("cannot create a key: {e}"))?;
        let name = format!("rata CA {label}");
        let params = ca_params(&name, now)?;
        let cert = params
            .self_signed(&key)
            .map_err(|e| format!("cannot create the CA: {e}"))?;
        let meta = CaMeta {
            name,
            created: now.to_string(),
            expires: now
                .saturating_add(jiff::Span::new().years(CA_YEARS))
                .to_string(),
            fingerprint: fingerprint(cert.der()),
        };
        write_private(&private.join(CA_KEY), key.serialize_pem().as_bytes())
            .map_err(err("cannot write ca.key"))?;
        fs::write(public.join(CA_CRT), cert.pem()).map_err(err("cannot write ca.crt"))?;
        write_json(&private.join(CA_META), &meta).map_err(err("cannot write ca.json"))?;
        if have_ca {
            Action::Renewed("replaced on request".into())
        } else {
            Action::Created
        }
    };
    let ca = ca_meta(private).ok_or("cannot read ca.json")?;
    match parse_date(&ca.expires) {
        Some(exp) if exp <= now => {
            return Err(format!(
                "this install's certificate authority expired on {}; replace it with: rata cert new --ca \
                 (then copy work/public/ca.crt to every host that connects to this one)",
                ca.expires
            ));
        }
        Some(exp) if (exp - now).get_days() < CA_WARN_DAYS => warnings.push(format!(
            "this install's certificate authority expires on {}; replace it with rata cert new --ca \
             and copy the new work/public/ca.crt to every host that connects to this one",
            ca.expires
        )),
        Some(_) => {}
        None => return Err("ca.json has no valid expiry date".into()),
    }

    // The server certificate.
    let old = host_meta(private)
        .filter(|_| private.join(HOST_KEY).is_file() && private.join(HOST_CRT).is_file());
    let reason = match &old {
        _ if force.host || force.ca => Some(
            if force.ca {
                "new CA"
            } else {
                "replaced on request"
            }
            .to_string(),
        ),
        None => None,
        Some(m) if m.ca != ca.fingerprint => Some("new CA".to_string()),
        Some(m) if m.names != names => Some(names_change(&m.names, names)),
        Some(m) => match (parse_date(&m.issued), parse_date(&m.expires)) {
            (Some(i), Some(e)) if (e - now).get_days() * 3 >= (e - i).get_days() => None,
            _ => Some(format!("expires {}", m.expires)),
        },
    };
    let host_action = match (&old, reason) {
        (Some(_), None) => Action::Kept,
        (None, _) => {
            issue_host(private, &ca, names, now)?;
            Action::Created
        }
        (Some(_), Some(r)) => {
            issue_host(private, &ca, names, now)?;
            Action::Renewed(r)
        }
    };
    Ok(Outcome {
        ca: ca_action,
        host: host_action,
        warnings,
    })
}

fn names_change(old: &[String], new: &[String]) -> String {
    let added: Vec<String> = new
        .iter()
        .filter(|n| !old.contains(n))
        .map(|n| format!("+{n}"))
        .collect();
    let removed: Vec<String> = old
        .iter()
        .filter(|n| !new.contains(n))
        .map(|n| format!("-{n}"))
        .collect();
    format!(
        "names: {}",
        added
            .into_iter()
            .chain(removed)
            .collect::<Vec<_>>()
            .join(" ")
    )
}

fn ca_params(name: &str, now: jiff::civil::Date) -> Result<rcgen::CertificateParams, String> {
    let mut p = rcgen::CertificateParams::default();
    p.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    p.key_usages = vec![
        rcgen::KeyUsagePurpose::KeyCertSign,
        rcgen::KeyUsagePurpose::CrlSign,
        rcgen::KeyUsagePurpose::DigitalSignature,
    ];
    p.distinguished_name = rcgen::DistinguishedName::new();
    p.distinguished_name.push(rcgen::DnType::CommonName, name);
    p.not_before = rcgen_date!(now);
    p.not_after = rcgen_date!(now.saturating_add(jiff::Span::new().years(CA_YEARS)));
    Ok(p)
}

fn issue_host(
    private: &Path,
    ca: &CaMeta,
    names: &[String],
    now: jiff::civil::Date,
) -> Result<(), String> {
    let ca_key_pem = fs::read_to_string(private.join(CA_KEY)).map_err(err("cannot read ca.key"))?;
    let ca_key = rcgen::KeyPair::from_pem(&ca_key_pem).map_err(|e| format!("ca.key: {e}"))?;
    let created = parse_date(&ca.created).ok_or("ca.json has no valid creation date")?;
    // Rebuild the authority's identity (same name and key) to sign with.
    let issuer = rcgen::Issuer::new(ca_params(&ca.name, created)?, ca_key);

    let mut p = rcgen::CertificateParams::new(names.to_vec())
        .map_err(|e| format!("bad certificate name: {e}"))?;
    p.distinguished_name = rcgen::DistinguishedName::new();
    p.distinguished_name.push(
        rcgen::DnType::CommonName,
        names
            .iter()
            .find(|n| n.parse::<IpAddr>().is_err() && *n != "localhost")
            .map_or("localhost", |s| s),
    );
    p.is_ca = rcgen::IsCa::ExplicitNoCa;
    p.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature];
    p.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    p.use_authority_key_identifier_extension = true;
    p.not_before = rcgen_date!(now);
    let expires = now.saturating_add(jiff::Span::new().days(HOST_DAYS));
    p.not_after = rcgen_date!(expires);
    let key = rcgen::KeyPair::generate().map_err(|e| format!("cannot create a key: {e}"))?;
    let cert = p
        .signed_by(&key, &issuer)
        .map_err(|e| format!("cannot issue the server certificate: {e}"))?;
    let meta = HostMeta {
        names: names.to_vec(),
        issued: now.to_string(),
        expires: expires.to_string(),
        ca: ca.fingerprint.clone(),
        fingerprint: fingerprint(cert.der()),
    };
    write_private(&private.join(HOST_KEY), key.serialize_pem().as_bytes())
        .map_err(err("cannot write host.key"))?;
    write_private(&private.join(HOST_CRT), cert.pem().as_bytes())
        .map_err(err("cannot write host.crt"))?;
    write_json(&private.join(HOST_META), &meta).map_err(err("cannot write host.json"))
}
