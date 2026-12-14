//! Turns source text into tokens, including Python's INDENT and DEDENT tokens.

use super::{Pos, SyntaxError};

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Name(String),
    Int(i64),
    /// The magnitude `2^63` (`9223372036854775808`), valid only when immediately negated to
    /// form `i64::MIN`.
    IntMin,
    Float(f64),
    Str(String),
    Bytes(Vec<u8>),
    /// The raw text between an f-string's quotes, plus whether it was a raw string. The
    /// parser splits it into literal and expression parts.
    FString {
        body: String,
        raw: bool,
        body_pos: Pos,
    },
    Kw(Kw),
    Op(&'static str),
    Newline,
    Indent,
    Dedent,
    Eof,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kw {
    False,
    None,
    True,
    And,
    As,
    Assert,
    Async,
    Await,
    Break,
    Class,
    Continue,
    Def,
    Del,
    Elif,
    Else,
    Except,
    Finally,
    For,
    From,
    Global,
    If,
    Import,
    In,
    Is,
    Lambda,
    Nonlocal,
    Not,
    Or,
    Pass,
    Raise,
    Return,
    Try,
    While,
    With,
    Yield,
}

fn keyword(s: &str) -> Option<Kw> {
    Some(match s {
        "False" => Kw::False,
        "None" => Kw::None,
        "True" => Kw::True,
        "and" => Kw::And,
        "as" => Kw::As,
        "assert" => Kw::Assert,
        "async" => Kw::Async,
        "await" => Kw::Await,
        "break" => Kw::Break,
        "class" => Kw::Class,
        "continue" => Kw::Continue,
        "def" => Kw::Def,
        "del" => Kw::Del,
        "elif" => Kw::Elif,
        "else" => Kw::Else,
        "except" => Kw::Except,
        "finally" => Kw::Finally,
        "for" => Kw::For,
        "from" => Kw::From,
        "global" => Kw::Global,
        "if" => Kw::If,
        "import" => Kw::Import,
        "in" => Kw::In,
        "is" => Kw::Is,
        "lambda" => Kw::Lambda,
        "nonlocal" => Kw::Nonlocal,
        "not" => Kw::Not,
        "or" => Kw::Or,
        "pass" => Kw::Pass,
        "raise" => Kw::Raise,
        "return" => Kw::Return,
        "try" => Kw::Try,
        "while" => Kw::While,
        "with" => Kw::With,
        "yield" => Kw::Yield,
        _ => return None,
    })
}

/// Operators and delimiters, longest first so that `**=` wins over `**` and `*`.
const OPS: &[&str] = &[
    "**=", "//=", ">>=", "<<=", "...", "->", ":=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=",
    "@=", "**", "//", "<<", ">>", "<=", ">=", "==", "!=", "+", "-", "*", "/", "%", "&", "|", "^",
    "~", "<", ">", "(", ")", "[", "]", "{", "}", ",", ":", ".", ";", "=", "@",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub pos: Pos,
}

/// CPython's limits on open brackets and indentation levels (counting the unindented
/// level). They keep the parser's recursion, and the tree it builds, shallow.
const MAX_BRACKETS: usize = 200;
const MAX_INDENTS: usize = 100;

pub struct Lexer<'a> {
    src: &'a str,
    byte: usize,
    line: u32,
    col: u32,
    indents: Vec<u32>,
    /// Open brackets; newlines and indentation are ignored inside them.
    depth: usize,
    at_line_start: bool,
    tokens: Vec<Token>,
    /// Where each token ends, recorded only for editors ([`Lexer::tokenize_spans`]).
    ends: Option<Vec<Pos>>,
}

impl<'a> Lexer<'a> {
    /// Lexes `src`. `start` is the position of its first character, which lets f-string
    /// expressions report positions in the enclosing file.
    pub fn tokenize(src: &'a str, start: Pos) -> Result<Vec<Token>, SyntaxError> {
        let mut lexer = Lexer {
            src,
            byte: 0,
            line: start.line,
            col: start.col,
            indents: vec![0],
            depth: 0,
            at_line_start: true,
            tokens: Vec::new(),
            ends: None,
        };
        lexer.run()?;
        Ok(lexer.tokens)
    }

    /// Lexes `src` for an editor: the tokens it could read, where each one ends (the
    /// position just past it), and the error that stopped it, if any.
    pub fn tokenize_spans(src: &'a str, start: Pos) -> (Vec<Token>, Vec<Pos>, Option<SyntaxError>) {
        let mut lexer = Lexer {
            src,
            byte: 0,
            line: start.line,
            col: start.col,
            indents: vec![0],
            depth: 0,
            at_line_start: true,
            tokens: Vec::new(),
            ends: Some(Vec::new()),
        };
        let error = lexer.run().err();
        let ends = lexer.ends.take().unwrap_or_default();
        (lexer.tokens, ends, error)
    }

    /// Processes backslash escapes in `src`, as in a normal (non-raw) string literal.
    pub fn unescape(src: &'a str, start: Pos) -> Result<String, SyntaxError> {
        let mut lexer = Lexer {
            src,
            byte: 0,
            line: start.line,
            col: start.col,
            indents: vec![0],
            depth: 0,
            at_line_start: false,
            tokens: Vec::new(),
            ends: None,
        };
        let mut out = String::with_capacity(src.len());
        while let Some(c) = lexer.bump() {
            if c == '\\' {
                lexer.escape(&mut out, false, start)?;
            } else {
                out.push(c);
            }
        }
        Ok(out)
    }

    fn pos(&self) -> Pos {
        Pos {
            line: self.line,
            col: self.col,
        }
    }

    #[inline]
    fn peek(&self) -> Option<char> {
        let b = *self.src.as_bytes().get(self.byte)?;
        if b < 0x80 {
            Some(b as char)
        } else {
            self.src[self.byte..].chars().next()
        }
    }

    #[inline]
    fn peek_at(&self, n: usize) -> Option<char> {
        self.src[self.byte..].chars().nth(n)
    }

    #[inline]
    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.byte += c.len_utf8();
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    #[inline]
    fn byte_offset(&self) -> usize {
        self.byte
    }

    /// Adds a token, once its characters have been read.
    fn push(&mut self, tok: Tok, pos: Pos) {
        let end = self.pos();
        if let Some(ends) = &mut self.ends {
            ends.push(end);
        }
        self.tokens.push(Token { tok, pos });
    }

    fn error<T>(&self, pos: Pos, msg: impl Into<String>) -> Result<T, SyntaxError> {
        Err(SyntaxError {
            msg: msg.into(),
            pos,
        })
    }

    fn run(&mut self) -> Result<(), SyntaxError> {
        loop {
            if self.at_line_start && self.depth == 0 {
                self.indentation()?;
            }
            let Some(c) = self.peek() else { break };
            let pos = self.pos();
            match c {
                ' ' | '\t' | '\x0c' | '\r' => {
                    self.bump();
                }
                '#' => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.bump();
                    }
                }
                '\\' if self.peek_at(1) == Some('\n')
                    || (self.peek_at(1) == Some('\r') && self.peek_at(2) == Some('\n')) =>
                {
                    self.bump();
                    if self.peek() == Some('\r') {
                        self.bump();
                    }
                    self.bump();
                }
                '\n' => {
                    self.bump();
                    if self.depth == 0 {
                        if !matches!(
                            self.tokens.last().map(|t| &t.tok),
                            None | Some(Tok::Newline)
                        ) {
                            self.push(Tok::Newline, pos);
                        }
                        self.at_line_start = true;
                    }
                }
                c if c.is_ascii_digit()
                    || (c == '.' && self.peek_at(1).is_some_and(|d| d.is_ascii_digit())) =>
                {
                    self.number()?
                }
                c if c == '_' || c.is_alphabetic() => self.name_or_string()?,
                '"' | '\'' => self.string(String::new())?,
                _ => self.operator()?,
            }
        }
        let end = self.pos();
        if !matches!(
            self.tokens.last().map(|t| &t.tok),
            None | Some(Tok::Newline)
        ) {
            self.push(Tok::Newline, end);
        }
        while self.indents.len() > 1 {
            self.indents.pop();
            self.push(Tok::Dedent, end);
        }
        self.push(Tok::Eof, end);
        Ok(())
    }

    /// Measures a line's indentation and emits INDENT/DEDENT tokens. Blank and
    /// comment-only lines are skipped.
    fn indentation(&mut self) -> Result<(), SyntaxError> {
        loop {
            let mut width = 0;
            while let Some(c) = self.peek() {
                match c {
                    ' ' => width += 1,
                    '\t' => width = (width / 8 + 1) * 8,
                    '\x0c' => width = 0,
                    _ => break,
                }
                self.bump();
            }
            match self.peek() {
                Some('#') => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.bump();
                    }
                }
                Some('\r') => {
                    self.bump();
                    continue;
                }
                Some('\n') => {}
                None => {
                    self.at_line_start = false;
                    return Ok(());
                }
                Some(_) => {
                    self.at_line_start = false;
                    let pos = self.pos();
                    let current = *self.indents.last().unwrap();
                    if width > current {
                        if self.indents.len() >= MAX_INDENTS {
                            return self.error(pos, "too many levels of indentation");
                        }
                        self.indents.push(width);
                        self.push(Tok::Indent, pos);
                    } else {
                        while width < *self.indents.last().unwrap() {
                            self.indents.pop();
                            self.push(Tok::Dedent, pos);
                        }
                        if width != *self.indents.last().unwrap() {
                            return self
                                .error(pos, "unindent does not match any outer indentation level");
                        }
                    }
                    return Ok(());
                }
            }
            // Blank or comment-only line: skip its newline and measure the next line.
            self.bump();
        }
    }

    fn name_or_string(&mut self) -> Result<(), SyntaxError> {
        let pos = self.pos();
        let start = self.byte_offset();
        while self.peek().is_some_and(|c| c == '_' || c.is_alphanumeric()) {
            self.bump();
        }
        let word = &self.src[start..self.byte_offset()];
        if matches!(self.peek(), Some('"' | '\'')) {
            let prefix = word.to_ascii_lowercase();
            if matches!(
                prefix.as_str(),
                "r" | "b" | "f" | "rb" | "br" | "fr" | "rf" | "u"
            ) {
                return self.string(prefix);
            }
        }
        let tok = match keyword(word) {
            Some(kw) => Tok::Kw(kw),
            None => Tok::Name(word.to_string()),
        };
        self.push(tok, pos);
        Ok(())
    }

    fn number(&mut self) -> Result<(), SyntaxError> {
        let pos = self.pos();
        let start = self.byte_offset();
        let radix = if self.peek() == Some('0') {
            match self.peek_at(1).map(|c| c.to_ascii_lowercase()) {
                Some('x') => 16,
                Some('o') => 8,
                Some('b') => 2,
                _ => 10,
            }
        } else {
            10
        };
        if radix != 10 {
            self.bump();
            self.bump();
            let digits_start = self.byte_offset();
            while self
                .peek()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                self.bump();
            }
            let digits: String = self.src[digits_start..self.byte_offset()]
                .chars()
                .filter(|&c| c != '_')
                .collect();
            return match u64::from_str_radix(&digits, radix) {
                Ok(n) if n <= i64::MAX as u64 => {
                    self.push(Tok::Int(n as i64), pos);
                    Ok(())
                }
                Ok(n) if n == 1u64 << 63 => {
                    self.push(Tok::IntMin, pos);
                    Ok(())
                }
                _ => self.error(
                    pos,
                    format!(
                        "invalid or too large integer literal '{}'",
                        &self.src[start..self.byte_offset()]
                    ),
                ),
            };
        }

        let mut is_float = false;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == '_' {
                self.bump();
            } else if c == '.' && !is_float {
                is_float = true;
                self.bump();
            } else if (c == 'e' || c == 'E')
                && (self.peek_at(1).is_some_and(|d| d.is_ascii_digit())
                    || (matches!(self.peek_at(1), Some('+' | '-'))
                        && self.peek_at(2).is_some_and(|d| d.is_ascii_digit())))
            {
                is_float = true;
                self.bump();
                if matches!(self.peek(), Some('+' | '-')) {
                    self.bump();
                }
            } else {
                break;
            }
        }
        if self.peek().is_some_and(|c| c == 'j' || c == 'J') {
            return self.error(pos, "complex numbers are not supported in ComputePy");
        }
        let text: String = self.src[start..self.byte_offset()]
            .chars()
            .filter(|&c| c != '_')
            .collect();
        if is_float {
            match text.parse::<f64>() {
                Ok(f) => self.push(Tok::Float(f), pos),
                Err(_) => return self.error(pos, format!("invalid number '{text}'")),
            }
        } else {
            match text.parse::<u64>() {
                Ok(n) if n <= i64::MAX as u64 => self.push(Tok::Int(n as i64), pos),
                Ok(n) if n == 1u64 << 63 => self.push(Tok::IntMin, pos),
                _ => {
                    return self.error(
                        pos,
                        format!(
                            "integer literal {text} is too large (ComputePy integers are 64-bit)"
                        ),
                    );
                }
            }
        }
        Ok(())
    }

    fn string(&mut self, prefix: String) -> Result<(), SyntaxError> {
        let pos = Pos {
            line: self.line,
            col: self.col - prefix.chars().count() as u32,
        };
        let raw = prefix.contains('r');
        let is_bytes = prefix.contains('b');
        let is_f = prefix.contains('f');
        let quote = self.bump().unwrap();
        let triple = self.peek() == Some(quote) && self.peek_at(1) == Some(quote);
        if triple {
            self.bump();
            self.bump();
        }
        let body_pos = self.pos();
        let body_start = self.byte_offset();
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return self.error(pos, "unterminated string literal");
            };
            if c == quote
                && (!triple || (self.peek_at(1) == Some(quote) && self.peek_at(2) == Some(quote)))
            {
                break;
            }
            if c == '\n' && !triple {
                return self.error(
                    pos,
                    "unterminated string literal (strings can't span lines unless triple-quoted)",
                );
            }
            if c == '\\' {
                if raw || is_f {
                    // Raw strings keep backslashes; f-strings process escapes when the
                    // parser splits them, so keep the escape and the next character.
                    let bs = self.bump().unwrap();
                    if raw && self.peek() == Some('\n') && !triple {
                        return self.error(
                            pos,
                            "unterminated string literal (strings can't span lines unless triple-quoted)",
                        );
                    }
                    if !is_f {
                        out.push(bs);
                    }
                    if let Some(next) = self.bump()
                        && !is_f
                    {
                        out.push(next);
                    }
                    continue;
                }
                self.bump();
                self.escape(&mut out, is_bytes, pos)?;
                continue;
            }
            if is_bytes && !c.is_ascii() {
                return self.error(pos, "bytes literals can only contain ASCII characters");
            }
            let ch = self.bump().unwrap();
            if !is_f {
                out.push(ch);
            }
        }
        let body_end = self.byte_offset();
        self.bump();
        if triple {
            self.bump();
            self.bump();
        }
        if is_f {
            let body = self.src[body_start..body_end].to_string();
            self.push(
                Tok::FString {
                    body,
                    raw,
                    body_pos,
                },
                pos,
            );
        } else if is_bytes {
            // Escapes like \xff were pushed as chars U+0000..U+00FF; map them back to bytes.
            let bytes = out.chars().map(|c| c as u32 as u8).collect();
            self.push(Tok::Bytes(bytes), pos);
        } else {
            self.push(Tok::Str(out), pos);
        }
        Ok(())
    }

    fn escape(&mut self, out: &mut String, is_bytes: bool, pos: Pos) -> Result<(), SyntaxError> {
        let Some(c) = self.bump() else {
            return self.error(pos, "unterminated string literal");
        };
        match c {
            '\n' => {}
            '\\' => out.push('\\'),
            '\'' => out.push('\''),
            '"' => out.push('"'),
            'a' => out.push('\x07'),
            'b' => out.push('\x08'),
            'f' => out.push('\x0c'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'v' => out.push('\x0b'),
            '0'..='7' => {
                let mut n = c.to_digit(8).unwrap();
                for _ in 0..2 {
                    match self.peek().and_then(|c| c.to_digit(8)) {
                        Some(d) => {
                            n = n * 8 + d;
                            self.bump();
                        }
                        None => break,
                    }
                }
                self.push_code(out, n, is_bytes, pos)?;
            }
            'x' => {
                let n = self.hex_digits(2, pos)?;
                self.push_code(out, n, is_bytes, pos)?;
            }
            'u' if !is_bytes => {
                let n = self.hex_digits(4, pos)?;
                self.push_code(out, n, false, pos)?;
            }
            'U' if !is_bytes => {
                let n = self.hex_digits(8, pos)?;
                self.push_code(out, n, false, pos)?;
            }
            other => {
                // Unknown escapes are kept as-is, as in Python.
                out.push('\\');
                out.push(other);
            }
        }
        Ok(())
    }

    fn hex_digits(&mut self, n: usize, pos: Pos) -> Result<u32, SyntaxError> {
        let mut value = 0;
        for _ in 0..n {
            match self.peek().and_then(|c| c.to_digit(16)) {
                Some(d) => {
                    value = value * 16 + d;
                    self.bump();
                }
                None => {
                    return self.error(
                        pos,
                        format!("truncated \\x, \\u or \\U escape: expected {n} hex digits"),
                    );
                }
            }
        }
        Ok(value)
    }

    fn push_code(
        &self,
        out: &mut String,
        n: u32,
        is_bytes: bool,
        pos: Pos,
    ) -> Result<(), SyntaxError> {
        if is_bytes && n > 0xFF {
            return self.error(pos, "byte escape out of range");
        }
        match char::from_u32(n) {
            Some(c) => {
                out.push(c);
                Ok(())
            }
            None => self.error(pos, format!("invalid character code {n:#x}")),
        }
    }

    fn operator(&mut self) -> Result<(), SyntaxError> {
        let pos = self.pos();
        let rest = &self.src[self.byte_offset()..];
        // Only operators starting with this character can match (longest first, as in
        // `OPS`).
        let first = rest.as_bytes()[0];
        let Some(op) = OPS
            .iter()
            .find(|op| op.as_bytes()[0] == first && rest.starts_with(**op))
        else {
            let c = self.peek().unwrap();
            return self.error(pos, format!("unexpected character {c:?}"));
        };
        for _ in 0..op.len() {
            self.bump();
        }
        match *op {
            "(" | "[" | "{" if self.depth == MAX_BRACKETS => {
                return self.error(pos, "too many nested parentheses");
            }
            "(" | "[" | "{" => self.depth += 1,
            ")" | "]" | "}" => self.depth = self.depth.saturating_sub(1),
            _ => {}
        }
        self.push(Tok::Op(op), pos);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(src: &str) -> Vec<Tok> {
        Lexer::tokenize(src, Pos { line: 1, col: 1 })
            .unwrap()
            .into_iter()
            .map(|t| t.tok)
            .collect()
    }

    fn err(src: &str) -> String {
        Lexer::tokenize(src, Pos { line: 1, col: 1 })
            .unwrap_err()
            .msg
    }

    #[test]
    fn indentation_produces_indent_and_dedent() {
        let t = toks("if x:\n    y\n\n    # comment\n    z\nw\n");
        use Tok::*;
        assert_eq!(
            t,
            vec![
                Kw(super::Kw::If),
                Name("x".into()),
                Op(":"),
                Newline,
                Indent,
                Name("y".into()),
                Newline,
                Name("z".into()),
                Newline,
                Dedent,
                Name("w".into()),
                Newline,
                Eof
            ]
        );
    }

    #[test]
    fn brackets_join_lines() {
        let t = toks("x = (1,\n  2)\n");
        assert!(!t[..t.len() - 2].contains(&Tok::Newline));
    }

    #[test]
    fn numbers() {
        assert_eq!(
            toks("0x1F 0b101 0o17 1_000 3.5 1e3 .5")[..7],
            [
                Tok::Int(31),
                Tok::Int(5),
                Tok::Int(15),
                Tok::Int(1000),
                Tok::Float(3.5),
                Tok::Float(1000.0),
                Tok::Float(0.5)
            ]
        );
        assert!(err("99999999999999999999").contains("64-bit"));
        assert!(err("3j").contains("complex"));
    }

    #[test]
    fn strings_and_escapes() {
        assert_eq!(
            toks(r#""a\tb" 'c\'d' r"\n" "\x41\u00e9""#)[..4],
            [
                Tok::Str("a\tb".into()),
                Tok::Str("c'd".into()),
                Tok::Str("\\n".into()),
                Tok::Str("Aé".into())
            ]
        );
        assert_eq!(toks("'''a\nb'''")[0], Tok::Str("a\nb".into()));
        assert_eq!(toks(r"b'\xff\x00'")[0], Tok::Bytes(vec![0xff, 0]));
        assert!(err("'abc").contains("unterminated"));
    }

    #[test]
    fn fstrings_keep_their_body() {
        match &toks("f'x={x!r:>4}'")[0] {
            Tok::FString { body, .. } => assert_eq!(body, "x={x!r:>4}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn longest_operator_wins() {
        assert_eq!(toks("a **= b")[1], Tok::Op("**="));
        assert_eq!(toks("a // b")[1], Tok::Op("//"));
    }

    #[test]
    fn bad_dedent_is_an_error() {
        assert!(err("if x:\n    y\n  z\n").contains("unindent"));
    }
}
