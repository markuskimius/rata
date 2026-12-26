//! The RMP book (docs/rmp/): every code block in a language chapter is a
//! region of an example program under rmp/examples/, which CI runs; every
//! language chapter has the same sections; links and anchors resolve; the
//! glossary and index are in order; and the contents, chapter numbers,
//! navigation lines, and "In code" lines follow `BOOK`.
//!
//! `RATA_WRITE_DOCS=1 cargo test --test docs` rewrites the code blocks
//! from the examples, and the generated parts from `BOOK`, instead of
//! checking them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The book's outline: parts, and their chapters' files under docs/rmp.
/// Chapters in the parts are numbered from 1; the appendices are lettered.
const BOOK: &[(&str, &[&str])] = &[
    (
        "Part I: Concepts",
        &[
            "concepts/introduction.md",
            "concepts/connecting.md",
            "concepts/sending-requests.md",
            "concepts/serving-topics.md",
            "concepts/warnings-and-errors.md",
            "concepts/slow-work.md",
            "concepts/status.md",
            "concepts/tls-and-secrets.md",
            "concepts/testing.md",
            "concepts/running-under-rata.md",
        ],
    ),
    (
        "Part II: Languages",
        &[
            "languages/rust.md",
            "languages/c.md",
            "languages/cpp.md",
            "languages/python.md",
            "languages/js.md",
            "languages/java.md",
        ],
    ),
    (
        "Part III: Reference",
        &["reference/protocol.md", "reference/client-errors.md"],
    ),
    ("Appendices", &["glossary.md", "term-index.md"]),
];

/// The language chapters (under docs/rmp/languages): file, code fence
/// language, example folder, and the name in "In code" lines.
const GUIDES: &[(&str, &str, &str, &str)] = &[
    ("rust.md", "rust", "rust", "Rust"),
    ("c.md", "c", "c", "C"),
    ("cpp.md", "cpp", "cpp", "C++"),
    ("python.md", "python", "python", "Python"),
    ("js.md", "js", "js", "JavaScript"),
    ("java.md", "java", "java", "Java"),
];

/// The sections of every language chapter, in order. A concept chapter
/// with one of these titles gets an "In code" line linking to the section
/// in each language chapter.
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

/// Held by every test that may rewrite pages (with `RATA_WRITE_DOCS`), so
/// two of them never write the same page at once.
static PAGES: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_pages() -> std::sync::MutexGuard<'static, ()> {
    PAGES.lock().unwrap_or_else(|e| e.into_inner())
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn docs() -> PathBuf {
    repo().join("docs").join("rmp")
}

fn existing_guides() -> Vec<(PathBuf, &'static str, PathBuf)> {
    GUIDES
        .iter()
        .map(|(f, lang, dir, _)| {
            (
                docs().join("languages").join(f),
                *lang,
                repo().join("rmp/examples").join(dir),
            )
        })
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
    let _pages = lock_pages();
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
        // Every region of every example in the folder (and below it) is
        // shown somewhere.
        for path in example_files(&dir) {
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
fn book_links_resolve() {
    let mut failures = Vec::new();
    for page in pages() {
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
                let at = format!("{}:{}", rel(&page), n + 1);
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

/// Every page of the book, README.md first.
fn pages() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|e| e == "md") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(&docs(), &mut out);
    out
}

/// A page's path under docs/rmp, with `/`.
fn rel(page: &Path) -> String {
    page.strip_prefix(docs())
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

/// The lines of `text` outside code blocks, by index.
fn outside_code(lines: &[&str]) -> Vec<usize> {
    let in_code: BTreeSet<usize> = fences(lines).iter().flat_map(|(a, _, b)| *a..=*b).collect();
    (0..lines.len()).filter(|i| !in_code.contains(i)).collect()
}

/// A chapter in the book's order.
struct Chapter {
    file: &'static str,
    /// "3." or "Appendix A."
    label: String,
    /// The title, without the label.
    title: String,
    /// The `## ` headings, outside code.
    sections: Vec<String>,
}

fn strip_label(h1: &str) -> &str {
    let t = h1.trim();
    if let Some((_, title)) = t.strip_prefix("Appendix ").and_then(|r| r.split_once(". ")) {
        return title;
    }
    match t.split_once(". ") {
        Some((n, title)) if n.chars().all(|c| c.is_ascii_digit()) => title,
        _ => t,
    }
}

fn chapters() -> Vec<Chapter> {
    let mut out = Vec::new();
    let mut number = 0;
    let mut letter = b'A';
    for (part, files) in BOOK {
        for file in *files {
            let text =
                fs::read_to_string(docs().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
            let lines: Vec<&str> = text.lines().collect();
            let h1 = lines
                .first()
                .and_then(|l| l.strip_prefix("# "))
                .unwrap_or_else(|| panic!("{file}: the first line must be its `# ` title"));
            let label = if *part == "Appendices" {
                let l = format!("Appendix {}.", letter as char);
                letter += 1;
                l
            } else {
                number += 1;
                format!("{number}.")
            };
            let sections = outside_code(&lines)
                .into_iter()
                .filter_map(|i| lines[i].strip_prefix("## ").map(String::from))
                .collect();
            out.push(Chapter {
                file,
                label,
                title: strip_label(h1).to_string(),
                sections,
            });
        }
    }
    out
}

/// The relative link from page `from` to `to` (both under docs/rmp).
fn link(from: &str, to: &str) -> String {
    let (from_dir, _) = from.rsplit_once('/').unwrap_or(("", from));
    if let Some(rest) = to
        .strip_prefix(&format!("{from_dir}/"))
        .filter(|_| !from_dir.is_empty())
    {
        return rest.to_string(); // the same folder
    }
    let depth = from.matches('/').count();
    format!("{}{to}", "../".repeat(depth))
}

/// Replace what's between each `<!-- NAME -->` and `<!-- /NAME -->` line.
fn fill(text: &str, name: &str, body: &str) -> (String, usize) {
    let (open, close) = (format!("<!-- {name} -->"), format!("<!-- /{name} -->"));
    let mut out = Vec::new();
    let mut count = 0;
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        out.push(line.to_string());
        if line.trim() == open {
            count += 1;
            for l in lines.by_ref() {
                if l.trim() == close {
                    break;
                }
            }
            if !body.is_empty() {
                out.extend(body.lines().map(String::from));
            }
            out.push(close.clone());
        }
    }
    (out.join("\n") + "\n", count)
}

/// What every page should be, from `BOOK`: (page, text).
fn generated() -> Vec<(String, String)> {
    let chs = chapters();
    let mut out = Vec::new();
    for (i, ch) in chs.iter().enumerate() {
        let path = docs().join(ch.file);
        let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        let rest = text.split_once('\n').map_or("", |(_, r)| r);
        let mut text = format!("# {} {}\n{rest}", ch.label, ch.title);
        let mut nav = Vec::new();
        if let Some(p) = i.checked_sub(1).map(|j| &chs[j]) {
            nav.push(format!(
                "[← {} {}]({})",
                p.label,
                p.title,
                link(ch.file, p.file)
            ));
        }
        nav.push(format!("[Contents]({})", link(ch.file, "README.md")));
        if let Some(n) = chs.get(i + 1) {
            nav.push(format!(
                "[{} {} →]({})",
                n.label,
                n.title,
                link(ch.file, n.file)
            ));
        }
        let (t, count) = fill(&text, "nav", &nav.join(" · "));
        assert_eq!(
            count, 2,
            "{}: needs a nav block after its title and one at its end",
            ch.file
        );
        text = t;
        if ch.file.starts_with("concepts/") && SECTIONS.contains(&ch.title.as_str()) {
            let anchor = slug(&ch.title);
            let langs: Vec<String> = GUIDES
                .iter()
                .map(|(f, _, _, name)| {
                    format!(
                        "[{name}]({})",
                        link(ch.file, &format!("languages/{f}#{anchor}"))
                    )
                })
                .collect();
            let (t, count) = fill(
                &text,
                "in-code",
                &format!("**In code:** {}", langs.join(" · ")),
            );
            assert_eq!(count, 1, "{}: needs one in-code block", ch.file);
            text = t;
        }
        out.push((ch.file.to_string(), text));
    }
    // The contents, in README.md.
    let mut toc = Vec::new();
    let mut k = 0;
    for (part, files) in BOOK {
        toc.push(format!("\n### {part}\n"));
        for _ in *files {
            let ch = &chs[k];
            k += 1;
            toc.push(format!("- [{} {}]({})", ch.label, ch.title, ch.file));
            if *part != "Appendices" && !ch.sections.is_empty() {
                let links: Vec<String> = ch
                    .sections
                    .iter()
                    .map(|s| format!("[{s}]({}#{})", ch.file, slug(s)))
                    .collect();
                toc.push(format!("  <br>{}", links.join(" · ")));
            }
        }
    }
    let readme = fs::read_to_string(docs().join("README.md"))
        .unwrap()
        .replace("\r\n", "\n");
    let (t, count) = fill(&readme, "toc", toc.join("\n").trim_start());
    assert_eq!(count, 1, "README.md: needs one toc block");
    out.push(("README.md".into(), t));
    out
}

#[test]
fn book_follows_its_outline() {
    let _pages = lock_pages();
    let write = std::env::var_os("RATA_WRITE_DOCS").is_some();
    let mut failures = Vec::new();
    for (file, want) in generated() {
        let path = docs().join(&file);
        // Line endings aside: a Windows checkout may have CRLF.
        if fs::read_to_string(&path).unwrap().replace("\r\n", "\n") != want {
            if write {
                fs::write(&path, want).unwrap();
            } else {
                failures.push(file);
            }
        }
    }
    // Every page is in the outline.
    let listed: BTreeSet<&str> = BOOK.iter().flat_map(|(_, f)| f.iter().copied()).collect();
    for page in pages() {
        let r = rel(&page);
        if r != "README.md" && !listed.contains(r.as_str()) {
            failures.push(format!("{r} is not in BOOK (tests/docs.rs)"));
        }
    }
    assert!(
        failures.is_empty(),
        "\nnot as BOOK makes them: {}\n(RATA_WRITE_DOCS=1 cargo test --test docs rewrites them)",
        failures.join(", ")
    );
}

/// A glossary or index term, for sorting: no backticks, lower case.
fn sort_key(term: &str) -> String {
    term.replace('`', "").to_lowercase()
}

#[test]
fn glossary_and_index_are_in_order() {
    let glossary = fs::read_to_string(docs().join("glossary.md")).unwrap();
    let terms: Vec<String> = glossary
        .lines()
        .filter_map(|l| l.strip_prefix("### "))
        .map(sort_key)
        .collect();
    assert!(terms.len() > 10);
    for w in terms.windows(2) {
        assert!(
            w[0] < w[1],
            "glossary.md: {:?} should come after {:?}",
            w[0],
            w[1]
        );
    }
    let index = fs::read_to_string(docs().join("term-index.md")).unwrap();
    let mut letter = None;
    let mut entries = Vec::new();
    for line in index.lines() {
        if let Some(l) = line.strip_prefix("## ") {
            letter = Some(l.to_string());
        } else if let Some(rest) = line.strip_prefix("- **") {
            let term = sort_key(rest.split_once("**").expect("- **term**: links").0);
            let first = term
                .chars()
                .find(|c| c.is_alphanumeric())
                .unwrap()
                .to_uppercase()
                .to_string();
            assert_eq!(
                letter.as_deref(),
                Some(first.as_str()),
                "term-index.md: {term} is under the wrong letter"
            );
            entries.push(term);
        }
    }
    for w in entries.windows(2) {
        assert!(
            w[0] < w[1],
            "term-index.md: {:?} should come after {:?}",
            w[0],
            w[1]
        );
    }
    for t in &terms {
        assert!(
            entries.contains(t),
            "term-index.md: the glossary's {t:?} is not in the index"
        );
    }
}

/// The files of an example folder, its subfolders included, but not
/// installed packages or build output.
fn example_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().unwrap().to_string_lossy();
        if p.is_dir() {
            if !matches!(
                name.as_ref(),
                "node_modules" | "build" | "target" | "__pycache__"
            ) {
                out.extend(example_files(&p));
            }
        } else if p.is_file() {
            out.push(p);
        }
    }
    out
}
