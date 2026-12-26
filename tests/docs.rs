//! The RMP programming guides (docs/rmp/): every code block in a language
//! guide is a region of an example program under rmp/examples/, which CI
//! runs; every language guide has the same sections; links resolve.
//!
//! `RATA_WRITE_DOCS=1 cargo test --test docs` rewrites the code blocks
//! from the examples instead of checking them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The language guides: file, code fence language, example folder.
const GUIDES: &[(&str, &str, &str)] = &[
    ("rust.md", "rust", "rust"),
    ("c.md", "c", "c"),
    ("cpp.md", "cpp", "cpp"),
    ("python.md", "python", "python"),
    ("js.md", "js", "js"),
    ("java.md", "java", "java"),
];

/// The sections of every language guide, in order (docs/rmp/guide.md).
const SECTIONS: &[&str] = &[
    "Install",
    "Quick start",
    "Connecting",
    "Sending requests",
    "Serving topics",
    "Warnings and errors",
    "Slow work",
    "Status",
    "TLS and secrets",
    "Testing",
    "Running under rata",
    "API summary",
];

const MARKER: &str = "<!-- example: ";

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn docs() -> PathBuf {
    repo().join("docs").join("rmp")
}

fn existing_guides() -> Vec<(PathBuf, &'static str, PathBuf)> {
    GUIDES
        .iter()
        .map(|(f, lang, dir)| (docs().join(f), *lang, repo().join("rmp/examples").join(dir)))
        .filter(|(p, _, _)| p.exists())
        .collect()
}

/// The marker line of a region: `[doc: NAME]` or `[/doc]` after `#` or `//`.
fn marker(line: &str) -> Option<Option<&str>> {
    let t = line.trim();
    let t = t.strip_prefix("//").or_else(|| t.strip_prefix('#'))?.trim();
    if t == "[/doc]" {
        return Some(None);
    }
    t.strip_prefix("[doc: ")?.strip_suffix(']').map(Some)
}

/// Every region of an example file: name to text, dedented.
fn regions(path: &Path) -> BTreeMap<String, String> {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut out = BTreeMap::new();
    let mut open: Vec<(String, Vec<&str>)> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        match marker(line) {
            Some(Some(name)) => open.push((name.to_string(), Vec::new())),
            Some(None) => {
                let (name, lines) = open.pop().unwrap_or_else(|| {
                    panic!("{}:{}: [/doc] without [doc: ...]", path.display(), n + 1)
                });
                let prev = out.insert(name.clone(), dedent(&lines));
                assert!(prev.is_none(), "{}: region {name} twice", path.display());
            }
            None => {
                for (_, lines) in &mut open {
                    lines.push(line);
                }
            }
        }
    }
    assert!(
        open.is_empty(),
        "{}: [doc: {}] is never closed",
        path.display(),
        open[0].0
    );
    out
}

fn dedent(lines: &[&str]) -> String {
    let indent = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    let mut s: Vec<&str> = lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                ""
            } else {
                &l[indent..]
            }
        })
        .collect();
    while s.last() == Some(&"") {
        s.pop();
    }
    while s.first() == Some(&"") {
        s.remove(0);
    }
    s.join("\n")
}

/// A guide's example blocks: (line of the marker, file, region, the block's
/// text, its first and last line indexes).
struct Block {
    line: usize,
    file: String,
    region: String,
    text: String,
    body: (usize, usize),
}

fn fence_lang(line: &str) -> Option<&str> {
    line.strip_prefix("```").map(str::trim)
}

/// Code blocks, in order: (line index of the opening fence, language, the
/// index of the closing fence).
fn fences(lines: &[&str]) -> Vec<(usize, String, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if let Some(lang) = fence_lang(lines[i]) {
            let end = (i + 1..lines.len())
                .find(|&j| lines[j].trim_end() == "```")
                .unwrap_or_else(|| panic!("an unclosed code block at line {}", i + 1));
            out.push((i, lang.to_string(), end));
            i = end + 1;
        } else {
            i += 1;
        }
    }
    out
}

fn blocks(guide: &Path, lang: &str) -> Vec<Block> {
    let text = fs::read_to_string(guide).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let name = guide.file_name().unwrap().to_string_lossy();
    let mut out = Vec::new();
    for (open, l, close) in fences(&lines) {
        let prev = open.checked_sub(1).map(|i| lines[i].trim());
        let marked = prev
            .and_then(|p| p.strip_prefix(MARKER))
            .and_then(|p| p.strip_suffix(" -->"));
        match marked {
            Some(target) => {
                assert_eq!(
                    l,
                    lang,
                    "{name}:{}: an example block must be ```{lang}",
                    open + 1
                );
                let (file, region) = target
                    .split_once('#')
                    .unwrap_or_else(|| panic!("{name}:{}: write the marker as PATH#REGION", open));
                out.push(Block {
                    line: open,
                    file: file.to_string(),
                    region: region.to_string(),
                    text: lines[open + 1..close].join("\n"),
                    body: (open + 1, close),
                });
            }
            None => assert_ne!(
                l,
                lang,
                "{name}:{}: a ```{lang} block with no `{MARKER}PATH#REGION -->` line before it; \
                 put the code in an example under rmp/examples so CI runs it",
                open + 1
            ),
        }
    }
    out
}

#[test]
fn example_blocks_match_the_examples() {
    let write = std::env::var_os("RATA_WRITE_DOCS").is_some();
    let mut failures = Vec::new();
    for (guide, lang, dir) in existing_guides() {
        let name = guide.file_name().unwrap().to_string_lossy().to_string();
        let mut used: BTreeSet<(String, String)> = BTreeSet::new();
        let blocks = blocks(&guide, lang);
        assert!(!blocks.is_empty(), "{name} has no example blocks");
        let mut replacements = Vec::new();
        for b in &blocks {
            let path = repo().join(&b.file);
            assert!(
                path.starts_with(&dir),
                "{name}:{}: {} is not under {}",
                b.line,
                b.file,
                dir.display()
            );
            let all = regions(&path);
            let want = all.get(&b.region).unwrap_or_else(|| {
                panic!("{name}:{}: {} has no region {}", b.line, b.file, b.region)
            });
            used.insert((b.file.clone(), b.region.clone()));
            if *want != b.text {
                replacements.push((b.body, want.clone()));
                failures.push(format!(
                    "{name}:{}: differs from {}#{}",
                    b.line + 1,
                    b.file,
                    b.region
                ));
            }
        }
        // Every region of every example in the folder is shown somewhere.
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if !path.is_file() {
                continue;
            }
            let rel = path
                .strip_prefix(repo())
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            for region in regions(&path).keys() {
                if !used.contains(&(rel.clone(), region.clone())) {
                    failures.push(format!("{rel}#{region} is not shown in {name}"));
                }
            }
        }
        if write && !replacements.is_empty() {
            let text = fs::read_to_string(&guide).unwrap();
            let mut lines: Vec<String> = text.lines().map(String::from).collect();
            for ((start, end), body) in replacements.into_iter().rev() {
                lines.splice(start..end, body.lines().map(String::from));
            }
            fs::write(&guide, lines.join("\n") + "\n").unwrap();
        }
    }
    if write {
        failures.retain(|f| !f.contains(": differs from "));
    }
    assert!(
        failures.is_empty(),
        "\n{}\n(RATA_WRITE_DOCS=1 cargo test --test docs rewrites the blocks)",
        failures.join("\n")
    );
}

#[test]
fn language_guides_have_the_same_sections() {
    let guides = existing_guides();
    assert!(!guides.is_empty());
    for (guide, _, _) in guides {
        let text = fs::read_to_string(&guide).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let in_code: BTreeSet<usize> = fences(&lines)
            .iter()
            .flat_map(|(a, _, b)| *a..=*b)
            .collect();
        let found: Vec<&str> = lines
            .iter()
            .enumerate()
            .filter(|(i, _)| !in_code.contains(i))
            .filter_map(|(_, l)| l.strip_prefix("## "))
            .collect();
        assert_eq!(
            found,
            SECTIONS,
            "{}: the sections differ from the other guides'",
            guide.display()
        );
    }
}

/// GitHub's anchor for a heading.
fn slug(heading: &str) -> String {
    heading
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

fn anchors(path: &Path) -> BTreeSet<String> {
    let text = fs::read_to_string(path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let in_code: BTreeSet<usize> = fences(&lines)
        .iter()
        .flat_map(|(a, _, b)| *a..=*b)
        .collect();
    lines
        .iter()
        .enumerate()
        .filter(|(i, l)| !in_code.contains(i) && l.starts_with('#'))
        .map(|(_, l)| slug(l.trim_start_matches('#')))
        .collect()
}

#[test]
fn guide_links_resolve() {
    let mut failures = Vec::new();
    for entry in fs::read_dir(docs()).unwrap() {
        let page = entry.unwrap().path();
        if page.extension().is_none_or(|e| e != "md") {
            continue;
        }
        let text = fs::read_to_string(&page).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let in_code: BTreeSet<usize> = fences(&lines)
            .iter()
            .flat_map(|(a, _, b)| *a..=*b)
            .collect();
        for (n, line) in lines.iter().enumerate() {
            if in_code.contains(&n) {
                continue;
            }
            let mut rest = *line;
            while let Some(i) = rest.find("](") {
                rest = &rest[i + 2..];
                let Some(end) = rest.find(')') else { break };
                let target = &rest[..end];
                rest = &rest[end..];
                if target.contains("://") || target.starts_with("mailto:") {
                    continue;
                }
                let (file, anchor) = target.split_once('#').unwrap_or((target, ""));
                let dest = if file.is_empty() {
                    page.clone()
                } else {
                    page.parent().unwrap().join(file)
                };
                let at = format!("{}:{}", page.file_name().unwrap().to_string_lossy(), n + 1);
                if !dest.exists() {
                    failures.push(format!("{at}: {target}: no such file"));
                } else if !anchor.is_empty() && !anchors(&dest).contains(anchor) {
                    failures.push(format!("{at}: {target}: no such heading"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn regions_and_slugs() {
    let dir = std::env::temp_dir().join(format!("rata-docs-test-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let f = dir.join("x.py");
    fs::write(
        &f,
        "a\n    # [doc: outer]\n    x = 1\n\n    # [doc: inner]\n    y = 2\n    # [/doc]\n    // [/doc]\n",
    )
    .unwrap();
    let r = regions(&f);
    assert_eq!(r["outer"], "x = 1\n\ny = 2");
    assert_eq!(r["inner"], "y = 2");
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(slug("The `status` topic"), "the-status-topic");
    assert_eq!(slug("TLS and secrets"), "tls-and-secrets");
    assert_eq!(marker("  // [doc: a-b]"), Some(Some("a-b")));
    assert_eq!(marker("# [/doc]"), Some(None));
    assert_eq!(marker("# doc"), None);
}
