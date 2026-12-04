//! TOML templates: `{{ }}` substitutions, `{% %}` blocks, and `if`/`for`
//! tags, with `#@` line markers. See "TOML templates" in `docs/rex.md`.
//!
//! Rendering keeps every output line on its source line's number, except
//! inside `for` loops; the `#@` markers on tag lines say which source line
//! the next output line comes from.

use std::collections::HashMap;
use std::sync::Arc;

use super::Env;
use super::error::{Error, Result, code};
use super::eval::{self, Globals, Interp};
use super::parse::{Directive, End, Parser};
use super::resolve::{self, Names};
use super::source::{Source, Span};
use super::value::{Value, format_float};

/// Render a TOML template. Markers name `source.name`.
pub fn render_toml(env: &Env, source: &Arc<Source>) -> Result<String> {
    eval::run(|| {
        let items = scan(env, source)?;
        let nodes = build(source, items)?;
        let mut r = Renderer {
            src: source,
            scopes: Scopes {
                base: env,
                layers: vec![HashMap::new()],
            },
            out: String::new(),
            pending_newlines: 0,
            context: Vec::new(),
        };
        r.render(&nodes)?;
        r.flush_pending();
        Ok(r.out)
    })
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

#[derive(Debug)]
enum TagKind {
    Block,
    If,
    Elif,
    Else,
    For,
    End,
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
    /// A whole-line `{% ... %}`.
    Tag {
        kind: TagKind,
        /// Offset after `{%`.
        expr: usize,
        /// The `{%` .. `%}` span, for messages and markers.
        span: Span,
        /// Source lines (1-based) the tag occupies.
        first_line: usize,
        last_line: usize,
    },
}

fn syntax(src: &Arc<Source>, msg: impl Into<String>, span: Span) -> Error {
    Error::new(code::TEMPLATE_SYNTAX, msg).at(src, span)
}

/// Phase 1: split the file into text, substitutions, and tags.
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
                let (d, after) = Parser::new(src, j + 2, n, max)?.directive()?;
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
                let kind = match d {
                    Directive::Block(_) => TagKind::Block,
                    Directive::If(_) => TagKind::If,
                    Directive::Elif(_) => TagKind::Elif,
                    Directive::Else => TagKind::Else,
                    Directive::For(..) => TagKind::For,
                    Directive::End => TagKind::End,
                };
                items.push(Item::Tag {
                    kind,
                    expr: j + 2,
                    span: Span::new(j, after),
                    first_line: src.line_col(j).0,
                    last_line: src.line_col(after.saturating_sub(1)).0,
                });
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
struct TagRef {
    expr: usize,
    span: Span,
    first_line: usize,
    last_line: usize,
}

#[derive(Debug)]
enum Node {
    Text(usize, usize),
    Subst {
        expr: usize,
        ctx: Ctx,
        lines: usize,
    },
    Block(TagRef),
    If {
        branches: Vec<(TagRef, Vec<Node>)>,
        else_: Option<(TagRef, Vec<Node>)>,
        end: TagRef,
    },
    For {
        tag: TagRef,
        body: Vec<Node>,
        end: TagRef,
    },
}

/// Phase 2: nest the items into `if` and `for` nodes.
fn build(src: &Arc<Source>, items: Vec<Item>) -> Result<Vec<Node>> {
    enum Open {
        If {
            branches: Vec<(TagRef, Vec<Node>)>,
            else_: Option<(TagRef, Vec<Node>)>,
        },
        For(TagRef),
    }
    let mut stack: Vec<(Open, Vec<Node>)> = Vec::new();
    let mut top: Vec<Node> = Vec::new();
    for item in items {
        let current = match stack.last_mut() {
            Some((_, nodes)) => nodes,
            None => &mut top,
        };
        match item {
            Item::Text(a, b) => current.push(Node::Text(a, b)),
            Item::Subst {
                expr, ctx, lines, ..
            } => current.push(Node::Subst { expr, ctx, lines }),
            Item::Tag {
                kind,
                expr,
                span,
                first_line,
                last_line,
            } => {
                let tag = TagRef {
                    expr,
                    span,
                    first_line,
                    last_line,
                };
                match kind {
                    TagKind::Block => current.push(Node::Block(tag)),
                    TagKind::If => stack.push((
                        Open::If {
                            branches: vec![(tag, Vec::new())],
                            else_: None,
                        },
                        Vec::new(),
                    )),
                    TagKind::For => stack.push((Open::For(tag), Vec::new())),
                    TagKind::Elif | TagKind::Else => {
                        let Some((Open::If { branches, else_ }, nodes)) = stack.last_mut() else {
                            return Err(syntax(src, "this tag has no {% if %} to belong to", span));
                        };
                        if else_.is_some() {
                            return Err(syntax(
                                src,
                                "nothing may follow {% else %} but {% end %}",
                                span,
                            ));
                        }
                        let body = std::mem::take(nodes);
                        if let Some(target) = else_.as_mut() {
                            target.1 = body;
                        } else {
                            branches.last_mut().unwrap().1 = body;
                        }
                        if let TagKind::Elif = kind {
                            branches.push((tag, Vec::new()));
                        } else {
                            *else_ = Some((tag, Vec::new()));
                        }
                    }
                    TagKind::End => {
                        let Some((open, nodes)) = stack.pop() else {
                            return Err(syntax(src, "this {% end %} has nothing to end", span));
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
                                    end: tag,
                                }
                            }
                            Open::For(t) => Node::For {
                                tag: t,
                                body: nodes,
                                end: tag,
                            },
                        };
                        match stack.last_mut() {
                            Some((_, nodes)) => nodes.push(node),
                            None => top.push(node),
                        }
                    }
                }
            }
        }
    }
    if let Some((open, _)) = stack.pop() {
        let span = match &open {
            Open::If { branches, .. } => branches[0].0.span,
            Open::For(t) => t.span,
        };
        return Err(syntax(src, "this tag is never closed with {% end %}", span));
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

    fn is_defined_here(&self, name: &str) -> bool {
        self.layers.last().is_some_and(|l| l.contains_key(name))
    }
}

struct Renderer<'a> {
    src: &'a Arc<Source>,
    scopes: Scopes<'a>,
    out: String,
    pending_newlines: usize,
    context: Vec<String>,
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
    fn with_context(&self, mut e: Error) -> Error {
        for c in self.context.iter().rev() {
            e.template.push(c.clone());
        }
        e
    }

    fn push_text(&mut self, s: &str) {
        if self.pending_newlines == 0 {
            self.out.push_str(s);
            return;
        }
        match s.find('\n') {
            Some(i) => {
                self.out.push_str(&s[..=i]);
                for _ in 0..self.pending_newlines {
                    self.out.push('\n');
                }
                self.pending_newlines = 0;
                self.out.push_str(&s[i + 1..]);
            }
            None => self.out.push_str(s),
        }
    }

    fn flush_pending(&mut self) {
        if self.pending_newlines > 0 {
            if !self.out.ends_with('\n') && !self.out.is_empty() {
                self.out.push('\n');
            }
            for _ in 0..self.pending_newlines {
                self.out.push('\n');
            }
            self.pending_newlines = 0;
        }
    }

    fn blank_lines(&mut self, n: usize) {
        for _ in 0..n {
            self.push_text("\n");
        }
    }

    fn marker(&mut self, text: &str, next_line: usize) {
        let body = format!("#@ {text}");
        let line = format!("{body:<52} [{}:{next_line}]\n", self.src.name);
        self.push_text(&line);
    }

    /// The source text of a tag's expression, for a marker.
    fn tag_text(&self, t: &TagRef) -> String {
        let inner = &self.src.text[t.expr..t.span.end.saturating_sub(2)];
        shorten(inner.trim(), 60)
    }

    fn interp(&self) -> Interp<'_> {
        Interp::new(&self.scopes, *self.scopes.base.limits(), self.src.clone())
    }

    /// Evaluate a directive's expression (re-parsed for this scope).
    fn directive(&mut self, t: &TagRef) -> Result<Directive> {
        let max = self.scopes.base.limits().nesting;
        Ok(Parser::new(self.src, t.expr, self.src.text.len(), max)?
            .directive()?
            .0)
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

    fn condition(&mut self, t: &TagRef) -> Result<bool> {
        let e = match self.directive(t)? {
            Directive::If(e) | Directive::Elif(e) => e,
            _ => unreachable!("an if or elif tag"),
        };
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
            self.render_node(node).map_err(|e| self.with_context(e))?;
        }
        Ok(())
    }

    fn render_node(&mut self, node: &Node) -> Result<()> {
        match node {
            Node::Text(a, b) => {
                let s = self.src.text[*a..*b].to_string();
                self.push_text(&s);
            }
            Node::Subst { expr, ctx, lines } => {
                let max = self.scopes.base.limits().nesting;
                let (e, _) =
                    Parser::new(self.src, *expr, self.src.text.len(), max)?.program(End::Braces)?;
                let span = Span::new(expr - 2, expr - 2).to(e.span);
                let v = self.eval_expr(e, false)?;
                let s = render_value(&v, *ctx).map_err(|e| e.at(self.src, span))?;
                self.push_text(&s);
                self.pending_newlines += lines;
            }
            Node::Block(t) => {
                let e = match self.directive(t)? {
                    Directive::Block(e) => e,
                    _ => unreachable!("a block"),
                };
                self.eval_expr(e, true)?;
                self.blank_lines(t.last_line - t.first_line + 1);
            }
            Node::If {
                branches,
                else_,
                end,
            } => {
                let mut taken = false;
                for (tag, body) in branches {
                    let text = self.tag_text(tag);
                    let word = text.split(' ').next().unwrap_or("if").to_string();
                    if taken {
                        self.marker(&format!("{text} → skipped"), tag.last_line + 1);
                        self.blank_lines(tag.last_line - tag.first_line);
                        self.skip(body);
                        continue;
                    }
                    let cond = self.condition(tag)?;
                    self.marker(&format!("{text} → {cond}"), tag.last_line + 1);
                    self.blank_lines(tag.last_line - tag.first_line);
                    if cond {
                        taken = true;
                        self.scoped(
                            format!("{word} at {}:{}", self.src.name, tag.first_line),
                            body,
                        )?;
                    } else {
                        self.skip(body);
                    }
                }
                if let Some((tag, body)) = else_ {
                    let what = if taken { "skipped" } else { "taken" };
                    self.marker(&format!("else → {what}"), tag.last_line + 1);
                    self.blank_lines(tag.last_line - tag.first_line);
                    if taken {
                        self.skip(body);
                    } else {
                        self.scoped(
                            format!("else at {}:{}", self.src.name, tag.first_line),
                            body,
                        )?;
                    }
                }
                self.marker("end if", end.last_line + 1);
                self.blank_lines(end.last_line - end.first_line);
            }
            Node::For { tag, body, end } => self.render_for(tag, body, end)?,
        }
        Ok(())
    }

    /// Render a body in a scope of its own.
    fn scoped(&mut self, context: String, body: &[Node]) -> Result<()> {
        self.scopes.layers.push(HashMap::new());
        self.context.push(context);
        let r = self.render(body);
        self.context.pop();
        self.scopes.layers.pop();
        r
    }

    /// Write blank lines for a skipped body, so later lines keep their
    /// numbers.
    fn skip(&mut self, body: &[Node]) {
        let mut lines = 0;
        count_lines(self.src, body, &mut lines);
        self.blank_lines(lines);
    }

    fn render_for(&mut self, tag: &TagRef, body: &[Node], end: &TagRef) -> Result<()> {
        let (mut pattern, e) = match self.directive(tag)? {
            Directive::For(p, e) => (p, e),
            _ => unreachable!("a for tag"),
        };
        let span = e.span;
        let text = self.tag_text(tag);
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
            self.marker(&format!("{text}: no passes"), end.last_line + 1);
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
            self.marker(
                &format!("{text}: pass {} of {n}, {bindings}", k + 1),
                tag.last_line + 1,
            );
            self.scopes.layers.push(layer);
            self.context.push(format!(
                "for pass {} of {n} ({bindings}), {}:{}",
                k + 1,
                self.src.name,
                tag.first_line
            ));
            let res = self.render(body);
            self.context.pop();
            self.scopes.layers.pop();
            res?;
        }
        self.marker("end for", end.last_line + 1);
        Ok(())
    }
}

fn count_lines(src: &Source, nodes: &[Node], lines: &mut usize) {
    for node in nodes {
        match node {
            Node::Text(a, b) => *lines += src.text[*a..*b].matches('\n').count(),
            Node::Subst { lines: l, .. } => *lines += l,
            Node::Block(t) => *lines += t.last_line - t.first_line + 1,
            Node::If {
                branches,
                else_,
                end,
            } => {
                for (t, body) in branches {
                    *lines += t.last_line - t.first_line + 1;
                    count_lines(src, body, lines);
                }
                if let Some((t, body)) = else_ {
                    *lines += t.last_line - t.first_line + 1;
                    count_lines(src, body, lines);
                }
                *lines += end.last_line - end.first_line + 1;
            }
            Node::For { tag, body, end } => {
                *lines += tag.last_line - tag.first_line + 1;
                count_lines(src, body, lines);
                *lines += end.last_line - end.first_line + 1;
            }
        }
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
        assert!(
            lines[10].starts_with("#@ for x in []: no passes") && lines[10].ends_with(":10]"),
            "{out}"
        );
        assert_eq!(lines[11], "last = true");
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
        assert!(lines[0].starts_with("#@ if [ 1, ] == [1] → true"), "{out}");
        assert!(lines[0].ends_with("[core/cfg/t.toml:4]"), "{out}");
        assert_eq!(&lines[3..], ["x = 1", lines[4], "y = 2"]);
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
