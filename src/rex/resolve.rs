//! Name resolution: gives every name a slot before evaluation, and
//! reports unknown and duplicate names.
//!
//! Each program and each function call has a frame. A name defined by
//! `const` (or a parameter) belongs to the whole frame, so it may be used
//! before its definition is reached (by a function called later); reading
//! it before it has a value is caught during evaluation.

use std::collections::HashMap;
use std::sync::Arc;

use super::ast::*;
use super::error::{Error, Result, code};
use super::source::{Source, Span};

/// Names visible from outside the program (built-ins, host names, and
/// names defined earlier).
pub trait Names {
    /// Whether `name` is visible.
    fn has(&self, name: &str) -> bool;
    /// Every visible name, for suggestions.
    fn all(&self) -> Vec<Arc<str>>;
    /// Whether `name` is a built-in function (not shadowed by a name the
    /// program's host or an earlier definition gave), so a suggestion can
    /// prefer the names in scope.
    fn is_builtin(&self, name: &str) -> bool {
        let _ = name;
        false
    }
    /// Whether `name` was defined by an earlier definition in the same
    /// scope, so defining it again is a duplicate.
    fn is_defined_here(&self, name: &str) -> bool {
        let _ = name;
        false
    }
}

#[derive(Default)]
struct Frame {
    names: HashMap<Arc<str>, u32>,
    nslots: u32,
}

struct Resolver<'a> {
    src: &'a Arc<Source>,
    outer: &'a dyn Names,
    frames: Vec<Frame>,
}

/// The result of resolving a program.
pub struct Resolved {
    /// Number of slots in the program's frame.
    pub nslots: usize,
    /// The names the program defines at its top level, and their slots.
    pub top_names: Vec<(Arc<str>, u32)>,
}

/// Resolve the names in `expr`, a whole program.
/// `defining` is true for a definition (`Env::define`, a template block),
/// whose top-level names must not repeat names defined earlier in the same
/// scope.
pub fn resolve(
    src: &Arc<Source>,
    expr: &mut Expr,
    outer: &dyn Names,
    defining: bool,
) -> Result<Resolved> {
    let mut r = Resolver {
        src,
        outer,
        frames: vec![Frame::default()],
    };
    r.declare_in(expr)?;
    for name in r.frames[0].names.keys() {
        if defining && outer.is_defined_here(name) {
            let span = find_binding(expr, name).unwrap_or_default();
            return Err(
                Error::new(code::NAME_DUPLICATE, format!("`{name}` is already defined"))
                    .at(src, span),
            );
        }
    }
    r.resolve(expr)?;
    let f = r.frames.pop().unwrap();
    let mut top_names: Vec<_> = f.names.into_iter().collect();
    top_names.sort_by_key(|(_, s)| *s);
    Ok(Resolved {
        nslots: f.nslots as usize,
        top_names,
    })
}

/// Resolve a pattern that binds names in a scope of its own (a template
/// `for` pass), and an expression in it. Returns the frame's slot count
/// and names.
pub fn resolve_pattern(
    src: &Arc<Source>,
    pattern: &mut Pattern,
    outer: &dyn Names,
) -> Result<Resolved> {
    let mut r = Resolver {
        src,
        outer,
        frames: vec![Frame::default()],
    };
    r.declare_pattern(pattern)?;
    r.resolve_pattern(pattern)?;
    let f = r.frames.pop().unwrap();
    let mut top_names: Vec<_> = f.names.into_iter().collect();
    top_names.sort_by_key(|(_, s)| *s);
    Ok(Resolved {
        nslots: f.nslots as usize,
        top_names,
    })
}

fn find_binding(e: &Expr, name: &str) -> Option<Span> {
    fn in_pattern(p: &Pattern, name: &str) -> Option<Span> {
        match p {
            Pattern::Bind(b) if &*b.name == name => Some(b.span),
            Pattern::Bind(_) | Pattern::Discard(_) => None,
            Pattern::Array { items, rest, .. } => items
                .iter()
                .find_map(|i| in_pattern(&i.pattern, name))
                .or_else(|| match rest {
                    Rest::Bind(p) => in_pattern(p, name),
                    _ => None,
                }),
            Pattern::Object { entries, rest, .. } => entries
                .iter()
                .find_map(|i| in_pattern(&i.pattern, name))
                .or_else(|| match rest {
                    Rest::Bind(p) => in_pattern(p, name),
                    _ => None,
                }),
        }
    }
    let mut found = None;
    walk_frame(e, &mut |x| {
        if found.is_none()
            && let ExprKind::Const(p, _) = &x.kind
        {
            found = in_pattern(p, name);
        }
    });
    found
}

/// Visit every expression in `e` that belongs to the same frame (not
/// inside function bodies).
fn walk_frame(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    match &e.kind {
        ExprKind::Lit(_) | ExprKind::MinIntMagnitude | ExprKind::Name(_) | ExprKind::Fn(_) => {}
        ExprKind::Array(elems) => {
            for el in elems {
                match el {
                    Elem::Value(x) | Elem::Spread(x) => walk_frame(x, f),
                }
            }
        }
        ExprKind::Object(entries) => {
            for en in entries {
                match en {
                    Entry::Pair(k, v) => {
                        walk_frame(k, f);
                        walk_frame(v, f);
                    }
                    Entry::Spread(x) => walk_frame(x, f),
                }
            }
        }
        ExprKind::Const(_, v) => walk_frame(v, f),
        ExprKind::Seq(xs) => xs.iter().for_each(|x| walk_frame(x, f)),
        ExprKind::Cond(a, b, c) => {
            walk_frame(a, f);
            walk_frame(b, f);
            walk_frame(c, f);
        }
        ExprKind::Coalesce(a, b)
        | ExprKind::And(a, b)
        | ExprKind::Or(a, b)
        | ExprKind::Binary(_, a, b) => {
            walk_frame(a, f);
            walk_frame(b, f);
        }
        ExprKind::Not(a) | ExprKind::Neg(a) => walk_frame(a, f),
        ExprKind::Chain(base, ops) => {
            walk_frame(base, f);
            for op in ops {
                match op {
                    PostOp::Member { .. } => {}
                    PostOp::Index { index, default, .. } => {
                        walk_frame(index, f);
                        if let Some(d) = default {
                            walk_frame(d, f);
                        }
                    }
                    PostOp::Call { args, .. } => {
                        for el in args {
                            match el {
                                Elem::Value(x) | Elem::Spread(x) => walk_frame(x, f),
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The optimal string alignment distance: insertions, deletions,
/// substitutions, and transpositions of adjacent characters each count as
/// one edit, so `nmae` is one edit from `name`.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev2: Vec<usize> = vec![0; b.len() + 1];
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cur[j] = cur[j].min(prev2[j - 2] + 1);
            }
        }
        prev2 = std::mem::replace(&mut prev, cur);
    }
    prev[b.len()]
}

impl Resolver<'_> {
    fn err(&self, c: &'static str, msg: impl Into<String>, span: Span) -> Error {
        Error::new(c, msg).at(self.src, span)
    }

    fn declare(&mut self, name: &Arc<str>, span: Span) -> Result<u32> {
        let frame = self.frames.last_mut().unwrap();
        if frame.names.contains_key(name) {
            return Err(self.err(
                code::NAME_DUPLICATE,
                format!("`{name}` is already defined in this scope"),
                span,
            ));
        }
        let slot = frame.nslots;
        frame.nslots += 1;
        frame.names.insert(name.clone(), slot);
        Ok(slot)
    }

    fn declare_pattern(&mut self, p: &mut Pattern) -> Result<()> {
        match p {
            Pattern::Bind(b) => {
                b.slot = self.declare(&b.name, b.span)?;
            }
            Pattern::Discard(_) => {}
            Pattern::Array { items, rest, .. } => {
                for i in items {
                    self.declare_pattern(&mut i.pattern)?;
                }
                if let Rest::Bind(p) = rest {
                    self.declare_pattern(p)?;
                }
            }
            Pattern::Object { entries, rest, .. } => {
                for i in entries {
                    self.declare_pattern(&mut i.pattern)?;
                }
                if let Rest::Bind(p) = rest {
                    self.declare_pattern(p)?;
                }
            }
        }
        Ok(())
    }

    /// Declare every `const` in the frame that `e` belongs to.
    fn declare_in(&mut self, e: &mut Expr) -> Result<()> {
        match &mut e.kind {
            ExprKind::Const(p, v) => {
                self.declare_pattern(p)?;
                self.declare_in(v)
            }
            ExprKind::Lit(_) | ExprKind::MinIntMagnitude | ExprKind::Name(_) | ExprKind::Fn(_) => {
                Ok(())
            }
            ExprKind::Array(elems) => {
                for el in elems {
                    match el {
                        Elem::Value(x) | Elem::Spread(x) => self.declare_in(x)?,
                    }
                }
                Ok(())
            }
            ExprKind::Object(entries) => {
                for en in entries {
                    match en {
                        Entry::Pair(k, v) => {
                            self.declare_in(k)?;
                            self.declare_in(v)?;
                        }
                        Entry::Spread(x) => self.declare_in(x)?,
                    }
                }
                Ok(())
            }
            ExprKind::Seq(xs) => {
                for x in xs {
                    self.declare_in(x)?;
                }
                Ok(())
            }
            ExprKind::Cond(a, b, c) => {
                self.declare_in(a)?;
                self.declare_in(b)?;
                self.declare_in(c)
            }
            ExprKind::Coalesce(a, b)
            | ExprKind::And(a, b)
            | ExprKind::Or(a, b)
            | ExprKind::Binary(_, a, b) => {
                self.declare_in(a)?;
                self.declare_in(b)
            }
            ExprKind::Not(a) | ExprKind::Neg(a) => self.declare_in(a),
            ExprKind::Chain(base, ops) => {
                self.declare_in(base)?;
                for op in ops {
                    match op {
                        PostOp::Member { .. } => {}
                        PostOp::Index { index, default, .. } => {
                            self.declare_in(index)?;
                            if let Some(d) = default {
                                self.declare_in(d)?;
                            }
                        }
                        PostOp::Call { args, .. } => {
                            for el in args {
                                match el {
                                    Elem::Value(x) | Elem::Spread(x) => self.declare_in(x)?,
                                }
                            }
                        }
                    }
                }
                Ok(())
            }
        }
    }

    fn lookup(&self, name: &Arc<str>, span: Span, as_key: bool) -> Result<Slot> {
        if &**name == "_" {
            return Err(self.err(
                code::NAME_UNKNOWN,
                "`_` discards a value and cannot be read",
                span,
            ));
        }
        for (up, frame) in self.frames.iter().rev().enumerate() {
            if let Some(&index) = frame.names.get(name) {
                return Ok(Slot::Local {
                    up: up as u32,
                    index,
                });
            }
        }
        if self.outer.has(name) {
            return Ok(Slot::Global);
        }
        let mut e = self.err(code::NAME_UNKNOWN, format!("`{name}` is not defined"), span);
        if as_key {
            e = e.hint(format!(
                "object keys are expressions; for the key \"{name}\", write \"{name}\": ..."
            ));
        } else {
            // The closest name wins; on a tie, a name in scope (a
            // constant, parameter, or loop variable) wins over a built-in,
            // then the alphabetically first, so the hint is stable.
            let local: Vec<Arc<str>> = self
                .frames
                .iter()
                .flat_map(|f| f.names.keys().cloned())
                .collect();
            let mut best: Option<(usize, bool, Arc<str>)> = None;
            let candidates =
                local
                    .iter()
                    .map(|c| (c.clone(), false))
                    .chain(self.outer.all().into_iter().map(|c| {
                        let builtin = !local.contains(&c) && self.outer.is_builtin(&c);
                        (c, builtin)
                    }));
            for (c, builtin) in candidates {
                let d = edit_distance(name, &c);
                if d > 2 || d >= name.chars().count() {
                    continue;
                }
                let better = best
                    .as_ref()
                    .is_none_or(|(bd, bb, bc)| (d, builtin, &*c) < (*bd, *bb, &**bc));
                if better {
                    best = Some((d, builtin, c));
                }
            }
            if let Some((_, _, c)) = best {
                e = e.hint(format!("did you mean `{c}`?"));
            }
        }
        Err(e)
    }

    fn resolve_pattern(&mut self, p: &mut Pattern) -> Result<()> {
        match p {
            Pattern::Bind(_) | Pattern::Discard(_) => Ok(()),
            Pattern::Array { items, rest, .. } => {
                for i in items {
                    self.resolve_pattern(&mut i.pattern)?;
                    if let Some(d) = &mut i.default {
                        self.resolve(d)?;
                    }
                }
                if let Rest::Bind(p) = rest {
                    self.resolve_pattern(p)?;
                }
                Ok(())
            }
            Pattern::Object { entries, rest, .. } => {
                for i in entries {
                    self.resolve(&mut i.key)?;
                    self.resolve_pattern(&mut i.pattern)?;
                    if let Some(d) = &mut i.default {
                        self.resolve(d)?;
                    }
                }
                if let Rest::Bind(p) = rest {
                    self.resolve_pattern(p)?;
                }
                Ok(())
            }
        }
    }

    fn resolve_key(&mut self, e: &mut Expr) -> Result<()> {
        if let ExprKind::Name(n) = &mut e.kind {
            n.slot = self.lookup(&n.name, e.span, true)?;
            Ok(())
        } else {
            self.resolve(e)
        }
    }

    fn resolve(&mut self, e: &mut Expr) -> Result<()> {
        let span = e.span;
        match &mut e.kind {
            ExprKind::Lit(_) => Ok(()),
            ExprKind::MinIntMagnitude => Err(self.err(
                code::SYNTAX_NUMBER,
                "this int does not fit in 64 bits",
                span,
            )),
            ExprKind::Name(n) => {
                n.slot = self.lookup(&n.name, span, false)?;
                Ok(())
            }
            ExprKind::Array(elems) => {
                for el in elems {
                    match el {
                        Elem::Value(x) | Elem::Spread(x) => self.resolve(x)?,
                    }
                }
                Ok(())
            }
            ExprKind::Object(entries) => {
                for en in entries {
                    match en {
                        Entry::Pair(k, v) => {
                            self.resolve_key(k)?;
                            self.resolve(v)?;
                        }
                        Entry::Spread(x) => self.resolve(x)?,
                    }
                }
                Ok(())
            }
            ExprKind::Fn(def) => {
                let def = Arc::get_mut(def).expect("a new function definition is not shared");
                self.frames.push(Frame::default());
                for p in &mut def.params {
                    self.declare_pattern(&mut p.pattern)?;
                }
                if let Some(r) = &mut def.rest {
                    self.declare_pattern(r)?;
                }
                self.declare_in(&mut def.body)?;
                for p in &mut def.params {
                    self.resolve_pattern(&mut p.pattern)?;
                    if let Some(d) = &mut p.default {
                        self.resolve(d)?;
                    }
                }
                if let Some(r) = &mut def.rest {
                    self.resolve_pattern(r)?;
                }
                self.resolve(&mut def.body)?;
                def.nslots = self.frames.pop().unwrap().nslots as usize;
                Ok(())
            }
            ExprKind::Const(p, v) => {
                if let (Pattern::Bind(b), ExprKind::Fn(def)) = (&**p, &mut v.kind)
                    && let Some(def) = Arc::get_mut(def)
                {
                    def.name = Some(b.name.to_string());
                }
                self.resolve_pattern(p)?;
                self.resolve(v)
            }
            ExprKind::Seq(xs) => {
                for x in xs {
                    self.resolve(x)?;
                }
                Ok(())
            }
            ExprKind::Cond(a, b, c) => {
                self.resolve(a)?;
                self.resolve(b)?;
                self.resolve(c)
            }
            ExprKind::Coalesce(a, b)
            | ExprKind::And(a, b)
            | ExprKind::Or(a, b)
            | ExprKind::Binary(_, a, b) => {
                self.resolve(a)?;
                self.resolve(b)
            }
            ExprKind::Not(a) | ExprKind::Neg(a) => self.resolve(a),
            ExprKind::Chain(base, ops) => {
                self.resolve(base)?;
                for op in ops {
                    match op {
                        PostOp::Member { .. } => {}
                        PostOp::Index { index, default, .. } => {
                            self.resolve(index)?;
                            if let Some(d) = default {
                                self.resolve(d)?;
                            }
                        }
                        PostOp::Call { args, .. } => {
                            for el in args {
                                match el {
                                    Elem::Value(x) | Elem::Spread(x) => self.resolve(x)?,
                                }
                            }
                        }
                    }
                }
                Ok(())
            }
        }
    }
}
