//! rex errors.
//!
//! Every error has a code of the form `rex.<category>.<kind>`; see
//! `docs/reference/rex-errors.md`. Codes never change; messages may be
//! reworded.

use std::borrow::Cow;
use std::fmt;
use std::sync::Arc;

use super::source::{Source, Span};

/// A position in a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// The source's name, such as a file path.
    pub source: String,
    /// First line (1-based).
    pub line: usize,
    /// First column (1-based, in characters).
    pub column: usize,
    /// Last line.
    pub end_line: usize,
    /// One past the last column.
    pub end_column: usize,
    /// The text of the first line, for showing the error.
    pub line_text: String,
    /// If the source is an included template: where it was included
    /// from, nearest first (`core/cfg/cron.toml:42`).
    pub included_from: Vec<String>,
}

impl Location {
    /// The location of `span` in `src`.
    pub fn new(src: &Source, span: Span) -> Location {
        let (line, column) = src.line_col(span.start);
        let (end_line, end_column) = src.line_col(span.end.max(span.start));
        Location {
            source: src.name.clone(),
            line,
            column,
            end_line,
            end_column,
            line_text: src.line_text(line).to_string(),
            included_from: Vec::new(),
        }
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.source, self.line, self.column)
    }
}

/// One function call in an error's trace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceEntry {
    /// `fn name`, `fn at 5:20` for a function without a name, or the
    /// built-in's name.
    pub function: String,
    /// Where the function was defined, if it was defined in rex.
    pub defined_at: Option<String>,
    /// Where it was called.
    pub called_from: String,
}

/// A rex error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// The code, such as `rex.value.key`.
    pub code: Cow<'static, str>,
    /// The message, for people.
    pub message: String,
    /// A likely fix, if there is one.
    pub hint: Option<Box<str>>,
    /// Where the error is.
    pub location: Option<Box<Location>>,
    /// The function calls that led to the error, innermost first.
    pub trace: Vec<TraceEntry>,
    /// In a template, the `if` branch or `for` pass that was running.
    pub template: Vec<String>,
}

impl Error {
    /// An error with a code and message and no location.
    pub fn new(code: impl Into<Cow<'static, str>>, message: impl Into<String>) -> Error {
        Error {
            code: code.into(),
            message: message.into(),
            hint: None,
            location: None,
            trace: Vec::new(),
            template: Vec::new(),
        }
    }

    /// Add a hint.
    pub fn hint(mut self, hint: impl Into<String>) -> Error {
        self.hint = Some(hint.into().into_boxed_str());
        self
    }

    /// Set the location, unless one is already set.
    pub fn at(mut self, src: &Arc<Source>, span: Span) -> Error {
        if self.location.is_none() {
            self.location = Some(Box::new(Location::new(src, span)));
        }
        self
    }

    /// The category: the part between `rex.` and the next `.`.
    pub fn category(&self) -> &str {
        self.code.split('.').nth(1).unwrap_or("")
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "error[{}]: {}", self.code, self.message)?;
        // The `=` lines line up with the `|` gutter, whose width is that
        // of the line number.
        let mut note = "   ".to_string();
        if let Some(loc) = &self.location {
            let num = loc.line.to_string();
            let pad = " ".repeat(num.len());
            note = format!("{pad} ");
            write!(f, "\n{pad}--> {loc}\n{pad} |\n{num} | {}", loc.line_text)?;
            let width = if loc.end_line == loc.line {
                loc.end_column.saturating_sub(loc.column).max(1)
            } else {
                loc.line_text
                    .chars()
                    .count()
                    .saturating_sub(loc.column - 1)
                    .max(1)
            };
            let lead: String = loc
                .line_text
                .chars()
                .take(loc.column - 1)
                .map(|c| if c == '\t' { '\t' } else { ' ' })
                .collect();
            write!(f, "\n{pad} | {lead}{}", "^".repeat(width))?;
        }
        if let Some(h) = &self.hint {
            write!(f, "\n{note}= hint: {h}")?;
        }
        for t in &self.trace {
            match &t.defined_at {
                Some(d) => write!(f, "\n{note}= in {}, defined at {d}", t.function)?,
                None => write!(f, "\n{note}= in {}", t.function)?,
            }
            write!(f, "\n{note}= called from {}", t.called_from)?;
        }
        for t in &self.template {
            write!(f, "\n{note}= in {t}")?;
        }
        for t in self.location.iter().flat_map(|l| &l.included_from) {
            write!(f, "\n{note}= included from {t}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Error {}

/// Result type for rex.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Error codes, as constants.
pub mod code {
    #![allow(missing_docs)]
    pub const SYNTAX_TOKEN: &str = "rex.syntax.token";
    pub const SYNTAX_UNCLOSED: &str = "rex.syntax.unclosed";
    pub const SYNTAX_NUMBER: &str = "rex.syntax.number";
    pub const SYNTAX_ESCAPE: &str = "rex.syntax.escape";
    pub const SYNTAX_KEY: &str = "rex.syntax.key";
    pub const SYNTAX_PATTERN: &str = "rex.syntax.pattern";
    pub const SYNTAX_RESERVED: &str = "rex.syntax.reserved";
    pub const NAME_UNKNOWN: &str = "rex.name.unknown";
    pub const NAME_DUPLICATE: &str = "rex.name.duplicate";
    pub const NAME_UNINITIALIZED: &str = "rex.name.uninitialized";
    pub const TYPE_OPERAND: &str = "rex.type.operand";
    pub const TYPE_CONDITION: &str = "rex.type.condition";
    pub const TYPE_CALL: &str = "rex.type.call";
    pub const TYPE_ARGUMENTS: &str = "rex.type.arguments";
    pub const TYPE_INDEX: &str = "rex.type.index";
    pub const TYPE_KEY: &str = "rex.type.key";
    pub const TYPE_SPREAD: &str = "rex.type.spread";
    pub const TYPE_PATTERN: &str = "rex.type.pattern";
    pub const VALUE_KEY: &str = "rex.value.key";
    pub const VALUE_INDEX: &str = "rex.value.index";
    pub const VALUE_PATTERN: &str = "rex.value.pattern";
    pub const VALUE_DUPLICATE: &str = "rex.value.duplicate";
    pub const VALUE_OVERFLOW: &str = "rex.value.overflow";
    pub const VALUE_DIVISION: &str = "rex.value.division";
    pub const VALUE_CONVERT: &str = "rex.value.convert";
    pub const VALUE_ARGUMENT: &str = "rex.value.argument";
    pub const VALUE_REGEX: &str = "rex.value.regex";
    pub const VALUE_PATH: &str = "rex.value.path";
    pub const VALUE_JSON: &str = "rex.value.json";
    pub const VALUE_ENV: &str = "rex.value.env";
    pub const LIMIT_DEPTH: &str = "rex.limit.depth";
    pub const LIMIT_NESTING: &str = "rex.limit.nesting";
    pub const LIMIT_STEPS: &str = "rex.limit.steps";
    pub const LIMIT_SIZE: &str = "rex.limit.size";
    pub const LIMIT_REGEX: &str = "rex.limit.regex";
    pub const LIMIT_INCLUDE: &str = "rex.limit.include";
    pub const IO_DISABLED: &str = "rex.io.disabled";
    pub const IO_READ: &str = "rex.io.read";
    pub const USER_ERROR: &str = "rex.user.error";
    pub const USER_ASSERT: &str = "rex.user.assert";
    pub const TEMPLATE_SYNTAX: &str = "rex.template.syntax";
    pub const TEMPLATE_RENDER: &str = "rex.template.render";
    pub const TEMPLATE_INCLUDE_MISSING: &str = "rex.template.include_missing";
    pub const TEMPLATE_INCLUDE_CYCLE: &str = "rex.template.include_cycle";
    pub const TEMPLATE_AFTER_INCLUDE: &str = "rex.template.after_include";
}
