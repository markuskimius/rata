//! The rata book (docs/): its outline (`BOOK`) gives every page its
//! number and title, its navigation lines, the contents, each part's list
//! of chapters, and the RMP concept chapters' "In code" lines; every code
//! block in an RMP language chapter is a region of an example program
//! under rmp/examples/, which CI runs; the language chapters have the same
//! sections; links and anchors resolve; the glossary and index are sorted.
//!
//! `RATA_WRITE_DOCS=1 cargo test --test docs` rewrites the code blocks
//! and the generated parts instead of checking them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The kind of a part of the book.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Unnumbered pages before Part I.
    Front,
    /// A numbered part (I, II, ...) with an opening page; its chapters
    /// are numbered through the whole book.
    Part,
    /// Lettered appendices.
    Appendices,
}

/// The book's outline (docs/): its parts, in order, with each part's
/// opening page (its folder's README.md) and pages.
const BOOK: &[(Kind, &str, Option<&str>, &[&str])] = &[
    (Kind::Front, "Front matter", None, &["preface.md"]),
    (
        Kind::Part,
        "Introducing rata",
        Some("intro/README.md"),
        &[
            "intro/what-is-rata.md",
            "intro/installing.md",
            "intro/tour.md",
            "intro/install-layout.md",
            "intro/conventions.md",
        ],
    ),
    (
        Kind::Part,
        "Running services",
        Some("services/README.md"),
        &[
            "services/configuring.md",
            "services/processes.md",
            "services/starting-and-stopping.md",
            "services/packages.md",
        ],
    ),
    (
        Kind::Part,
        "Monitoring and alerts",
        Some("monitoring/README.md"),
        &[
            "monitoring/rata-mon.md",
            "monitoring/configuring.md",
            "monitoring/health-checks.md",
            "monitoring/notifications.md",
            "monitoring/csv-files.md",
        ],
    ),
    (
        Kind::Part,
        "Scheduled jobs",
        Some("jobs/README.md"),
        &[
            "jobs/schedules.md",
            "jobs/how-jobs-run.md",
            "jobs/rata-job.md",
        ],
    ),
    (
        Kind::Part,
        "Archiving",
        Some("archive/README.md"),
        &["archive/rules.md", "archive/running.md"],
    ),
    (
        Kind::Part,
        "REX, the rata expression language",
        Some("rex/README.md"),
        &[
            "rex/tutorial.md",
            "rex/values-and-syntax.md",
            "rex/operators-and-scope.md",
            "rex/functions.md",
            "rex/templates.md",
            "rex/errors.md",
        ],
    ),
    (
        Kind::Part,
        "Messaging with RMP",
        Some("rmp/README.md"),
        &[
            "rmp/concepts/introduction.md",
            "rmp/concepts/connecting.md",
            "rmp/concepts/sending-requests.md",
            "rmp/concepts/serving-topics.md",
            "rmp/concepts/warnings-and-errors.md",
            "rmp/concepts/slow-work.md",
            "rmp/concepts/status.md",
            "rmp/concepts/tls-and-secrets.md",
            "rmp/concepts/testing.md",
            "rmp/concepts/running-under-rata.md",
        ],
    ),
    (
        Kind::Part,
        "RMP in your language",
        Some("rmp/languages/README.md"),
        &[
            "rmp/languages/rust.md",
            "rmp/languages/c.md",
            "rmp/languages/cpp.md",
            "rmp/languages/python.md",
            "rmp/languages/js.md",
            "rmp/languages/java.md",
        ],
    ),
    (
        Kind::Part,
        "rata as a Rust library",
        Some("library/README.md"),
        &["library/crate.md"],
    ),
    (
        Kind::Part,
        "Reference",
        Some("reference/README.md"),
        &[
            "reference/commands.md",
            "reference/service-toml.md",
            "reference/monitor-toml.md",
            "reference/cron-toml.md",
            "reference/archive-toml.md",
            "reference/files.md",
            "reference/environment.md",
            "reference/exit-codes.md",
            "reference/rex-functions.md",
            "reference/rex-errors.md",
            "reference/rmp-protocol.md",
            "reference/rmp-errors.md",
        ],
    ),
    (
        Kind::Appendices,
        "Appendices",
        None,
        &[
            "upgrading.md",
            "design/alerts.md",
            "design/cron.md",
            "design/rex.md",
            "design/rmp.md",
            "contributing.md",
            "glossary.md",
            "term-index.md",
        ],
    ),
];

/// Pages under docs/ that are not in the book: stubs left where a page
/// used to be, so old links still lead somewhere.
const STUBS: &[&str] = &["rmp.md", "rex.md"];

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
    repo().join("docs")
}

fn existing_guides() -> Vec<(PathBuf, &'static str, PathBuf)> {
    GUIDES
        .iter()
        .map(|(f, lang, dir, _)| {
            (
                docs().join("rmp/languages").join(f),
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

/// Every Markdown page under docs/, in path order.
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

/// A page's path under docs/, with `/`.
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

/// A page of the book, in the book's order.
struct Page {
    file: &'static str,
    kind: Kind,
    /// A part's opening page.
    opener: bool,
    /// "Part III.", "12.", "Appendix B.", or "" (front matter).
    label: String,
    /// The title, without the label.
    title: String,
    /// The `## ` headings, outside code.
    sections: Vec<String>,
}

impl Page {
    fn heading(&self) -> String {
        if self.label.is_empty() {
            self.title.clone()
        } else {
            format!("{} {}", self.label, self.title)
        }
    }
}

fn roman(n: usize) -> String {
    const R: &[(usize, &str)] = &[(10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
    let mut n = n;
    let mut out = String::new();
    for (v, s) in R {
        while n >= *v {
            out.push_str(s);
            n -= v;
        }
    }
    out
}

/// A title without its label ("12. ", "Part III. ", "Appendix B. ").
fn strip_label(h1: &str) -> &str {
    let t = h1.trim();
    for prefix in ["Appendix ", "Part "] {
        if let Some((_, title)) = t.strip_prefix(prefix).and_then(|r| r.split_once(". ")) {
            return title;
        }
    }
    match t.split_once(". ") {
        Some((n, title)) if n.chars().all(|c| c.is_ascii_digit()) => title,
        _ => t,
    }
}

/// Every page of the book, in order, with its label and title.
fn book() -> Vec<Page> {
    let mut out = Vec::new();
    let (mut part, mut chapter, mut letter) = (0, 0, b'A');
    let read = |file: &str| {
        let text = fs::read_to_string(docs().join(file))
            .unwrap_or_else(|e| panic!("{file}: {e}"))
            .replace("\r\n", "\n");
        let lines: Vec<&str> = text.lines().collect();
        let h1 = lines
            .first()
            .and_then(|l| l.strip_prefix("# "))
            .unwrap_or_else(|| panic!("{file}: the first line must be its `# ` title"));
        let sections = outside_code(&lines)
            .into_iter()
            .filter_map(|i| lines[i].strip_prefix("## ").map(String::from))
            .collect();
        (strip_label(h1).to_string(), sections)
    };
    for (kind, title, opener, files) in BOOK {
        if let Some(o) = opener {
            part += 1;
            let (_, sections) = read(o);
            out.push(Page {
                file: o,
                kind: *kind,
                opener: true,
                label: format!("Part {}.", roman(part)),
                title: title.to_string(),
                sections,
            });
        }
        for file in *files {
            let (title, sections) = read(file);
            let label = match kind {
                Kind::Front => String::new(),
                Kind::Part => {
                    chapter += 1;
                    format!("{chapter}.")
                }
                Kind::Appendices => {
                    let l = format!("Appendix {}.", letter as char);
                    letter += 1;
                    l
                }
            };
            out.push(Page {
                file,
                kind: *kind,
                opener: false,
                label,
                title,
                sections,
            });
        }
    }
    out
}

/// The relative link from page `from` to page `to` (both under docs/).
fn link(from: &str, to: &str) -> String {
    let (from_dir, _) = from.rsplit_once('/').unwrap_or(("", from));
    if let Some(rest) = to
        .strip_prefix(&format!("{from_dir}/"))
        .filter(|_| !from_dir.is_empty())
    {
        return rest.to_string(); // the same folder, or below it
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

/// A list of pages, each with its sections on the line below, for the
/// contents and the part openings. Links are relative to `from`.
fn page_list(from: &str, pages: &[&Page], sections: bool) -> Vec<String> {
    let mut out = Vec::new();
    for p in pages {
        out.push(format!("- [{}]({})", p.heading(), link(from, p.file)));
        if sections && !p.sections.is_empty() {
            let links: Vec<String> = p
                .sections
                .iter()
                .map(|s| format!("[{s}]({}#{})", link(from, p.file), slug(s)))
                .collect();
            out.push(format!("  <br>{}", links.join(" · ")));
        }
    }
    out
}

/// What every generated page should be, from `BOOK`: (page, text).
fn generated() -> Vec<(String, String)> {
    let all = book();
    let mut out = Vec::new();
    for (i, p) in all.iter().enumerate() {
        let path = docs().join(p.file);
        let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        let rest = text.split_once('\n').map_or("", |(_, r)| r);
        let mut text = format!("# {}\n{rest}", p.heading());
        let mut nav = Vec::new();
        if let Some(prev) = i.checked_sub(1).map(|j| &all[j]) {
            nav.push(format!(
                "[← {}]({})",
                prev.heading(),
                link(p.file, prev.file)
            ));
        }
        nav.push(format!("[Contents]({})", link(p.file, "README.md")));
        if let Some(next) = all.get(i + 1) {
            nav.push(format!(
                "[{} →]({})",
                next.heading(),
                link(p.file, next.file)
            ));
        }
        let (t, count) = fill(&text, "nav", &nav.join(" · "));
        assert_eq!(
            count, 2,
            "{}: needs a nav block after its title and one at its end",
            p.file
        );
        text = t;
        if p.opener {
            let chapters: Vec<&Page> = all[i + 1..]
                .iter()
                .take_while(|q| !q.opener && q.kind == p.kind)
                .collect();
            let (t, count) = fill(
                &text,
                "part-contents",
                &page_list(p.file, &chapters, true).join("\n"),
            );
            assert_eq!(count, 1, "{}: needs one part-contents block", p.file);
            text = t;
        }
        if p.file.starts_with("rmp/concepts/") && SECTIONS.contains(&p.title.as_str()) {
            let anchor = slug(&p.title);
            let langs: Vec<String> = GUIDES
                .iter()
                .map(|(f, _, _, name)| {
                    format!(
                        "[{name}]({})",
                        link(p.file, &format!("rmp/languages/{f}#{anchor}"))
                    )
                })
                .collect();
            let (t, count) = fill(
                &text,
                "in-code",
                &format!("**In code:** {}", langs.join(" · ")),
            );
            assert_eq!(count, 1, "{}: needs one in-code block", p.file);
            text = t;
        }
        out.push((p.file.to_string(), text));
    }
    // The contents, in README.md.
    let mut toc = Vec::new();
    let mut i = 0;
    while i < all.len() {
        let p = &all[i];
        if p.opener {
            toc.push(format!("\n**[{}]({})**\n", p.heading(), p.file));
            i += 1;
            let chapters: Vec<&Page> = all[i..]
                .iter()
                .take_while(|q| !q.opener && q.kind == p.kind)
                .collect();
            i += chapters.len();
            toc.extend(page_list("README.md", &chapters, false));
        } else {
            let kind = p.kind;
            let group: Vec<&Page> = all[i..]
                .iter()
                .take_while(|q| !q.opener && q.kind == kind)
                .collect();
            i += group.len();
            if kind == Kind::Appendices {
                toc.push("\n**Appendices**\n".into());
            } else {
                toc.push(String::new());
            }
            toc.extend(page_list("README.md", &group, false));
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
    // Every page is in the outline (or a stub).
    let listed: BTreeSet<&str> = BOOK
        .iter()
        .flat_map(|(_, _, o, f)| o.iter().chain(f.iter()).copied())
        .collect();
    for page in pages() {
        let r = rel(&page);
        if r != "README.md" && !listed.contains(r.as_str()) && !STUBS.contains(&r.as_str()) {
            failures.push(format!("{r} is not in BOOK (tests/docs.rs)"));
        }
    }
    assert!(
        failures.is_empty(),
        "\nnot as BOOK makes them: {}\n(RATA_WRITE_DOCS=1 cargo test --test docs rewrites them)",
        failures.join(", ")
    );
}

#[test]
fn roman_numerals_and_labels() {
    assert_eq!(roman(1), "I");
    assert_eq!(roman(4), "IV");
    assert_eq!(roman(9), "IX");
    assert_eq!(roman(10), "X");
    assert_eq!(roman(14), "XIV");
    assert_eq!(strip_label("Part IV. Scheduled jobs"), "Scheduled jobs");
    assert_eq!(strip_label("12. Health checks"), "Health checks");
    assert_eq!(strip_label("Appendix C. Upgrading"), "Upgrading");
    assert_eq!(strip_label("service.toml"), "service.toml");
    assert_eq!(
        link("intro/tour.md", "intro/conventions.md"),
        "conventions.md"
    );
    assert_eq!(
        link("rmp/README.md", "rmp/concepts/status.md"),
        "concepts/status.md"
    );
    assert_eq!(
        link("rmp/concepts/status.md", "glossary.md"),
        "../../glossary.md"
    );
    assert_eq!(link("preface.md", "intro/README.md"), "intro/README.md");
}

/// A glossary or index term, for sorting: no backticks, lower case.
fn sort_key(term: &str) -> String {
    // Leading punctuation is ignored, as in a printed index: `--dry-run`
    // sorts under D.
    term.replace('`', "")
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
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
