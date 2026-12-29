//! The Reference (docs/reference/) against the code.
//!
//! - Every command, option, and usage line that `rata`, `rata-monitor`,
//!   `rata-cron`, and `rmp` print in their help is in `commands.md`, in that
//!   command's section, and every option the chapter lists exists.
//! - The keys in each `*-toml.md` chapter's key tables are exactly the keys
//!   the real parser accepts (it names them when it rejects an unknown
//!   one), and each key's example value passes the parser.
//! - Every ```toml block in docs/ is valid TOML, unless the line before it
//!   is `<!-- toml: fragment -->`; a block marked `<!-- toml: service -->`
//!   (or `monitor`, `cron`, `archive`) passes that file's parser.
//! - Every CSV column, metric, and notifier variable is documented.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use assert_cmd::Command;

fn docs() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("docs")
}

fn read(rel: &str) -> String {
    fs::read_to_string(docs().join(rel))
        .unwrap()
        .replace("\r\n", "\n")
}

// ---------------------------------------------------------------- markdown

/// The lines of `text` with a flag for each: inside a code block or not.
fn code_lines(text: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    let mut in_code = false;
    for l in text.lines() {
        let fence = l.trim_start().starts_with("```");
        out.push((l, in_code || fence));
        if fence {
            in_code = !in_code;
        }
    }
    out
}

/// The `## ` sections of a page: heading (without backticks) to text.
fn sections(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut cur: Option<(String, String)> = None;
    for (l, code) in code_lines(text) {
        if !code && let Some(h) = l.strip_prefix("## ") {
            if let Some((k, v)) = cur.take() {
                out.insert(k, v);
            }
            cur = Some((h.replace('`', "").trim().to_string(), String::new()));
        } else if let Some((_, v)) = &mut cur {
            v.push_str(l);
            v.push('\n');
        }
    }
    if let Some((k, v)) = cur {
        out.insert(k, v);
    }
    out
}

/// Whether `text` mentions the option `flag` (`-v`, `--json`) as a whole
/// word: not as part of `--json-x` or `x-v`.
fn mentions(text: &str, flag: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    text.match_indices(flag).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + flag.len()..].chars().next();
        !before.is_some_and(word) && !after.is_some_and(word)
    })
}

/// The cells of a table row.
fn cells(row: &str) -> Vec<String> {
    let t = row.trim().trim_start_matches('|').trim_end_matches('|');
    t.split('|').map(|c| c.trim().to_string()).collect()
}

fn unquote(cell: &str) -> &str {
    cell.trim().trim_start_matches('`').trim_end_matches('`')
}

// ---------------------------------------------------------------- commands

/// What a program's help says about one command.
#[derive(Default, Debug)]
struct Help {
    usage: String,
    /// Each option: its short and long forms.
    options: Vec<(Option<String>, String)>,
    commands: Vec<String>,
}

fn help_of(program: &str, args: &[&str]) -> Help {
    let out = Command::cargo_bin(program)
        .unwrap()
        .args(args)
        .env_remove("RATA")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{program} {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let h = parse_help(&String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"));
    // Named as the book names it on every platform (no `.exe` on Windows).
    assert!(
        h.usage.is_empty() || h.usage == program || h.usage.starts_with(&format!("{program} ")),
        "{program} {args:?}: usage names the program otherwise: {}",
        h.usage
    );
    h
}

fn parse_help(text: &str) -> Help {
    let mut h = Help::default();
    let mut block = "";
    for l in text.lines() {
        if let Some(u) = l.strip_prefix("Usage: ") {
            if h.usage.is_empty() {
                // Taken as printed: the programs name themselves `rata` and
                // `rmp` on every platform, never `rata.exe`.
                h.usage = u.trim().to_string();
            }
            block = "";
            continue;
        }
        if l.is_empty() {
            block = "";
            continue;
        }
        if !l.starts_with(' ') {
            block = l.trim_end_matches(':');
            continue;
        }
        let t = l.trim_start();
        match block {
            "Commands" => {
                if let Some(name) = t.split_whitespace().next() {
                    h.commands.push(name.to_string());
                }
            }
            "Options" if t.starts_with('-') => {
                let (short, rest) = match t.split_once(", ") {
                    Some((s, r)) if s.len() == 2 => (Some(s.to_string()), r),
                    _ => (None, t),
                };
                let long: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                    .collect();
                assert!(long.starts_with("--"), "can't read option line {l:?}");
                h.options.push((short, long));
            }
            _ => {}
        }
    }
    h
}

/// Check one command's section against its help. `global` options are
/// documented once, elsewhere.
fn check_command(
    failures: &mut Vec<String>,
    secs: &BTreeMap<String, String>,
    name: &str,
    help: &Help,
    global: &BTreeSet<String>,
) {
    let Some(text) = secs.get(name) else {
        failures.push(format!("commands.md: no section `## \\`{name}\\``"));
        return;
    };
    if !text.contains(&help.usage) {
        failures.push(format!(
            "commands.md, {name}: the usage line `{}` is missing",
            help.usage
        ));
    }
    let mut known = global.clone();
    for (short, long) in &help.options {
        known.insert(long.clone());
        if let Some(s) = short {
            known.insert(s.clone());
        }
        if global.contains(long) {
            continue;
        }
        for f in short.iter().chain([long]) {
            if !mentions(text, f) {
                failures.push(format!("commands.md, {name}: option {f} is not documented"));
            }
        }
    }
    // Every option the section's tables list exists.
    for l in text.lines().filter(|l| l.starts_with("| `-")) {
        let first = &cells(l)[0];
        for tok in first.split(['`', ',', ' ']) {
            if tok.starts_with('-') && !known.contains(tok) {
                failures.push(format!(
                    "commands.md, {name}: {tok} is not an option of {name}"
                ));
            }
        }
    }
}

#[test]
fn every_command_and_option_is_documented() {
    let secs = sections(&read("reference/commands.md"));
    let mut failures = Vec::new();

    // rata: the top-level options are the common ones.
    let top = help_of("rata", &["help"]);
    assert!(!top.commands.is_empty(), "no commands in `rata help`");
    let mut global = BTreeSet::new();
    let common = secs.get("Common options").cloned().unwrap_or_default();
    for (short, long) in &top.options {
        global.insert(long.clone());
        for f in short.iter().chain([long]) {
            global.insert(f.clone());
            if !mentions(&common, f) {
                failures.push(format!("commands.md, Common options: {f} is missing"));
            }
        }
    }
    for cmd in &top.commands {
        let h = help_of("rata", &["help", cmd]);
        check_command(&mut failures, &secs, &format!("rata {cmd}"), &h, &global);
        for sub in &h.commands {
            let hs = help_of("rata", &["help", cmd, sub]);
            check_command(
                &mut failures,
                &secs,
                &format!("rata {cmd} {sub}"),
                &hs,
                &global,
            );
        }
    }

    // rmp: its own top-level options go in the `rmp` section.
    let top = help_of("rmp", &["--help"]);
    assert!(!top.commands.is_empty(), "no commands in `rmp --help`");
    let mut global = BTreeSet::new();
    let rmp = secs.get("rmp").cloned().unwrap_or_default();
    for (short, long) in &top.options {
        global.insert(long.clone());
        for f in short.iter().chain([long]) {
            global.insert(f.clone());
            if !mentions(&rmp, f) {
                failures.push(format!("commands.md, rmp: {f} is missing"));
            }
        }
    }
    for cmd in &top.commands {
        let name = format!("rmp {cmd}");
        if cmd == "help" {
            // `rmp help --help` is not a thing; the section is enough.
            if !secs.contains_key(&name) {
                failures.push(format!("commands.md: no section for {name}"));
            }
            continue;
        }
        let h = help_of("rmp", &[cmd, "--help"]);
        check_command(&mut failures, &secs, &name, &h, &global);
    }

    // The services' programs.
    for program in ["rata-monitor", "rata-cron"] {
        let h = help_of(program, &["--help"]);
        check_command(&mut failures, &secs, program, &h, &BTreeSet::new());
    }

    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn help_parsing() {
    let h = parse_help(
        "About\n\nUsage: x run [OPTIONS] <A>\n\nCommands:\n  one  Do one\n\nOptions:\n  -t, --timeout <SECS>  Wait\n                        [default: 10]\n      --json            JSON\n\nMore text\n  --not-an-option\n",
    );
    assert_eq!(h.usage, "x run [OPTIONS] <A>");
    assert_eq!(h.commands, ["one"]);
    assert_eq!(
        h.options,
        [
            (Some("-t".to_string()), "--timeout".to_string()),
            (None, "--json".to_string())
        ]
    );
    assert!(mentions("use `--secret FILE`", "--secret"));
    assert!(!mentions("use --secret-addr", "--secret"));
    assert!(!mentions("x-v", "-v"));
    assert!(mentions("`-v`, `--verbose`", "-v"));
}

// ---------------------------------------------------------------- config files

/// The parsers, by the names the `<!-- toml: NAME -->` markers use.
fn parse_with(kind: &str, text: &str) -> Result<(), String> {
    let p = Path::new("x.toml");
    match kind {
        "service" => rata::config::Config::parse(text, p)
            .map(drop)
            .map_err(|e| e.to_string()),
        "monitor" => rata::monitor::MonitorConfig::parse(text, p)
            .map(drop)
            .map_err(|e| e.to_string()),
        "cron" => rata::cron::CronConfig::parse(text, p)
            .map(drop)
            .map_err(|e| e.to_string()),
        // A [[node]] needs the cluster's name.
        "cluster" => {
            let top = text.split('[').next().unwrap_or("");
            let named = top
                .lines()
                .any(|l| l.split('=').next().is_some_and(|k| k.trim() == "name"));
            let text = if text.contains("[[node]]") && !named {
                format!("name = \"TEST\"\n{text}")
            } else {
                text.to_string()
            };
            rata::cluster::ClusterConfig::parse(&text, p)
                .map(drop)
                .map_err(|e| e.to_string())
        }
        "archive" => {
            static ROOT: OnceLock<tempfile::TempDir> = OnceLock::new();
            let dir = ROOT.get_or_init(|| tempfile::tempdir().unwrap());
            let rata = rata::env::Rata::from_path(dir.path()).unwrap();
            rata::archive::ArchiveConfig::parse(text, p, &rata)
                .map(drop)
                .map_err(|e| e.to_string())
        }
        other => panic!("no parser named {other}"),
    }
}

/// Minimal valid tables for each scope, to add one key to. A key passes
/// when it passes with any of them.
fn bases(kind: &str, scope: &str) -> Vec<&'static str> {
    match (kind, scope) {
        (_, "") | ("monitor", "disks" | "net") => vec![""],
        ("service", "service") => vec![
            "name = \"A\"\nstart = \"x\"\nport = 7770",
            "name = \"B\"\nhost = \"h.example.com\"\nport = 7767",
        ],
        ("monitor", "check") => vec![
            "metric = \"disk.used_pct\"\nwarn = 80\nerror = 95",
            "metric = \"service.restarts\"\nwarn = 3",
            "metric = \"job.failed\"",
        ],
        ("monitor", "notify") => vec!["command = [\"true\"]"],
        ("monitor", "heartbeat") => vec!["every = \"30s\"\ncommand = [\"true\"]"],
        ("cron", "job") => vec!["name = \"A\"\ncommand = \"x\""],
        ("cluster", "node") => vec!["name = \"A\"\nhost = \"a.example.com\""],
        ("archive", "rule") => vec![
            "path = \"work/log\"\nmatch = [\"*.log\"]\ndelete_after = \"90d\"",
            "path = \"work/log\"\nmatch = [\"*.log\"]\nmove_after = \"30d\"\nmove_to = \"archive/{yyyy}\"",
        ],
        _ => panic!("no base for [{scope}] in {kind}"),
    }
}

/// A document with `table` at `scope` (an array of tables if `array`).
fn document(scope: &str, array: bool, table: toml::Table) -> String {
    let top = if scope.is_empty() {
        table
    } else {
        let mut top = toml::Table::new();
        let v = toml::Value::Table(table);
        top.insert(
            scope.into(),
            if array {
                toml::Value::Array(vec![v])
            } else {
                v
            },
        );
        top
    };
    toml::to_string(&top).unwrap()
}

/// The keys the parser accepts at `scope`, from the message it gives for
/// an unknown one.
fn accepted_keys(kind: &str, scope: &str, array: bool) -> BTreeSet<String> {
    const BOGUS: &str = "zzz_not_a_key";
    let mut t: toml::Table = toml::from_str(bases(kind, scope)[0]).unwrap();
    t.insert(BOGUS.into(), toml::Value::Integer(1));
    let err = parse_with(kind, &document(scope, array, t))
        .expect_err("the parser accepted an unknown key");
    let line = err
        .lines()
        .find(|l| l.contains(&format!("unknown field `{BOGUS}`")))
        .unwrap_or_else(|| panic!("{kind} [{scope}]: not an unknown-field error: {err}"));
    let expected = line.split_once("expected").map_or("", |(_, r)| r);
    expected
        .split('`')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// A documented key: its scope's table name (`""` for the top level),
/// whether that is an array of tables, the key, and its example.
struct DocKey {
    scope: String,
    array: bool,
    key: String,
    example: String,
}

/// The keys in a chapter's key tables (first header cell `Key`). A table
/// belongs to the TOML table its nearest heading names in backticks
/// (`[[check]]`, `[disks]`), else the top level; "RMP settings" go in both
/// the top level and `[[service]]`.
fn doc_keys(text: &str) -> Vec<DocKey> {
    let mut out = Vec::new();
    let mut heading = String::new();
    let mut example_col: Option<usize> = None;
    let mut in_table = false;
    for (l, code) in code_lines(text) {
        if code {
            continue;
        }
        if l.starts_with('#') {
            heading = l.trim_start_matches('#').trim().to_string();
            continue;
        }
        if !l.starts_with('|') {
            in_table = false;
            example_col = None;
            continue;
        }
        let c = cells(l);
        if !in_table {
            in_table = true;
            example_col = (c[0] == "Key").then(|| {
                c.iter()
                    .position(|x| x == "Example")
                    .expect("a key table needs an Example column")
            });
            continue;
        }
        let Some(ex) = example_col else { continue };
        if c[0].starts_with("---") {
            continue;
        }
        let scopes: Vec<(String, bool)> = if heading == "RMP settings" {
            vec![(String::new(), false), ("service".into(), true)]
        } else if let Some((_, r)) = heading.split_once("`[[") {
            vec![(r.split("]]").next().unwrap().to_string(), true)]
        } else if let Some((_, r)) = heading.split_once("`[") {
            vec![(r.split(']').next().unwrap().to_string(), false)]
        } else {
            vec![(String::new(), false)]
        };
        for (scope, array) in scopes {
            out.push(DocKey {
                scope,
                array,
                key: unquote(&c[0]).to_string(),
                example: unquote(&c[ex]).to_string(),
            });
        }
    }
    out
}

#[test]
fn config_chapters_list_exactly_the_keys_the_parsers_accept() {
    let mut failures = Vec::new();
    for (kind, page) in [
        ("service", "reference/service-toml.md"),
        ("monitor", "reference/monitor-toml.md"),
        ("cron", "reference/cron-toml.md"),
        ("archive", "reference/archive-toml.md"),
        ("cluster", "reference/cluster-toml.md"),
    ] {
        let keys = doc_keys(&read(page));
        let mut scopes: BTreeMap<String, bool> = BTreeMap::new();
        for k in &keys {
            scopes.insert(k.scope.clone(), k.array);
        }
        assert!(scopes.contains_key(""), "{page}: no top-level key table");
        for (scope, array) in &scopes {
            let mut want = accepted_keys(kind, scope, *array);
            if scope.is_empty() {
                // The tables are documented by their own headings.
                for t in scopes.keys().filter(|s| !s.is_empty()) {
                    if !want.remove(t) {
                        failures.push(format!("{page}: the parser has no table [{t}]"));
                    }
                }
            }
            let have: BTreeSet<String> = keys
                .iter()
                .filter(|k| &k.scope == scope)
                .map(|k| k.key.clone())
                .collect();
            for k in want.difference(&have) {
                failures.push(format!("{page}: [{scope}] {k} is not documented"));
            }
            for k in have.difference(&want) {
                failures.push(format!(
                    "{page}: [{scope}] {k} is not a key the parser takes"
                ));
            }
        }
        // Every example passes the parser in some valid table.
        for k in &keys {
            let value: toml::Table = match toml::from_str(&format!("v = {}", k.example)) {
                Ok(v) => v,
                Err(e) => {
                    failures.push(format!(
                        "{page}: [{}] {}: the example {} is not TOML: {e}",
                        k.scope, k.key, k.example
                    ));
                    continue;
                }
            };
            let errors: Vec<String> = bases(kind, &k.scope)
                .iter()
                .filter_map(|b| {
                    let mut t: toml::Table = toml::from_str(b).unwrap();
                    t.insert(k.key.clone(), value["v"].clone());
                    parse_with(kind, &document(&k.scope, k.array, t)).err()
                })
                .collect();
            if errors.len() == bases(kind, &k.scope).len() {
                failures.push(format!(
                    "{page}: [{}] {} = {}: {}",
                    k.scope,
                    k.key,
                    k.example,
                    errors.join(" / ")
                ));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

// ---------------------------------------------------------------- toml blocks

/// Every Markdown page under docs/.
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

/// The ```toml blocks of a page: (line number, marker, text).
fn toml_blocks(text: &str) -> Vec<(usize, Option<String>, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim_start();
        let Some(lang) = t.strip_prefix("```") else {
            i += 1;
            continue;
        };
        let end = (i + 1..lines.len())
            .find(|&j| lines[j].trim() == "```")
            .unwrap_or(lines.len());
        if lang.trim() == "toml" {
            let marker = lines[..i]
                .iter()
                .rev()
                .find(|l| !l.trim().is_empty())
                .and_then(|l| {
                    l.trim()
                        .strip_prefix("<!-- toml:")?
                        .strip_suffix("-->")
                        .map(|m| m.trim().to_string())
                });
            let body = lines[i + 1..end.min(lines.len())].join("\n");
            out.push((i + 1, marker, body));
        }
        i = end + 1;
    }
    out
}

#[test]
fn toml_blocks_in_the_book_are_valid() {
    let mut failures = Vec::new();
    for page in pages() {
        let rel = page
            .strip_prefix(docs())
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let text = fs::read_to_string(&page).unwrap().replace("\r\n", "\n");
        for (line, marker, body) in toml_blocks(&text) {
            let at = format!("docs/{rel}:{line}");
            match marker.as_deref() {
                Some("fragment") => continue,
                None => {}
                Some(k @ ("service" | "monitor" | "cron" | "archive" | "cluster")) => {
                    if let Err(e) = parse_with(k, &body) {
                        failures.push(format!("{at}: not a valid {k}.toml: {e}"));
                        continue;
                    }
                }
                Some(other) => {
                    failures.push(format!("{at}: unknown marker `toml: {other}`"));
                    continue;
                }
            }
            if let Err(e) = toml::from_str::<toml::Table>(&body) {
                failures.push(format!(
                    "{at}: not TOML (mark it <!-- toml: fragment --> if it isn't meant to be): {}",
                    e.message()
                ));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn toml_block_markers() {
    let blocks = toml_blocks(
        "<!-- toml: service -->\n\n```toml\na = 1\n```\n\ntext\n```toml\nb = 2\n```\n  ```toml\n  c = 3\n  ```\n",
    );
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0].1.as_deref(), Some("service"));
    assert_eq!(blocks[0].2, "a = 1");
    assert_eq!(blocks[1].1, None);
    assert_eq!(blocks[2].2, "  c = 3");
}

// ---------------------------------------------------------------- files and names

#[test]
fn csv_columns_are_documented() {
    use rata::monitor::sample::{AlertRow, CheckRow, DiskRow, NetRow, Row, ServiceRow, SystemRow};
    let secs = sections(&read("reference/files.md"));
    let text = read("reference/files.md");
    // The `### <kind>_YYYYMMDD.csv` subsections of "Monitor CSV files".
    let sub = |name: &str| -> String {
        let head = format!("### `{name}_YYYYMMDD.csv`");
        let start = text
            .find(&head)
            .unwrap_or_else(|| panic!("files.md: no {head}"));
        let rest = &text[start + head.len()..];
        let end = rest.find("\n#").unwrap_or(rest.len());
        rest[..end].to_string()
    };
    let mut failures = Vec::new();
    let mut check = |where_: &str, text: &str, cols: &[&str]| {
        for c in cols {
            if !text.contains(&format!("`{c}`")) {
                failures.push(format!("files.md, {where_}: column {c} is not documented"));
            }
        }
    };
    check("system", &sub(SystemRow::CATEGORY), SystemRow::HEADER);
    check("disk", &sub(DiskRow::CATEGORY), DiskRow::HEADER);
    check("net", &sub(NetRow::CATEGORY), NetRow::HEADER);
    check("service", &sub(ServiceRow::CATEGORY), ServiceRow::HEADER);
    check("check", &sub(CheckRow::CATEGORY), CheckRow::HEADER);
    check("alert", &sub(AlertRow::CATEGORY), AlertRow::HEADER);
    check("node", &sub("node"), rata::cluster::runtime::HISTORY_HEADER);
    check(
        "Job runs",
        &secs["Job runs"],
        rata::cron::runs::RunRow::HEADER,
    );
    let state = serde_json::to_value(rata::monitor::jobs::JobState::new("A")).unwrap();
    let keys: Vec<&str> = state
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    check("Job state files", &secs["Job state files"], &keys);
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn metrics_and_notifier_variables_are_documented() {
    use rata::monitor::check::{Level, Metric};
    let monitor = read("reference/monitor-toml.md");
    let metrics = &sections(&monitor)["Metrics"];
    let mut failures = Vec::new();
    for m in Metric::ALL {
        if !metrics.contains(&format!("| `{}` |", m.name())) {
            failures.push(format!("monitor-toml.md: metric {} has no row", m.name()));
        }
    }
    let env = read("reference/environment.md");
    let msg = rata::monitor::notify::Message::test("h", "/r", Level::Ok);
    for (name, _) in msg.env("s") {
        for (page, text) in [("monitor-toml.md", &monitor), ("environment.md", &env)] {
            if !text.contains(&format!("`{name}`")) {
                failures.push(format!("{page}: {name} is not documented"));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// The `## `topic`` headings of a page.
fn topic_headings(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|l| l.strip_prefix("## `"))
        .filter_map(|l| l.strip_suffix('`'))
        .map(str::to_string)
        .collect()
}

#[test]
fn every_topic_rata_serves_is_documented() {
    use rata::cluster::topics::{CONTROL_TOPICS, PEER_TOPICS, READ_TOPICS};
    let set = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
    // The monitor: `status`, and the read-only and control topics.
    let mut monitor = set(&["status"]);
    monitor.extend(set(READ_TOPICS));
    monitor.extend(set(CONTROL_TOPICS));
    assert_eq!(
        topic_headings(&read("reference/monitor-topics.md")),
        monitor,
        "reference/monitor-topics.md"
    );
    // Between monitors: the peer topics, and the polling of `node_state`.
    let mut peers = set(PEER_TOPICS);
    peers.insert("node_state".into());
    assert_eq!(
        topic_headings(&read("reference/cluster-messages.md")),
        peers,
        "reference/cluster-messages.md"
    );
    assert_eq!(
        topic_headings(&read("reference/cron-topics.md")),
        set(&["status"]),
        "reference/cron-topics.md"
    );
}
