//! Completion: what could go at a position, best first.
//!
//! Scopes and names come from the lexer's tokens rather than the syntax tree, so
//! completion keeps working while the text has errors, as it usually does mid-edit.

use std::collections::HashSet;

use compute_lang::syntax::Tok;
use compute_protocol::msg::lang as k;

use super::highlight::Lexed;
use super::library::{LIBRARY, Member};
use super::text::Text;

/// The most items offered.
pub const MAX_ITEMS: usize = 50;

pub struct Completions {
    /// The character index where the completed word starts.
    pub start: usize,
    pub items: Vec<Member>,
}

/// A block of code and the names it binds.
struct Scope {
    kind: ScopeKind,
    /// The character range it covers.
    start: usize,
    end: usize,
    names: Vec<Member>,
    seen_names: HashSet<String>,
    /// For a class: the attributes its methods set on `self`, and its methods.
    attributes: Vec<Member>,
    seen_attrs: HashSet<String>,
    parent: Option<usize>,
}

#[derive(Clone, Copy, PartialEq)]
enum ScopeKind {
    Module,
    Class,
    Function,
}

/// Completions at character index `at`. `modules` are other importable modules, such as
/// the disc's own files.
pub fn complete(text: &Text, tokens: &[Lexed], at: usize, modules: &[String]) -> Completions {
    let at = at.min(text.len());
    let mut start = at;
    while start > 0 && is_word(text.chars[start - 1]) {
        start -= 1;
    }
    let empty = Completions {
        start,
        items: Vec::new(),
    };
    // Nothing inside strings and comments.
    if in_string_token(tokens, at)
        || (text.slice(text.line_start(at), at).contains('#') && in_comment(text, tokens, at))
    {
        return empty;
    }
    let prefix = text.slice(start, at);
    let before = text.slice(text.line_start(at), start);
    let scopes = scopes(text, tokens);
    let candidates: Vec<Member> = if let Some(receiver) = before.strip_suffix('.').map(receiver_of)
    {
        match receiver.as_str() {
            "" => Vec::new(),
            "self" => class_attributes(&scopes, at),
            name => match module_named(text, tokens, name) {
                Some(module) => LIBRARY.modules.get(&module).cloned().unwrap_or_default(),
                None => {
                    // A value of unknown type: names used as attributes in this text, and the
                    // methods of builtin types.
                    let mut out: Vec<Member> = attribute_words(text, tokens, start)
                        .into_iter()
                        .map(|w| Member {
                            name: w,
                            kind: k::ITEM_ATTRIBUTE,
                            detail: String::new(),
                            doc: String::new(),
                        })
                        .collect();
                    out.extend(LIBRARY.methods.iter().cloned());
                    out
                }
            },
        }
    } else if let Some(module) = from_import_module(before) {
        LIBRARY.modules.get(&module).cloned().unwrap_or_default()
    } else if is_module_position(before) {
        module_names(modules)
    } else if before.trim_start().starts_with("def ") || before.trim_start().starts_with("class ") {
        // Naming something new.
        Vec::new()
    } else {
        let mut out = visible_names(&scopes, at);
        out.extend(LIBRARY.builtins.iter().cloned());
        out.extend(LIBRARY.keywords.iter().cloned());
        out
    };
    Completions {
        start,
        items: rank(candidates, prefix),
    }
}

fn is_word(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn in_string_token(tokens: &[Lexed], at: usize) -> bool {
    let idx = tokens.partition_point(|t| t.start < at);
    idx > 0
        && tokens[idx - 1].end > at
        && matches!(
            tokens[idx - 1].tok,
            Tok::Str(_) | Tok::Bytes(_) | Tok::FString { .. }
        )
}

fn in_comment(text: &Text, tokens: &[Lexed], at: usize) -> bool {
    let line_start = text.line_start(at);
    let mut ti = tokens.partition_point(|t| t.end <= line_start);
    for i in line_start..at {
        while ti < tokens.len() && tokens[ti].end <= i {
            ti += 1;
        }
        if text.chars[i] == '#' && !(ti < tokens.len() && tokens[ti].start <= i) {
            return true;
        }
    }
    false
}

/// The dotted name just before a `.`: `screen` in `screen.te`, `a.b` in `a.b.c`.
fn receiver_of(before_dot: &str) -> String {
    let chars: Vec<char> = before_dot.chars().collect();
    let mut i = chars.len();
    while i > 0 && (is_word(chars[i - 1]) || chars[i - 1] == '.') {
        i -= 1;
    }
    chars[i..]
        .iter()
        .collect::<String>()
        .trim_matches('.')
        .to_string()
}

/// The module `name` stands for, if `import` bound it, or if it is a module's own name.
fn module_named(text: &Text, tokens: &[Lexed], name: &str) -> Option<String> {
    let word = |i: usize| text.slice(tokens[i].start, tokens[i].end);
    for i in 0..tokens.len() {
        if word(i) != "import" || !matches!(tokens[i].tok, Tok::Kw(_)) {
            continue;
        }
        let mut j = i + 1;
        while j < tokens.len() && matches!(tokens[j].tok, Tok::Name(_)) {
            let mut dotted = word(j).to_string();
            while j + 2 < tokens.len() && word(j + 1) == "." {
                dotted = format!("{dotted}.{}", word(j + 2));
                j += 2;
            }
            let bound = if j + 2 < tokens.len() && word(j + 1) == "as" {
                j += 2;
                word(j).to_string()
            } else {
                dotted.clone()
            };
            if bound == name {
                return Some(dotted);
            }
            j += 1;
            if j < tokens.len() && word(j) == "," {
                j += 1;
            } else {
                break;
            }
        }
    }
    None
}

/// `from screen import te`: the module whose names complete.
fn from_import_module(before: &str) -> Option<String> {
    let rest = before.trim_start().strip_prefix("from ")?;
    let (module, names) = rest.split_once(" import ")?;
    let names_ok = names.chars().all(|c| is_word(c) || c == ',' || c == ' ');
    names_ok.then(|| module.trim().to_string())
}

/// After `import` or `from`, where a module's name goes.
fn is_module_position(before: &str) -> bool {
    let t = before.trim_start();
    if let Some(rest) = t.strip_prefix("import ") {
        return rest
            .chars()
            .all(|c| is_word(c) || matches!(c, ',' | ' ' | '.'));
    }
    if let Some(rest) = t.strip_prefix("from ") {
        return !rest.contains(' ');
    }
    false
}

fn module_names(extra: &[String]) -> Vec<Member> {
    let mut names: Vec<String> = LIBRARY.modules.keys().cloned().collect();
    names.extend(extra.iter().cloned());
    names.sort();
    names.dedup();
    names
        .into_iter()
        .map(|n| Member {
            name: n,
            kind: k::ITEM_MODULE,
            detail: String::new(),
            doc: String::new(),
        })
        .collect()
}

/// Words used after a `.` anywhere in the text, other than the one being typed.
fn attribute_words(text: &Text, tokens: &[Lexed], typing: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in tokens.windows(2) {
        if matches!(w[0].tok, Tok::Op("."))
            && matches!(w[1].tok, Tok::Name(_))
            && w[1].start != typing
        {
            out.push(text.slice(w[1].start, w[1].end).to_string());
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The scopes the tokens describe: the module, then each class and function, by
/// indentation, with the names each binds.
fn scopes(text: &Text, tokens: &[Lexed]) -> Vec<Scope> {
    let mut scopes = vec![Scope {
        kind: ScopeKind::Module,
        start: 0,
        end: text.len(),
        names: Vec::new(),
        seen_names: HashSet::new(),
        attributes: Vec::new(),
        seen_attrs: HashSet::new(),
        parent: None,
    }];
    // Open scopes, innermost last, with the indentation of their bodies.
    let mut open: Vec<(usize, usize)> = vec![(0, 0)];
    let word = |i: usize| text.slice(tokens[i].start, tokens[i].end);
    let indent_of = |i: usize| text.chars[text.line_start(tokens[i].start)..tokens[i].start].len();
    let starts_line = |i: usize| {
        text.slice(text.line_start(tokens[i].start), tokens[i].start)
            .trim()
            .is_empty()
    };
    // The body of a `def` or `class` just seen starts at the first deeper line after it.
    let mut pending: Option<(usize, usize)> = None;
    let mut i = 0;
    while i < tokens.len() {
        if starts_line(i) {
            let indent = indent_of(i);
            if let Some((scope, header_indent)) = pending.take() {
                if indent > header_indent {
                    scopes[scope].start = tokens[i].start;
                    open.push((scope, indent));
                } else {
                    // A one-line body: the scope is just its header line.
                    scopes[scope].end = tokens[i].start;
                }
            }
            while open.len() > 1 && indent < open.last().unwrap().1 {
                let (scope, _) = open.pop().unwrap();
                scopes[scope].end = tokens[i].start;
            }
        }
        let current = open.last().unwrap().0;
        let w = word(i);
        match (&tokens[i].tok, w) {
            (Tok::Kw(_), "def" | "class")
                if i + 1 < tokens.len() && matches!(tokens[i + 1].tok, Tok::Name(_)) =>
            {
                let name = word(i + 1).to_string();
                let is_class = w == "class";
                let detail = if is_class {
                    String::new()
                } else {
                    params_text(text, tokens, i + 2)
                };
                let kind = if is_class {
                    k::ITEM_CLASS
                } else if scopes[current].kind == ScopeKind::Class {
                    k::ITEM_METHOD
                } else {
                    k::ITEM_FUNCTION
                };
                let member = Member {
                    name: name.clone(),
                    kind,
                    detail: detail.clone(),
                    doc: String::new(),
                };
                if scopes[current].kind == ScopeKind::Class {
                    let mut method = member.clone();
                    method.detail = detail
                        .replacen("(self, ", "(", 1)
                        .replacen("(self)", "()", 1);
                    bind_attr(&mut scopes[current], method);
                }
                bind(&mut scopes[current], member);
                let scope = scopes.len();
                scopes.push(Scope {
                    kind: if is_class {
                        ScopeKind::Class
                    } else {
                        ScopeKind::Function
                    },
                    start: tokens[i].start,
                    end: text.len(),
                    names: Vec::new(),
                    seen_names: HashSet::new(),
                    attributes: Vec::new(),
                    seen_attrs: HashSet::new(),
                    parent: Some(current),
                });
                if !is_class {
                    for p in param_names(text, tokens, i + 2) {
                        bind(&mut scopes[scope], variable(&p));
                    }
                }
                pending = Some((scope, indent_of(i)));
            }
            // `self.name = ...` in a method: an attribute of its class.
            (Tok::Name(_), "self")
                if starts_line(i)
                    && i + 3 < tokens.len()
                    && word(i + 1) == "."
                    && is_assignment(word(i + 3)) =>
            {
                if let Some(class) = scopes[current]
                    .parent
                    .filter(|&p| scopes[p].kind == ScopeKind::Class)
                {
                    let attr = word(i + 2);
                    let mut m = variable(attr);
                    m.kind = k::ITEM_ATTRIBUTE;
                    bind_attr(&mut scopes[class], m);
                }
            }
            // `a = ...`, `a, b = ...`, `a: int = ...`, `a += ...` at a statement's start.
            (Tok::Name(_), _) if starts_line(i) || (i > 0 && word(i - 1) == ";") => {
                let mut j = i;
                let mut targets = Vec::new();
                while j < tokens.len() && matches!(tokens[j].tok, Tok::Name(_)) {
                    targets.push(word(j).to_string());
                    if j + 1 < tokens.len() && word(j + 1) == "," {
                        j += 2;
                    } else {
                        j += 1;
                        break;
                    }
                }
                if j < tokens.len() && (is_assignment(word(j)) || word(j) == ":") {
                    for t in targets {
                        bind(&mut scopes[current], variable(&t));
                        // `name: type` in a class body declares an instance attribute.
                        if scopes[current].kind == ScopeKind::Class && word(j) == ":" {
                            let mut m = variable(&t);
                            m.kind = k::ITEM_ATTRIBUTE;
                            bind_attr(&mut scopes[current], m);
                        }
                    }
                }
            }
            // `for a, b in`, `with x as a`, `except E as a`, `import a as b`, `from m import a`.
            (Tok::Kw(_), "for") => {
                let for_line = text.line_start(tokens[i].start);
                let mut j = i + 1;
                while j < tokens.len()
                    && text.line_start(tokens[j].start) == for_line
                    && !matches!(word(j), "in" | ":" | ";")
                {
                    if matches!(tokens[j].tok, Tok::Name(_)) {
                        bind(&mut scopes[current], variable(word(j)));
                    }
                    j += 1;
                }
            }
            (Tok::Kw(_), "as")
                if i + 1 < tokens.len() && matches!(tokens[i + 1].tok, Tok::Name(_)) =>
            {
                bind(&mut scopes[current], variable(word(i + 1)));
            }
            (Tok::Kw(_), "import") => {
                let from = text
                    .slice(text.line_start(tokens[i].start), tokens[i].start)
                    .trim_start()
                    .starts_with("from ");
                let mut j = i + 1;
                while j < tokens.len() && matches!(tokens[j].tok, Tok::Name(_)) {
                    let first = j;
                    // Walk dotted module paths (`import a.b as c` binds `c`; `import a.b` binds `a`).
                    if !from {
                        while j + 2 < tokens.len()
                            && word(j + 1) == "."
                            && matches!(tokens[j + 2].tok, Tok::Name(_))
                        {
                            j += 2;
                        }
                    }
                    let bound = if j + 2 < tokens.len()
                        && word(j + 1) == "as"
                        && matches!(tokens[j + 2].tok, Tok::Name(_))
                    {
                        j += 2;
                        j
                    } else {
                        first
                    };
                    let mut m = variable(word(bound));
                    if !from {
                        m.kind = k::ITEM_MODULE;
                    }
                    bind(&mut scopes[current], m);
                    j += 1;
                    if j < tokens.len() && word(j) == "," {
                        j += 1;
                    } else {
                        break;
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    scopes
}

fn is_assignment(op: &str) -> bool {
    matches!(
        op,
        "=" | "+="
            | "-="
            | "*="
            | "/="
            | "//="
            | "%="
            | "**="
            | "<<="
            | ">>="
            | "&="
            | "|="
            | "^="
            | ":="
    )
}

fn variable(name: &str) -> Member {
    let kind = if name.len() > 1
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    {
        k::ITEM_CONSTANT
    } else {
        k::ITEM_VARIABLE
    };
    Member {
        name: name.to_string(),
        kind,
        detail: String::new(),
        doc: String::new(),
    }
}

fn bind(scope: &mut Scope, member: Member) {
    if scope.seen_names.insert(member.name.clone()) {
        scope.names.push(member);
    }
}

fn bind_attr(scope: &mut Scope, member: Member) {
    if scope.seen_attrs.insert(member.name.clone()) {
        scope.attributes.push(member);
    }
}

/// The text of a parameter list starting at token `i` (the `(`), as one line.
fn params_text(text: &Text, tokens: &[Lexed], i: usize) -> String {
    let Some(end) = matching_paren(text, tokens, i) else {
        return "()".into();
    };
    let inner = text.slice(tokens[i].start, tokens[end].end);
    inner.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The names of the parameters in the list starting at token `i`.
fn param_names(text: &Text, tokens: &[Lexed], i: usize) -> Vec<String> {
    let Some(end) = matching_paren(text, tokens, i) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut depth = 0;
    let mut expect_name = true;
    for t in &tokens[i + 1..end] {
        let w = text.slice(t.start, t.end);
        match w {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            "," if depth == 0 => expect_name = true,
            "*" | "**" | "/" => {}
            _ if expect_name && depth == 0 && matches!(t.tok, Tok::Name(_)) => {
                out.push(w.to_string());
                expect_name = false;
            }
            _ => {}
        }
    }
    out
}

fn matching_paren(text: &Text, tokens: &[Lexed], i: usize) -> Option<usize> {
    if i >= tokens.len() || text.slice(tokens[i].start, tokens[i].end) != "(" {
        return None;
    }
    let mut depth = 0;
    for (j, t) in tokens.iter().enumerate().skip(i) {
        match text.slice(t.start, t.end) {
            "(" => depth += 1,
            ")" => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
    }
    None
}

/// The scopes holding `at`, innermost first.
fn enclosing(scopes: &[Scope], at: usize) -> Vec<usize> {
    let mut inner: Vec<usize> = (0..scopes.len())
        .filter(|&s| scopes[s].start <= at && at <= scopes[s].end)
        .collect();
    inner.sort_by_key(|&s| std::cmp::Reverse(scopes[s].start));
    inner
}

/// The names visible at `at`: its function's, the functions around it, and the module's
/// (a class body's names aren't visible inside its methods, as in Python).
fn visible_names(scopes: &[Scope], at: usize) -> Vec<Member> {
    let mut out = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for (n, s) in enclosing(scopes, at).into_iter().enumerate() {
        if scopes[s].kind == ScopeKind::Class && n > 0 {
            continue;
        }
        for m in &scopes[s].names {
            if seen.insert(m.name.as_str()) {
                out.push(m.clone());
            }
        }
    }
    out
}

/// `self.` in a method: the attributes and methods of its class.
fn class_attributes(scopes: &[Scope], at: usize) -> Vec<Member> {
    enclosing(scopes, at)
        .into_iter()
        .find(|&s| scopes[s].kind == ScopeKind::Class)
        .map(|s| scopes[s].attributes.clone())
        .unwrap_or_default()
}

/// Filters by the prefix and orders best first: exact-case prefix matches, then any-case
/// prefix matches, then matches at a word start (after `_`), then other in-order matches;
/// within each, the document's own names before builtins and keywords.
fn rank(candidates: Vec<Member>, prefix: &str) -> Vec<Member> {
    let lower = prefix.to_lowercase();
    let mut scored: Vec<(u8, usize, Member)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (order, m) in candidates.into_iter().enumerate() {
        if m.name == prefix && !prefix.is_empty() {
            continue;
        }
        let name = m.name.to_lowercase();
        let score = if m.name.starts_with(prefix) {
            0
        } else if name.starts_with(&lower) {
            1
        } else if name.split('_').any(|part| part.starts_with(&lower)) {
            2
        } else if is_subsequence(&lower, &name) {
            3
        } else {
            continue;
        };
        if seen.insert(m.name.clone()) {
            scored.push((score, order, m));
        }
    }
    scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(MAX_ITEMS)
        .map(|(_, _, m)| m)
        .collect()
}

fn is_subsequence(needle: &str, hay: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().all(|c| it.any(|h| h == c))
}

#[cfg(test)]
mod tests {
    use super::super::highlight::lex;
    use super::*;

    /// Completions where `|` is in `src`.
    fn at(src: &str) -> (String, Vec<String>) {
        let at = src.chars().position(|c| c == '|').unwrap();
        let src = src.replace('|', "");
        let text = Text::new(&src);
        let lexing = lex(&text);
        let c = complete(&text, &lexing.tokens, at, &["helpers".to_string()]);
        (
            text.slice(c.start, at).to_string(),
            c.items.into_iter().map(|m| m.name).collect(),
        )
    }

    #[test]
    fn module_members_after_a_dot() {
        let (prefix, items) = at("import screen\nscreen.te|\n");
        assert_eq!(prefix, "te");
        assert_eq!(items[0], "text");
        assert!(
            items.contains(&"set_text_color".to_string())
                && items.contains(&"clear_text".to_string())
        );
        let (_, items) = at("import screen as s\ns.|");
        assert!(items.contains(&"rect".to_string()));
        let (_, items) = at("from events import p|");
        assert_eq!(items, ["poll"]);
    }

    #[test]
    fn names_in_scope_come_first() {
        let src = "COUNT = 3\ndef load(path, *, limit=2):\n    total = 0\n    for line in path:\n        to|\ndef other():\n    hidden = 1\n";
        let (_, items) = at(src);
        assert_eq!(items[0], "total");
        let (_, items) = at(
            "COUNT = 3\ndef load(path, *, limit=2):\n    total = 0\n    for line in path:\n        l|\n",
        );
        assert!(items.contains(&"line".to_string()) && items.contains(&"limit".to_string()));
        assert!(items.contains(&"load".to_string()) && items.contains(&"len".to_string()));
        assert!(!items.contains(&"hidden".to_string()));
        // Keywords too.
        let (_, items) = at("whi|");
        assert_eq!(items[0], "while");
    }

    #[test]
    fn self_attributes_in_methods() {
        let src = "class Chart:\n    def __init__(self, counts):\n        self.counts = counts\n        self.top = 1\n\n    def draw(self, scale):\n        self.|\n";
        let (_, items) = at(src);
        for want in ["counts", "top", "draw"] {
            assert!(items.contains(&want.to_string()), "{want} in {items:?}");
        }
    }

    #[test]
    fn modules_after_import_and_nothing_in_strings_or_names() {
        let (_, items) = at("import sc|");
        assert_eq!(items, ["screen"]);
        let (_, items) = at("import |");
        assert!(items.contains(&"helpers".to_string()) && items.contains(&"math".to_string()));
        assert_eq!(at("print('te|')").1, Vec::<String>::new());
        assert_eq!(at("x = 1  # pri|").1, Vec::<String>::new());
        assert_eq!(at("def te|").1, Vec::<String>::new());
    }

    #[test]
    fn works_on_text_with_errors() {
        // The file doesn't parse (a missing colon), but completion still sees its names.
        let (_, items) = at("import screen\nvalue = 1\nwhile True\n    val|\n");
        assert_eq!(items[0], "value");
        let (_, items) = at("x = \"open\nscreen.|");
        assert!(items.is_empty() || items.iter().all(|i| !i.is_empty()));
    }

    #[test]
    fn hostile_text_never_panics() {
        for src in [
            "(".repeat(3000) + "|",
            "|".to_string(),
            "def f(".repeat(500) + "|",
            "a.".repeat(5000) + "|",
            "class A:\n".repeat(300) + "    self.|",
            "\u{0}é😀.|".to_string(),
        ] {
            let _ = at(&src);
        }
    }

    #[test]
    fn dotted_import_alias_and_incomplete_for_stay_scoped() {
        // `import a.b as c` binds `c`, not `a`.
        let (_, items) = at("import screen.sub as sc_mod\nsc|");
        assert!(items.contains(&"sc_mod".to_string()), "{items:?}");
        let (_, items) = at("import screen.sub as sc_mod\nscr|");
        assert!(!items.contains(&"screen".to_string()), "{items:?}");

        // An incomplete `for` header must not swallow names from following lines.
        let (_, items) = at("for item\nfoo(arg_name)\narg|");
        assert!(!items.contains(&"arg_name".to_string()), "{items:?}");
    }
}
