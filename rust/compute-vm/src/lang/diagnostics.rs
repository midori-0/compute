//! Syntax and compile errors, from the real ComputePy compiler.

use super::highlight::Lexed;
use super::text::Text;

/// An error to underline, as the editor sees positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub message: String,
}

/// The compiler's error for the text, if any. The compiler stops at its first error, as
/// CPython does, so there is at most one.
pub fn check(text: &Text, tokens: &[Lexed]) -> Vec<Diagnostic> {
    match compute_lang::compiler::compile(text.src, "<editor>") {
        Ok(_) => Vec::new(),
        Err(e) => {
            let at = text.index(e.pos);
            let (start, end) = extent(text, tokens, at);
            let (line, col) = text.editor_pos(start);
            let (end_line, end_col) = text.editor_pos(end);
            vec![Diagnostic {
                line,
                col,
                end_line,
                end_col,
                message: e.msg,
            }]
        }
    }
}

/// What to underline for an error at `at`: the token there, or at the end of a line the
/// token before it on that line (where a missing `:` or `)` belongs), or one character.
fn extent(text: &Text, tokens: &[Lexed], at: usize) -> (usize, usize) {
    if let Some(t) = tokens.iter().find(|t| t.start <= at && at < t.end) {
        return (t.start, t.end);
    }
    let line_start = text.line_start(at);
    let at_line_end = text.slice(at, text.line_end(at)).trim().is_empty();
    if at_line_end
        && let Some(t) = tokens
            .iter()
            .rev()
            .find(|t| t.end <= at && t.start >= line_start)
    {
        return (t.start, t.end);
    }
    let end = (at + 1).min(text.line_end(at)).max(at);
    if end > at {
        (at, end)
    } else {
        (at.saturating_sub(1).max(line_start), at)
    }
}

#[cfg(test)]
mod tests {
    use super::super::highlight::lex;
    use super::*;

    fn check_src(src: &str) -> Vec<Diagnostic> {
        let text = Text::new(src);
        let lexing = lex(&text);
        check(&text, &lexing.tokens)
    }

    #[test]
    fn valid_text_has_no_errors() {
        assert_eq!(
            check_src("import screen\nfor i in range(3):\n    print(i)\n"),
            []
        );
        assert_eq!(check_src(""), []);
    }

    #[test]
    fn errors_underline_the_token_they_name() {
        let d = check_src("import screen, time\nfrom events import *\n");
        assert_eq!(
            d,
            [Diagnostic {
                line: 1,
                col: 19,
                end_line: 1,
                end_col: 20,
                message: "'from ... import *' is not supported. Import the names you need".into()
            }]
        );
        // A missing colon underlines the end of its line's last token.
        let d = check_src("while poll() is None\n    pass\n");
        assert_eq!((d[0].line, d[0].col, d[0].end_col), (0, 16, 20));
        assert!(d[0].message.starts_with("expected ':'"), "{d:?}");
        // Compile errors from the scope rules, not just the parser.
        let d = check_src("def f():\n    x = 1\n    global x\n");
        assert!(
            d[0].message.contains("before its global declaration"),
            "{d:?}"
        );
    }

    #[test]
    fn hostile_text_reports_errors_instead_of_crashing() {
        for src in [
            "(".repeat(10_000),
            "x = ".to_string() + &"-".repeat(50_000) + "1",
            "if x:\n".repeat(200) + "pass",
            "\0\0\0".to_string(),
            "x = 99999999999999999999999\n".to_string(),
            "def f(a, a): pass".to_string(),
        ] {
            let d = check_src(&src);
            assert_eq!(d.len(), 1, "{}", &src[..src.len().min(40)]);
            assert!(d[0].end_line > d[0].line || d[0].end_col >= d[0].col);
        }
    }
}
