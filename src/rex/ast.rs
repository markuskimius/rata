//! The syntax tree.

use std::sync::Arc;

use super::source::Span;
use super::value::Value;

/// An expression.
#[derive(Debug)]
pub struct Expr {
    /// What it is.
    pub kind: ExprKind,
    /// Where it is.
    pub span: Span,
}

/// Binary operators other than `&&`, `||`, and `??`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    FloorDiv,
    Rem,
    Pow,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl BinOp {
    /// The operator's text.
    pub fn text(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::FloorDiv => "//",
            BinOp::Rem => "%",
            BinOp::Pow => "**",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
        }
    }
}

/// Kinds of expression.
#[derive(Debug)]
pub enum ExprKind {
    /// A literal.
    Lit(Value),
    /// The int literal 2^63, valid only right after `-`.
    MinIntMagnitude,
    /// A name.
    Name(Name),
    /// `[...]`
    Array(Vec<Elem>),
    /// `{...}`
    Object(Vec<Entry>),
    /// `fn(...) { ... }`
    Fn(Arc<FnDef>),
    /// `const pattern = value`
    Const(Box<Pattern>, Box<Expr>),
    /// `a; b; c`
    Seq(Vec<Expr>),
    /// `c ? a : b`
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
    /// `a ?? b`
    Coalesce(Box<Expr>, Box<Expr>),
    /// `a && b`
    And(Box<Expr>, Box<Expr>),
    /// `a || b`
    Or(Box<Expr>, Box<Expr>),
    /// `!a`
    Not(Box<Expr>),
    /// `-a`
    Neg(Box<Expr>),
    /// `a op b`
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// A primary followed by `.k`, `?.k`, `[i]`, `?.[i]`, and calls.
    Chain(Box<Expr>, Vec<PostOp>),
}

/// An element of an array literal or argument list.
#[derive(Debug)]
pub enum Elem {
    /// A value.
    Value(Expr),
    /// `...value`
    Spread(Expr),
}

/// An entry of an object literal.
#[derive(Debug)]
pub enum Entry {
    /// `key: value`
    Pair(Expr, Expr),
    /// `...value`
    Spread(Expr),
}

/// A step in a chain.
#[derive(Debug)]
pub enum PostOp {
    /// `.key` or `?.key`
    Member {
        /// The key.
        key: Arc<str>,
        /// Whether it is `?.`.
        optional: bool,
        /// Where it is.
        span: Span,
    },
    /// `[i]`, `[i, d]`, `?.[i]`, or `?.[i, d]`
    Index {
        /// The key or index.
        index: Expr,
        /// The default.
        default: Option<Expr>,
        /// Whether it is `?.[`.
        optional: bool,
        /// Where it is.
        span: Span,
    },
    /// `(args)`
    Call {
        /// The arguments.
        args: Vec<Elem>,
        /// Where it is.
        span: Span,
    },
}

/// Where a name's value is found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// Not yet resolved.
    Unresolved,
    /// In a frame: `up` frames out from the current one, at `index`.
    Local {
        /// Frames out.
        up: u32,
        /// Slot index.
        index: u32,
    },
    /// Outside the program: looked up by name.
    Global,
}

/// A name being read.
#[derive(Debug)]
pub struct Name {
    /// The name.
    pub name: Arc<str>,
    /// Where its value is.
    pub slot: Slot,
}

/// A function definition.
#[derive(Debug)]
pub struct FnDef {
    /// The parameters, without the rest parameter.
    pub params: Vec<Param>,
    /// The rest parameter.
    pub rest: Option<Pattern>,
    /// The body.
    pub body: Expr,
    /// Number of slots in a call's frame.
    pub nslots: usize,
    /// The name, if defined as `const name = fn ...`.
    pub name: Option<String>,
    /// Where it is (the `fn` keyword).
    pub span: Span,
}

/// A parameter.
#[derive(Debug)]
pub struct Param {
    /// The pattern.
    pub pattern: Pattern,
    /// The default.
    pub default: Option<Expr>,
}

/// A name being defined.
#[derive(Debug)]
pub struct Binding {
    /// The name.
    pub name: Arc<str>,
    /// Its slot in the current frame.
    pub slot: u32,
    /// Where it is.
    pub span: Span,
}

/// A pattern.
#[derive(Debug)]
pub enum Pattern {
    /// A name.
    Bind(Binding),
    /// `_`
    Discard(Span),
    /// `[a, b = 1, ...rest]`
    Array {
        /// The elements.
        items: Vec<PItem>,
        /// What happens to extra elements.
        rest: Rest,
        /// Where it is.
        span: Span,
    },
    /// `{"k": p = d, ...rest}`
    Object {
        /// The entries.
        entries: Vec<PEntry>,
        /// What happens to extra keys.
        rest: Rest,
        /// Where it is.
        span: Span,
    },
}

/// An element of an array pattern.
#[derive(Debug)]
pub struct PItem {
    /// The pattern.
    pub pattern: Pattern,
    /// The default.
    pub default: Option<Expr>,
}

/// An entry of an object pattern.
#[derive(Debug)]
pub struct PEntry {
    /// The key.
    pub key: Expr,
    /// The pattern.
    pub pattern: Pattern,
    /// The default.
    pub default: Option<Expr>,
}

/// The `...` part of a pattern.
#[derive(Debug)]
pub enum Rest {
    /// No `...`: extra elements or keys are an error.
    Exact,
    /// A bare `...`: extras are ignored.
    Ignore,
    /// `...name`: extras are captured.
    Bind(Box<Pattern>),
}

impl Pattern {
    /// Where the pattern is.
    pub fn span(&self) -> Span {
        match self {
            Pattern::Bind(b) => b.span,
            Pattern::Discard(s) => *s,
            Pattern::Array { span, .. } | Pattern::Object { span, .. } => *span,
        }
    }
}
