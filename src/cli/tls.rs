//! `rata cert` and `rata secret`.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use super::{EXIT_FAILED, EXIT_OK};
use crate::config::Config;
use crate::env::Rata;
use crate::error::Error;
use crate::lock::Lock;
use crate::rmp::{auth, keys, pki};

/// A short fingerprint of a secret, for comparing copies without showing it.
fn secret_fingerprint(text: &str) -> String {
    let fp = pki::fingerprint(text.as_bytes());
    format!("sha256 {}:…:{}", &fp[..11], &fp[fp.len() - 2..])
}

/// `rata cert`: show this install's authority and server certificate.
pub(super) fn show(rata: &Rata, pem: bool) -> Result<u8, Error> {
    let (private, public) = keys::paths(rata);
    if pem {
        let path = public.join(pki::CA_CRT);
        return Ok(match fs::read_to_string(&path) {
            Ok(text) => {
                print!("{text}");
                EXIT_OK
            }
            Err(_) => no_ca(),
        });
    }
    let Some(ca) = pki::ca_meta(&private) else {
        return Ok(no_ca());
    };
    let mut o = io::stdout().lock();
    let _ = writeln!(o, "CA           {}", ca.name);
    let _ = writeln!(o, "             sha256 {}", ca.fingerprint);
    let _ = writeln!(
        o,
        "             created {}   expires {}",
        ca.created, ca.expires
    );
    match pki::host_meta(&private) {
        Some(h) => {
            let _ = writeln!(o, "server cert  {}", h.names.join(", "));
            let _ = writeln!(o, "             sha256 {}", h.fingerprint);
            let _ = writeln!(
                o,
                "             issued {}   expires {}",
                h.issued, h.expires
            );
        }
        None => {
            let _ = writeln!(o, "server cert  none yet (run rata install)");
        }
    }
    let _ = writeln!(
        o,
        "copy to other hosts: {}",
        rata.display_path(&public.join(pki::CA_CRT))
    );
    Ok(EXIT_OK)
}

fn no_ca() -> u8 {
    eprintln!("error: this install has no certificate authority yet; run: rata install");
    EXIT_FAILED
}

/// `rata cert new`: create what's missing or due, or replace on request.
pub(super) fn new(rata: &Rata, host: bool, ca: bool) -> Result<u8, Error> {
    rata.ensure_runtime_dirs()?;
    let _lock = Lock::acquire(rata, Lock::wait_limit())?;
    let cfg = match Config::load(rata) {
        Ok(c) => c,
        Err(Error::ConfigNotFound(_)) => Config::parse("", &rata.config_path())?,
        Err(e) => return Err(e),
    };
    let o = match keys::renew(rata, &cfg, pki::Force { ca, host }) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: {e}");
            return Ok(EXIT_FAILED);
        }
    };
    let (private, _) = keys::paths(rata);
    let mut out = io::stdout().lock();
    match (&o.ca, pki::ca_meta(&private)) {
        (pki::Action::Kept, Some(m)) => {
            let _ = writeln!(out, "CA           kept (expires {})", m.expires);
        }
        (pki::Action::Created, Some(m)) => {
            let _ = writeln!(out, "CA           created: sha256 {}", m.fingerprint);
        }
        (pki::Action::Renewed(_), Some(m)) => {
            let _ = writeln!(out, "CA           replaced: sha256 {}", m.fingerprint);
        }
        (_, None) => {}
    }
    match &o.host {
        pki::Action::Kept => {
            let _ = writeln!(out, "server cert  kept");
        }
        pki::Action::Created => {
            let _ = writeln!(out, "server cert  issued");
        }
        pki::Action::Renewed(why) => {
            let _ = writeln!(out, "server cert  renewed ({why})");
        }
    }
    for w in &o.warnings {
        eprintln!("warning: {w}");
    }
    if !matches!(o.ca, pki::Action::Kept) {
        let _ = writeln!(
            out,
            "note: copy work/public/ca.crt to every host that connects to this one"
        );
    }
    Ok(EXIT_OK)
}

/// The secrets in a file, each with the comment line written before it.
fn listed(contents: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    let mut comment = None;
    for line in contents.lines() {
        let l = line.trim();
        if let Some(c) = l.strip_prefix('#') {
            comment = Some(c.trim().to_string());
        } else if !l.is_empty() {
            out.push((l.to_string(), comment.take()));
        }
    }
    out
}

fn print_list(path: &Path, contents: &str) {
    let mut o = io::stdout().lock();
    let _ = writeln!(o, "{}", path.display());
    for (i, (s, comment)) in listed(contents).iter().enumerate() {
        let role = if i == 0 { "presented" } else { "accepted" };
        let note = comment.as_deref().unwrap_or("");
        let _ = writeln!(
            o,
            "  {}  {}   {role:<9}  {note}",
            i + 1,
            secret_fingerprint(s)
        );
    }
}

/// `rata secret FILE`: create a secret, show a file's fingerprints, or add
/// a new first secret (`rotate`). `-` prints a new secret.
pub(super) fn secret(file: &str, rotate: bool) -> Result<u8, Error> {
    if file == "-" {
        println!("{}", auth::new_secret());
        return Ok(EXIT_OK);
    }
    let path = Path::new(file);
    let fail = |msg: String| {
        eprintln!("error: {msg}");
        Ok(EXIT_FAILED)
    };
    if !file.ends_with(".secret") {
        return fail(format!("{file}: a secret file's name must end in .secret"));
    }
    let created = format!(
        "# created {}\n",
        crate::datetime::format(jiff::Timestamp::now())
    );
    match fs::read_to_string(path) {
        Ok(contents) => {
            if let Err(e) = auth::parse_secrets(file, &contents) {
                return fail(e);
            }
            if rotate {
                let new = format!("{created}{}\n{contents}", auth::new_secret());
                if let Err(e) = pki::write_private(path, new.as_bytes()) {
                    return fail(format!("{file}: {e}"));
                }
                print_list(path, &new);
                println!(
                    "note: copy the file to every host that uses it; once all have it, delete the old secret"
                );
            } else {
                print_list(path, &contents);
            }
            Ok(EXIT_OK)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if rotate {
                return fail(format!(
                    "{file} doesn't exist; create it first: rata secret {file}"
                ));
            }
            if let Some(dir) = path
                .parent()
                .filter(|d| !d.as_os_str().is_empty() && !d.exists())
            {
                if let Err(e) = fs::create_dir_all(dir) {
                    return fail(format!("{}: {e}", dir.display()));
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
                }
            }
            let s = auth::new_secret();
            if let Err(e) = pki::write_private(path, format!("{created}{s}\n").as_bytes()) {
                return fail(format!("{file}: {e}"));
            }
            println!("wrote {file} ({})", secret_fingerprint(&s));
            Ok(EXIT_OK)
        }
        Err(e) => fail(format!("{file}: {e}")),
    }
}
