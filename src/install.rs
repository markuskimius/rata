//! `rata install`: render the config sources in `$RATA/*/cfg/*.toml` into
//! a read-only `$RATA/work/cfg`.
//!
//! Each source is a rex TOML template (see `docs/rex/templates.md`). Templates may
//! `include` other files; relative paths start from `$RATA`. Every file is
//! rendered and validated before anything changes; then the new directory
//! replaces the old one with two renames. The design is in
//! `docs/design/rex.md`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::env::Rata;
use crate::error::{Error, Result};
use crate::rex::{self, Object, Source, Value};

/// The start of the footer line that marks a file rendered by `rata
/// install`.
pub const FOOTER_PREFIX: &str = "#@ generated from ";

/// A config source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    /// Its path.
    pub path: PathBuf,
    /// Its path relative to `$RATA`, with `/` separators:
    /// `core/cfg/service.toml`.
    pub rel: String,
    /// The package directory: `core`.
    pub package: String,
    /// The file name: `service.toml`.
    pub name: String,
}

impl SourceFile {
    /// The output path relative to `$RATA`: `work/cfg/service.toml`.
    pub fn target_rel(&self) -> String {
        format!("work/cfg/{}", self.name)
    }
}

/// A source that could not be installed, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileError {
    /// The source, relative to `$RATA`.
    pub source: String,
    /// What is wrong, ready to print.
    pub message: String,
}

/// What [`install`] did.
#[derive(Debug, Default)]
pub struct Report {
    /// Each source installed (or, with `check`, rendered) and its output,
    /// relative to `$RATA`.
    pub files: Vec<(String, String)>,
    /// Output files that were removed because their source is gone.
    pub removed: Vec<String>,
    /// For each source that included files: the source and the files, at
    /// any depth, relative to `$RATA` unless written as absolute paths.
    pub included: Vec<(String, Vec<String>)>,
    /// Problems. If there are any, nothing was changed.
    pub errors: Vec<FileError>,
    /// What else was done, such as creating this install's certificates.
    pub notes: Vec<String>,
    /// Things to look at that didn't stop the install.
    pub warnings: Vec<String>,
}

impl Report {
    /// Whether everything rendered and validated.
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

fn io_err(context: String) -> impl FnOnce(io::Error) -> Error {
    move |e| Error::io(context, e)
}

/// Every `$RATA/<package>/cfg/*.toml` except `work/cfg`, sorted by package
/// and name. Two sources with the same file name are an error.
pub fn sources(rata: &Rata) -> Result<Vec<SourceFile>> {
    let root = rata.root();
    let mut out = Vec::new();
    let entries = fs::read_dir(root).map_err(io_err(format!("cannot read {}", root.display())))?;
    let mut packages: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != "work" && !n.starts_with('.'))
        .collect();
    packages.sort();
    for package in packages {
        let cfg = root.join(&package).join("cfg");
        let Ok(files) = fs::read_dir(&cfg) else {
            continue;
        };
        let mut names: Vec<String> = files
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".toml") && !n.starts_with('.'))
            .collect();
        names.sort();
        for name in names {
            out.push(SourceFile {
                path: cfg.join(&name),
                rel: format!("{package}/cfg/{name}"),
                package: package.clone(),
                name,
            });
        }
    }
    for (i, a) in out.iter().enumerate() {
        if let Some(b) = out[i + 1..].iter().find(|b| b.name == a.name) {
            return Err(Error::Install(format!(
                "{} and {} would both install work/cfg/{}; rename one of them",
                a.rel, b.rel, a.name
            )));
        }
    }
    Ok(out)
}

/// What templates see beyond the built-ins: `rata.cluster`, `rata.node`,
/// and `rata.services`, and the base ports relative ports resolve against.
/// `rata install` renders `cluster.toml` first, then `service.toml`, then
/// everything else, so each file sees what came before it.
#[derive(Debug, Clone, Default)]
pub struct Context {
    /// `rata.cluster`: the cluster and its nodes, or null without one.
    pub cluster: Option<Value>,
    /// `rata.node`: this node.
    pub node: Option<Value>,
    /// `rata.services`: this node's services, by name.
    pub services: Option<Value>,
    /// The base ports for `service.toml`'s relative ports.
    pub bases: crate::config::BasePorts,
}

/// The rex environment for rendering `src`: the built-ins and `rata`.
pub fn template_env(rata: &Rata, src: &SourceFile) -> rex::Env {
    template_env_with(rata, src, &Context::default())
}

/// Like [`template_env`], with the values of `ctx` in `rata`.
pub fn template_env_with(rata: &Rata, src: &SourceFile, ctx: &Context) -> rex::Env {
    let version = env!("CARGO_PKG_VERSION");
    let mut parts = version
        .split(['.', '-', '+'])
        .map(|p| p.parse::<i64>().unwrap_or(0));
    let mut o = Object::new();
    o.insert("root".into(), Value::from(rata.root_str()));
    o.insert("version".into(), Value::from(version));
    o.insert(
        "version_major".into(),
        Value::Int(parts.next().unwrap_or(0)),
    );
    o.insert(
        "version_minor".into(),
        Value::Int(parts.next().unwrap_or(0)),
    );
    o.insert(
        "version_patch".into(),
        Value::Int(parts.next().unwrap_or(0)),
    );
    o.insert("file".into(), Value::from(src.rel.as_str()));
    o.insert("target".into(), Value::from(src.target_rel()));
    o.insert("package".into(), Value::from(src.package.as_str()));
    for (k, v) in [
        ("cluster", &ctx.cluster),
        ("node", &ctx.node),
        ("services", &ctx.services),
    ] {
        if let Some(v) = v {
            o.insert(k.into(), v.clone());
        }
    }
    let mut env = rex::Env::new();
    env.set("rata", Value::object(o));
    env.set_file_root(Some(rata.root().to_path_buf()));
    env.set_include_env(|parent, path| {
        let mut env = parent.clone();
        if let Some(Value::Object(o)) = parent.get("rata") {
            let mut o = (*o).clone();
            o.insert("file".into(), Value::from(path));
            o.insert("package".into(), Value::from(package_of(path).as_str()));
            env.set("rata", Value::object(o));
        }
        env
    });
    env
}

/// The package an included file is in: the first part of its path under
/// `$RATA`, or `""` if it is outside `$RATA`.
pub fn package_of(path: &str) -> String {
    if path.starts_with('/') || path.starts_with('\\') || path.get(1..2) == Some(":") {
        return String::new();
    }
    let mut parts: Vec<&str> = Vec::new();
    for p in path.split(['/', '\\']) {
        match p {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return String::new();
                }
            }
            p => parts.push(p),
        }
    }
    if parts.len() < 2 {
        return String::new();
    }
    parts[0].to_string()
}

/// The footer line for a file rendered from `src` at `when`.
pub fn footer(src: &SourceFile, when: &str) -> String {
    format!(
        "{FOOTER_PREFIX}{} by rata install {} at {when}",
        src.rel,
        env!("CARGO_PKG_VERSION")
    )
}

/// Whether `text` was rendered by `rata install` (it ends with a footer).
pub fn is_generated(text: &str) -> bool {
    text.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .is_some_and(|l| l.starts_with(FOOTER_PREFIX))
}

/// Render one source. Returns the output text, or the error ready to
/// print.
pub fn render(rata: &Rata, src: &SourceFile, when: &str) -> std::result::Result<String, String> {
    render_full(rata, src, when).map(|r| r.text)
}

/// Render one source, and say which files it included.
pub fn render_full(
    rata: &Rata,
    src: &SourceFile,
    when: &str,
) -> std::result::Result<rex::template::Rendered, String> {
    render_with(rata, src, when, &Context::default())
}

/// Render one source in a context (see [`Context`]).
pub fn render_with(
    rata: &Rata,
    src: &SourceFile,
    when: &str,
    ctx: &Context,
) -> std::result::Result<rex::template::Rendered, String> {
    let text = fs::read_to_string(&src.path).map_err(|e| match e.kind() {
        io::ErrorKind::InvalidData => format!("error: {} is not valid UTF-8", src.rel),
        _ => format!("error: cannot read {}: {e}", src.rel),
    })?;
    let source: Arc<Source> = Source::new(src.rel.clone(), text);
    let env = template_env_with(rata, src, ctx);
    let rendered = rex::template::render_toml_full(&env, &source).map_err(|e| e.to_string())?;
    let mut out = rendered.text;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&footer(src, when));
    out.push('\n');
    validate(rata, &src.name, &out, &ctx.bases).map_err(|e| annotate_text(&e.to_string(), &out))?;
    Ok(rex::template::Rendered {
        text: out,
        included: rendered.included,
    })
}

/// Check rendered text: the files rata reads get their full checks; any
/// other file must be valid TOML.
fn validate(rata: &Rata, name: &str, text: &str, bases: &crate::config::BasePorts) -> Result<()> {
    let path = Path::new("work").join("cfg").join(name);
    match name {
        "service.toml" => crate::config::Config::parse_with(text, &path, bases).map(|_| ()),
        "cluster.toml" => crate::cluster::ClusterConfig::parse(text, &path).map(|_| ()),
        #[cfg(feature = "monitor")]
        "monitor.toml" => crate::monitor::MonitorConfig::parse(text, &path).map(|_| ()),
        #[cfg(feature = "archive")]
        "archive.toml" => crate::archive::ArchiveConfig::parse(text, &path, rata).map(|_| ()),
        #[cfg(feature = "cron")]
        "cron.toml" => crate::cron::CronConfig::parse(text, &path).map(|_| ()),
        _ => {
            let _ = rata;
            toml::from_str::<toml::Table>(text)
                .map(|_| ())
                .map_err(|e| Error::ConfigParse {
                    path,
                    message: e.to_string().trim_end().to_string(),
                })
        }
    }
}

/// The source file and line that line `line` (1-based) of a rendered file
/// came from, using its `#@` markers and footer.
pub fn source_line(text: &str, line: usize) -> Option<(String, usize)> {
    source_chain(text, line).map(|(f, n, _)| (f, n))
}

/// Like [`source_line`], and also where the source file was included
/// from, nearest first (`core/cfg/cron.toml:42`); empty unless it was
/// included.
pub fn source_chain(text: &str, line: usize) -> Option<(String, usize, Vec<String>)> {
    let lines: Vec<&str> = text.lines().collect();
    if line == 0 || line > lines.len() {
        return None;
    }
    let footer = lines.iter().rev().find(|l| l.starts_with(FOOTER_PREFIX))?;
    let top = footer[FOOTER_PREFIX.len()..].split(' ').next()?.to_string();
    for m in (0..line - 1).rev() {
        let l = lines[m];
        if l.starts_with("#@ ")
            && !l.starts_with(FOOTER_PREFIX)
            && let Some((file, n)) = marker_target(l)
        {
            let chain = if file == top {
                Vec::new()
            } else {
                include_chain(&lines[..=m], &file)
            };
            return Some((file, n + (line - 1 - m - 1), chain));
        }
    }
    Some((top, line, Vec::new()))
}

/// The chain in the nearest `#@ begin <file>, included from ...` marker.
fn include_chain(lines: &[&str], file: &str) -> Vec<String> {
    let prefix = format!("#@ begin {file}, included from ");
    for l in lines.iter().rev() {
        if let Some(rest) = l.strip_prefix(&prefix) {
            let rest = rest.rfind(" [").map_or(rest, |i| &rest[..i]).trim_end();
            return rest.split(" ← ").map(str::to_string).collect();
        }
    }
    Vec::new()
}

/// `file:line`, then a `= included from` line for each step of the chain.
fn chain_text(file: &str, line: usize, chain: &[String], pad: &str) -> String {
    let mut s = format!("{file}:{line}");
    for c in chain {
        s.push_str(&format!("\n{pad}= included from {c}"));
    }
    s
}

/// The indent of the `= source` lines after `message`: under the `|` of
/// the gutter of a TOML parse error (as wide as its line number, plus
/// one), or two spaces when the message has no gutter.
fn note_pad(message: &str) -> String {
    let gutter = message.lines().any(|l| l.trim_start().starts_with('|'));
    match error_line(message) {
        Some(n) if gutter => " ".repeat(n.to_string().len() + 1),
        _ => "  ".into(),
    }
}

/// The `[file:line]` at the end of a marker line.
fn marker_target(l: &str) -> Option<(String, usize)> {
    let inner = l.trim_end().strip_suffix(']')?;
    let open = inner.rfind('[')?;
    let (file, n) = inner[open + 1..].rsplit_once(':')?;
    Some((file.to_string(), n.parse().ok()?))
}

/// The first line number a config error message mentions.
fn error_line(message: &str) -> Option<usize> {
    // `work/cfg/x.toml:12:5: ...` (ConfigInvalid) or the toml crate's
    // `TOML parse error at line 12, column 5`.
    if let Some(i) = message.find("at line ") {
        let digits: String = message[i + 8..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        return digits.parse().ok();
    }
    let first = message.lines().next()?;
    let mut parts = first.split(':');
    parts.next()?;
    parts.next()?.trim().parse().ok()
}

/// `message`, followed by where its line came from, if the rendered
/// `text` says.
fn annotate_text(message: &str, text: &str) -> String {
    let mut out = format!("error: {message}");
    let pad = note_pad(message);
    if let Some((file, line, chain)) = error_line(message).and_then(|l| source_chain(text, l)) {
        out.push_str(&format!(
            "\n{pad}= source: {}",
            chain_text(&file, line, &chain, &pad)
        ));
    }
    if let Some((file, line, chain)) = first_defined(message).and_then(|l| source_chain(text, l)) {
        out.push_str(&format!(
            "\n{pad}= first defined: {}",
            chain_text(&file, line, &chain, &pad)
        ));
    }
    out
}

/// The line in a "(first defined on line N)" message.
fn first_defined(message: &str) -> Option<usize> {
    let i = message.find("first defined on line ")?;
    let digits: String = message[i + 22..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// For a config error in a rendered file in `work/cfg`, the source line
/// it came from (`core/cfg/service.toml:15`), if the file says.
pub fn error_source(error: &Error) -> Option<String> {
    let (path, message) = match error {
        Error::ConfigParse { path, message } => (path, message.clone()),
        Error::ConfigInvalid {
            path, line, column, ..
        } => (path, format!("x:{line}:{column}:")),
        _ => return None,
    };
    let text = fs::read_to_string(path).ok()?;
    if !is_generated(&text) {
        return None;
    }
    let (file, line, chain) = source_chain(&text, error_line(&message)?)?;
    Some(chain_text(&file, line, &chain, "  "))
}

/// The `= source` lines to print after `error` (the error's own text),
/// lined up with its gutter: what [`error_source`] says, in full.
pub fn error_source_note(error: &Error) -> Option<String> {
    let pad = note_pad(&error.to_string());
    let (path, message) = match error {
        Error::ConfigParse { path, message } => (path, message.clone()),
        Error::ConfigInvalid {
            path, line, column, ..
        } => (path, format!("x:{line}:{column}:")),
        _ => return None,
    };
    let text = fs::read_to_string(path).ok()?;
    if !is_generated(&text) {
        return None;
    }
    let (file, line, chain) = source_chain(&text, error_line(&message)?)?;
    Some(format!(
        "{pad}= source: {}",
        chain_text(&file, line, &chain, &pad)
    ))
}

/// `.toml` files in `work/cfg` that `rata install` did not write.
pub fn unmanaged(rata: &Rata) -> Result<Vec<PathBuf>> {
    let dir = rata.cfg_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(Vec::new());
    };
    let mut out: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml") && p.is_file())
        .filter(|p| !fs::read_to_string(p).is_ok_and(|t| is_generated(&t)))
        .collect();
    out.sort();
    Ok(out)
}

/// Move the files in `work/cfg` that `rata install` did not write into
/// `core/cfg`, so they become sources. Returns their new paths.
pub fn adopt(rata: &Rata) -> Result<Vec<PathBuf>> {
    let files = unmanaged(rata)?;
    let core = rata.core_cfg_dir();
    for f in &files {
        let dest = core.join(f.file_name().unwrap());
        if dest.exists() {
            return Err(Error::Install(format!(
                "cannot adopt {}: {} already exists",
                rata.display_path(f),
                rata.display_path(&dest)
            )));
        }
    }
    fs::create_dir_all(&core).map_err(io_err(format!("cannot create {}", core.display())))?;
    let mut moved = Vec::new();
    for f in files {
        let dest = core.join(f.file_name().unwrap());
        set_writable(&f, true);
        fs::copy(&f, &dest).map_err(io_err(format!(
            "cannot copy {} to {}",
            f.display(),
            dest.display()
        )))?;
        set_writable(&rata.cfg_dir(), true);
        fs::remove_file(&f).map_err(io_err(format!("cannot remove {}", f.display())))?;
        moved.push(dest);
    }
    Ok(moved)
}

/// The file `rata install` writes for the RMP libraries in other languages.
pub const RMP_JSON: &str = "rmp.json";

/// Every source, rendered in order: `cluster.toml`, then `service.toml`
/// (once per node of a cluster, to learn every node's ports), then the
/// rest, each with what came before it in its [`Context`].
#[derive(Debug)]
pub struct RenderedAll<'a> {
    /// Each source and its result, in the order of the sources.
    pub files: Vec<(
        &'a SourceFile,
        std::result::Result<rex::template::Rendered, String>,
    )>,
    /// The sources that rendered, and their text, in the same order.
    pub texts: Vec<(&'a SourceFile, String)>,
    /// Problems that aren't one source's own: which node this is, and
    /// other nodes' renderings of `service.toml`.
    pub errors: Vec<FileError>,
    /// The context the last files were rendered in.
    pub context: Context,
    /// `cluster.json`, when there is a `cluster.toml`.
    pub map: Option<crate::cluster::map::ClusterMap>,
}

/// This machine's names and addresses, to find its `[[node]]`.
fn local_names() -> Vec<String> {
    #[cfg(feature = "rmp")]
    {
        crate::rmp::pki::detect_names(&[], &[])
    }
    #[cfg(not(feature = "rmp"))]
    {
        sysinfo::System::host_name().into_iter().collect()
    }
}

fn sysinfo_host() -> String {
    sysinfo::System::host_name()
        .filter(|h| !h.is_empty())
        .map(|h| h.to_ascii_lowercase())
        .unwrap_or_else(|| "localhost".into())
}

fn to_value(v: &serde_json::Value) -> Value {
    Value::from_json(&v.to_string(), 64).expect("valid JSON")
}

fn node_json(
    c: &crate::cluster::ClusterConfig,
    n: &crate::cluster::NodeConfig,
) -> serde_json::Value {
    serde_json::json!({
        "name": n.name,
        "host": n.host,
        "base_port": c.base_port_of(n),
        "port": c.cluster_port_of(n),
        "default_role": n.default_role,
    })
}

fn services_json(cfg: &crate::config::Config) -> serde_json::Value {
    let mut m = serde_json::Map::new();
    for s in &cfg.services {
        m.insert(
            s.name.clone(),
            serde_json::json!({
                "port": s.port,
                "port_offset": s.port_offset,
                "description": s.description,
                "run_in": s.run_in,
            }),
        );
    }
    serde_json::Value::Object(m)
}

/// Render every source in order (see [`RenderedAll`]).
pub fn render_all<'a>(rata: &Rata, srcs: &'a [SourceFile], when: &str) -> RenderedAll<'a> {
    use crate::cluster::map::{ClusterMap, NodeEntry};
    type Result1 = std::result::Result<rex::template::Rendered, String>;
    let mut results: Vec<Option<Result1>> = vec![None; srcs.len()];
    let mut errors = Vec::new();
    let mut ctx = Context::default();
    let mut map = None;
    let cluster_src = srcs
        .iter()
        .position(|s| s.name == crate::cluster::config::FILE);
    let cluster_rel = cluster_src.map(|i| srcs[i].rel.clone()).unwrap_or_default();
    let mut cluster: Option<crate::cluster::ClusterConfig> = None;
    if let Some(i) = cluster_src {
        let r = render_with(rata, &srcs[i], when, &ctx);
        if let Ok(r) = &r {
            cluster =
                crate::cluster::ClusterConfig::parse(&r.text, Path::new("work/cfg/cluster.toml"))
                    .ok();
        }
        results[i] = Some(r);
    }
    let mut this: Option<crate::cluster::NodeConfig> = None;
    match &cluster {
        Some(c) if c.is_cluster() => {
            match c.this_node(&local_names()) {
                Ok(n) => this = Some(n.clone()),
                Err(e) => errors.push(FileError {
                    source: cluster_rel.clone(),
                    message: format!("error: {e}"),
                }),
            }
            let nodes: Vec<serde_json::Value> = c.nodes.iter().map(|n| node_json(c, n)).collect();
            ctx.cluster = Some(to_value(&serde_json::json!({
                "name": c.name,
                "base_port": c.base_port,
                "nodes": nodes,
            })));
            if let Some(n) = &this {
                ctx.node = Some(to_value(&node_json(c, n)));
            }
            ctx.bases = crate::config::BasePorts {
                this: this.as_ref().map_or(c.base_port, |n| c.base_port_of(n)),
                nodes: c
                    .nodes
                    .iter()
                    .map(|n| (n.name.clone(), c.base_port_of(n)))
                    .collect(),
            };
        }
        _ => {
            let base = cluster
                .as_ref()
                .map_or(crate::config::DEFAULT_BASE_PORT, |c| c.base_port);
            let host = sysinfo_host();
            ctx.cluster = Some(Value::Null);
            ctx.node = Some(to_value(&serde_json::json!({
                "name": host,
                "host": host,
                "base_port": base,
                "port": u32::from(base) + u32::from(crate::cluster::config::DEFAULT_PORT_OFFSET),
                "default_role": "primary",
            })));
            ctx.bases.this = base;
        }
    }
    if let Some(i) = srcs.iter().position(|s| s.name == "service.toml") {
        let r = render_with(rata, &srcs[i], when, &ctx);
        let path = Path::new("work/cfg/service.toml");
        let mine = r
            .as_ref()
            .ok()
            .and_then(|r| crate::config::Config::parse_with(&r.text, path, &ctx.bases).ok());
        if let Some(cfg) = &mine {
            ctx.services = Some(to_value(&services_json(cfg)));
        }
        if let (Some(c), Some(me)) = (&cluster, &this) {
            let mut nodes = std::collections::BTreeMap::new();
            for n in &c.nodes {
                let services: Option<crate::config::Config> = if n.name == me.name {
                    mine.clone()
                } else {
                    let mut other = ctx.clone();
                    other.node = Some(to_value(&node_json(c, n)));
                    other.services = None;
                    other.bases.this = c.base_port_of(n);
                    let parsed = render_with(rata, &srcs[i], when, &other).and_then(|r| {
                        crate::config::Config::parse_with(&r.text, path, &other.bases)
                            .map_err(|e| e.to_string())
                    });
                    match parsed {
                        Ok(cfg) => Some(cfg),
                        Err(e) => {
                            errors.push(FileError {
                                source: srcs[i].rel.clone(),
                                message: format!("error: rendered for node {}: {e}", n.name),
                            });
                            None
                        }
                    }
                };
                let ports = services
                    .map(|cfg| {
                        cfg.services
                            .iter()
                            .filter_map(|s| s.port.map(|p| (s.name.clone(), p)))
                            .collect()
                    })
                    .unwrap_or_default();
                nodes.insert(
                    n.name.clone(),
                    NodeEntry {
                        host: n.host.clone(),
                        base_port: c.base_port_of(n),
                        port: c.cluster_port_of(n),
                        default_role: n.default_role,
                        services: ports,
                    },
                );
            }
            errors.extend(shared_ports(&nodes, &cluster_rel));
            map = Some(ClusterMap {
                version: 1,
                cluster: c.name.clone(),
                this_node: me.name.clone(),
                base_port: c.base_port_of(me),
                nodes,
            });
        } else if let Some(c) = &cluster
            && !c.is_cluster()
        {
            map = Some(ClusterMap {
                version: 1,
                cluster: String::new(),
                this_node: String::new(),
                base_port: c.base_port,
                nodes: Default::default(),
            });
        }
        results[i] = Some(r);
    }
    for (i, s) in srcs.iter().enumerate() {
        if results[i].is_none() {
            results[i] = Some(render_with(rata, s, when, &ctx));
        }
    }
    let files: Vec<(&SourceFile, Result1)> = srcs
        .iter()
        .zip(results)
        .map(|(s, r)| (s, r.expect("every source rendered")))
        .collect();
    let texts = files
        .iter()
        .filter_map(|(s, r)| r.as_ref().ok().map(|r| (*s, r.text.clone())))
        .collect();
    RenderedAll {
        files,
        texts,
        errors,
        context: ctx,
        map,
    }
}

/// Two nodes on one host must not share a port.
fn shared_ports(
    nodes: &std::collections::BTreeMap<String, crate::cluster::map::NodeEntry>,
    source: &str,
) -> Vec<FileError> {
    let mut out = Vec::new();
    let names: Vec<&String> = nodes.keys().collect();
    let ports = |e: &crate::cluster::map::NodeEntry| {
        let mut v: Vec<(u16, String)> = e.services.iter().map(|(s, p)| (*p, s.clone())).collect();
        v.push((e.port, "the cluster port".into()));
        v
    };
    for (i, a) in names.iter().enumerate() {
        for b in &names[i + 1..] {
            let (x, y) = (&nodes[*a], &nodes[*b]);
            if !x.host.eq_ignore_ascii_case(&y.host) {
                continue;
            }
            for (p, what) in ports(x) {
                if let Some((_, other)) = ports(y).into_iter().find(|(q, _)| *q == p) {
                    out.push(FileError {
                        source: source.to_string(),
                        message: format!(
                            "error: nodes {a} and {b} are both on {} and both use port {p} ({what} on {a}, {other} on {b}); give one of them another base_port",
                            x.host
                        ),
                    });
                }
            }
        }
    }
    out
}

/// Render and validate every source and, unless `check` is set, replace
/// `work/cfg` with the result. Files in `work/cfg` that `rata install`
/// did not write stop it (see [`adopt`]).
pub fn install(rata: &Rata, check: bool) -> Result<Report> {
    recover(rata)?;
    if !check {
        let stray = unmanaged(rata)?;
        if !stray.is_empty() {
            let names: Vec<String> = stray.iter().map(|p| rata.display_path(p)).collect();
            return Err(Error::Install(format!(
                "work/cfg has files that rata install did not write: {}\n\
                 Move them into core/cfg, where you can edit them, with: rata install --adopt",
                names.join(", ")
            )));
        }
    }
    let srcs = sources(rata)?;
    if srcs.is_empty() {
        return Err(Error::Install(format!(
            "no config sources found in {}{}*{}cfg",
            rata.root().display(),
            std::path::MAIN_SEPARATOR,
            std::path::MAIN_SEPARATOR
        )));
    }
    let when = crate::datetime::format(jiff::Timestamp::now());
    let mut report = Report::default();
    let all = render_all(rata, &srcs, &when);
    for (s, r) in all.files {
        match r {
            Ok(r) => {
                if !r.included.is_empty() {
                    report.included.push((s.rel.clone(), r.included));
                }
                report.files.push((s.rel.clone(), s.target_rel()));
            }
            Err(message) => {
                report.errors.push(FileError {
                    source: s.rel.clone(),
                    message,
                });
                report.files.push((s.rel.clone(), s.target_rel()));
            }
        }
    }
    report.errors.extend(all.errors);
    if !report.ok() {
        return Ok(report);
    }
    let rendered: Vec<(&SourceFile, String)> = all.texts;
    #[cfg(feature = "rmp")]
    let bases = all.context.bases.clone();
    #[cfg(feature = "rmp")]
    let keys = {
        let text = rendered
            .iter()
            .find(|(s, _)| s.name == "service.toml")
            .map_or("", |(_, t)| t.as_str());
        let cfg =
            crate::config::Config::parse_with(text, Path::new("work/cfg/service.toml"), &bases)?;
        let st = crate::rmp::keys::stage(rata, &cfg, check);
        report.notes.extend(st.notes.iter().cloned());
        report.warnings.extend(st.warnings.iter().cloned());
        for e in &st.errors {
            report.errors.push(FileError {
                source: "work/private".into(),
                message: format!("error: {e}"),
            });
        }
        if !report.ok() {
            return Ok(report);
        }
        let json = match crate::rmp::setup::compile(rata, &cfg, &st.secrets) {
            Ok(v) => serde_json::to_string_pretty(&v).expect("JSON") + "\n",
            Err(e) => {
                report.errors.push(FileError {
                    source: "work/cfg/rmp.json".into(),
                    message: format!("error: {e}"),
                });
                return Ok(report);
            }
        };
        (st, json)
    };
    if check {
        return Ok(report);
    }

    let work = rata.work_dir();
    let cfg = rata.cfg_dir();
    let new = work.join("cfg.new");
    let old = work.join("cfg.old");
    fs::create_dir_all(&work).map_err(io_err(format!("cannot create {}", work.display())))?;
    remove_tree(&new)?;
    fs::create_dir(&new).map_err(io_err(format!("cannot create {}", new.display())))?;
    for (s, text) in &rendered {
        let p = new.join(&s.name);
        fs::write(&p, text).map_err(io_err(format!("cannot write {}", p.display())))?;
        set_writable(&p, false);
    }
    #[cfg(feature = "rmp")]
    {
        let p = new.join(RMP_JSON);
        fs::write(&p, &keys.1).map_err(io_err(format!("cannot write {}", p.display())))?;
        set_writable(&p, false);
    }
    if let Some(map) = &all.map {
        let p = new.join(crate::cluster::map::FILE);
        let text = serde_json::to_string_pretty(map).expect("JSON") + "\n";
        fs::write(&p, text).map_err(io_err(format!("cannot write {}", p.display())))?;
        set_writable(&p, false);
    }
    if let Ok(entries) = fs::read_dir(&cfg) {
        let mut gone: Vec<String> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| {
                !rendered.iter().any(|(s, _)| &s.name == n)
                    && n != RMP_JSON
                    && !(n == crate::cluster::map::FILE && all.map.is_some())
            })
            .map(|n| format!("work/cfg/{n}"))
            .collect();
        gone.sort();
        report.removed = gone;
    }
    if cfg.exists() {
        set_writable(&cfg, true);
        fs::rename(&cfg, &old).map_err(io_err(format!(
            "cannot rename {} to {}",
            cfg.display(),
            old.display()
        )))?;
    }
    fs::rename(&new, &cfg).map_err(io_err(format!(
        "cannot rename {} to {}",
        new.display(),
        cfg.display()
    )))?;
    set_writable(&cfg, false);
    remove_tree(&old)?;
    #[cfg(feature = "rmp")]
    crate::rmp::keys::commit(rata, &keys.0).map_err(Error::Install)?;
    Ok(report)
}

/// Finish or undo an install that was interrupted.
fn recover(rata: &Rata) -> Result<()> {
    let work = rata.work_dir();
    let cfg = rata.cfg_dir();
    let old = work.join("cfg.old");
    if old.exists() {
        if cfg.exists() {
            remove_tree(&old)?;
        } else {
            fs::rename(&old, &cfg).map_err(io_err(format!(
                "cannot rename {} back to {}",
                old.display(),
                cfg.display()
            )))?;
        }
    }
    remove_tree(&work.join("cfg.new"))
}

/// Make a file or directory writable (`true`) or read-only (`false`).
/// Errors are ignored: a later step reports anything that matters.
pub fn set_writable(path: &Path, writable: bool) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = match (meta.is_dir(), writable) {
            (true, true) => 0o755,
            (true, false) => 0o555,
            (false, true) => 0o644,
            (false, false) => 0o444,
        };
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    {
        // Windows ignores the read-only attribute on directories.
        if !meta.is_dir() {
            let mut perms = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(!writable);
            let _ = fs::set_permissions(path, perms);
        }
    }
}

/// Remove a directory tree that may hold read-only files.
fn remove_tree(dir: &Path) -> Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    make_tree_writable(dir);
    fs::remove_dir_all(dir).map_err(io_err(format!("cannot remove {}", dir.display())))
}

fn make_tree_writable(dir: &Path) {
    set_writable(dir, true);
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.filter_map(|e| e.ok()) {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                make_tree_writable(&p);
            } else {
                set_writable(&p, true);
            }
        }
    }
}

/// Render one output file by name (`service.toml`) without installing it.
pub fn print(rata: &Rata, name: &str) -> Result<std::result::Result<String, String>> {
    let srcs = sources(rata)?;
    let Some(src) = srcs
        .iter()
        .find(|s| s.name == name || s.rel == name || s.target_rel() == name)
    else {
        let names: Vec<&str> = srcs.iter().map(|s| s.name.as_str()).collect();
        return Err(Error::Install(format!(
            "no source for {name} (sources: {})",
            if names.is_empty() {
                "none".to_string()
            } else {
                names.join(", ")
            }
        )));
    };
    let when = crate::datetime::format(jiff::Timestamp::now());
    let all = render_all(rata, &srcs, &when);
    let result = all
        .files
        .into_iter()
        .find(|(s, _)| *s == src)
        .map(|(_, r)| r.map(|r| r.text))
        .expect("the source is among the sources");
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Rata) {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("core/cfg")).unwrap();
        let rata = Rata::from_path(tmp.path()).unwrap();
        (tmp, rata)
    }

    fn cleanup(rata: &Rata) {
        make_tree_writable(&rata.work_dir());
    }

    const CLUSTER: &str = r#"this_node = "NY1B"
name = "PRICES"
[[node]]
name = "NY1"
host = "ny1.example.com"
[[node]]
name = "NY1B"
host = "ny1.example.com"
base_port = 7800
default_role = "secondary"
"#;

    #[test]
    fn cluster_values_and_ports() {
        let (_tmp, rata) = setup();
        let cfg = rata.core_cfg_dir();
        fs::write(cfg.join("cluster.toml"), CLUSTER).unwrap();
        fs::write(
            cfg.join("service.toml"),
            "[[service]]\nname = \"MON\"\nstart = \"m\"\nport = \"+67\"\n\
             [[service]]\nname = \"PRICES\"\nstart = \"p --node {{ rata.node.name }}\"\n\
             port = {{ rata.node.base_port + 70 }}\n",
        )
        .unwrap();
        fs::write(
            cfg.join("extra.toml"),
            "url = \"http://localhost:{{ rata.services.PRICES.port }}\"\n\
             roles = {{ map(rata.cluster.nodes, fn(n) { n.default_role }) }}\n",
        )
        .unwrap();
        let r = install(&rata, false).unwrap();
        assert!(r.ok(), "{:?}", r.errors);
        let c = crate::config::Config::load(&rata).unwrap();
        let ports: Vec<_> = c.services.iter().map(|s| (s.port, s.port_offset)).collect();
        assert_eq!(ports, [(Some(7867), Some(67)), (Some(7870), None)]);
        let extra = fs::read_to_string(rata.cfg_dir().join("extra.toml")).unwrap();
        assert!(extra.contains("http://localhost:7870"), "{extra}");
        assert!(extra.contains("[\"primary\", \"secondary\"]"), "{extra}");
        let map = crate::cluster::map::ClusterMap::load(&rata.cfg_dir()).unwrap();
        assert_eq!(map.this_node, "NY1B");
        assert_eq!(
            map.service_on("NY1", "PRICES"),
            Some(("ny1.example.com", 7770))
        );
        assert_eq!(
            map.service_on("NY1B", "MON"),
            Some(("ny1.example.com", 7867))
        );
        assert_eq!(map.nodes["NY1"].port, 7769);
        cleanup(&rata);
    }

    #[test]
    fn nodes_on_one_host_must_not_share_ports() {
        let (_tmp, rata) = setup();
        let cfg = rata.core_cfg_dir();
        fs::write(
            cfg.join("cluster.toml"),
            CLUSTER.replace("base_port = 7800\n", ""),
        )
        .unwrap();
        fs::write(
            cfg.join("service.toml"),
            "[[service]]\nname = \"MON\"\nstart = \"m\"\nport = \"+67\"\n",
        )
        .unwrap();
        let r = install(&rata, true).unwrap();
        assert!(!r.ok());
        let msg = &r.errors[0].message;
        assert!(msg.contains("both use port"), "{msg}");
        cleanup(&rata);
    }

    const SERVICE: &str = "{% const n = 2 %}\n{% for i in range(0, n) %}\n[[service]]\nname = \"W{{ i }}\"\nstart = \"worker {{ i }}\"\n{% end %}\n";

    #[test]
    fn installs_read_only_and_replaces() {
        let (_tmp, rata) = setup();
        fs::write(rata.core_cfg_dir().join("service.toml"), SERVICE).unwrap();
        fs::write(rata.core_cfg_dir().join("extra.toml"), "a = {{ 1 + 1 }}\n").unwrap();
        let r = install(&rata, false).unwrap();
        assert!(r.ok(), "{:?}", r.errors);
        assert_eq!(r.files.len(), 2);
        let svc = fs::read_to_string(rata.config_path()).unwrap();
        assert!(svc.contains("name = \"W1\""), "{svc}");
        assert!(is_generated(&svc));
        let c = crate::config::Config::load(&rata).unwrap();
        assert_eq!(c.services.len(), 2);
        let extra = fs::read_to_string(rata.cfg_dir().join("extra.toml")).unwrap();
        assert!(extra.starts_with("a = 2\n"));
        assert!(
            fs::write(rata.config_path(), "x").is_err(),
            "output is read-only"
        );

        // A source removed: its output goes away on the next install.
        fs::remove_file(rata.core_cfg_dir().join("extra.toml")).unwrap();
        let r = install(&rata, false).unwrap();
        assert_eq!(r.removed, vec!["work/cfg/extra.toml"]);
        assert!(!rata.cfg_dir().join("extra.toml").exists());
        assert!(!rata.work_dir().join("cfg.old").exists());
        cleanup(&rata);
    }

    #[test]
    fn errors_change_nothing_and_name_the_source() {
        let (_tmp, rata) = setup();
        fs::write(rata.core_cfg_dir().join("service.toml"), SERVICE).unwrap();
        install(&rata, false).unwrap();
        let before = fs::read_to_string(rata.config_path()).unwrap();

        // A rex error.
        fs::write(
            rata.core_cfg_dir().join("service.toml"),
            "[[service]]\nname = {{ \"a\" + 1 }}\nstart = \"x\"\n",
        )
        .unwrap();
        let r = install(&rata, false).unwrap();
        assert!(!r.ok());
        assert!(
            r.errors[0].message.contains("--> core/cfg/service.toml:2:"),
            "{}",
            r.errors[0].message
        );
        assert_eq!(fs::read_to_string(rata.config_path()).unwrap(), before);

        // A config error after a loop, mapped back through the markers.
        fs::write(
            rata.core_cfg_dir().join("service.toml"),
            "{% for i in [1, 2] %}\n[[service]]\nname = \"W{{ i }}\"\nstart = \"x {{ i }}\"\n{% end %}\n[[service]]\nname = \"BAD\"\nstart = \"\"\n",
        )
        .unwrap();
        let r = install(&rata, false).unwrap();
        assert!(!r.ok());
        let m = &r.errors[0].message;
        assert!(m.contains("= source: core/cfg/service.toml:8"), "{m}");
        assert_eq!(fs::read_to_string(rata.config_path()).unwrap(), before);
        cleanup(&rata);
    }

    #[test]
    fn check_changes_nothing() {
        let (_tmp, rata) = setup();
        fs::write(rata.core_cfg_dir().join("service.toml"), SERVICE).unwrap();
        let r = install(&rata, true).unwrap();
        assert!(r.ok());
        assert!(!rata.cfg_dir().exists());
    }

    #[test]
    fn duplicate_sources_are_an_error() {
        let (tmp, rata) = setup();
        fs::write(rata.core_cfg_dir().join("x.toml"), "").unwrap();
        fs::create_dir_all(tmp.path().join("addon/cfg")).unwrap();
        fs::write(tmp.path().join("addon/cfg/x.toml"), "").unwrap();
        let e = install(&rata, false).unwrap_err().to_string();
        assert!(e.contains("addon/cfg/x.toml and core/cfg/x.toml"), "{e}");
    }

    #[test]
    fn refuses_hand_written_files_until_adopted() {
        let (_tmp, rata) = setup();
        fs::create_dir_all(rata.cfg_dir()).unwrap();
        fs::write(rata.cfg_dir().join("service.toml"), "# mine\n").unwrap();
        let e = install(&rata, false).unwrap_err().to_string();
        assert!(e.contains("rata install --adopt"), "{e}");
        let moved = adopt(&rata).unwrap();
        assert_eq!(moved, vec![rata.core_cfg_dir().join("service.toml")]);
        let r = install(&rata, false).unwrap();
        assert!(r.ok(), "{:?}", r.errors);
        assert!(
            fs::read_to_string(rata.config_path())
                .unwrap()
                .starts_with("# mine\n")
        );
        cleanup(&rata);
    }

    #[test]
    fn recovers_an_interrupted_swap() {
        let (_tmp, rata) = setup();
        fs::write(rata.core_cfg_dir().join("service.toml"), SERVICE).unwrap();
        install(&rata, false).unwrap();
        let work = rata.work_dir();
        set_writable(&rata.cfg_dir(), true);
        fs::rename(rata.cfg_dir(), work.join("cfg.old")).unwrap();
        fs::create_dir(work.join("cfg.new")).unwrap();
        install(&rata, false).unwrap();
        assert!(rata.config_path().is_file());
        assert!(!work.join("cfg.old").exists());
        assert!(!work.join("cfg.new").exists());
        cleanup(&rata);
    }

    #[test]
    fn rata_names() {
        let (_tmp, rata) = setup();
        fs::write(
            rata.core_cfg_dir().join("x.toml"),
            "a = {{ [rata.file, rata.target, rata.package, rata.version_major >= 0] }}\nb = {{ rata.root }}\n",
        )
        .unwrap();
        let srcs = sources(&rata).unwrap();
        let out = render(&rata, &srcs[0], "now").unwrap();
        assert!(
            out.starts_with("a = [\"core/cfg/x.toml\", \"work/cfg/x.toml\", \"core\", true]\n"),
            "{out}"
        );
        assert!(
            out.contains("\n#@ generated from core/cfg/x.toml by rata install "),
            "{out}"
        );
        assert!(out.ends_with(" at now\n"), "{out}");
    }

    #[test]
    fn config_errors_name_their_source() {
        let (_tmp, rata) = setup();
        fs::create_dir_all(rata.cfg_dir()).unwrap();
        // A rendered file (it has the footer) whose line 3 came from line 7.
        let text = "#@ for x: pass 1 of 1   [core/cfg/service.toml:6]\n[[service]]\nname = \"\"\nstart = \"x\"\n#@ generated from core/cfg/service.toml by rata install 0.7.0 at now\n";
        fs::write(rata.config_path(), text).unwrap();
        let e = crate::config::Config::load(&rata).unwrap_err();
        assert_eq!(
            error_source(&e).as_deref(),
            Some("core/cfg/service.toml:7"),
            "{e}"
        );

        // A parse error is mapped too.
        fs::write(
            rata.config_path(),
            format!(
                "x = = 1\n{}\n",
                "#@ generated from core/cfg/service.toml by rata install 0.7.0 at now"
            ),
        )
        .unwrap();
        let e = crate::config::Config::load(&rata).unwrap_err();
        assert_eq!(
            error_source(&e).as_deref(),
            Some("core/cfg/service.toml:1"),
            "{e}"
        );

        // A hand-written file is not.
        fs::write(rata.config_path(), "[[service]]\nname = \"\"\n").unwrap();
        let e = crate::config::Config::load(&rata).unwrap_err();
        assert_eq!(error_source(&e), None);
    }

    #[test]
    fn print_renders_one_file() {
        let (_tmp, rata) = setup();
        fs::write(rata.core_cfg_dir().join("x.toml"), "a = {{ 2 * 3 }}\n").unwrap();
        for name in ["x.toml", "core/cfg/x.toml", "work/cfg/x.toml"] {
            let out = print(&rata, name).unwrap().unwrap();
            assert!(out.starts_with("a = 6\n"), "{out}");
        }
        let e = print(&rata, "y.toml").unwrap_err().to_string();
        assert!(e.contains("no source for y.toml (sources: x.toml)"), "{e}");
        assert!(!rata.cfg_dir().exists(), "print changes nothing");
    }

    #[test]
    fn adopt_refuses_to_overwrite_a_source() {
        let (_tmp, rata) = setup();
        fs::create_dir_all(rata.cfg_dir()).unwrap();
        fs::write(rata.cfg_dir().join("service.toml"), "# mine\n").unwrap();
        fs::write(rata.core_cfg_dir().join("service.toml"), "# source\n").unwrap();
        let e = adopt(&rata).unwrap_err().to_string();
        assert!(e.contains("already exists"), "{e}");
        assert!(rata.config_path().is_file(), "nothing was moved");
    }

    #[test]
    fn invalid_utf8_source_is_reported() {
        let (_tmp, rata) = setup();
        fs::write(rata.core_cfg_dir().join("x.toml"), b"a = \"\xff\"\n").unwrap();
        let r = install(&rata, true).unwrap();
        assert!(
            r.errors[0]
                .message
                .contains("core/cfg/x.toml is not valid UTF-8"),
            "{:?}",
            r.errors
        );
    }

    #[test]
    fn no_sources_is_an_error() {
        let (_tmp, rata) = setup();
        let e = install(&rata, false).unwrap_err().to_string();
        assert!(e.contains("no config sources found"), "{e}");
    }

    #[test]
    fn source_lines() {
        let text = "a\n#@ for x: pass 1 of 2   [core/cfg/s.toml:3]\nb\nc\n#@ end for   [core/cfg/s.toml:9]\nd\n#@ generated from core/cfg/s.toml by rata install 0.7.0 at now\n";
        assert_eq!(source_line(text, 1), Some(("core/cfg/s.toml".into(), 1)));
        assert_eq!(source_line(text, 4), Some(("core/cfg/s.toml".into(), 4)));
        assert_eq!(source_line(text, 6), Some(("core/cfg/s.toml".into(), 9)));
    }

    #[cfg(feature = "cron")]
    const CRON: &str = "version = 1\n\n[[job]]\nname = \"CORE\"\nschedule = \"@reboot\"\ncommand = \"x\"\n\n{% include glob(\"*/include/cron.toml\") %}\n";

    #[cfg(feature = "cron")]
    fn package(rata: &Rata, pkg: &str, file: &str, text: &str) {
        let dir = rata.root().join(pkg).join("include");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(file), text).unwrap();
    }

    #[cfg(feature = "cron")]
    fn job(name: &str) -> String {
        format!(
            "[[job]]\nname = \"{name}\"\nschedule = \"@reboot\"\ncommand = \"{{{{ rata.package }}}}/bin/x\"\n"
        )
    }

    #[test]
    #[cfg(feature = "cron")]
    fn packages_add_jobs() {
        let (_tmp, rata) = setup();
        fs::write(rata.core_cfg_dir().join("cron.toml"), CRON).unwrap();
        let r = install(&rata, false).unwrap();
        assert!(r.ok(), "{:?}", r.errors);
        assert!(r.included.is_empty(), "no packages yet");

        package(&rata, "foo", "cron.toml", &job("FOO"));
        package(&rata, "bar", "cron.toml", &job("BAR"));
        let r = install(&rata, false).unwrap();
        assert!(r.ok(), "{:?}", r.errors);
        assert_eq!(
            r.included,
            vec![(
                "core/cfg/cron.toml".to_string(),
                vec![
                    "bar/include/cron.toml".to_string(),
                    "foo/include/cron.toml".to_string()
                ]
            )]
        );
        let c = crate::cron::CronConfig::load(&rata).unwrap();
        let names: Vec<&str> = c.jobs.iter().map(|j| j.name.as_str()).collect();
        assert_eq!(names, ["CORE", "BAR", "FOO"]);
        let text = fs::read_to_string(rata.cfg_dir().join("cron.toml")).unwrap();
        assert!(text.contains("command = \"foo/bin/x\""), "{text}");
        cleanup(&rata);
    }

    #[test]
    fn source_notes_line_up_with_the_gutter() {
        // A TOML parse error: under the `|` of a gutter as wide as the line number.
        let toml = |n: usize| {
            let w = n.to_string().len();
            format!(
                "x: TOML parse error at line {n}, column 1\n{} |\n{n} | bad\n",
                " ".repeat(w)
            )
        };
        assert_eq!(note_pad(&toml(7)), "  ");
        assert_eq!(note_pad(&toml(76)), "   ");
        assert_eq!(note_pad(&toml(123)), "    ");
        // No gutter: two spaces.
        assert_eq!(note_pad("work/cfg/service.toml:12:5: bad name"), "  ");
        assert_eq!(note_pad("no line at all"), "  ");
    }

    #[test]
    #[cfg(feature = "cron")]
    fn package_errors_name_the_package_file() {
        let (_tmp, rata) = setup();
        fs::write(rata.core_cfg_dir().join("cron.toml"), CRON).unwrap();
        install(&rata, false).unwrap();
        let before = fs::read_to_string(rata.cfg_dir().join("cron.toml")).unwrap();

        // A config error in a package file.
        package(
            &rata,
            "foo",
            "cron.toml",
            "[[job]]\nname = \"FOO\"\nshedule = \"@reboot\"\n",
        );
        let r = install(&rata, false).unwrap();
        assert!(!r.ok());
        let m = &r.errors[0].message;
        assert!(
            m.contains(
                "= source: foo/include/cron.toml:3\n   = included from core/cfg/cron.toml:8"
            ),
            "{m}"
        );
        assert_eq!(
            fs::read_to_string(rata.cfg_dir().join("cron.toml")).unwrap(),
            before
        );

        // The same job name in two files.
        package(&rata, "foo", "cron.toml", &job("CORE"));
        let r = install(&rata, false).unwrap();
        let m = &r.errors[0].message;
        assert!(m.contains("duplicate job name"), "{m}");
        assert!(m.contains("= source: foo/include/cron.toml:2"), "{m}");
        assert!(m.contains("= first defined: core/cfg/cron.toml:4"), "{m}");

        // A rex error in a package file.
        package(&rata, "foo", "cron.toml", "[[job]]\nname = {{ nope }}\n");
        let r = install(&rata, false).unwrap();
        let m = &r.errors[0].message;
        assert!(m.contains("--> foo/include/cron.toml:2:"), "{m}");
        assert!(m.contains("= included from core/cfg/cron.toml:8"), "{m}");
        cleanup(&rata);
    }

    #[test]
    fn package_of_paths() {
        assert_eq!(package_of("foo/include/cron.toml"), "foo");
        assert_eq!(package_of("core/../foo/include/cron.toml"), "foo");
        assert_eq!(package_of("../x/cron.toml"), "");
        assert_eq!(package_of("/etc/cron.toml"), "");
        assert_eq!(package_of("cron.toml"), "");
    }

    #[test]
    fn source_chains() {
        let text = concat!(
            "[a]\n",
            "#@ include \"foo/inc.toml\"          [core/cfg/s.toml:3]\n",
            "#@ begin foo/inc.toml, included from core/cfg/s.toml:2 [foo/inc.toml:1]\n",
            "[[job]]\n",
            "x = 1\n",
            "#@ end foo/inc.toml               [core/cfg/s.toml:3]\n",
            "y = 2\n",
            "#@ generated from core/cfg/s.toml by rata install 0.8.0 at now\n",
        );
        assert_eq!(
            source_chain(text, 5),
            Some((
                "foo/inc.toml".into(),
                2,
                vec!["core/cfg/s.toml:2".to_string()]
            ))
        );
        assert_eq!(
            source_chain(text, 7),
            Some(("core/cfg/s.toml".into(), 3, vec![]))
        );
    }
}
