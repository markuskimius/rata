//! The lexer: rex source text to tokens, one at a time.

use super::error::{Error, code};
use super::source::Span;

/// Words that are keywords.
pub const KEYWORDS: &[&str] = &[
    "null", "true", "false", "nan", "inf", "const", "fn", "if", "elif", "else", "for", "in", "end",
    "include",
];

/// Words reserved for later versions.
pub const RESERVED: &[&str] = &[
    "var", "let", "global", "local", "while", "match", "import", "return", "break", "continue",
    "and", "or", "not", "then",
];

/// Punctuation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P {
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Semi,
    Colon,
    Dot,
    QDot,
    Ellipsis,
    Question,
    QQ,
    Assign,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    SlashSlash,
    Percent,
    StarStar,
    Bang,
    AndAnd,
    OrOr,
    /// `%}`, the end of a template block or tag.
    PercentBrace,
}

impl P {
    /// The punctuation's text.
    pub fn text(self) -> &'static str {
        match self {
            P::LParen => "(",
            P::RParen => ")",
            P::LBracket => "[",
            P::RBracket => "]",
            P::LBrace => "{",
            P::RBrace => "}",
            P::Comma => ",",
            P::Semi => ";",
            P::Colon => ":",
            P::Dot => ".",
            P::QDot => "?.",
            P::Ellipsis => "...",
            P::Question => "?",
            P::QQ => "??",
            P::Assign => "=",
            P::Eq => "==",
            P::Ne => "!=",
            P::Lt => "<",
            P::Le => "<=",
            P::Gt => ">",
            P::Ge => ">=",
            P::Plus => "+",
            P::Minus => "-",
            P::Star => "*",
            P::Slash => "/",
            P::SlashSlash => "//",
            P::Percent => "%",
            P::StarStar => "**",
            P::Bang => "!",
            P::AndAnd => "&&",
            P::OrOr => "||",
            P::PercentBrace => "%}",
        }
    }
}

/// A token.
#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    /// An int literal. Up to 2^63, which is only valid after `-`.
    Int(u64),
    /// A float literal.
    Float(f64),
    /// A string literal, with escapes processed.
    Str(String),
    /// A name (not a keyword or reserved word).
    Name(String),
    /// A keyword.
    Kw(&'static str),
    /// A reserved word.
    Reserved(&'static str),
    /// Punctuation.
    P(P),
    /// The end of the text.
    Eof,
}

impl Tok {
    /// A short description for error messages.
    pub fn describe(&self) -> String {
        match self {
            Tok::Int(_) | Tok::Float(_) => "a number".into(),
            Tok::Str(_) => "a string".into(),
            Tok::Name(n) => format!("`{n}`"),
            Tok::Kw(k) | Tok::Reserved(k) => format!("`{k}`"),
            Tok::P(p) => format!("`{}`", p.text()),
            Tok::Eof => "the end".into(),
        }
    }
}

/// A token and where it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// The token.
    pub tok: Tok,
    /// Where it is.
    pub span: Span,
}

/// The lexer.
pub struct Lexer<'a> {
    text: &'a str,
    pos: usize,
    end: usize,
}

fn err(c: &'static str, msg: impl Into<String>, start: usize, end: usize) -> LexError {
    Box::new((Error::new(c, msg), Span::new(start, end)))
}

/// A lexer error: the error and where it is.
pub type LexError = Box<(Error, Span)>;

impl<'a> Lexer<'a> {
    /// A lexer over `text[start..end]`.
    pub fn new(text: &'a str, start: usize, end: usize) -> Lexer<'a> {
        Lexer {
            text,
            pos: start,
            end,
        }
    }

    fn peek_byte(&self, ahead: usize) -> Option<u8> {
        let i = self.pos + ahead;
        if i < self.end {
            Some(self.text.as_bytes()[i])
        } else {
            None
        }
    }

    /// Skip whitespace and comments.
    fn skip_trivia(&mut self) -> std::result::Result<(), LexError> {
        loop {
            match self.peek_byte(0) {
                Some(b' ' | b'\t' | b'\n' | b'\r') => self.pos += 1,
                Some(b'#') => {
                    while let Some(b) = self.peek_byte(0) {
                        if b == b'\n' {
                            break;
                        }
                        self.pos += 1;
                    }
                }
                Some(b'/') if self.peek_byte(1) == Some(b'*') => {
                    let start = self.pos;
                    self.pos += 2;
                    loop {
                        match self.peek_byte(0) {
                            None => {
                                return Err(err(
                                    code::SYNTAX_UNCLOSED,
                                    "this comment is never closed with `*/`",
                                    start,
                                    start + 2,
                                ));
                            }
                            Some(b'*') if self.peek_byte(1) == Some(b'/') => {
                                self.pos += 2;
                                break;
                            }
                            Some(_) => self.pos += 1,
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    /// The next token.
    pub fn next_token(&mut self) -> std::result::Result<Token, LexError> {
        self.skip_trivia()?;
        let start = self.pos;
        let Some(b) = self.peek_byte(0) else {
            return Ok(Token {
                tok: Tok::Eof,
                span: Span::new(start, start),
            });
        };
        let tok = match b {
            b'0'..=b'9' => self.number()?,
            b'"' => Tok::Str(self.string()?),
            b'\'' => Tok::Str(self.raw_string()?),
            b'A'..=b'Z' | b'a'..=b'z' | b'_' => {
                while let Some(b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_') = self.peek_byte(0) {
                    self.pos += 1;
                }
                let word = &self.text[start..self.pos];
                if let Some(k) = KEYWORDS.iter().find(|k| **k == word) {
                    Tok::Kw(k)
                } else if let Some(r) = RESERVED.iter().find(|r| **r == word) {
                    Tok::Reserved(r)
                } else {
                    Tok::Name(word.to_string())
                }
            }
            _ => Tok::P(self.punct()?),
        };
        Ok(Token {
            tok,
            span: Span::new(start, self.pos),
        })
    }

    fn punct(&mut self) -> std::result::Result<P, LexError> {
        let start = self.pos;
        let b0 = self.peek_byte(0).unwrap();
        let b1 = self.peek_byte(1);
        let b2 = self.peek_byte(2);
        let (p, n) = match (b0, b1) {
            (b'.', Some(b'.')) if b2 == Some(b'.') => (P::Ellipsis, 3),
            (b'?', Some(b'.')) => (P::QDot, 2),
            (b'?', Some(b'?')) => (P::QQ, 2),
            (b'=', Some(b'=')) => (P::Eq, 2),
            (b'!', Some(b'=')) => (P::Ne, 2),
            (b'<', Some(b'=')) => (P::Le, 2),
            (b'>', Some(b'=')) => (P::Ge, 2),
            (b'/', Some(b'/')) => (P::SlashSlash, 2),
            (b'*', Some(b'*')) => (P::StarStar, 2),
            (b'&', Some(b'&')) => (P::AndAnd, 2),
            (b'|', Some(b'|')) => (P::OrOr, 2),
            (b'%', Some(b'}')) => (P::PercentBrace, 2),
            (b'(', _) => (P::LParen, 1),
            (b')', _) => (P::RParen, 1),
            (b'[', _) => (P::LBracket, 1),
            (b']', _) => (P::RBracket, 1),
            (b'{', _) => (P::LBrace, 1),
            (b'}', _) => (P::RBrace, 1),
            (b',', _) => (P::Comma, 1),
            (b';', _) => (P::Semi, 1),
            (b':', _) => (P::Colon, 1),
            (b'.', _) => (P::Dot, 1),
            (b'?', _) => (P::Question, 1),
            (b'=', _) => (P::Assign, 1),
            (b'<', _) => (P::Lt, 1),
            (b'>', _) => (P::Gt, 1),
            (b'+', _) => (P::Plus, 1),
            (b'-', _) => (P::Minus, 1),
            (b'*', _) => (P::Star, 1),
            (b'/', _) => (P::Slash, 1),
            (b'%', _) => (P::Percent, 1),
            (b'!', _) => (P::Bang, 1),
            _ => {
                let c = self.text[start..].chars().next().unwrap();
                let hint = match c {
                    '&' => " (did you mean `&&`?)",
                    '|' => " (did you mean `||`?)",
                    '`' => " (strings use \"...\" or '...')",
                    _ => "",
                };
                return Err(err(
                    code::SYNTAX_TOKEN,
                    format!("unexpected character `{c}`{hint}"),
                    start,
                    start + c.len_utf8(),
                ));
            }
        };
        self.pos += n;
        Ok(p)
    }

    /// Read digits (with `_` between them) in `radix`; returns the digits
    /// without underscores.
    fn digits(&mut self, radix: u32) -> std::result::Result<String, LexError> {
        let start = self.pos;
        let mut out = String::new();
        let mut last_us = false;
        while let Some(b) = self.peek_byte(0) {
            let c = b as char;
            if c == '_' {
                if out.is_empty() || last_us {
                    return Err(err(
                        code::SYNTAX_NUMBER,
                        "`_` must be between digits",
                        self.pos,
                        self.pos + 1,
                    ));
                }
                last_us = true;
            } else if c.is_digit(radix) {
                out.push(c);
                last_us = false;
            } else {
                break;
            }
            self.pos += 1;
        }
        if last_us {
            return Err(err(
                code::SYNTAX_NUMBER,
                "`_` must be between digits",
                self.pos - 1,
                self.pos,
            ));
        }
        if out.is_empty() {
            return Err(err(
                code::SYNTAX_NUMBER,
                "expected digits",
                start,
                self.pos.max(start + 1).min(self.end.max(start)),
            ));
        }
        Ok(out)
    }

    fn number(&mut self) -> std::result::Result<Tok, LexError> {
        let start = self.pos;
        let radix = match (self.peek_byte(0), self.peek_byte(1)) {
            (Some(b'0'), Some(b'x')) => 16,
            (Some(b'0'), Some(b'o')) => 8,
            (Some(b'0'), Some(b'b')) => 2,
            _ => 10,
        };
        let tok = if radix != 10 {
            self.pos += 2;
            let d = self.digits(radix)?;
            let v = u64::from_str_radix(&d, radix)
                .ok()
                .filter(|v| *v <= 1 << 63);
            match v {
                Some(v) => Tok::Int(v),
                None => {
                    return Err(err(
                        code::SYNTAX_NUMBER,
                        "this int does not fit in 64 bits",
                        start,
                        self.pos,
                    ));
                }
            }
        } else {
            let int_part = self.digits(10)?;
            if int_part.len() > 1 && int_part.starts_with('0') {
                return Err(err(
                    code::SYNTAX_NUMBER,
                    "a number cannot start with 0 (use 0o for octal)",
                    start,
                    self.pos,
                ));
            }
            let mut text = int_part.clone();
            let mut is_float = false;
            if self.peek_byte(0) == Some(b'.') && matches!(self.peek_byte(1), Some(b'0'..=b'9')) {
                self.pos += 1;
                text.push('.');
                text.push_str(&self.digits(10)?);
                is_float = true;
            }
            if let Some(b'e' | b'E') = self.peek_byte(0) {
                self.pos += 1;
                text.push('e');
                if let Some(s @ (b'+' | b'-')) = self.peek_byte(0) {
                    self.pos += 1;
                    text.push(s as char);
                }
                text.push_str(&self.digits(10)?);
                is_float = true;
            }
            if is_float {
                let f: f64 = text.parse().unwrap();
                if f.is_infinite() {
                    return Err(err(
                        code::SYNTAX_NUMBER,
                        "this number is too large for a float",
                        start,
                        self.pos,
                    ));
                }
                Tok::Float(f)
            } else {
                match int_part.parse::<u64>().ok().filter(|v| *v <= 1 << 63) {
                    Some(v) => Tok::Int(v),
                    None => {
                        return Err(err(
                            code::SYNTAX_NUMBER,
                            "this int does not fit in 64 bits",
                            start,
                            self.pos,
                        ));
                    }
                }
            }
        };
        if let Some(b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.') = self.peek_byte(0)
            && (self.peek_byte(0) != Some(b'.') || matches!(self.peek_byte(1), Some(b'0'..=b'9')))
        {
            let mut e = self.pos + 1;
            while e < self.end && self.text.as_bytes()[e].is_ascii_alphanumeric() {
                e += 1;
            }
            return Err(err(code::SYNTAX_NUMBER, "invalid number", start, e));
        }
        Ok(tok)
    }

    fn unclosed_string(&self, start: usize) -> LexError {
        err(
            code::SYNTAX_UNCLOSED,
            "this string is never closed",
            start,
            start + 1,
        )
    }

    fn raw_string(&mut self) -> std::result::Result<String, LexError> {
        let start = self.pos;
        self.pos += 1;
        let body_start = self.pos;
        match self.text[body_start..self.end].find('\'') {
            Some(i) => {
                self.pos = body_start + i + 1;
                Ok(normalize_newlines(&self.text[body_start..body_start + i]))
            }
            None => Err(self.unclosed_string(start)),
        }
    }

    fn string(&mut self) -> std::result::Result<String, LexError> {
        let start = self.pos;
        self.pos += 1;
        let mut out = String::new();
        loop {
            let rest = &self.text[self.pos..self.end];
            let Some(c) = rest.chars().next() else {
                return Err(self.unclosed_string(start));
            };
            match c {
                '"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                '\r' => {
                    self.pos += 1;
                    if self.peek_byte(0) == Some(b'\n') {
                        self.pos += 1;
                    }
                    out.push('\n');
                }
                '\\' => {
                    let esc_start = self.pos;
                    self.pos += 1;
                    let Some(e) = self.peek_byte(0) else {
                        return Err(self.unclosed_string(start));
                    };
                    self.pos += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => out.push(self.unicode_escape(esc_start)?),
                        _ => {
                            let c = self.text[self.pos - 1..].chars().next().unwrap();
                            return Err(err(
                                code::SYNTAX_ESCAPE,
                                format!("unknown escape `\\{c}`"),
                                esc_start,
                                self.pos - 1 + c.len_utf8(),
                            ));
                        }
                    }
                }
                c => {
                    out.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
    }

    fn hex4(&mut self, esc_start: usize) -> std::result::Result<u32, LexError> {
        let s = self
            .text
            .get(self.pos..(self.pos + 4).min(self.end))
            .unwrap_or("");
        if s.len() == 4 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
            self.pos += 4;
            Ok(u32::from_str_radix(s, 16).unwrap())
        } else {
            Err(err(
                code::SYNTAX_ESCAPE,
                "`\\u` needs 4 hex digits, or `\\u{...}`",
                esc_start,
                self.pos,
            ))
        }
    }

    fn unicode_escape(&mut self, esc_start: usize) -> std::result::Result<char, LexError> {
        if self.peek_byte(0) == Some(b'{') {
            self.pos += 1;
            let ds = self.pos;
            while let Some(b) = self.peek_byte(0) {
                if !b.is_ascii_hexdigit() {
                    break;
                }
                self.pos += 1;
            }
            let digits = &self.text[ds..self.pos];
            if self.peek_byte(0) != Some(b'}') || digits.is_empty() || digits.len() > 6 {
                return Err(err(
                    code::SYNTAX_ESCAPE,
                    "`\\u{...}` needs 1 to 6 hex digits",
                    esc_start,
                    self.pos,
                ));
            }
            self.pos += 1;
            let v = u32::from_str_radix(digits, 16).unwrap();
            return char::from_u32(v).ok_or_else(|| {
                err(
                    code::SYNTAX_ESCAPE,
                    "not a Unicode scalar value",
                    esc_start,
                    self.pos,
                )
            });
        }
        let hi = self.hex4(esc_start)?;
        if (0xD800..0xDC00).contains(&hi) {
            if self.peek_byte(0) == Some(b'\\') && self.peek_byte(1) == Some(b'u') {
                let save = self.pos;
                self.pos += 2;
                let lo = self.hex4(save)?;
                if (0xDC00..0xE000).contains(&lo) {
                    let c = 0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00);
                    return Ok(char::from_u32(c).unwrap());
                }
            }
            return Err(err(
                code::SYNTAX_ESCAPE,
                "unpaired surrogate in `\\u` escape",
                esc_start,
                self.pos,
            ));
        }
        char::from_u32(hi).ok_or_else(|| {
            err(
                code::SYNTAX_ESCAPE,
                "unpaired surrogate in `\\u` escape",
                esc_start,
                self.pos,
            )
        })
    }
}

fn normalize_newlines(s: &str) -> String {
    if s.contains('\r') {
        s.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        s.to_string()
    }
}
