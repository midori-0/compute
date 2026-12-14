//! What completion knows without reading the document: the builtins, the keywords, and the
//! modules programs can import. The computer modules' functions come from the ROM's own
//! library files, read with the ComputePy parser; their descriptions come from the
//! player-facing documentation, `docs/computepy.md`, so the editor says what the docs say.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use compute_lang::syntax::ast::{Const, ExprKind, Params, Stmt, StmtKind};
use compute_lang::syntax::parse_module;
use compute_protocol::msg::lang as k;

use crate::rom;

/// One thing completion can offer.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub name: String,
    pub kind: i64,
    /// A short note shown beside the name, such as a function's parameters.
    pub detail: String,
    /// Its documentation, if any.
    pub doc: String,
}

impl Member {
    fn new(name: &str, kind: i64, detail: &str, doc: &str) -> Member {
        Member {
            name: name.to_string(),
            kind,
            detail: detail.to_string(),
            doc: doc.to_string(),
        }
    }
}

pub struct Library {
    pub builtins: Vec<Member>,
    pub keywords: Vec<Member>,
    /// Importable modules and what each defines.
    pub modules: BTreeMap<String, Vec<Member>>,
    /// Methods of common builtin types, offered after a `.` on a value of unknown type.
    pub methods: Vec<Member>,
}

/// ComputePy's keywords, without the ones it rejects (`async`, `await`).
const KEYWORDS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "break", "class", "continue", "def", "del",
    "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is",
    "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield",
];

static DOCS: &str = include_str!("../../../../docs/computepy.md");

pub static LIBRARY: LazyLock<Library> = LazyLock::new(build);

fn build() -> Library {
    let docs = table_docs(DOCS);
    let mut modules: BTreeMap<String, Vec<Member>> = BTreeMap::new();
    for (module, names) in compute_lang::vm::native_modules() {
        let members = names
            .into_iter()
            .map(|n| {
                let kind = if n.chars().all(|c| c.is_ascii_lowercase())
                    && module == "math"
                    && is_math_constant(n)
                {
                    k::ITEM_CONSTANT
                } else {
                    k::ITEM_FUNCTION
                };
                let doc = docs
                    .get(&format!("{module}.{n}"))
                    .cloned()
                    .unwrap_or_default();
                Member::new(
                    n,
                    kind,
                    if kind == k::ITEM_FUNCTION { "()" } else { "" },
                    &doc,
                )
            })
            .collect();
        modules.insert(module.to_string(), members);
    }
    for name in rom::list("lib") {
        let Some(module) = name.strip_suffix(".py") else {
            continue;
        };
        let Some(source) = rom::file(&format!("lib/{name}")) else {
            continue;
        };
        let Ok(parsed) = parse_module(source) else {
            continue;
        };
        let members = module_members(module, &parsed.body, &docs);
        modules
            .entry(module.to_string())
            .or_default()
            .extend(members);
    }
    let builtins = compute_lang::vm::builtin_names()
        .into_iter()
        .map(|n| {
            let kind = if n.chars().next().is_some_and(char::is_uppercase) || is_type(n) {
                k::ITEM_CLASS
            } else {
                k::ITEM_FUNCTION
            };
            Member::new(n, kind, "", "")
        })
        .collect();
    let keywords = KEYWORDS
        .iter()
        .map(|w| Member::new(w, k::ITEM_KEYWORD, "", ""))
        .collect();
    let mut methods: Vec<Member> = Vec::new();
    for (class, names) in compute_lang::vm::builtin_methods() {
        for n in names {
            match methods.iter_mut().find(|m| m.name == n) {
                Some(m) => m.detail = format!("{}, {class}", m.detail),
                None => methods.push(Member::new(n, k::ITEM_METHOD, class, "")),
            }
        }
    }
    Library {
        builtins,
        keywords,
        modules,
        methods,
    }
}

fn is_math_constant(n: &str) -> bool {
    matches!(n, "pi" | "e" | "tau" | "inf" | "nan")
}

fn is_type(n: &str) -> bool {
    matches!(
        n,
        "int"
            | "float"
            | "bool"
            | "str"
            | "bytes"
            | "list"
            | "tuple"
            | "dict"
            | "set"
            | "range"
            | "slice"
            | "object"
            | "type"
    )
}

/// The public names a ROM module defines, with their parameters and descriptions.
fn module_members(module: &str, body: &[Stmt], docs: &BTreeMap<String, String>) -> Vec<Member> {
    let mut out = Vec::new();
    for stmt in body {
        match &stmt.kind {
            StmtKind::FunctionDef(f) if !f.name.starts_with('_') => {
                let doc = docs
                    .get(&format!("{module}.{}", f.name))
                    .cloned()
                    .or_else(|| docstring(&f.body))
                    .unwrap_or_default();
                out.push(Member::new(
                    &f.name,
                    k::ITEM_FUNCTION,
                    &signature(&f.params),
                    &doc,
                ));
            }
            StmtKind::ClassDef(c) if !c.name.starts_with('_') => {
                out.push(Member::new(
                    &c.name,
                    k::ITEM_CLASS,
                    "",
                    &docstring(&c.body).unwrap_or_default(),
                ));
            }
            StmtKind::Assign { targets, .. } => {
                for target in targets {
                    for name in target_names(&target.kind) {
                        if name.starts_with('_') {
                            continue;
                        }
                        let kind = if name
                            .chars()
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                        {
                            k::ITEM_CONSTANT
                        } else {
                            k::ITEM_VARIABLE
                        };
                        let doc = docs
                            .get(&format!("{module}.{name}"))
                            .cloned()
                            .unwrap_or_default();
                        out.push(Member::new(&name, kind, "", &doc));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn target_names(e: &ExprKind) -> Vec<String> {
    match e {
        ExprKind::Name(n) => vec![n.clone()],
        ExprKind::Tuple(items) | ExprKind::List(items) => {
            items.iter().flat_map(|i| target_names(&i.kind)).collect()
        }
        _ => Vec::new(),
    }
}

/// A function's parameters as written: `(x, y, color=0)`.
pub fn signature(params: &Params) -> String {
    let mut parts: Vec<String> = params
        .args
        .iter()
        .map(|p| {
            if p.default.is_some() {
                format!("{}=…", p.name)
            } else {
                p.name.clone()
            }
        })
        .collect();
    if let Some(v) = &params.vararg {
        parts.push(format!("*{v}"));
    } else if !params.kwonly.is_empty() {
        parts.push("*".into());
    }
    parts.extend(params.kwonly.iter().map(|p| {
        if p.default.is_some() {
            format!("{}=…", p.name)
        } else {
            p.name.clone()
        }
    }));
    if let Some(kw) = &params.kwarg {
        parts.push(format!("**{kw}"));
    }
    format!("({})", parts.join(", "))
}

fn docstring(body: &[Stmt]) -> Option<String> {
    match body.first().map(|s| &s.kind) {
        Some(StmtKind::Expr(e)) => match &e.kind {
            ExprKind::Const(Const::Str(s)) => {
                Some(s.split_whitespace().collect::<Vec<_>>().join(" "))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Descriptions from the documentation's tables: a row whose first cell names
/// `module.name` (perhaps with arguments) describes it in its second cell.
fn table_docs(markdown: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in markdown.lines() {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        if cells.len() < 4 || !cells[1].starts_with('`') {
            continue;
        }
        let description = cells[2].replace('`', "");
        for code in cells[1].split('`').skip(1).step_by(2) {
            let name = code.split('(').next().unwrap_or("").trim();
            if name.contains('.') && !description.is_empty() {
                let mut text = description.clone();
                if let Some(first) = text.get(..1) {
                    text.replace_range(..1, &first.to_uppercase());
                }
                out.entry(name.to_string()).or_insert(text);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_computer_modules_and_their_docs() {
        let lib = &*LIBRARY;
        let screen = &lib.modules["screen"];
        let text = screen.iter().find(|m| m.name == "text").unwrap();
        assert_eq!(text.detail, "(x, y, text)");
        assert!(
            text.doc.starts_with("Draws text with its top-left corner"),
            "{}",
            text.doc
        );
        assert!(
            screen
                .iter()
                .any(|m| m.name == "width" && m.kind == k::ITEM_VARIABLE)
        );
        let events = &lib.modules["events"];
        assert!(
            events
                .iter()
                .any(|m| m.name == "poll" && m.doc.contains("next event"))
        );
        assert!(events.iter().all(|m| !m.name.starts_with('_')));
        assert!(
            lib.modules["keys"]
                .iter()
                .any(|m| m.name == "ENTER" && m.kind == k::ITEM_CONSTANT)
        );
        assert!(
            lib.modules["math"]
                .iter()
                .any(|m| m.name == "pi" && m.kind == k::ITEM_CONSTANT)
        );
        assert!(lib.modules.contains_key("computer") && !lib.modules.contains_key("host"));
        assert!(lib.builtins.iter().any(|m| m.name == "print"));
        assert!(lib.keywords.iter().all(|m| m.name != "async"));
    }
}
