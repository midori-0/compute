//! Highlighting from the real ComputePy lexer.
//!
//! The lexer stops at its first error, but an editor's text is often mid-edit: a string
//! still being typed, a stray character. So lexing starts again after each error, and
//! what the error covered is marked (the rest of an unclosed string as a string, other
//! unreadable text as invalid), so one typo never leaves the rest of the file plain.

use std::collections::HashSet;
use std::sync::LazyLock;

use compute_lang::syntax::{self, Tok};
use compute_protocol::msg::lang as k;

use super::text::Text;

/// A token, by character index.
#[derive(Clone, Debug)]
pub struct Lexed {
    pub tok: Tok,
    pub start: usize,
    pub end: usize,
}

/// What the lexer read, and the spans its errors covered.
pub struct Lexing {
    pub tokens: Vec<Lexed>,
    /// `(start, end, kind)` for text the lexer stopped on.
    pub covered: Vec<(usize, usize, u8)>,
}

/// A highlighted span on one line, as the editor sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub line: u32,
    pub col: u32,
    pub len: u32,
    pub kind: u8,
}

/// The most times lexing starts again: one per error, each further on.
const MAX_RESTARTS: usize = 10_000;

/// Lexes the whole text, starting again after each error.
pub fn lex(text: &Text) -> Lexing {
    let mut tokens = Vec::new();
    let mut covered = Vec::new();
    let mut at = 0;
    for _ in 0..MAX_RESTARTS {
        let (spans, error) = syntax::tokens(&text.src[text.byte(at)..], text.lexer_pos(at));
        for s in spans {
            if matches!(s.tok, Tok::Newline | Tok::Indent | Tok::Dedent | Tok::Eof) {
                continue;
            }
            let (start, end) = (text.index(s.start), text.index(s.end));
            if end > start {
                tokens.push(Lexed {
                    tok: s.tok,
                    start,
                    end,
                });
            }
        }
        let Some(error) = error else { break };
        let p = text.index(error.pos).max(at);
        let next = if error.msg.starts_with("unterminated string literal") {
            if is_triple_quoted(text, p) {
                // Everything after an unclosed triple quote is inside it.
                covered.push((p, text.len(), k::TOKEN_STRING));
                break;
            }
            let end = text.line_end(p);
            covered.push((p, end, k::TOKEN_STRING));
            end
        } else if error.msg.contains("indent") {
            // Indentation the lexer can't follow: carry on from the line's first token
            // with fresh indentation; nothing on the line is wrong in itself.
            if p > at { p } else { text.line_end(p) }
        } else {
            let mut q = p;
            while q < text.len() && !text.chars[q].is_whitespace() {
                q += 1;
            }
            let q = q.max(p + 1).min(text.len());
            covered.push((p, q, k::TOKEN_INVALID));
            q
        };
        if next <= at || next >= text.len() {
            break;
        }
        at = next;
    }
    tokens.sort_by_key(|t| t.start);
    Lexing { tokens, covered }
}

fn is_triple_quoted(text: &Text, mut p: usize) -> bool {
    while p < text.len() && text.chars[p].is_ascii_alphabetic() {
        p += 1;
    }
    let q = text.chars.get(p).copied();
    matches!(q, Some('"' | '\''))
        && text.chars.get(p + 1).copied() == q
        && text.chars.get(p + 2).copied() == q
}

/// What each name in the text is, where the tokens alone can tell.
pub struct Names {
    /// Names bound to modules by `import`.
    pub modules: HashSet<String>,
    /// Classes the text defines.
    pub classes: HashSet<String>,
}

pub fn names(text: &Text, tokens: &[Lexed]) -> Names {
    let mut modules = HashSet::new();
    let mut classes = HashSet::new();
    let word = |i: usize| text.slice(tokens[i].start, tokens[i].end);
    for (i, t) in tokens.iter().enumerate() {
        if !matches!(t.tok, Tok::Kw(_)) {
            continue;
        }
        match word(i) {
            // `import a.b as c, d`: the names bound are `c` and `d`.
            "import" if starts_line(text, t.start) => {
                let mut j = i + 1;
                while j < tokens.len() && matches!(tokens[j].tok, Tok::Name(_)) {
                    let first = word(j);
                    while j + 2 < tokens.len()
                        && word(j + 1) == "."
                        && matches!(tokens[j + 2].tok, Tok::Name(_))
                    {
                        j += 2;
                    }
                    if j + 2 < tokens.len() && word(j + 1) == "as" {
                        modules.insert(word(j + 2).to_string());
                        j += 2;
                    } else {
                        modules.insert(first.to_string());
                    }
                    j += 1;
                    if j < tokens.len() && word(j) == "," {
                        j += 1;
                    } else {
                        break;
                    }
                }
            }
            "class" => {
                if let Some(next) = tokens.get(i + 1).filter(|n| matches!(n.tok, Tok::Name(_))) {
                    classes.insert(text.slice(next.start, next.end).to_string());
                }
            }
            _ => {}
        }
    }
    Names { modules, classes }
}

/// Whether only whitespace comes before `index` on its line.
fn starts_line(text: &Text, index: usize) -> bool {
    text.slice(text.line_start(index), index).trim().is_empty()
}

/// The builtins' names, sorted.
static BUILTINS: LazyLock<Vec<&'static str>> = LazyLock::new(compute_lang::vm::builtin_names);

/// Whether `name` is a builtin: a function, type or exception every program can use.
fn is_builtin(name: &str) -> bool {
    BUILTINS.binary_search(&name).is_ok()
}

/// What part of an import statement a token is in.
#[derive(Clone, Copy, PartialEq)]
enum Import {
    None,
    /// `import a.b as c`: every name is a module.
    Modules,
    /// `from a.b ...`: the module's name.
    From,
    /// `... import x, y as z`: names from the module, whatever they are.
    Members,
}

/// The highlighting kind of each token.
pub fn classify(text: &Text, tokens: &[Lexed], names: &Names) -> Vec<u8> {
    let word = |i: usize| text.slice(tokens[i].start, tokens[i].end);
    let mut kinds = Vec::with_capacity(tokens.len());
    let mut import = Import::None;
    for i in 0..tokens.len() {
        let line_start = starts_line(text, tokens[i].start);
        if line_start {
            import = Import::None;
        }
        let prev = if i > 0 { word(i - 1) } else { "" };
        let next = if i + 1 < tokens.len() {
            word(i + 1)
        } else {
            ""
        };
        let kind = match &tokens[i].tok {
            Tok::Kw(_) => {
                match word(i) {
                    "import" if line_start => import = Import::Modules,
                    "from" if line_start => import = Import::From,
                    "import" if import == Import::From => import = Import::Members,
                    _ => {}
                }
                if matches!(word(i), "True" | "False" | "None") {
                    k::TOKEN_CONSTANT
                } else {
                    k::TOKEN_KEYWORD
                }
            }
            Tok::Int(_) | Tok::IntMin | Tok::Float(_) => k::TOKEN_NUMBER,
            Tok::Str(_) | Tok::Bytes(_) | Tok::FString { .. } => k::TOKEN_STRING,
            Tok::Op("@") if line_start => k::TOKEN_DECORATOR,
            Tok::Op(_) => k::TOKEN_PUNCTUATION,
            Tok::Name(n) => {
                if import == Import::Modules || import == Import::From {
                    k::TOKEN_MODULE
                } else if i > 0 && prev == "@" && starts_line(text, tokens[i - 1].start) {
                    k::TOKEN_DECORATOR
                } else if prev == "def" {
                    k::TOKEN_FUNCTION
                } else if prev == "class" || (prev != "." && names.classes.contains(n.as_str())) {
                    k::TOKEN_CLASS
                } else if n == "self" || n == "cls" {
                    k::TOKEN_SELF
                } else if prev == "." {
                    if next == "(" {
                        k::TOKEN_FUNCTION
                    } else {
                        k::TOKEN_NAME
                    }
                } else if names.modules.contains(n.as_str()) {
                    k::TOKEN_MODULE
                } else if is_builtin(n) {
                    k::TOKEN_BUILTIN
                } else if next == "(" {
                    k::TOKEN_FUNCTION
                } else if n.len() > 1
                    && n.chars().any(|c| c.is_ascii_uppercase())
                    && n.chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                {
                    k::TOKEN_CONSTANT
                } else {
                    k::TOKEN_NAME
                }
            }
            Tok::Newline | Tok::Indent | Tok::Dedent | Tok::Eof => k::TOKEN_NAME,
        };
        kinds.push(kind);
    }
    kinds
}

/// Comments: a `#` outside every token runs to the end of its line.
fn comments(text: &Text, occupied: &[(usize, usize)]) -> Vec<(usize, usize, u8)> {
    let mut out = Vec::new();
    let mut next = 0;
    let mut i = 0;
    while i < text.len() {
        while next < occupied.len() && occupied[next].1 <= i {
            next += 1;
        }
        if next < occupied.len() && occupied[next].0 <= i {
            i = occupied[next].1;
            continue;
        }
        if text.chars[i] == '#' {
            let end = text.line_end(i);
            out.push((i, end, k::TOKEN_COMMENT));
            i = end;
        }
        i += 1;
    }
    out
}

/// Every highlighted span of the text, one line each, in order.
pub fn highlight(text: &Text, lexing: &Lexing) -> Vec<Span> {
    let names = names(text, &lexing.tokens);
    let kinds = classify(text, &lexing.tokens, &names);
    let mut spans: Vec<(usize, usize, u8)> = lexing
        .tokens
        .iter()
        .zip(kinds)
        .filter(|(_, kind)| *kind != k::TOKEN_NAME)
        .map(|(t, kind)| (t.start, t.end, kind))
        .collect();
    spans.extend(&lexing.covered);
    let mut occupied: Vec<(usize, usize)> =
        lexing.tokens.iter().map(|t| (t.start, t.end)).collect();
    occupied.extend(lexing.covered.iter().map(|&(s, e, _)| (s, e)));
    occupied.sort_unstable();
    spans.extend(comments(text, &occupied));
    spans.sort_unstable();
    // Split spans that cross lines, as triple-quoted strings do.
    let mut out = Vec::with_capacity(spans.len());
    for (start, end, kind) in spans {
        let mut s = start;
        while s < end {
            let line_end = text.line_end(s).min(end);
            let (line, col) = text.editor_pos(s);
            let (_, end_col) = text.editor_pos(line_end);
            if end_col > col {
                out.push(Span {
                    line,
                    col,
                    len: end_col - col,
                    kind,
                });
            }
            s = line_end + 1;
        }
    }
    // Re-sort after splitting multi-line spans and drop overlapping duplicates so encoded
    // deltas are always monotonic and non-overlapping.
    out.sort_unstable_by_key(|s| (s.line, s.col));
    let mut clean: Vec<Span> = Vec::with_capacity(out.len());
    for s in out {
        if let Some(prev) = clean.last()
            && prev.line == s.line
            && s.col < prev.col.saturating_add(prev.len)
        {
            continue;
        }
        clean.push(s);
    }
    clean
}

/// Encodes spans as [`compute_protocol::msg::lang`] describes, stopping cleanly before
/// exceeding `max_bytes` so an `ANALYSIS` message always fits in the bridge ring.
pub fn encode_capped(spans: &[Span], max_bytes: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity((spans.len() * 4).min(max_bytes));
    let (mut line, mut col) = (0u32, 0u32);
    for s in spans {
        let Some(delta_line) = s.line.checked_sub(line) else {
            continue;
        };
        let column = if delta_line == 0 {
            let Some(c) = s.col.checked_sub(col) else {
                continue;
            };
            c
        } else {
            s.col
        };
        let before = out.len();
        for v in [delta_line, column, s.len] {
            leb128(&mut out, v);
        }
        out.push(s.kind);
        if out.len() > max_bytes {
            out.truncate(before);
            break;
        }
        (line, col) = (s.line, s.col);
    }
    out
}

/// Encodes spans as [`compute_protocol::msg::lang`] describes.
#[cfg(test)]
pub fn encode(spans: &[Span]) -> Vec<u8> {
    encode_capped(spans, usize::MAX)
}

fn leb128(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(src: &str) -> Vec<(String, u8)> {
        let text = Text::new(src);
        let lexing = lex(&text);
        let lines: Vec<&str> = src.split('\n').collect();
        highlight(&text, &lexing)
            .into_iter()
            .map(|s| {
                let line: Vec<u16> = lines[s.line as usize].encode_utf16().collect();
                let part = &line[s.col as usize..(s.col + s.len) as usize];
                (String::from_utf16(part).unwrap(), s.kind)
            })
            .collect()
    }

    fn kind_of(spans: &[(String, u8)], text: &str) -> Option<u8> {
        spans.iter().find(|(t, _)| t == text).map(|&(_, k)| k)
    }

    #[test]
    fn highlights_a_valid_program() {
        let s = spans(
            "# Chart\nimport screen, time\nfrom events import poll\n\nCOLORS = [0x5AA0FF, 1.5]\n\nclass Chart:\n    def draw(self, n=None):\n        screen.rect(1, 2)\n        print(f\"{n}\", 'a')  # done\n        return Chart()\n\n@on(\"key\")\ndef key(e):\n    pass\n",
        );
        let want = [
            ("# Chart", k::TOKEN_COMMENT),
            ("import", k::TOKEN_KEYWORD),
            ("screen", k::TOKEN_MODULE),
            ("events", k::TOKEN_MODULE),
            ("COLORS", k::TOKEN_CONSTANT),
            ("0x5AA0FF", k::TOKEN_NUMBER),
            ("1.5", k::TOKEN_NUMBER),
            ("Chart", k::TOKEN_CLASS),
            ("draw", k::TOKEN_FUNCTION),
            ("self", k::TOKEN_SELF),
            ("None", k::TOKEN_CONSTANT),
            ("rect", k::TOKEN_FUNCTION),
            ("print", k::TOKEN_BUILTIN),
            ("f\"{n}\"", k::TOKEN_STRING),
            ("'a'", k::TOKEN_STRING),
            ("# done", k::TOKEN_COMMENT),
            ("@", k::TOKEN_DECORATOR),
            ("on", k::TOKEN_DECORATOR),
            ("key", k::TOKEN_FUNCTION),
            ("(", k::TOKEN_PUNCTUATION),
        ];
        for (text, kind) in want {
            assert_eq!(kind_of(&s, text), Some(kind), "{text:?} in {s:?}");
        }
        // Plain names aren't sent at all.
        assert_eq!(kind_of(&s, "n"), None);
    }

    #[test]
    fn keeps_highlighting_past_errors() {
        // An unclosed string while typing, and a stray character, mid-file.
        let s = spans("x = \"hel\ny = 2 $ 3\nprint(y)  # ok\n");
        assert_eq!(kind_of(&s, "\"hel"), Some(k::TOKEN_STRING));
        assert_eq!(kind_of(&s, "$"), Some(k::TOKEN_INVALID));
        assert_eq!(kind_of(&s, "3"), Some(k::TOKEN_NUMBER));
        assert_eq!(kind_of(&s, "print"), Some(k::TOKEN_BUILTIN));
        assert_eq!(kind_of(&s, "# ok"), Some(k::TOKEN_COMMENT));
        // An unclosed triple-quoted string takes the rest of the file, line by line.
        let s = spans("a = 1\nb = '''doc\nstill\n");
        assert_eq!(kind_of(&s, "'''doc"), Some(k::TOKEN_STRING));
        assert_eq!(kind_of(&s, "still"), Some(k::TOKEN_STRING));
        // Indentation the lexer can't follow.
        let s = spans("if x:\n        a = 1\n    b = 2\n");
        assert_eq!(kind_of(&s, "2"), Some(k::TOKEN_NUMBER));
    }

    #[test]
    fn spans_are_in_utf16_columns() {
        let s = spans("s = '😀' + 'x'\n");
        assert_eq!(kind_of(&s, "'😀'"), Some(k::TOKEN_STRING));
        assert_eq!(kind_of(&s, "'x'"), Some(k::TOKEN_STRING));
    }

    #[test]
    fn hostile_text_never_panics() {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let alphabet: Vec<char> = "ab_ 0123'\"\\#:()[]{}.,=+-*/@$\n\t\r😀é\u{0}"
            .chars()
            .collect();
        for _ in 0..3000 {
            let len = (next() % 80) as usize;
            let src: String = (0..len)
                .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
                .collect();
            let text = Text::new(&src);
            let spans = highlight(&text, &lex(&text));
            for s in &spans {
                assert!(s.len > 0);
            }
            let _ = encode(&spans);
        }
        // Deep nesting and very long lines.
        for src in [
            "(".repeat(5000),
            "x = ".to_string() + &"1+".repeat(20000) + "1",
            "\"".repeat(10001),
        ] {
            let text = Text::new(&src);
            let _ = highlight(&text, &lex(&text));
        }
    }

    #[test]
    fn encodes_relative_positions() {
        let spans = [
            Span {
                line: 0,
                col: 2,
                len: 3,
                kind: 1,
            },
            Span {
                line: 0,
                col: 7,
                len: 200,
                kind: 2,
            },
            Span {
                line: 3,
                col: 1,
                len: 1,
                kind: 3,
            },
        ];
        assert_eq!(encode(&spans), [0, 2, 3, 1, 0, 5, 200, 1, 2, 3, 1, 1, 3]);
    }

    #[test]
    fn encode_capped_respects_budget_and_handles_unsorted_spans() {
        let spans = [
            Span {
                line: 0,
                col: 5,
                len: 2,
                kind: 1,
            },
            Span {
                line: 0,
                col: 3,
                len: 1,
                kind: 2,
            },
            Span {
                line: 0,
                col: 9,
                len: 1,
                kind: 3,
            },
        ];
        // Out-of-order span on same line must not underflow; cap truncates cleanly.
        let capped = encode_capped(&spans, 8);
        assert!(capped.len() <= 8);
        assert!(!capped.is_empty());
    }
}
