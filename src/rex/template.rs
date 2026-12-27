//! TOML templates: `{{ }}` substitutions and `{% %}` blocks, which hold
//! rex and the statements `if`, `for`, and `include`, with `#@` line
//! markers. See `docs/rex/templates.md`.
//!
//! Every output line keeps its source line's number until the first `for`
//! pass or `include` adds lines: block lines and skipped lines become
//! blank lines. Markers go on their statement's own line when they can,
//! and each ends with the source line of the next output line.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::Env;
use super::error::{Error, Result, code};
use super::eval::{self, Globals, Interp};
use super::parse::{self, BlockItem, End, Parser, StmtKind};
use super::resolve::{self, Names};
use super::source::{Source, Span};
use super::value::{Value, format_float};

/// A rendered template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    /// The output.
    pub text: String,
    /// Every file included, at any depth, in order, as its `include`
    /// named it.
    pub included: Vec<String>,
}

/// Render a TOML template. Markers name `source.name`.
pub fn render_toml(env: &Env, source: &Arc<Source>) -> Result<String> {
    Ok(render_toml_full(env, source)?.text)
}

/// Render a TOML template, and say which files it included. With file
/// access on, `source.name` is taken as the template's path (relative to
/// the file root) for finding include cycles.
pub fn render_toml_full(env: &Env, source: &Arc<Source>) -> Result<Rendered> {
    eval::run(|| {
        let mut shared = Shared {
            included: Vec::new(),
            open: Vec::new(),
        };
        if let Some(root) = env.file_root() {
            shared.open.push(identity(&root.join(&source.name)));
        }
        let text = render_file(env, source, Vec::new(), &mut shared)?;
        Ok(Rendered {
            text,
            included: shared.included,
        })
    })
}

/// A file's identity, for finding include cycles.
fn identity(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

/// State shared by a template and the templates it includes.
struct Shared {
    included: Vec<String>,
    /// The files being rendered, outermost first.
    open: Vec<PathBuf>,
}

/// Render one file. `chain` is where it was included from, nearest
/// first; it is empty for the outermost file.
fn render_file(
    env: &Env,
    src: &Arc<Source>,
    chain: Vec<(String, usize)>,
    shared: &mut Shared,
) -> Result<String> {
    let items = scan(env, src)?;
    let nodes = build(src, items)?;
    let top = chain.is_empty();
    let mut r = Renderer {
        src,
        scopes: Scopes {
            base: env,
            layers: vec![HashMap::new()],
        },
        out: String::new(),
        mapped: Some(1),
        pending: Vec::new(),
        chain,
        guard: if top { None } else { Some(Guard::Start) },
        line: LineState::Fresh,
        shared,
    };
    r.render(&nodes)?;
    if !r.out.is_empty() && !r.out.ends_with('\n') {
        r.out.push('\n');
        if let Some(m) = &mut r.mapped {
            *m += 1;
        }
    }
    if top {
        // Blank lines for trailing blocks, so the output has as many lines
        // as the source.
        let end = src.text.lines().count() + 1;
        r.flush(Some(end));
        if let Some(m) = r.mapped
            && m < end
        {
            r.pad(end - m);
        }
    } else {
        r.flush(None);
    }
    Ok(r.out)
}

/// Where a substitution is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ctx {
    /// A TOML key (before `=`, or in a `[...]` header).
    Key,
    /// A TOML value.
    Value,
    /// Inside a basic string (`"..."` or `"""..."""`).
    Basic,
    /// Inside a literal string (`'...'` or `'''...'''`).
    Literal,
}

/// A statement or expressions from a block, with the line its marker
/// goes on.
#[derive(Debug, Clone, Copy)]
struct Stmt {
    item: BlockItem,
    /// The line it starts on.
    first_line: usize,
    /// The line it ends on, where its marker goes.
    line: usize,
}

#[derive(Debug)]
enum Item {
    /// Text copied as it is.
    Text(usize, usize),
    /// `{{ ... }}`: the offset after `{{`, the offset after `}}`, where.
    Subst {
        expr: usize,
        end: usize,
        ctx: Ctx,
        lines: usize,
        open: Span,
    },
    /// An item of a `{% ... %}` block.
    Stmt(Stmt),
}

fn syntax(src: &Arc<Source>, msg: impl Into<String>, span: Span) -> Error {
    Error::new(code::TEMPLATE_SYNTAX, msg).at(src, span)
}

/// Phase 1: split the file into text, substitutions, and block items.
fn scan(env: &Env, src: &Arc<Source>) -> Result<Vec<Item>> {
    let text = src.text.as_str();
    let b = text.as_bytes();
    let n = b.len();
    let max = env.limits().nesting;
    let mut items = Vec::new();
    let mut i = 0;
    let mut text_start = 0;
    let mut line_start = true;
    // TOML state.
    let mut stack: Vec<u8> = Vec::new();
    let mut key_pos = true;
    let mut in_header = false;

    let flush = |items: &mut Vec<Item>, from: usize, to: usize| {
        if to > from {
            items.push(Item::Text(from, to));
        }
    };

    while i < n {
        let c = b[i];
        if line_start {
            let mut j = i;
            while j < n && (b[j] == b' ' || b[j] == b'\t') {
                j += 1;
            }
            if text[j..].starts_with("{%") {
                flush(&mut items, text_start, i);
                let (block, after) = Parser::new(src, j + 2, n, max)?.block()?;
                let mut k = after;
                while k < n && (b[k] == b' ' || b[k] == b'\t' || b[k] == b'\r') {
                    k += 1;
                }
                if k < n && b[k] != b'\n' {
                    return Err(syntax(
                        src,
                        "nothing may follow `%}` on its line",
                        Span::new(k, k + 1),
                    ));
                }
                let line_end = if k < n { k + 1 } else { k };
                for item in block {
                    items.push(Item::Stmt(Stmt {
                        item,
                        first_line: src.line_col(item.span.start).0,
                        line: src
                            .line_col(item.span.end.saturating_sub(1).max(item.span.start))
                            .0,
                    }));
                }
                i = line_end;
                text_start = i;
                line_start = true;
                continue;
            }
            if j > i {
                i = j;
                line_start = false;
                continue;
            }
        }
        line_start = false;
        match c {
            b'\n' => {
                if stack.is_empty() {
                    key_pos = true;
                    in_header = false;
                }
                line_start = true;
                i += 1;
            }
            b'#' => {
                while i < n && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'{' if text[i..].starts_with("{{") => {
                flush(&mut items, text_start, i);
                let ctx = if key_pos || in_header {
                    Ctx::Key
                } else {
                    Ctx::Value
                };
                let item = subst(src, i, ctx, max)?;
                if let Item::Subst { end, .. } = item {
                    i = end;
                }
                items.push(item);
                text_start = i;
            }
            b'"' | b'\'' => {
                let multi = text[i..].starts_with(if c == b'"' { "\"\"\"" } else { "'''" });
                let delim = if multi { 3 } else { 1 };
                let ctx = if c == b'"' { Ctx::Basic } else { Ctx::Literal };
                i += delim;
                loop {
                    if i >= n {
                        break;
                    }
                    let d = b[i];
                    if d == b'\n' && !multi {
                        break;
                    }
                    if c == b'"' && d == b'\\' {
                        i += 2;
                        continue;
                    }
                    if d == c && (!multi || text[i..].starts_with(&text[i..i + 1].repeat(3))) {
                        i += delim;
                        // A multi-line string may end with up to two more quotes.
                        while multi && i < n && b[i] == c {
                            i += 1;
                        }
                        break;
                    }
                    if text[i..].starts_with("{{") {
                        flush(&mut items, text_start, i);
                        let item = subst(src, i, ctx, max)?;
                        if let Item::Subst {
                            end, lines, open, ..
                        } = item
                        {
                            if lines > 0 {
                                return Err(Error::new(
                                    code::TEMPLATE_RENDER,
                                    "a {{ }} inside a TOML string must be on one line",
                                )
                                .at(src, open));
                            }
                            i = end;
                        }
                        items.push(item);
                        text_start = i;
                        continue;
                    }
                    i += text[i..].chars().next().map_or(1, char::len_utf8);
                }
                key_pos = false;
            }
            b'=' if stack.is_empty() || stack.last() == Some(&b'{') => {
                key_pos = false;
                i += 1;
            }
            b'[' => {
                if stack.is_empty() && key_pos && !in_header {
                    in_header = true;
                } else if !in_header {
                    stack.push(b'[');
                    key_pos = false;
                }
                i += 1;
            }
            b']' => {
                if in_header {
                    in_header = false;
                    key_pos = false;
                    if text[i..].starts_with("]]") {
                        i += 1;
                    }
                } else {
                    stack.pop();
                }
                i += 1;
            }
            b'{' => {
                stack.push(b'{');
                key_pos = true;
                i += 1;
            }
            b'}' => {
                stack.pop();
                key_pos = false;
                i += 1;
            }
            b',' => {
                if stack.last() == Some(&b'{') {
                    key_pos = true;
                }
                i += 1;
            }
            _ => i += text[i..].chars().next().map_or(1, char::len_utf8),
        }
    }
    flush(&mut items, text_start, n);
    Ok(items)
}

fn subst(src: &Arc<Source>, at: usize, ctx: Ctx, max: u32) -> Result<Item> {
    let (_, end) = Parser::new(src, at + 2, src.text.len(), max)?
        .program(End::Braces)
        .map_err(|e| {
            if e.code == code::SYNTAX_TOKEN && e.message.ends_with("found the end") {
                Error::new(code::TEMPLATE_SYNTAX, "this {{ is never closed with }}")
                    .at(src, Span::new(at, at + 2))
            } else {
                e
            }
        })?;
    let first = src.line_col(at).0;
    let last = src.line_col(end - 1).0;
    Ok(Item::Subst {
        expr: at + 2,
        end,
        ctx,
        lines: last - first,
        open: Span::new(at, at + 2),
    })
}

#[derive(Debug)]
enum Node {
    Text(usize, usize),
    Subst {
        expr: usize,
        ctx: Ctx,
    },
    Exprs(Stmt),
    Include(Stmt),
    If {
        branches: Vec<(Stmt, Vec<Node>)>,
        else_: Option<(Stmt, Vec<Node>)>,
        end: Stmt,
    },
    For {
        stmt: Stmt,
        body: Vec<Node>,
        end: Stmt,
    },
}

/// Phase 2: nest the items into `if` and `for` nodes. Statements nest
/// across blocks, so text between blocks can be a body.
fn build(src: &Arc<Source>, items: Vec<Item>) -> Result<Vec<Node>> {
    enum Open {
        If {
            branches: Vec<(Stmt, Vec<Node>)>,
            else_: Option<(Stmt, Vec<Node>)>,
        },
        For(Stmt),
    }
    let mut stack: Vec<(Open, Vec<Node>)> = Vec::new();
    let mut top: Vec<Node> = Vec::new();
    for item in items {
        let current = match stack.last_mut() {
            Some((_, nodes)) => nodes,
            None => &mut top,
        };
        let st = match item {
            Item::Text(a, b) => {
                current.push(Node::Text(a, b));
                continue;
            }
            Item::Subst { expr, ctx, .. } => {
                current.push(Node::Subst { expr, ctx });
                continue;
            }
            Item::Stmt(st) => st,
        };
        let span = st.item.span;
        match st.item.kind {
            StmtKind::Exprs => current.push(Node::Exprs(st)),
            StmtKind::Include => current.push(Node::Include(st)),
            StmtKind::If => stack.push((
                Open::If {
                    branches: vec![(st, Vec::new())],
                    else_: None,
                },
                Vec::new(),
            )),
            StmtKind::For => stack.push((Open::For(st), Vec::new())),
            StmtKind::Elif | StmtKind::Else => {
                let word = st.item.kind.word();
                let Some((Open::If { branches, else_ }, nodes)) = stack.last_mut() else {
                    return Err(syntax(
                        src,
                        format!("this `{word}` has no `if` to belong to"),
                        span,
                    ));
                };
                if else_.is_some() {
                    return Err(syntax(src, "nothing may follow `else` but `end`", span));
                }
                let body = std::mem::take(nodes);
                branches.last_mut().unwrap().1 = body;
                if st.item.kind == StmtKind::Elif {
                    branches.push((st, Vec::new()));
                } else {
                    *else_ = Some((st, Vec::new()));
                }
            }
            StmtKind::End => {
                let Some((open, nodes)) = stack.pop() else {
                    return Err(syntax(src, "this `end` has nothing to end", span));
                };
                let node = match open {
                    Open::If {
                        mut branches,
                        mut else_,
                    } => {
                        match else_.as_mut() {
                            Some(e) => e.1 = nodes,
                            None => branches.last_mut().unwrap().1 = nodes,
                        }
                        Node::If {
                            branches,
                            else_,
                            end: st,
                        }
                    }
                    Open::For(t) => Node::For {
                        stmt: t,
                        body: nodes,
                        end: st,
                    },
                };
                match stack.last_mut() {
                    Some((_, nodes)) => nodes.push(node),
                    None => top.push(node),
                }
            }
        }
    }
    if let Some((open, _)) = stack.pop() {
        let (word, span) = match &open {
            Open::If { branches, .. } => ("if", branches[0].0.item.span),
            Open::For(t) => ("for", t.item.span),
        };
        return Err(syntax(
            src,
            format!("this `{word}` is never closed with `end`"),
            span,
        ));
    }
    Ok(top)
}

/// The names visible in a template: one layer per scope (file, `if`
/// branch, `for` pass), over the environment.
struct Scopes<'e> {
    base: &'e Env,
    layers: Vec<HashMap<Arc<str>, Value>>,
}

impl Globals for Scopes<'_> {
    fn get(&self, name: &str) -> Option<Value> {
        for l in self.layers.iter().rev() {
            if let Some(v) = l.get(name) {
                return Some(v.clone());
            }
        }
        Globals::get(self.base, name)
    }

    fn file_root(&self) -> Option<&Path> {
        self.base.file_root()
    }
}

impl Names for Scopes<'_> {
    fn has(&self, name: &str) -> bool {
        Globals::get(self, name).is_some()
    }

    fn all(&self) -> Vec<Arc<str>> {
        let mut v = self.base.all();
        for l in &self.layers {
            v.extend(l.keys().cloned());
        }
        v
    }

    fn is_builtin(&self, name: &str) -> bool {
        !self.layers.iter().any(|l| l.contains_key(name)) && self.base.is_builtin(name)
    }

    fn is_defined_here(&self, name: &str) -> bool {
        self.layers.last().is_some_and(|l| l.contains_key(name))
    }
}

/// A marker waiting for the next output line.
struct Marker {
    text: String,
    /// The source line it belongs on.
    home: usize,
    /// For a `begin` marker: the file and line that come next.
    target: Option<(String, usize)>,
}

/// What a key may not follow.
enum Guard {
    /// The start of an included file.
    Start,
    /// An `include` (`file:line`).
    AfterInclude(String),
}

/// Where the output is within a line, for the key check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineState {
    /// At the start of a line, or only spaces so far.
    Fresh,
    /// Past the first character.
    Decided,
}

struct Renderer<'a> {
    src: &'a Arc<Source>,
    scopes: Scopes<'a>,
    out: String,
    /// The source line the next output line maps to, if known.
    mapped: Option<usize>,
    pending: Vec<Marker>,
    /// Where this file was included from, nearest first.
    chain: Vec<(String, usize)>,
    guard: Option<Guard>,
    line: LineState,
    shared: &'a mut Shared,
}

/// Shorten text for a marker.
fn shorten(s: &str, max: usize) -> String {
    let flat: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        let mut t: String = flat.chars().take(max - 1).collect();
        t.push('…');
        t
    }
}

impl Renderer<'_> {
    fn max_nesting(&self) -> u32 {
        self.scopes.base.limits().nesting
    }

    fn pad(&mut self, n: usize) {
        for _ in 0..n {
            self.out.push('\n');
        }
        if let Some(m) = &mut self.mapped {
            *m += n;
        }
    }

    fn write_marker(&mut self, text: &str, file: &str, line: usize) {
        let body = format!("#@ {text}");
        self.out.push_str(&format!("{body:<52} [{file}:{line}]\n"));
    }

    fn queue(&mut self, text: String, home: usize) {
        self.pending.push(Marker {
            text,
            home,
            target: None,
        });
    }

    /// Write the waiting markers, each on its own line when the output
    /// has not passed it. `next` is the source line of the text that
    /// follows, if text follows.
    fn flush(&mut self, next: Option<usize>) {
        let pending = std::mem::take(&mut self.pending);
        let n = pending.len();
        for (i, m) in pending.into_iter().enumerate() {
            let placed = match self.mapped {
                Some(at) if at <= m.home => {
                    self.pad(m.home - at);
                    true
                }
                _ => false,
            };
            if let Some((file, line)) = m.target {
                self.write_marker(&m.text, &file, line);
                self.mapped = None;
                continue;
            }
            let last = i + 1 == n;
            let target = match next {
                Some(s) if last && (!placed || s < m.home + 1) => s,
                _ => m.home + 1,
            };
            let name = self.src.name.clone();
            self.write_marker(&m.text, &name, target);
            self.mapped = Some(target);
        }
    }

    /// Before writing source line `s`: write waiting markers, and blank
    /// lines for the lines in between.
    fn sync(&mut self, s: usize) {
        if !self.pending.is_empty() {
            self.flush(Some(s));
        }
        match self.mapped {
            Some(at) if at <= s => self.pad(s - at),
            _ => {
                let name = self.src.name.clone();
                self.write_marker("continued", &name, s);
                self.mapped = Some(s);
            }
        }
    }

    /// Sync if `offset` starts a source line.
    fn sync_at(&mut self, offset: usize) {
        if offset == 0 || self.src.text.as_bytes()[offset - 1] == b'\n' {
            let line = self.src.line_col(offset).0;
            self.sync(line);
        }
    }

    /// Check one output character: after an `include`, or at the start of
    /// an included file, a key may not come before a table header.
    fn check(&mut self, c: char, span: Span) -> Result<()> {
        match self.line {
            LineState::Fresh => match c {
                ' ' | '\t' | '\r' | '\n' => {}
                '#' => self.line = LineState::Decided,
                '[' => {
                    self.guard = None;
                    self.line = LineState::Decided;
                }
                _ => {
                    match &self.guard {
                        None => {}
                        Some(Guard::Start) => {
                            return Err(Error::new(
                                code::TEMPLATE_AFTER_INCLUDE,
                                "an included file must start with a table header, not a key",
                            )
                            .hint(
                                "a key here would belong to the last table of the file \
                                 that includes this one",
                            )
                            .at(self.src, span));
                        }
                        Some(Guard::AfterInclude(at)) => {
                            return Err(Error::new(
                                code::TEMPLATE_AFTER_INCLUDE,
                                format!(
                                    "a key after the include at {at} would belong to the \
                                     last table of the included file"
                                ),
                            )
                            .hint("put the include at the end of the file, or start a table here")
                            .at(self.src, span));
                        }
                    }
                    self.line = LineState::Decided;
                }
            },
            LineState::Decided => {
                if c == '\n' {
                    self.line = LineState::Fresh;
                }
            }
        }
        Ok(())
    }

    /// Write TOML output that came from `span`.
    fn write_toml(&mut self, s: &str, span: Span) -> Result<()> {
        for c in s.chars() {
            self.check(c, span)?;
        }
        self.out.push_str(s);
        if let Some(m) = &mut self.mapped {
            *m += s.matches('\n').count();
        }
        Ok(())
    }

    fn text(&mut self, a: usize, b: usize) -> Result<()> {
        let src = self.src;
        let mut i = a;
        while i < b {
            self.sync_at(i);
            let j = src.text[i..b].find('\n').map_or(b, |k| i + k + 1);
            let piece = &src.text[i..j];
            for (k, c) in piece.char_indices() {
                self.check(c, Span::new(i + k, i + k + c.len_utf8()))?;
            }
            self.out.push_str(piece);
            if piece.ends_with('\n')
                && let Some(m) = &mut self.mapped
            {
                *m += 1;
            }
            i = j;
        }
        Ok(())
    }

    /// The text of a statement, for a marker: `if x > 1`.
    fn stmt_text(&self, st: &Stmt) -> String {
        let word = st.item.kind.word();
        let (a, b) = st.item.body;
        let header = self.src.text[a..b].trim();
        if header.is_empty() {
            word.to_string()
        } else {
            format!("{word} {}", shorten(header, 60))
        }
    }

    fn header(&self, st: &Stmt) -> Result<super::ast::Expr> {
        let (a, b) = st.item.body;
        parse::parse_header(self.src, a, b, self.max_nesting())
    }

    fn interp(&self) -> Interp<'_> {
        Interp::new(&self.scopes, *self.scopes.base.limits(), self.src.clone())
    }

    fn eval_expr(&mut self, mut e: super::ast::Expr, defining: bool) -> Result<Value> {
        let r = resolve::resolve(self.src, &mut e, &self.scopes, defining)?;
        let (v, frame) = {
            let mut interp = self.interp();
            interp.eval_program(&e, r.nslots)?
        };
        if defining {
            let layer = self.scopes.layers.last_mut().unwrap();
            for (name, slot) in r.top_names {
                if let Some(val) = frame.get(slot) {
                    layer.insert(name, val.clone());
                }
            }
        }
        Ok(v)
    }

    fn condition(&mut self, st: &Stmt) -> Result<bool> {
        let e = self.header(st)?;
        let span = e.span;
        match self.eval_expr(e, false)? {
            Value::Bool(b) => Ok(b),
            v => Err(Error::new(
                code::TYPE_CONDITION,
                format!("a condition must be true or false, not {}", v.type_name()),
            )
            .hint("compare explicitly, or use truthy(x)")
            .at(self.src, span)),
        }
    }

    fn render(&mut self, nodes: &[Node]) -> Result<()> {
        for node in nodes {
            self.render_node(node)?;
        }
        Ok(())
    }

    fn render_node(&mut self, node: &Node) -> Result<()> {
        match node {
            Node::Text(a, b) => self.text(*a, *b)?,
            Node::Subst { expr, ctx } => {
                self.sync_at(expr - 2);
                let (e, _) = Parser::new(self.src, *expr, self.src.text.len(), self.max_nesting())?
                    .program(End::Braces)?;
                let span = Span::new(expr - 2, expr - 2).to(e.span);
                let v = self.eval_expr(e, false)?;
                let s = render_value(&v, *ctx).map_err(|e| e.at(self.src, span))?;
                self.write_toml(&s, span)?;
            }
            Node::Exprs(st) => {
                let (a, b) = st.item.body;
                let e = parse::parse_exprs(self.src, a, b, self.max_nesting())?;
                self.eval_expr(e, true)?;
            }
            Node::Include(st) => self.include(st)?,
            Node::If {
                branches,
                else_,
                end,
            } => {
                let mut taken = false;
                for (st, body) in branches {
                    let text = self.stmt_text(st);
                    if taken {
                        self.queue(format!("{text} → skipped"), st.line);
                        continue;
                    }
                    let cond = self.condition(st)?;
                    self.queue(format!("{text} → {cond}"), st.line);
                    if cond {
                        taken = true;
                        let word = st.item.kind.word();
                        self.scoped(
                            format!("{word} at {}:{}", self.src.name, st.first_line),
                            body,
                        )?;
                    }
                }
                if let Some((st, body)) = else_ {
                    let what = if taken { "skipped" } else { "taken" };
                    self.queue(format!("else → {what}"), st.line);
                    if !taken {
                        self.scoped(format!("else at {}:{}", self.src.name, st.first_line), body)?;
                    }
                }
                self.queue("end if".into(), end.line);
            }
            Node::For { stmt, body, end } => self.render_for(stmt, body, end)?,
        }
        Ok(())
    }

    /// Render a body in a scope of its own.
    fn scoped(&mut self, context: String, body: &[Node]) -> Result<()> {
        self.scopes.layers.push(HashMap::new());
        let r = self.render(body);
        self.scopes.layers.pop();
        r.map_err(|mut e| {
            e.template.push(context);
            e
        })
    }

    fn render_for(&mut self, st: &Stmt, body: &[Node], end: &Stmt) -> Result<()> {
        let (a, b) = st.item.body;
        let (mut pattern, e) = parse::parse_for_header(self.src, a, b, self.max_nesting())?;
        let span = e.span;
        let text = self.stmt_text(st);
        let items = match self.eval_expr(e, false)? {
            Value::Array(a) => a,
            v => {
                return Err(Error::new(
                    code::TYPE_OPERAND,
                    format!("for needs an array, not {}", v.type_name()),
                )
                .at(self.src, span));
            }
        };
        let r = resolve::resolve_pattern(self.src, &mut pattern, &self.scopes)?;
        if items.is_empty() {
            self.queue(format!("{text}: no passes"), end.line);
            return Ok(());
        }
        let n = items.len();
        for (k, item) in items.iter().enumerate() {
            let frame = {
                let mut interp = self.interp();
                interp.bind_new_frame(&pattern, item.clone(), r.nslots)?
            };
            let mut layer = HashMap::new();
            let mut shown = Vec::new();
            for (name, slot) in &r.top_names {
                if let Some(v) = frame.get(*slot) {
                    shown.push(format!("{name} = {}", shorten(&v.to_string(), 40)));
                    layer.insert(name.clone(), v.clone());
                }
            }
            let bindings = shown.join(", ");
            self.queue(
                format!("{text}: pass {} of {n}, {bindings}", k + 1),
                st.line,
            );
            self.scopes.layers.push(layer);
            let res = self.render(body);
            self.scopes.layers.pop();
            res.map_err(|mut e| {
                e.template.push(format!(
                    "for pass {} of {n} ({bindings}), {}:{}",
                    k + 1,
                    self.src.name,
                    st.first_line
                ));
                e
            })?;
        }
        self.queue("end for".into(), end.line);
        Ok(())
    }

    /// `include value`: render each file and write it here.
    fn include(&mut self, st: &Stmt) -> Result<()> {
        let e = self.header(st)?;
        let span = e.span;
        let paths: Vec<Arc<str>> = match self.eval_expr(e, false)? {
            Value::Str(s) => vec![s],
            Value::Array(a) => a
                .iter()
                .map(|v| match v {
                    Value::Str(s) => Ok(s.clone()),
                    v => Err(Error::new(
                        code::TYPE_OPERAND,
                        format!(
                            "include needs strings, but the array holds {}",
                            v.type_name()
                        ),
                    )
                    .at(self.src, span)),
                })
                .collect::<Result<_>>()?,
            v => {
                return Err(Error::new(
                    code::TYPE_OPERAND,
                    format!(
                        "include needs a string or an array of strings, not {}",
                        v.type_name()
                    ),
                )
                .at(self.src, span));
            }
        };
        let Some(root) = self.scopes.base.file_root().map(Path::to_path_buf) else {
            return Err(
                Error::new(code::IO_DISABLED, "include needs file access, which is off")
                    .hint("the program using rex turns it on with Env::set_file_root")
                    .at(self.src, span),
            );
        };
        let text = self.stmt_text(st);
        let here = (self.src.name.clone(), st.first_line);
        let here_text = format!("{}:{}", here.0, here.1);
        if paths.is_empty() {
            self.queue(format!("{text}: no files"), st.line);
        } else {
            self.queue(text, st.line);
        }
        let mut chain = vec![here];
        chain.extend(self.chain.iter().cloned());
        let from = chain
            .iter()
            .map(|(f, l)| format!("{f}:{l}"))
            .collect::<Vec<_>>()
            .join(" ← ");
        for p in paths {
            let limit = self.scopes.base.limits().include_depth;
            if chain.len() > limit as usize {
                return Err(Error::new(
                    code::LIMIT_INCLUDE,
                    format!("includes are nested more than {limit} deep"),
                )
                .at(self.src, span));
            }
            let full = root.join(&*p);
            let id = identity(&full);
            if self.shared.open.contains(&id) {
                return Err(Error::new(
                    code::TEMPLATE_INCLUDE_CYCLE,
                    format!("{p} includes itself (it is already being rendered)"),
                )
                .at(self.src, span));
            }
            let body = match fs::read_to_string(&full) {
                Ok(t) => t,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    return Err(Error::new(
                        code::TEMPLATE_INCLUDE_MISSING,
                        format!("cannot include {p}: there is no such file"),
                    )
                    .hint("to include a file only if it exists, use glob(\"path\")")
                    .at(self.src, span));
                }
                Err(e) => {
                    return Err(
                        Error::new(code::IO_READ, format!("cannot include {p}: {e}"))
                            .at(self.src, span),
                    );
                }
            };
            self.shared.included.push(p.to_string());
            self.pending.push(Marker {
                text: format!("begin {p}, included from {from}"),
                home: st.line,
                target: Some((p.to_string(), 1)),
            });
            self.flush(None);
            let child_src = Source::new(p.to_string(), body);
            let child_env = self.scopes.base.include_env(&p);
            self.shared.open.push(id);
            let r = render_file(&child_env, &child_src, chain.clone(), self.shared);
            self.shared.open.pop();
            let out = r.map_err(|e| match e.location {
                Some(mut loc) => {
                    loc.included_from.push(here_text.clone());
                    Error {
                        location: Some(loc),
                        ..e
                    }
                }
                None => e.at(self.src, span),
            })?;
            self.out.push_str(&out);
            self.mapped = None;
            self.line = LineState::Fresh;
            self.queue(format!("end {p}"), st.line);
        }
        self.guard = Some(Guard::AfterInclude(here_text));
        Ok(())
    }
}

fn render_err(msg: impl Into<String>) -> Error {
    Error::new(code::TEMPLATE_RENDER, msg)
}

/// Escape text for a TOML basic string (without the quotes).
fn toml_escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
}

fn toml_key(k: &str, out: &mut String) {
    if !k.is_empty()
        && k.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        out.push_str(k);
    } else {
        out.push('"');
        toml_escape(k, out);
        out.push('"');
    }
}

/// Write a value as a TOML value.
fn toml_value(v: &Value, out: &mut String) -> Result<()> {
    match v {
        Value::Null => {
            return Err(render_err("TOML has no null"));
        }
        Value::Func(_) => return Err(render_err("a function cannot be written to TOML")),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => out.push_str(&i.to_string()),
        Value::Float(f) => out.push_str(&format_float(*f)),
        Value::Str(s) => {
            out.push('"');
            toml_escape(s, out);
            out.push('"');
        }
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                toml_value(x, out)?;
            }
            out.push(']');
        }
        Value::Object(o) => {
            if o.is_empty() {
                out.push_str("{}");
                return Ok(());
            }
            out.push_str("{ ");
            for (i, (k, x)) in o.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                toml_key(k, out);
                out.push_str(" = ");
                toml_value(x, out)?;
            }
            out.push_str(" }");
        }
    }
    Ok(())
}

fn scalar_text(v: &Value) -> Result<String> {
    Ok(match v {
        Value::Str(s) => s.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => format_float(*f),
        Value::Bool(b) => b.to_string(),
        v => {
            return Err(render_err(format!(
                "inside a TOML string, the value must be a string, number, or bool, not {}",
                v.type_name()
            )));
        }
    })
}

/// Render a substitution's value for its context.
fn render_value(v: &Value, ctx: Ctx) -> Result<String> {
    let mut out = String::new();
    match ctx {
        Ctx::Value => toml_value(v, &mut out)?,
        Ctx::Key => match v {
            Value::Str(s) => toml_key(s, &mut out),
            v => {
                return Err(render_err(format!(
                    "a TOML key must be a string, not {}",
                    v.type_name()
                ))
                .hint("convert it with str()"));
            }
        },
        Ctx::Basic => toml_escape(&scalar_text(v)?, &mut out),
        Ctx::Literal => {
            let s = scalar_text(v)?;
            if let Some(c) = s
                .chars()
                .find(|&c| c == '\'' || ((c as u32) < 0x20 && c != '\t') || c == '\u{7f}')
            {
                let what = if c == '\'' {
                    "a `'`".to_string()
                } else if c == '\n' {
                    "a line break".to_string()
                } else {
                    format!("the control character U+{:04X}", c as u32)
                };
                return Err(render_err(format!(
                    "a literal TOML string ('...') cannot hold {what}"
                ))
                .hint("use a basic string (\"...\") instead"));
            }
            out.push_str(&s);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(text: &str) -> String {
        let src = Source::new("core/cfg/t.toml", text);
        match render_toml(&Env::new(), &src) {
            Ok(s) => s,
            Err(e) => panic!("{e}"),
        }
    }

    fn render_err(text: &str) -> Error {
        let src = Source::new("core/cfg/t.toml", text);
        render_toml(&Env::new(), &src).unwrap_err()
    }

    #[test]
    fn plain_toml_is_unchanged() {
        let t = "# c {{ not evaluated }}\n[a]\nx = \"s\" # c\ny = [1, {a = 1}]\n[[b]]\nz = '''\nq\n'''\n";
        assert_eq!(render(t), t);
    }

    #[test]
    fn substitutions() {
        let t = concat!(
            "port  = {{ 8080 + 1 }}\n",
            "hosts = {{ split(\"a,b\", \",\") }}\n",
            "db    = {{ {\"host\": \"x\", \"port\": 5432, \"a b\": 1} }}\n",
            "f     = {{ [1.5, nan, -inf, 3.0] }}\n",
            "s     = {{ \"a\\\"b\\nc\" }}\n",
            "{{ \"key-\" + \"W1\" }} = 1\n",
            "{{ \"a b\" }} = 2\n",
            "path  = \"{{ \"C:\\\\x\" }}/log\"\n",
            "lit   = 'x-{{ 5 }}'\n",
            "t     = { {{ \"k\" }} = {{ 1 }} }\n",
            "[{{ \"sec\" + \"tion\" }}]\n",
            "brace = \"{{ \"{{\" }}\"\n",
        );
        assert_eq!(
            render(t),
            concat!(
                "port  = 8081\n",
                "hosts = [\"a\", \"b\"]\n",
                "db    = { host = \"x\", port = 5432, \"a b\" = 1 }\n",
                "f     = [1.5, nan, -inf, 3.0]\n",
                "s     = \"a\\\"b\\nc\"\n",
                "key-W1 = 1\n",
                "\"a b\" = 2\n",
                "path  = \"C:\\\\x/log\"\n",
                "lit   = 'x-5'\n",
                "t     = { k = 1 }\n",
                "[section]\n",
                "brace = \"{{\"\n",
            )
        );
    }

    #[test]
    fn multi_line_substitution_keeps_line_numbers() {
        let t = "a = {{ [\n  1,\n  2] }} # c\nb = 1\n";
        assert_eq!(render(t), "a = [1, 2] # c\n\n\nb = 1\n");
    }

    #[test]
    fn blocks_and_scope() {
        let t = "{%\n  const base = 8080;\n  const port = fn(n) { base + n };\n%}\nport = {{ port(1) }}\n{% const x = 1 %}\nx = {{ const x = 2; x }}\n";
        assert_eq!(render(t), "\n\n\n\nport = 8081\n\nx = 2\n");
        let e = render_err("{% const a = 1 %}\n{% const a = 2 %}\n");
        assert_eq!(e.code, "rex.name.duplicate");
    }

    #[test]
    fn if_tags() {
        let t =
            "{% if 1 > 2 %}\na = 1\n{% elif true %}\nb = 2\n{% else %}\nc = 3\n{% end %}\nd = 4\n";
        let out = render(t);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 8);
        assert!(lines[0].starts_with("#@ if 1 > 2 → false"), "{out}");
        assert!(lines[0].ends_with("[core/cfg/t.toml:2]"), "{out}");
        assert_eq!(lines[1], "");
        assert!(lines[2].starts_with("#@ elif true → true"), "{out}");
        assert_eq!(lines[3], "b = 2");
        assert!(lines[4].starts_with("#@ else → skipped"), "{out}");
        assert_eq!(lines[5], "");
        assert!(lines[6].starts_with("#@ end if"), "{out}");
        assert!(lines[6].ends_with("[core/cfg/t.toml:8]"), "{out}");
        assert_eq!(lines[7], "d = 4");
    }

    #[test]
    fn for_tags() {
        let t = concat!(
            "{% const workers = [\"W1\", \"W2\"] %}\n",
            "{% for [i, name] in enumerate(workers) %}\n",
            "[[service]]\n",
            "name = \"{{ name }}\"\n",
            "port = {{ 8080 + i }}\n",
            "{% end %}\n",
            "{% for x in [] %}\n",
            "never = 1\n",
            "{% end %}\n",
            "last = true\n",
        );
        let out = render(t);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], "");
        assert!(
            lines[1].starts_with(
                "#@ for [i, name] in enumerate(workers): pass 1 of 2, i = 0, name = \"W1\""
            ),
            "{out}"
        );
        assert!(lines[1].ends_with("[core/cfg/t.toml:3]"), "{out}");
        assert_eq!(
            &lines[2..5],
            ["[[service]]", "name = \"W1\"", "port = 8080"]
        );
        assert!(lines[5].contains("pass 2 of 2"), "{out}");
        assert_eq!(
            &lines[6..9],
            ["[[service]]", "name = \"W2\"", "port = 8081"]
        );
        assert!(
            lines[9].starts_with("#@ end for") && lines[9].ends_with(":7]"),
            "{out}"
        );
        assert_eq!(&lines[10..12], ["", ""]);
        assert!(
            lines[12].starts_with("#@ for x in []: no passes") && lines[12].ends_with(":10]"),
            "{out}"
        );
        assert_eq!(lines[13], "last = true");
    }

    #[test]
    fn errors() {
        let cases = [
            ("a = {{ 1", "rex.template.syntax"),
            ("{% if true %}\na = 1\n", "rex.template.syntax"),
            ("{% end %}\n", "rex.template.syntax"),
            (
                "{% if true %}\n{% else %}\n{% elif true %}\n{% end %}\n",
                "rex.template.syntax",
            ),
            ("{% const a = 1 %} x\n", "rex.template.syntax"),
            ("a = {{ null }}\n", "rex.template.render"),
            ("a = \"{{ [1] }}\"\n", "rex.template.render"),
            ("a = '{{ \"it's\" }}'\n", "rex.template.render"),
            ("a = \"{{ 1 +\n 2 }}\"\n", "rex.template.render"),
            ("{{ 1 }} = 2\n", "rex.template.render"),
            ("{% if 1 %}\n{% end %}\n", "rex.type.condition"),
            ("a = {{ nope }}\n", "rex.name.unknown"),
        ];
        for (t, want) in cases {
            assert_eq!(render_err(t).code, want, "{t}");
        }
    }

    #[test]
    fn nested_tags_and_scopes() {
        let t = concat!(
            "{% for n in [1, 2, 3] %}\n",
            "{% const sq = n * n %}\n",
            "{% if sq > 3 %}\n",
            "big = {{ sq }}\n",
            "{% else %}\n",
            "small = {{ sq }}\n",
            "{% end %}\n",
            "{% end %}\n",
            "{% if true %}\n",
            "{% const inner = 1 %}\n",
            "{% end %}\n",
            "after = {{ inner ?? 0 }}\n",
        );
        let e = render_err(t);
        assert_eq!(e.code, "rex.name.unknown", "names in a branch stay in it");

        let t = t.replace("after = {{ inner ?? 0 }}\n", "after = 1\n");
        let out = render(&t);
        let body: Vec<&str> = out
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with("#@"))
            .collect();
        assert_eq!(body, ["small = 1", "big = 4", "big = 9", "after = 1"]);
        assert!(out.contains("#@ else → taken"), "{out}");
    }

    #[test]
    fn multi_line_tags_keep_line_numbers() {
        let t = "{% if [\n  1,\n] == [1] %}\nx = 1\n{% end %}\ny = 2\n";
        let out = render(t);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 6);
        assert_eq!(&lines[..2], ["", ""]);
        assert!(lines[2].starts_with("#@ if [ 1, ] == [1] → true"), "{out}");
        assert!(lines[2].ends_with("[core/cfg/t.toml:4]"), "{out}");
        assert_eq!(lines[3], "x = 1");
        assert!(lines[4].starts_with("#@ end if"), "{out}");
        assert_eq!(lines[5], "y = 2");
    }

    #[test]
    fn error_text_names_the_pass() {
        let t = "{% for n in [1] %}\nx = {{ n + \"a\" }}\n{% end %}\n";
        let text = render_err(t).to_string();
        assert!(text.contains("--> core/cfg/t.toml:2:8"), "{text}");
        assert!(
            text.contains("= in for pass 1 of 1 (n = 1), core/cfg/t.toml:1"),
            "{text}"
        );
    }

    #[test]
    fn errors_name_the_loop_pass() {
        let t = "{% for n in [1, 2] %}\nx = {{ \"a\" + (n == 2 ? 1 : \"b\") }}\n{% end %}\n";
        let e = render_err(t);
        assert_eq!(e.code, "rex.type.operand");
        let loc = e.location.as_ref().unwrap();
        assert_eq!((loc.line, loc.column), (2, 8));
        assert_eq!(
            e.template,
            vec!["for pass 2 of 2 (n = 2), core/cfg/t.toml:1"]
        );
    }
}

#[cfg(test)]
mod include_tests {
    use super::*;
    use std::fs;

    /// A file root holding `files` (path, text).
    fn root(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (p, t) in files {
            let path = dir.path().join(p);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, t).unwrap();
        }
        dir
    }

    fn env(dir: &tempfile::TempDir) -> Env {
        let mut env = Env::new();
        env.set_file_root(Some(dir.path().to_path_buf()));
        env
    }

    fn render_in(dir: &tempfile::TempDir, name: &str) -> Result<Rendered> {
        let text = fs::read_to_string(dir.path().join(name)).unwrap();
        render_toml_full(&env(dir), &Source::new(name, text))
    }

    fn code_of(dir: &tempfile::TempDir, name: &str) -> String {
        render_in(dir, name).unwrap_err().code.to_string()
    }

    const PKG_A: &str = "[[job]]\nname = \"A\"\n";
    const PKG_B: &str = "[[job]]\nname = \"B\"\n";

    fn body(out: &str) -> Vec<&str> {
        out.lines()
            .filter(|l| !l.is_empty() && !l.starts_with("#@"))
            .collect()
    }

    #[test]
    fn statements_in_one_block() {
        let dir = root(&[
            (
                "core/cfg/t.toml",
                concat!(
                    "x = 1\n",
                    "{%\n",
                    "  const win = false;\n",
                    "  const pkgs = glob(\"*/include/t.toml\");\n",
                    "  if win\n",
                    "    include \"nope.toml\"\n",
                    "  end\n",
                    "  for p in pkgs\n",
                    "    include p\n",
                    "  end\n",
                    "%}\n",
                ),
            ),
            ("a/include/t.toml", PKG_A),
            ("b/include/t.toml", PKG_B),
        ]);
        let r = render_in(&dir, "core/cfg/t.toml").unwrap();
        assert_eq!(
            body(&r.text),
            [
                "x = 1",
                "[[job]]",
                "name = \"A\"",
                "[[job]]",
                "name = \"B\""
            ]
        );
        assert_eq!(r.included, ["a/include/t.toml", "b/include/t.toml"]);
        assert!(r.text.contains("#@ if win → false"), "{}", r.text);
    }

    #[test]
    fn statements_across_blocks() {
        let dir = root(&[(
            "core/cfg/t.toml",
            "{%\n  const on = true;\n  if on\n%}\na = 1\n{% else %}\nb = 2\n{% end %}\nc = 3\n",
        )]);
        let r = render_in(&dir, "core/cfg/t.toml").unwrap();
        assert_eq!(body(&r.text), ["a = 1", "c = 3"]);
        let lines: Vec<&str> = r.text.lines().collect();
        assert_eq!(lines[4], "a = 1", "line numbers are kept:\n{}", r.text);
        assert_eq!(lines[8], "c = 3", "{}", r.text);
    }

    #[test]
    fn include_values() {
        let dir = root(&[
            ("core/cfg/one.toml", "{% include \"a/include/t.toml\" %}\n"),
            (
                "core/cfg/many.toml",
                "{% include [\"a/include/t.toml\", \"b/include/t.toml\"] %}\n",
            ),
            ("core/cfg/none.toml", "a = 1\n{% include [] %}\n"),
            (
                "core/cfg/dotdot.toml",
                "{% include \"core/../a/include/t.toml\" %}\n",
            ),
            ("core/cfg/missing.toml", "{% include \"nope.toml\" %}\n"),
            ("core/cfg/int.toml", "{% include 1 %}\n"),
            (
                "core/cfg/array.toml",
                "{% include [\"a/include/t.toml\", 1] %}\n",
            ),
            (
                "core/cfg/skipped.toml",
                "{% if false %}\n{% include \"nope.toml\" %}\n{% end %}\n",
            ),
            ("a/include/t.toml", PKG_A),
            ("b/include/t.toml", PKG_B),
        ]);
        let r = render_in(&dir, "core/cfg/one.toml").unwrap();
        assert_eq!(body(&r.text), ["[[job]]", "name = \"A\""]);
        let r = render_in(&dir, "core/cfg/many.toml").unwrap();
        assert_eq!(r.included, ["a/include/t.toml", "b/include/t.toml"]);
        let r = render_in(&dir, "core/cfg/none.toml").unwrap();
        assert!(r.text.contains("#@ include []: no files"), "{}", r.text);
        assert!(r.included.is_empty());
        let r = render_in(&dir, "core/cfg/dotdot.toml").unwrap();
        assert_eq!(body(&r.text), ["[[job]]", "name = \"A\""]);
        assert_eq!(
            code_of(&dir, "core/cfg/missing.toml"),
            "rex.template.include_missing"
        );
        assert_eq!(code_of(&dir, "core/cfg/int.toml"), "rex.type.operand");
        assert_eq!(code_of(&dir, "core/cfg/array.toml"), "rex.type.operand");
        assert!(render_in(&dir, "core/cfg/skipped.toml").is_ok());

        let abs = dir.path().join("a/include/t.toml");
        let text = format!("{{% include {:?} %}}\n", abs.to_string_lossy());
        let r = render_toml_full(&env(&dir), &Source::new("core/cfg/x.toml", text)).unwrap();
        assert_eq!(body(&r.text), ["[[job]]", "name = \"A\""]);
    }

    #[test]
    fn file_access_is_off_by_default() {
        for t in ["{% include \"a.toml\" %}\n", "a = {{ glob(\"*\") }}\n"] {
            let e = render_toml(&Env::new(), &Source::new("t.toml", t)).unwrap_err();
            assert_eq!(e.code, "rex.io.disabled", "{t}");
        }
    }

    #[test]
    fn cycles_and_depth() {
        let dir = root(&[
            ("a.toml", "{% include \"b.toml\" %}\n"),
            ("b.toml", "{% include \"a.toml\" %}\n"),
            ("self.toml", "{% include \"self.toml\" %}\n"),
            ("d1.toml", "{% include \"d2.toml\" %}\n"),
            ("d2.toml", "{% include \"d3.toml\" %}\n"),
            ("d3.toml", "[t]\n"),
        ]);
        assert_eq!(code_of(&dir, "a.toml"), "rex.template.include_cycle");
        assert_eq!(code_of(&dir, "self.toml"), "rex.template.include_cycle");
        assert!(render_in(&dir, "d1.toml").is_ok());
        let mut e = env(&dir);
        e.limits_mut().include_depth = 1;
        let text = fs::read_to_string(dir.path().join("d1.toml")).unwrap();
        let err = render_toml(&e, &Source::new("d1.toml", text)).unwrap_err();
        assert_eq!(err.code, "rex.limit.include");
    }

    #[test]
    fn included_files_have_their_own_scope() {
        let dir = root(&[
            ("p.toml", "{% const x = 1 %}\n{% include \"c.toml\" %}\n"),
            ("c.toml", "[t]\nx = {{ x }}\n"),
            ("q.toml", "{% include \"d.toml\" %}\n[u]\ny = {{ y }}\n"),
            ("d.toml", "{% const y = 1 %}\n[t]\n"),
            ("r.toml", "{% include \"e.toml\" %}\n"),
            ("e.toml", "[t]\nwho = {{ who }}\n"),
        ]);
        assert_eq!(code_of(&dir, "p.toml"), "rex.name.unknown");
        assert_eq!(code_of(&dir, "q.toml"), "rex.name.unknown");
        let mut e = env(&dir);
        e.set("who", Value::from("parent"));
        e.set_include_env(|parent, path| {
            let mut e = parent.clone();
            e.set("who", Value::from(path));
            e
        });
        let text = fs::read_to_string(dir.path().join("r.toml")).unwrap();
        let out = render_toml(&e, &Source::new("r.toml", text)).unwrap();
        assert!(out.contains("who = \"e.toml\""), "{out}");
    }

    #[test]
    fn keys_after_an_include() {
        let dir = root(&[
            ("pkg.toml", PKG_A),
            ("empty.toml", ""),
            ("key.toml", "{% include \"empty.toml\" %}\nx = 1\n"),
            ("ok.toml", "{% include \"pkg.toml\" %}\n\n# c\n[t]\nx = 1\n"),
            (
                "subst.toml",
                "{% include \"pkg.toml\" %}\n{{ \"k\" }} = 1\n",
            ),
            (
                "branch.toml",
                "{% include \"pkg.toml\" %}\n{% if true %}\nx = 1\n{% end %}\n",
            ),
            ("start.toml", "{% include \"bad.toml\" %}\n"),
            ("bad.toml", "# c\nversion = 1\n[[job]]\n"),
            ("startsubst.toml", "{% include \"badsubst.toml\" %}\n"),
            ("badsubst.toml", "{{ \"k\" }} = 1\n"),
        ]);
        for f in [
            "key.toml",
            "subst.toml",
            "branch.toml",
            "start.toml",
            "startsubst.toml",
        ] {
            assert_eq!(code_of(&dir, f), "rex.template.after_include", "{f}");
        }
        assert!(render_in(&dir, "ok.toml").is_ok());
        let e = render_in(&dir, "key.toml").unwrap_err();
        let loc = e.location.as_ref().unwrap();
        assert_eq!((loc.source.as_str(), loc.line), ("key.toml", 2));
        let e = render_in(&dir, "start.toml").unwrap_err();
        let loc = e.location.as_ref().unwrap();
        assert_eq!((loc.source.as_str(), loc.line), ("bad.toml", 2));
        assert_eq!(loc.included_from, ["start.toml:1"]);
    }

    #[test]
    fn markers_and_chains() {
        let dir = root(&[
            ("core/cfg/t.toml", "[a]\n{% include \"foo/inc.toml\" %}\n"),
            (
                "foo/inc.toml",
                "[[job]]\nname = \"FOO\"\n{% include \"foo/extra.toml\" %}\n",
            ),
            ("foo/extra.toml", "[[job]]\nname = {{ 1 + \"x\" }}\n"),
        ]);
        let e = render_in(&dir, "core/cfg/t.toml").unwrap_err();
        assert_eq!(e.code, "rex.type.operand");
        assert_eq!(e.location.as_ref().unwrap().source, "foo/extra.toml");
        assert_eq!(
            e.location.as_ref().unwrap().included_from,
            ["foo/inc.toml:3", "core/cfg/t.toml:2"]
        );
        let text = e.to_string();
        assert!(
            text.contains(
                "\n  = included from foo/inc.toml:3\n  = included from core/cfg/t.toml:2"
            ),
            "{text}"
        );

        fs::write(dir.path().join("foo/extra.toml"), "[[job]]\nname = \"X\"\n").unwrap();
        let out = render_in(&dir, "core/cfg/t.toml").unwrap().text;
        let lines: Vec<&str> = out.lines().collect();
        let marker = |prefix: &str, target: &str| {
            assert!(
                lines
                    .iter()
                    .any(|l| l.starts_with(prefix) && l.ends_with(target)),
                "{prefix} ... {target}\n{out}"
            )
        };
        marker(
            "#@ begin foo/inc.toml, included from core/cfg/t.toml:2 ",
            "[foo/inc.toml:1]",
        );
        marker(
            "#@ begin foo/extra.toml, included from foo/inc.toml:3 ← core/cfg/t.toml:2 ",
            "[foo/extra.toml:1]",
        );
        marker("#@ end foo/extra.toml ", "[foo/inc.toml:4]");
        marker("#@ end foo/inc.toml ", "[core/cfg/t.toml:3]");
    }

    #[test]
    fn statement_syntax() {
        let bad = |t: &str| render_toml(&Env::new(), &Source::new("t.toml", t)).unwrap_err();
        let e = bad("{%\n  const a = 1\n  if true\n  end\n%}\n");
        assert_eq!(e.code, "rex.syntax.token");
        assert!(
            e.message.contains("missing `;` before `if`"),
            "{}",
            e.message
        );
        // A header ends at the end of its line, except inside brackets.
        let e = bad("{% if true\n  && false %}\n{% end %}\n");
        assert_eq!(e.code, "rex.syntax.token");
        let ok = "{% if [\n  true,\n][0] %}\nx = 1\n{% end %}\n";
        assert!(render_toml(&Env::new(), &Source::new("t.toml", ok)).is_ok());
        assert_eq!(bad("{% const include = 1 %}\n").code, "rex.syntax.reserved");
        assert_eq!(bad("x = {{ include }}\n").code, "rex.syntax.token");
        assert_eq!(bad("{% if %}\n{% end %}\n").code, "rex.syntax.token");
        assert_eq!(bad("{% include %}\n").code, "rex.syntax.token");
        assert_eq!(bad("{% for x in [1]\n%}\n").code, "rex.template.syntax");
    }
}
