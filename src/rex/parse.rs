//! The parser: tokens to a syntax tree.

use std::collections::HashSet;
use std::sync::Arc;

use super::ast::*;
use super::error::{Error, Result, code};
use super::lex::{Lexer, P, Tok, Token};
use super::source::{Source, Span};
use super::value::Value;

/// What ends the text being parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The end of the text.
    Eof,
    /// `}}` (a template substitution).
    Braces,
    /// `%}` (a template block or tag).
    PercentBrace,
}

/// What an item of a template block (`{% ... %}`) is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StmtKind {
    /// rex expressions, separated by `;`.
    Exprs,
    /// `if value`
    If,
    /// `elif value`
    Elif,
    /// `else`
    Else,
    /// `for pattern in value`
    For,
    /// `end`
    End,
    /// `include value`
    Include,
}

impl StmtKind {
    /// The statement's word (`""` for expressions).
    pub fn word(self) -> &'static str {
        match self {
            StmtKind::Exprs => "",
            StmtKind::If => "if",
            StmtKind::Elif => "elif",
            StmtKind::Else => "else",
            StmtKind::For => "for",
            StmtKind::End => "end",
            StmtKind::Include => "include",
        }
    }
}

/// An item of a template block: a statement, or rex expressions.
#[derive(Debug, Clone, Copy)]
pub struct BlockItem {
    /// What it is.
    pub kind: StmtKind,
    /// The whole item, from its first token to its last.
    pub span: Span,
    /// The text after the statement's word (its header), or the
    /// expressions, as a byte range to parse again when it runs.
    pub body: (usize, usize),
}

/// Statement words: they start a statement in a template block.
const STATEMENT_WORDS: &[&str] = &["if", "elif", "else", "for", "end", "include"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Closer {
    End(End),
    RParen,
    RBrace,
}

/// The parser.
pub struct Parser<'a> {
    src: &'a Arc<Source>,
    lex: Lexer<'a>,
    tok: Token,
    prev_end: usize,
    depth: u32,
    max_depth: u32,
    end: usize,
}

impl<'a> Parser<'a> {
    /// A parser over `src.text[start..end]`.
    pub fn new(src: &'a Arc<Source>, start: usize, end: usize, max_depth: u32) -> Result<Self> {
        let mut lex = Lexer::new(&src.text, start, end);
        let tok = lex.next_token().map_err(|b| b.0.at(src, b.1))?;
        Ok(Parser {
            src,
            lex,
            tok,
            prev_end: start,
            depth: 0,
            max_depth,
            end,
        })
    }

    fn error(&self, c: &'static str, msg: impl Into<String>, span: Span) -> Error {
        Error::new(c, msg).at(self.src, span)
    }

    fn bump(&mut self) -> Result<Token> {
        let next = self.lex.next_token().map_err(|b| b.0.at(self.src, b.1))?;
        self.prev_end = self.tok.span.end;
        Ok(std::mem::replace(&mut self.tok, next))
    }

    fn at(&self, p: P) -> bool {
        self.tok.tok == Tok::P(p)
    }

    fn eat(&mut self, p: P) -> Result<bool> {
        if self.at(p) {
            self.bump()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn unexpected(&self, expected: &str) -> Error {
        let mut e = self.error(
            code::SYNTAX_TOKEN,
            format!("expected {expected}, found {}", self.tok.tok.describe()),
            self.tok.span,
        );
        if let Tok::Reserved(w) = self.tok.tok {
            e = self.reserved_error(w, self.tok.span);
        }
        e
    }

    fn reserved_error(&self, word: &str, span: Span) -> Error {
        let e = self.error(
            code::SYNTAX_RESERVED,
            format!("`{word}` is reserved for a later version of rex"),
            span,
        );
        match word {
            "let" | "var" => e.hint("define a name with const"),
            "and" => e.hint("use &&"),
            "or" => e.hint("use ||"),
            "not" => e.hint("use !"),
            "return" => e.hint("a function's value is its last expression"),
            "then" => e.hint("use c ? a : b"),
            _ => e,
        }
    }

    fn expect(&mut self, p: P) -> Result<Token> {
        if self.at(p) {
            self.bump()
        } else {
            Err(self.unexpected(&format!("`{}`", p.text())))
        }
    }

    fn enter(&mut self, span: Span) -> Result<()> {
        self.depth += 1;
        if self.depth > self.max_depth {
            return Err(self.error(
                code::LIMIT_NESTING,
                format!("expressions are nested more than {} deep", self.max_depth),
                span,
            ));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    /// Whether the current token closes what is being parsed.
    fn at_closer(&self, c: Closer) -> bool {
        match c {
            Closer::RParen => self.at(P::RParen),
            Closer::RBrace => self.at(P::RBrace),
            Closer::End(End::Eof) => self.tok.tok == Tok::Eof,
            Closer::End(End::PercentBrace) => self.at(P::PercentBrace),
            Closer::End(End::Braces) => {
                self.at(P::RBrace)
                    && self.tok.span.end < self.end
                    && self.src.text.as_bytes()[self.tok.span.end] == b'}'
            }
        }
    }

    fn closer_text(c: Closer) -> &'static str {
        match c {
            Closer::RParen => "`)`",
            Closer::RBrace => "`}`",
            Closer::End(End::Eof) => "the end",
            Closer::End(End::PercentBrace) => "`%}`",
            Closer::End(End::Braces) => "`}}`",
        }
    }

    /// Finish at `end`; returns the byte offset just after it.
    fn finish(&mut self, end: End) -> Result<usize> {
        if !self.at_closer(Closer::End(end)) {
            return Err(self.unexpected(Self::closer_text(Closer::End(end))));
        }
        Ok(match end {
            End::Eof => self.tok.span.end,
            End::PercentBrace => self.tok.span.end,
            End::Braces => self.tok.span.end + 1,
        })
    }

    /// Parse a whole program: a sequence followed by `end`. Returns the
    /// tree and the offset just after the end.
    pub fn program(mut self, end: End) -> Result<(Expr, usize)> {
        let e = self.sequence(Closer::End(end))?;
        let after = self.finish(end)?;
        Ok((e, after))
    }

    /// Parse a template block: the text after `{%`, up to and including
    /// `%}`. Returns its items and the offset just after `%}`.
    ///
    /// A statement's header (`if`, `elif`, `for`, `include`) ends at the
    /// end of its line, unless the line break is inside brackets, or at
    /// `%}`. Expressions end at `%}` or at a `;` followed by a statement
    /// word; a statement word right after an expression is an error.
    pub fn block(mut self) -> Result<(Vec<BlockItem>, usize)> {
        let mut items = Vec::new();
        while !self.at(P::PercentBrace) {
            if self.tok.tok == Tok::Eof {
                return Err(self.unexpected("`%}`"));
            }
            let start = self.tok.span.start;
            let kind = match self.tok.tok {
                Tok::Kw("if") => StmtKind::If,
                Tok::Kw("elif") => StmtKind::Elif,
                Tok::Kw("else") => StmtKind::Else,
                Tok::Kw("for") => StmtKind::For,
                Tok::Kw("end") => StmtKind::End,
                Tok::Kw("include") => StmtKind::Include,
                _ => StmtKind::Exprs,
            };
            match kind {
                StmtKind::Else | StmtKind::End => {
                    let t = self.bump()?;
                    items.push(BlockItem {
                        kind,
                        span: t.span,
                        body: (t.span.end, t.span.end),
                    });
                }
                StmtKind::If | StmtKind::Elif | StmtKind::For | StmtKind::Include => {
                    let word = self.bump()?;
                    let end = self.header_end(word.span.end)?;
                    let hstart = self.tok.span.start.min(end);
                    let max = self.max_depth;
                    if kind == StmtKind::For {
                        parse_for_header(self.src, hstart, end, max)?;
                    } else {
                        parse_header(self.src, hstart, end, max)?;
                    }
                    let last = self.src.text[..end].trim_end().len().max(word.span.end);
                    items.push(BlockItem {
                        kind,
                        span: Span::new(start, last),
                        body: (hstart, end),
                    });
                    self.seek(end)?;
                }
                StmtKind::Exprs => {
                    loop {
                        self.value()?;
                        if self.eat(P::Semi)? {
                            if self.at(P::PercentBrace) || self.at_statement_word() {
                                break;
                            }
                            continue;
                        }
                        if let Tok::Kw(w) = self.tok.tok
                            && self.at_statement_word()
                        {
                            return Err(self
                                .error(
                                    code::SYNTAX_TOKEN,
                                    format!("missing `;` before `{w}`"),
                                    self.tok.span,
                                )
                                .hint("end the expression before a statement with `;`"));
                        }
                        if !self.at(P::PercentBrace) {
                            return Err(self.unexpected("`;` or `%}`"));
                        }
                        break;
                    }
                    items.push(BlockItem {
                        kind,
                        span: Span::new(start, self.prev_end),
                        body: (start, self.tok.span.start),
                    });
                }
            }
        }
        if items.is_empty() {
            return Err(self.unexpected("an expression or a statement"));
        }
        let after = self.finish(End::PercentBrace)?;
        Ok((items, after))
    }

    fn at_statement_word(&self) -> bool {
        matches!(self.tok.tok, Tok::Kw(w) if STATEMENT_WORDS.contains(&w))
    }

    /// Where a statement header that starts at `from` ends: at the first
    /// line break outside brackets, or at `%}`.
    fn header_end(&self, from: usize) -> Result<usize> {
        let mut lex = Lexer::new(&self.src.text, from, self.end);
        let mut depth = 0usize;
        let mut prev_end = from;
        loop {
            let t = lex.next_token().map_err(|b| b.0.at(self.src, b.1))?;
            let line_break = self.src.text[prev_end..t.span.start].contains('\n');
            match t.tok {
                Tok::Eof | Tok::P(P::PercentBrace) => return Ok(t.span.start),
                _ if depth == 0 && line_break => return Ok(t.span.start),
                Tok::P(P::LParen | P::LBracket | P::LBrace) => depth += 1,
                Tok::P(P::RParen | P::RBracket | P::RBrace) => depth = depth.saturating_sub(1),
                _ => {}
            }
            prev_end = t.span.end;
        }
    }

    /// Continue parsing at `pos`.
    fn seek(&mut self, pos: usize) -> Result<()> {
        self.lex = Lexer::new(&self.src.text, pos, self.end);
        self.prev_end = pos;
        self.tok = self.lex.next_token().map_err(|b| b.0.at(self.src, b.1))?;
        Ok(())
    }

    fn sequence(&mut self, closer: Closer) -> Result<Expr> {
        let start = self.tok.span;
        let mut items = Vec::new();
        loop {
            if self.at_closer(closer) {
                if items.is_empty() {
                    return Err(self.unexpected("an expression"));
                }
                break;
            }
            items.push(self.value()?);
            if !self.eat(P::Semi)? {
                break;
            }
        }
        if !self.at_closer(closer) {
            let what = format!("`;` or {}", Self::closer_text(closer));
            return Err(self.unexpected(&what));
        }
        if items.len() == 1 {
            Ok(items.pop().unwrap())
        } else {
            let span = start.to(items.last().unwrap().span);
            Ok(Expr {
                kind: ExprKind::Seq(items),
                span,
            })
        }
    }

    fn value(&mut self) -> Result<Expr> {
        self.enter(self.tok.span)?;
        let r = if self.tok.tok == Tok::Kw("const") {
            let kw = self.bump()?;
            let pat = self.pattern()?;
            if self.at(P::Eq) {
                return Err(self.unexpected("`=`"));
            }
            self.expect(P::Assign)?;
            let v = self.value()?;
            let span = kw.span.to(v.span);
            Ok(Expr {
                kind: ExprKind::Const(Box::new(pat), Box::new(v)),
                span,
            })
        } else {
            self.conditional()
        };
        self.leave();
        r
    }

    fn conditional(&mut self) -> Result<Expr> {
        let c = self.coalesce()?;
        if self.eat(P::Question)? {
            let a = self.value()?;
            self.expect(P::Colon)?;
            let b = self.value()?;
            let span = c.span.to(b.span);
            return Ok(Expr {
                kind: ExprKind::Cond(Box::new(c), Box::new(a), Box::new(b)),
                span,
            });
        }
        Ok(c)
    }

    fn coalesce(&mut self) -> Result<Expr> {
        let mut l = self.or()?;
        while self.eat(P::QQ)? {
            let r = self.or()?;
            let span = l.span.to(r.span);
            l = Expr {
                kind: ExprKind::Coalesce(Box::new(l), Box::new(r)),
                span,
            };
        }
        Ok(l)
    }

    fn or(&mut self) -> Result<Expr> {
        let mut l = self.and()?;
        while self.eat(P::OrOr)? {
            let r = self.and()?;
            let span = l.span.to(r.span);
            l = Expr {
                kind: ExprKind::Or(Box::new(l), Box::new(r)),
                span,
            };
        }
        Ok(l)
    }

    fn and(&mut self) -> Result<Expr> {
        let mut l = self.equality()?;
        while self.eat(P::AndAnd)? {
            let r = self.equality()?;
            let span = l.span.to(r.span);
            l = Expr {
                kind: ExprKind::And(Box::new(l), Box::new(r)),
                span,
            };
        }
        Ok(l)
    }

    fn binary(l: Expr, op: BinOp, r: Expr) -> Expr {
        let span = l.span.to(r.span);
        Expr {
            kind: ExprKind::Binary(op, Box::new(l), Box::new(r)),
            span,
        }
    }

    fn equality(&mut self) -> Result<Expr> {
        let l = self.relation()?;
        let op = match self.tok.tok {
            Tok::P(P::Eq) => BinOp::Eq,
            Tok::P(P::Ne) => BinOp::Ne,
            _ => return Ok(l),
        };
        self.bump()?;
        let r = self.relation()?;
        if matches!(self.tok.tok, Tok::P(P::Eq | P::Ne)) {
            return Err(self
                .error(
                    code::SYNTAX_TOKEN,
                    "comparisons cannot be chained",
                    self.tok.span,
                )
                .hint("use parentheses, or && between two comparisons"));
        }
        Ok(Self::binary(l, op, r))
    }

    fn relation(&mut self) -> Result<Expr> {
        let l = self.sum()?;
        let op = match self.tok.tok {
            Tok::P(P::Lt) => BinOp::Lt,
            Tok::P(P::Le) => BinOp::Le,
            Tok::P(P::Gt) => BinOp::Gt,
            Tok::P(P::Ge) => BinOp::Ge,
            _ => return Ok(l),
        };
        self.bump()?;
        let r = self.sum()?;
        if matches!(self.tok.tok, Tok::P(P::Lt | P::Le | P::Gt | P::Ge)) {
            return Err(self
                .error(
                    code::SYNTAX_TOKEN,
                    "comparisons cannot be chained",
                    self.tok.span,
                )
                .hint("write a < b && b < c"));
        }
        Ok(Self::binary(l, op, r))
    }

    fn sum(&mut self) -> Result<Expr> {
        let mut l = self.product()?;
        loop {
            let op = match self.tok.tok {
                Tok::P(P::Plus) => BinOp::Add,
                Tok::P(P::Minus) => BinOp::Sub,
                _ => return Ok(l),
            };
            self.bump()?;
            let r = self.product()?;
            l = Self::binary(l, op, r);
        }
    }

    fn product(&mut self) -> Result<Expr> {
        let mut l = self.unary()?;
        loop {
            let op = match self.tok.tok {
                Tok::P(P::Star) => BinOp::Mul,
                Tok::P(P::Slash) => BinOp::Div,
                Tok::P(P::SlashSlash) => BinOp::FloorDiv,
                Tok::P(P::Percent) => BinOp::Rem,
                _ => return Ok(l),
            };
            self.bump()?;
            let r = self.unary()?;
            l = Self::binary(l, op, r);
        }
    }

    fn unary(&mut self) -> Result<Expr> {
        match self.tok.tok {
            Tok::P(P::Minus) => {
                let t = self.bump()?;
                self.enter(t.span)?;
                let e = self.unary()?;
                self.leave();
                let span = t.span.to(e.span);
                if let ExprKind::MinIntMagnitude = e.kind {
                    return Ok(Expr {
                        kind: ExprKind::Lit(Value::Int(i64::MIN)),
                        span,
                    });
                }
                Ok(Expr {
                    kind: ExprKind::Neg(Box::new(e)),
                    span,
                })
            }
            Tok::P(P::Bang) => {
                let t = self.bump()?;
                self.enter(t.span)?;
                let e = self.unary()?;
                self.leave();
                let span = t.span.to(e.span);
                Ok(Expr {
                    kind: ExprKind::Not(Box::new(e)),
                    span,
                })
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Result<Expr> {
        let base = self.postfix()?;
        if self.eat(P::StarStar)? {
            self.enter(base.span)?;
            let exp = self.unary()?;
            self.leave();
            return Ok(Self::binary(base, BinOp::Pow, exp));
        }
        Ok(base)
    }

    fn key_after_dot(&mut self) -> Result<(Arc<str>, Span)> {
        let t = self.bump()?;
        match t.tok {
            Tok::Name(n) => Ok((Arc::from(n.as_str()), t.span)),
            Tok::Kw(k) | Tok::Reserved(k) => Ok((Arc::from(k), t.span)),
            other => Err(self.error(
                code::SYNTAX_TOKEN,
                format!("expected a key after `.`, found {}", other.describe()),
                t.span,
            )),
        }
    }

    fn index(&mut self, start: Span, optional: bool) -> Result<PostOp> {
        self.expect(P::LBracket)?;
        let index = self.value()?;
        let default = if self.eat(P::Comma)? {
            Some(self.value()?)
        } else {
            None
        };
        let close = self.expect(P::RBracket)?;
        Ok(PostOp::Index {
            index,
            default,
            optional,
            span: start.to(close.span),
        })
    }

    fn postfix(&mut self) -> Result<Expr> {
        let base = self.primary()?;
        let mut ops = Vec::new();
        let mut end = base.span;
        loop {
            match self.tok.tok {
                Tok::P(P::Dot) => {
                    let dot = self.bump()?;
                    let (key, ks) = self.key_after_dot()?;
                    end = ks;
                    ops.push(PostOp::Member {
                        key,
                        optional: false,
                        span: dot.span.to(ks),
                    });
                }
                Tok::P(P::QDot) => {
                    let q = self.bump()?;
                    if self.at(P::LBracket) {
                        let op = self.index(q.span, true)?;
                        if let PostOp::Index { span, .. } = &op {
                            end = *span;
                        }
                        ops.push(op);
                    } else {
                        let (key, ks) = self.key_after_dot()?;
                        end = ks;
                        ops.push(PostOp::Member {
                            key,
                            optional: true,
                            span: q.span.to(ks),
                        });
                    }
                }
                Tok::P(P::LBracket) => {
                    let s = self.tok.span;
                    let op = self.index(s, false)?;
                    if let PostOp::Index { span, .. } = &op {
                        end = *span;
                    }
                    ops.push(op);
                }
                Tok::P(P::LParen) => {
                    let open = self.bump()?;
                    let args = self.elems(P::RParen)?;
                    let close = self.expect(P::RParen)?;
                    end = close.span;
                    ops.push(PostOp::Call {
                        args,
                        span: open.span.to(close.span),
                    });
                }
                _ => break,
            }
        }
        if ops.is_empty() {
            return Ok(base);
        }
        if let ExprKind::MinIntMagnitude = base.kind {
            return Err(self.min_int_error(base.span));
        }
        let span = base.span.to(end);
        Ok(Expr {
            kind: ExprKind::Chain(Box::new(base), ops),
            span,
        })
    }

    fn min_int_error(&self, span: Span) -> Error {
        self.error(
            code::SYNTAX_NUMBER,
            "this int does not fit in 64 bits",
            span,
        )
    }

    /// Elements up to (not including) `close`.
    fn elems(&mut self, close: P) -> Result<Vec<Elem>> {
        let mut out = Vec::new();
        while !self.at(close) {
            if self.eat(P::Ellipsis)? {
                out.push(Elem::Spread(self.value()?));
            } else {
                out.push(Elem::Value(self.value()?));
            }
            if !self.eat(P::Comma)? {
                break;
            }
        }
        if !self.at(close) {
            return Err(self.unexpected(&format!("`,` or `{}`", close.text())));
        }
        Ok(out)
    }

    fn primary(&mut self) -> Result<Expr> {
        let t = self.tok.clone();
        let lit = |v: Value| Expr {
            kind: ExprKind::Lit(v),
            span: t.span,
        };
        match t.tok {
            Tok::Int(v) => {
                self.bump()?;
                if v == 1 << 63 {
                    Ok(Expr {
                        kind: ExprKind::MinIntMagnitude,
                        span: t.span,
                    })
                } else {
                    Ok(lit(Value::Int(v as i64)))
                }
            }
            Tok::Float(f) => {
                self.bump()?;
                Ok(lit(Value::Float(f)))
            }
            Tok::Str(s) => {
                self.bump()?;
                Ok(lit(Value::str(s)))
            }
            Tok::Kw("null") => {
                self.bump()?;
                Ok(lit(Value::Null))
            }
            Tok::Kw("true") => {
                self.bump()?;
                Ok(lit(Value::Bool(true)))
            }
            Tok::Kw("false") => {
                self.bump()?;
                Ok(lit(Value::Bool(false)))
            }
            Tok::Kw("nan") => {
                self.bump()?;
                Ok(lit(Value::Float(f64::NAN)))
            }
            Tok::Kw("inf") => {
                self.bump()?;
                Ok(lit(Value::Float(f64::INFINITY)))
            }
            Tok::Name(n) => {
                self.bump()?;
                Ok(Expr {
                    kind: ExprKind::Name(Name {
                        name: Arc::from(n.as_str()),
                        slot: Slot::Unresolved,
                    }),
                    span: t.span,
                })
            }
            Tok::Kw("fn") => self.function(),
            Tok::P(P::LParen) => {
                self.bump()?;
                let e = self.sequence(Closer::RParen)?;
                self.expect(P::RParen)?;
                Ok(e)
            }
            Tok::P(P::LBracket) => {
                self.bump()?;
                let elems = self.elems(P::RBracket)?;
                let close = self.expect(P::RBracket)?;
                Ok(Expr {
                    kind: ExprKind::Array(elems),
                    span: t.span.to(close.span),
                })
            }
            Tok::P(P::LBrace) => self.object(),
            Tok::Kw("if") => Err(self
                .error(
                    code::SYNTAX_TOKEN,
                    "`if` is only for template statements",
                    t.span,
                )
                .hint("use c ? a : b")),
            Tok::Kw(w @ ("include" | "for" | "elif" | "else" | "end")) => Err(self.error(
                code::SYNTAX_TOKEN,
                format!("`{w}` is only for template statements"),
                t.span,
            )),
            Tok::Reserved(w) => Err(self.reserved_error(w, t.span)),
            _ => Err(self.unexpected("an expression")),
        }
    }

    fn object(&mut self) -> Result<Expr> {
        let open = self.expect(P::LBrace)?;
        let mut entries = Vec::new();
        let mut seen: HashSet<Arc<str>> = HashSet::new();
        while !self.at(P::RBrace) {
            if self.eat(P::Ellipsis)? {
                entries.push(Entry::Spread(self.value()?));
            } else {
                let k = self.value()?;
                if let ExprKind::Lit(Value::Str(s)) = &k.kind
                    && !seen.insert(s.clone())
                {
                    return Err(self.error(
                        code::SYNTAX_KEY,
                        format!("the key \"{s}\" appears twice"),
                        k.span,
                    ));
                }
                self.expect(P::Colon)?;
                let v = self.value()?;
                entries.push(Entry::Pair(k, v));
            }
            if !self.eat(P::Comma)? {
                break;
            }
        }
        if !self.at(P::RBrace) {
            return Err(self.unexpected("`,` or `}`"));
        }
        let close = self.bump()?;
        Ok(Expr {
            kind: ExprKind::Object(entries),
            span: open.span.to(close.span),
        })
    }

    fn function(&mut self) -> Result<Expr> {
        let kw = self.bump()?;
        self.expect(P::LParen)?;
        let mut params = Vec::new();
        let mut rest = None;
        let mut seen_default: Option<Span> = None;
        while !self.at(P::RParen) {
            if self.at(P::Ellipsis) {
                let dots = self.bump()?;
                let p = match self.tok.tok {
                    Tok::Name(_) => self.pattern()?,
                    _ => {
                        return Err(self.error(
                            code::SYNTAX_PATTERN,
                            "a rest parameter needs a name: `...name`",
                            dots.span,
                        ));
                    }
                };
                rest = Some(p);
                self.eat(P::Comma)?;
                if !self.at(P::RParen) {
                    return Err(self.error(
                        code::SYNTAX_PATTERN,
                        "the rest parameter must be last",
                        self.tok.span,
                    ));
                }
                break;
            }
            let pattern = self.pattern()?;
            let default = if self.eat(P::Assign)? {
                seen_default = Some(pattern.span());
                Some(self.value()?)
            } else {
                if seen_default.is_some() {
                    return Err(self.error(
                        code::SYNTAX_PATTERN,
                        "a parameter without a default cannot follow one with a default",
                        pattern.span(),
                    ));
                }
                None
            };
            params.push(Param { pattern, default });
            if !self.eat(P::Comma)? {
                break;
            }
        }
        self.expect(P::RParen)?;
        self.expect(P::LBrace)?;
        let body = self.sequence(Closer::RBrace)?;
        let close = self.expect(P::RBrace)?;
        Ok(Expr {
            kind: ExprKind::Fn(Arc::new(FnDef {
                params,
                rest,
                body,
                nslots: 0,
                name: None,
                span: kw.span,
            })),
            span: kw.span.to(close.span),
        })
    }

    /// Parse a pattern.
    pub fn pattern(&mut self) -> Result<Pattern> {
        let t = self.tok.clone();
        match t.tok {
            Tok::Name(n) => {
                self.bump()?;
                if n == "_" {
                    Ok(Pattern::Discard(t.span))
                } else {
                    Ok(Pattern::Bind(Binding {
                        name: Arc::from(n.as_str()),
                        slot: 0,
                        span: t.span,
                    }))
                }
            }
            Tok::P(P::LBracket) => {
                self.bump()?;
                self.enter(t.span)?;
                let mut items = Vec::new();
                let mut rest = Rest::Exact;
                while !self.at(P::RBracket) {
                    if self.at(P::Ellipsis) {
                        rest = self.rest(P::RBracket)?;
                        break;
                    }
                    let pattern = self.pattern()?;
                    let default = if self.eat(P::Assign)? {
                        Some(self.value()?)
                    } else {
                        None
                    };
                    items.push(PItem { pattern, default });
                    if !self.eat(P::Comma)? {
                        break;
                    }
                }
                let close = self.expect(P::RBracket)?;
                self.leave();
                Ok(Pattern::Array {
                    items,
                    rest,
                    span: t.span.to(close.span),
                })
            }
            Tok::P(P::LBrace) => {
                self.bump()?;
                self.enter(t.span)?;
                let mut entries = Vec::new();
                let mut rest = Rest::Exact;
                while !self.at(P::RBrace) {
                    if self.at(P::Ellipsis) {
                        rest = self.rest(P::RBrace)?;
                        break;
                    }
                    let key = self.value()?;
                    self.expect(P::Colon)?;
                    let pattern = self.pattern()?;
                    let default = if self.eat(P::Assign)? {
                        Some(self.value()?)
                    } else {
                        None
                    };
                    entries.push(PEntry {
                        key,
                        pattern,
                        default,
                    });
                    if !self.eat(P::Comma)? {
                        break;
                    }
                }
                let close = self.expect(P::RBrace)?;
                self.leave();
                Ok(Pattern::Object {
                    entries,
                    rest,
                    span: t.span.to(close.span),
                })
            }
            Tok::Reserved(w) => Err(self.reserved_error(w, t.span)),
            Tok::Kw(k) => Err(self.error(
                code::SYNTAX_RESERVED,
                format!("`{k}` is a keyword and cannot be a name"),
                t.span,
            )),
            _ => Err(self.unexpected("a name or pattern")),
        }
    }

    /// `...` or `...name` at the end of a pattern.
    fn rest(&mut self, close: P) -> Result<Rest> {
        self.expect(P::Ellipsis)?;
        let r = match self.tok.tok {
            Tok::Name(_) => {
                let p = self.pattern()?;
                match p {
                    Pattern::Discard(_) => Rest::Ignore,
                    p => Rest::Bind(Box::new(p)),
                }
            }
            _ => Rest::Ignore,
        };
        self.eat(P::Comma)?;
        if !self.at(close) {
            return Err(self.error(code::SYNTAX_PATTERN, "`...` must come last", self.tok.span));
        }
        Ok(r)
    }
}

/// Parse expressions in `src.text[start..end]` (a block item's body).
pub fn parse_exprs(src: &Arc<Source>, start: usize, end: usize, max_depth: u32) -> Result<Expr> {
    Ok(Parser::new(src, start, end, max_depth)?
        .program(End::Eof)?
        .0)
}

/// Parse a statement header that is one value: `if`, `elif`, `include`.
pub fn parse_header(src: &Arc<Source>, start: usize, end: usize, max_depth: u32) -> Result<Expr> {
    let mut p = Parser::new(src, start, end, max_depth)?;
    let v = p.value()?;
    p.finish(End::Eof)?;
    Ok(v)
}

/// Parse a `for` header: `pattern in value`.
pub fn parse_for_header(
    src: &Arc<Source>,
    start: usize,
    end: usize,
    max_depth: u32,
) -> Result<(Pattern, Expr)> {
    let mut p = Parser::new(src, start, end, max_depth)?;
    let pat = p.pattern()?;
    if p.tok.tok != Tok::Kw("in") {
        return Err(p.unexpected("`in`"));
    }
    p.bump()?;
    let v = p.value()?;
    p.finish(End::Eof)?;
    Ok((pat, v))
}

/// Parse a whole program.
pub fn parse_program(src: &Arc<Source>, max_depth: u32) -> Result<Expr> {
    let p = Parser::new(src, 0, src.text.len(), max_depth)?;
    Ok(p.program(End::Eof)?.0)
}
