//! Files: `glob`. These need file access (`Env::set_file_root`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::super::error::{Error, Result, code};
use super::super::eval::Interp;
use super::super::value::Value;
use super::arg_str;
use crate::glob::Glob;

/// The file root, or a `rex.io.disabled` error naming `what`.
pub fn root<'a>(i: &'a Interp, what: &str) -> Result<&'a Path> {
    i.file_root().ok_or_else(|| {
        Error::new(
            code::IO_DISABLED,
            format!("{what} needs file access, which is off"),
        )
        .hint("the program using rex turns it on with Env::set_file_root")
    })
}

pub fn glob(i: &mut Interp, a: &[Value]) -> Result<Value> {
    let pattern = arg_str(a, 0)?;
    let root = root(i, "glob")?;
    let files = find(root, pattern)?;
    Ok(Value::array(files.into_iter().map(Value::str).collect()))
}

/// Split a pattern into its start (`""` for a relative pattern, `/` or
/// `C:/` for an absolute one) and the rest.
fn split_start(pattern: &str) -> (&str, &str) {
    let b = pattern.as_bytes();
    if b.first() == Some(&b'/') {
        return pattern.split_at(1);
    }
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\')
    {
        return pattern.split_at(3);
    }
    ("", pattern)
}

fn join_text(base: &str, part: &str) -> String {
    if base.is_empty() {
        part.to_string()
    } else if base.ends_with('/') || base.ends_with('\\') {
        format!("{base}{part}")
    } else {
        format!("{base}/{part}")
    }
}

/// The files matching `pattern`, sorted, with `/` between the parts. A
/// relative pattern starts from `root` and gives relative paths.
pub fn find(root: &Path, pattern: &str) -> Result<Vec<String>> {
    let (start, rest) = split_start(pattern);
    let base = if start.is_empty() {
        root.to_path_buf()
    } else {
        PathBuf::from(start)
    };
    let mut found: Vec<(String, PathBuf)> = vec![(start.to_string(), base)];
    let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return Ok(Vec::new());
    }
    for part in parts {
        let g =
            Glob::new(part).map_err(|m| Error::new(code::VALUE_ARGUMENT, format!("glob: {m}")))?;
        let mut next = Vec::new();
        for (text, path) in found {
            if let Some(lit) = g.literal() {
                let p = path.join(&lit);
                if lit == "." || lit == ".." || p.exists() {
                    next.push((join_text(&text, &lit), p));
                }
                continue;
            }
            let entries = match fs::read_dir(&path) {
                Ok(e) => e,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                    ) =>
                {
                    continue;
                }
                Err(_) if !path.is_dir() => continue,
                Err(e) => {
                    return Err(Error::new(
                        code::IO_READ,
                        format!("glob: cannot read {}: {e}", path.display()),
                    ));
                }
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                if g.matches(name) {
                    next.push((join_text(&text, name), entry.path()));
                }
            }
        }
        found = next;
    }
    let mut out: Vec<String> = found
        .into_iter()
        .filter(|(_, p)| p.is_file())
        .map(|(t, _)| t)
        .collect();
    out.sort();
    out.dedup();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::super::Env;

    fn eval(root: &std::path::Path, expr: &str) -> String {
        let mut env = Env::new();
        env.set_file_root(Some(root.to_path_buf()));
        match env.eval(expr, "t") {
            Ok(v) => v.to_string(),
            Err(e) => e.code.to_string(),
        }
    }

    #[test]
    fn glob_finds_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("rata");
        for p in [
            "core/cfg/cron.toml",
            "foo/include/cron.toml",
            "bar/include/cron.toml",
            "bar/include/service.toml",
            "baz/include/cron.toml/x",
            "outside.toml",
        ] {
            let path = if p == "outside.toml" {
                dir.path().join(p)
            } else {
                root.join(p)
            };
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let r = root.as_path();
        assert_eq!(
            eval(r, r#"glob("*/include/cron.toml")"#),
            r#"["bar/include/cron.toml", "foo/include/cron.toml"]"#,
            "sorted, and files only"
        );
        assert_eq!(
            eval(r, r#"glob("{foo,core}/*/*.toml")"#),
            r#"["core/cfg/cron.toml", "foo/include/cron.toml"]"#
        );
        assert_eq!(
            eval(r, r#"glob("bar/include/[r-t]*.toml")"#),
            r#"["bar/include/service.toml"]"#
        );
        assert_eq!(eval(r, r#"glob("*/nothing/*.toml")"#), "[]");
        assert_eq!(
            eval(r, r#"glob("core/cfg/cron.toml")"#),
            r#"["core/cfg/cron.toml"]"#
        );
        assert_eq!(eval(r, r#"glob("core/cfg/none.toml")"#), "[]");
        assert_eq!(eval(r, r#"glob("../*.toml")"#), r#"["../outside.toml"]"#);
        let abs = dir.path().to_string_lossy().replace('\\', "/");
        assert_eq!(
            eval(r, &format!("glob(\"{abs}/*.toml\")")),
            format!("[\"{abs}/outside.toml\"]")
        );
        assert_eq!(eval(r, r#"glob("[a")"#), "rex.value.argument");
        assert_eq!(eval(r, "glob(1)"), "rex.type.arguments");
        let off = Env::new().eval(r#"glob("*")"#, "t").unwrap_err();
        assert_eq!(off.code, "rex.io.disabled");
    }
}
