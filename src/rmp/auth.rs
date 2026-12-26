//! Secrets and the challenge/response that proves a client holds one.
//!
//! The secret never travels: the server sends a random `nonce`, and the
//! client answers with `proof` = HMAC-SHA256 keyed with the secret's text,
//! of the nonce's text, in base64url without padding. See `docs/rmp/reference/protocol.md`.

use aws_lc_rs::{constant_time, hmac, rand};

/// The prefix every RMP version 1 secret starts with.
pub const SECRET_PREFIX: &str = "rmp1_";

const SECRET_BYTES: usize = 32;
const NONCE_BYTES: usize = 16;

/// Encode `bytes` as base64: the URL-safe alphabet without padding, or the
/// standard alphabet with padding.
pub fn b64(bytes: &[u8], url: bool) -> String {
    let alphabet: &[u8; 64] = if url {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
    } else {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
    };
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        let digits = chunk.len() + 1;
        for i in 0..4 {
            if i < digits {
                out.push(alphabet[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else if !url {
                out.push('=');
            }
        }
    }
    out
}

fn random(n: usize) -> Vec<u8> {
    let mut v = vec![0u8; n];
    rand::fill(&mut v).expect("the system random number generator failed");
    v
}

/// A fresh nonce for a `challenge`.
pub fn nonce() -> String {
    b64(&random(NONCE_BYTES), true)
}

/// A new secret: `rmp1_` and 32 random bytes in base64url.
pub fn new_secret() -> String {
    format!("{SECRET_PREFIX}{}", b64(&random(SECRET_BYTES), true))
}

/// The `proof` for a nonce.
pub fn proof(secret: &str, nonce: &str) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    b64(hmac::sign(&key, nonce.as_bytes()).as_ref(), true)
}

/// Whether `s` has the shape of a version 1 secret.
pub fn valid_secret(s: &str) -> bool {
    s.strip_prefix(SECRET_PREFIX).is_some_and(|rest| {
        rest.len() == SECRET_BYTES.div_ceil(3) * 4 - 1
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

/// One secret a server accepts, with the name of the file it came from.
#[derive(Clone)]
pub struct Secret {
    /// The file name, such as `monitoring.secret`.
    pub name: String,
    text: String,
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secret")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl Secret {
    /// A secret from its text. Fails if the text isn't a valid secret.
    pub fn new(name: impl Into<String>, text: &str) -> Result<Secret, String> {
        let text = text.trim();
        if !valid_secret(text) {
            return Err("not an RMP secret (expected rmp1_ and 43 base64url characters)".into());
        }
        Ok(Secret {
            name: name.into(),
            text: text.to_string(),
        })
    }

    /// The secret's text, for computing a proof.
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// Read a `.secret` file's contents: one secret per line; blank lines and
/// `#` comments are ignored. Every secret is accepted by a server; a client
/// proves the first. Errors name the line.
pub fn parse_secrets(name: &str, contents: &str) -> Result<Vec<Secret>, String> {
    let mut out = Vec::new();
    for (i, line) in contents.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        out.push(Secret::new(name, line).map_err(|e| format!("{name}:{}: {e}", i + 1))?);
    }
    if out.is_empty() {
        return Err(format!("{name}: no secret in the file"));
    }
    Ok(out)
}

/// Read a `.secret` file ([`parse_secrets`]): every secret in it, each
/// named by the file's name, as a server accepts them. Fails with
/// `invalid_argument` if the file can't be read or holds no valid secret.
pub fn read_secrets(path: &std::path::Path) -> Result<Vec<Secret>, super::Error> {
    let invalid = |e: String| super::Error::new(super::msg::code::INVALID_ARGUMENT, e);
    let text =
        std::fs::read_to_string(path).map_err(|e| invalid(format!("{}: {e}", path.display())))?;
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    parse_secrets(&name, &text).map_err(invalid)
}

/// The first secret's text in a `.secret` file: the one a client proves
/// ([`read_secrets`]).
pub fn read_secret(path: &std::path::Path) -> Result<String, super::Error> {
    Ok(read_secrets(path)?.remove(0).text)
}

/// Check a `proof` against every secret. Returns the one that matches.
pub fn verify<'a>(secrets: &'a [Secret], nonce: &str, proof_text: &str) -> Option<&'a Secret> {
    // Compare against every secret, in constant time for each.
    let mut found = None;
    for s in secrets {
        if constant_time::verify_slices_are_equal(
            proof(&s.text, nonce).as_bytes(),
            proof_text.as_bytes(),
        )
        .is_ok()
            && found.is_none()
        {
            found = Some(s);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    // The test vector in docs/rmp/reference/protocol.md.
    const SECRET: &str = "rmp1_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
    const NONCE: &str = "ZGVmZ2hpamtsbW5vcHFycw";
    const PROOF: &str = "yj2odqGAjsdLgKZfZRjqP9Wq8Hi4_op9yt6nxoWmO0Y";

    #[test]
    fn spec_test_vector() {
        assert_eq!(
            format!(
                "{SECRET_PREFIX}{}",
                b64(&(0u8..32).collect::<Vec<_>>(), true)
            ),
            SECRET
        );
        assert_eq!(b64(&(100u8..116).collect::<Vec<_>>(), true), NONCE);
        assert_eq!(proof(SECRET, NONCE), PROOF);
        let secrets = parse_secrets("t.secret", &format!("# c\n\n{SECRET}\n")).unwrap();
        assert_eq!(
            verify(&secrets, NONCE, PROOF).map(|s| s.name.as_str()),
            Some("t.secret")
        );
        assert!(verify(&secrets, NONCE, "x").is_none());
    }

    #[test]
    fn base64_matches_rfc_4648() {
        for (input, std, url) in [
            ("", "", ""),
            ("f", "Zg==", "Zg"),
            ("fo", "Zm8=", "Zm8"),
            ("foo", "Zm9v", "Zm9v"),
            ("foob", "Zm9vYg==", "Zm9vYg"),
            ("fooba", "Zm9vYmE=", "Zm9vYmE"),
            ("foobar", "Zm9vYmFy", "Zm9vYmFy"),
        ] {
            assert_eq!(b64(input.as_bytes(), false), std);
            assert_eq!(b64(input.as_bytes(), true), url);
        }
        assert_eq!(b64(&[0xfb, 0xff], true), "-_8");
    }

    #[test]
    fn new_values_have_the_documented_shape() {
        assert_eq!(nonce().len(), 22);
        let s = new_secret();
        assert!(valid_secret(&s), "{s}");
        assert_eq!(proof(&s, &nonce()).len(), 43);
    }

    #[test]
    fn secret_files() {
        let a = new_secret();
        let b = new_secret();
        let secrets = parse_secrets("g.secret", &format!("{a}\n{b}\n")).unwrap();
        assert_eq!(secrets.len(), 2);
        assert_eq!(secrets[0].text(), a);
        let n = nonce();
        assert!(verify(&secrets, &n, &proof(&b, &n)).is_some());
        let err = parse_secrets("g.secret", "# x\nrmp1_short\n").unwrap_err();
        assert!(err.starts_with("g.secret:2:"), "{err}");
        assert!(parse_secrets("e.secret", "# only a comment\n").is_err());
        assert!(!format!("{:?}", secrets[0]).contains(&a));
    }

    #[test]
    fn reading_secret_files() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (new_secret(), new_secret());
        let path = tmp.path().join("g.secret");
        std::fs::write(&path, format!("# two\n{a}\n{b}\n")).unwrap();
        let all = read_secrets(&path).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].text(), b);
        assert_eq!(all[0].name, "g.secret");
        assert_eq!(read_secret(&path).unwrap(), a);
        let err = read_secret(&tmp.path().join("none.secret")).unwrap_err();
        assert_eq!(err.code, "invalid_argument");
        assert!(err.message.contains("none.secret"), "{err}");
        std::fs::write(&path, "rmp1_short\n").unwrap();
        let err = read_secrets(&path).unwrap_err();
        assert_eq!(err.code, "invalid_argument");
        assert!(err.message.starts_with("g.secret:1:"), "{err}");
    }
}
