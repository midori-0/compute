//! Lexing and parsing ComputePy source into a syntax tree.

pub mod ast;
mod lexer;
mod parser;

use std::fmt;

pub use lexer::Tok;
pub use parser::{parse_module, parse_module_at};

/// A token and the span of source it covers, for editors.
#[derive(Clone, Debug, PartialEq)]
pub struct TokenSpan {
    pub tok: Tok,
    pub start: Pos,
    /// The position just past the token's last character.
    pub end: Pos,
}

/// Lexes `src` for an editor, such as for highlighting: the tokens up to the first error,
/// each with its span, and that error. `start` is the position of `src`'s first character,
/// so part of a file can be lexed on its own.
pub fn tokens(src: &str, start: Pos) -> (Vec<TokenSpan>, Option<SyntaxError>) {
    let (tokens, ends, error) = lexer::Lexer::tokenize_spans(src, start);
    let spans = tokens
        .into_iter()
        .zip(ends)
        .map(|(t, end)| TokenSpan {
            tok: t.tok,
            start: t.pos,
            end,
        })
        .collect();
    (spans, error)
}

/// A 1-based line and column in a source file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Pos {
    pub line: u32,
    pub col: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntaxError {
    pub msg: String,
    pub pos: Pos,
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.pos.line, self.pos.col, self.msg
        )
    }
}

impl std::error::Error for SyntaxError {}

#[cfg(test)]
mod tests;
