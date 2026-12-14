use super::ast::*;
use super::parse_module;

fn parse(src: &str) -> Vec<Stmt> {
    match parse_module(src) {
        Ok(m) => m.body,
        Err(e) => panic!("{src:?}: {e}"),
    }
}

fn expr(src: &str) -> ExprKind {
    match parse(src).remove(0).kind {
        StmtKind::Expr(e) => e.kind,
        other => panic!("not an expression: {other:?}"),
    }
}

fn err(src: &str) -> String {
    parse_module(src).unwrap_err().to_string()
}

#[test]
fn precedence() {
    // 1 + 2 * 3 ** 2  ->  1 + (2 * (3 ** 2))
    let ExprKind::BinOp {
        op: BinOp::Add,
        right,
        ..
    } = expr("1 + 2 * 3 ** 2")
    else {
        panic!()
    };
    let ExprKind::BinOp {
        op: BinOp::Mul,
        right,
        ..
    } = right.kind
    else {
        panic!()
    };
    assert!(matches!(right.kind, ExprKind::BinOp { op: BinOp::Pow, .. }));

    // not a == b and c  ->  (not (a == b)) and c
    let ExprKind::BoolOp {
        op: BoolOp::And,
        values,
    } = expr("not a == b and c")
    else {
        panic!()
    };
    assert!(matches!(
        values[0].kind,
        ExprKind::UnaryOp {
            op: UnaryOp::Not,
            ..
        }
    ));

    // -2 ** 2 is -(2 ** 2)
    assert!(matches!(
        expr("-x ** 2"),
        ExprKind::UnaryOp {
            op: UnaryOp::Neg,
            ..
        }
    ));
    assert_eq!(expr("-5"), ExprKind::Const(Const::Int(-5)));
}

#[test]
fn chained_comparisons() {
    let ExprKind::Compare { ops, .. } = expr("a < b <= c is not d not in e") else {
        panic!()
    };
    assert_eq!(ops, vec![CmpOp::Lt, CmpOp::LtE, CmpOp::IsNot, CmpOp::NotIn]);
}

#[test]
fn assignments() {
    let body = parse("a = b = 1\nx, *y = z\nobj.f[i] += 2\nn: int = 3\nm: int\n");
    assert!(matches!(&body[0].kind, StmtKind::Assign { targets, .. } if targets.len() == 2));
    assert!(
        matches!(&body[1].kind, StmtKind::Assign { targets, .. } if matches!(targets[0].kind, ExprKind::Tuple(_)))
    );
    assert!(matches!(
        &body[2].kind,
        StmtKind::AugAssign { op: BinOp::Add, .. }
    ));
    assert!(matches!(
        &body[3].kind,
        StmtKind::AnnAssign { value: Some(_), .. }
    ));
    assert!(matches!(
        &body[4].kind,
        StmtKind::AnnAssign { value: None, .. }
    ));
    assert!(err("f() = 1").contains("cannot assign"));
    assert!(err("a, *b, *c = d").contains("multiple starred"));
}

#[test]
fn compound_statements() {
    let src = "\
def f(a, b=1, *args, c, d=2, **kw) -> int:
    if a:
        return b
    elif c:
        pass
    else:
        for i, x in enumerate(args):
            while True:
                break
            else:
                continue
    try:
        raise ValueError('x') from None
    except (TypeError, ValueError) as e:
        pass
    except Exception:
        pass
    else:
        pass
    finally:
        del a, b
    with open('f') as fh, lock:
        yield fh
";
    let body = parse(src);
    let StmtKind::FunctionDef(f) = &body[0].kind else {
        panic!()
    };
    assert_eq!(f.params.args.len(), 2);
    assert_eq!(f.params.vararg.as_deref(), Some("args"));
    assert_eq!(f.params.kwonly.len(), 2);
    assert_eq!(f.params.kwarg.as_deref(), Some("kw"));
    assert_eq!(f.body.len(), 3);
}

#[test]
fn classes_and_decorators() {
    let body =
        parse("@dataclass\nclass A(Base):\n    x: int = 0\n    def m(self): return self.x\n");
    let StmtKind::ClassDef(c) = &body[0].kind else {
        panic!()
    };
    assert_eq!(c.decorators.len(), 1);
    assert!(c.base.is_some());
    assert_eq!(c.body.len(), 2);
    assert!(err("class A(B, C): pass").contains("at most one base class"));
    assert!(err("class A(metaclass=M): pass").contains("metaclass"));
}

#[test]
fn displays_and_comprehensions() {
    assert!(
        matches!(expr("[x * 2 for x in xs if x if y for z in x]"), ExprKind::ListComp { generators, .. } if generators.len() == 2)
    );
    assert!(matches!(
        expr("{k: v for k, v in d.items()}"),
        ExprKind::DictComp { .. }
    ));
    assert!(matches!(expr("{x for x in s}"), ExprKind::SetComp { .. }));
    assert!(matches!(
        expr("(x for x in s)"),
        ExprKind::GeneratorExp { .. }
    ));
    assert!(
        matches!(expr("sum(x for x in s)"), ExprKind::Call { args, .. } if matches!(args[0], Arg::Pos(Expr { kind: ExprKind::GeneratorExp { .. }, .. })))
    );
    assert!(matches!(expr("{}"), ExprKind::Dict(items) if items.is_empty()));
    assert!(matches!(expr("{1, 2}"), ExprKind::Set(items) if items.len() == 2));
    assert!(matches!(expr("{'a': 1, **b}"), ExprKind::Dict(items) if items[1].0.is_none()));
    assert!(matches!(expr("(1,)"), ExprKind::Tuple(items) if items.len() == 1));
    assert!(matches!(expr("()"), ExprKind::Tuple(items) if items.is_empty()));
    assert!(
        matches!(expr("[*a, b]"), ExprKind::List(items) if matches!(items[0].kind, ExprKind::Starred(_)))
    );
}

#[test]
fn calls_subscripts_and_slices() {
    let ExprKind::Call { args, .. } = expr("f(1, *a, k=2, **kw)") else {
        panic!()
    };
    assert!(
        matches!(args.as_slice(), [Arg::Pos(_), Arg::Star(_), Arg::Kw(k, _), Arg::DoubleStar(_)] if k == "k")
    );
    assert!(
        matches!(expr("a[1:2]"), ExprKind::Subscript { index, .. } if matches!(index.kind, ExprKind::Slice { .. }))
    );
    assert!(
        matches!(expr("a[::2]"), ExprKind::Subscript { index, .. } if matches!(&index.kind, ExprKind::Slice { lower: None, upper: None, step: Some(_) }))
    );
    assert!(
        matches!(expr("a[1, 2]"), ExprKind::Subscript { index, .. } if matches!(index.kind, ExprKind::Tuple(_)))
    );
    assert!(err("f(k=1, 2)").contains("positional argument follows keyword"));
}

#[test]
fn lambda_ternary_walrus() {
    assert!(
        matches!(expr("lambda x, y=1: x + y"), ExprKind::Lambda(f) if f.params.args.len() == 2)
    );
    assert!(matches!(expr("a if c else b"), ExprKind::IfExp { .. }));
    let StmtKind::If { test, .. } = &parse("if (n := len(a)) > 1: pass")[0].kind else {
        panic!()
    };
    assert!(matches!(test.kind, ExprKind::Compare { .. }));
}

#[test]
fn strings_concatenate_and_fstrings_split() {
    assert_eq!(expr("'a' 'b'"), ExprKind::Const(Const::Str("ab".into())));
    assert_eq!(
        expr("b'a' b'b'"),
        ExprKind::Const(Const::Bytes(b"ab".to_vec()))
    );
    let ExprKind::FString(parts) = expr("f'x={x + 1!r:>{w}} {{lit}}\\n'") else {
        panic!()
    };
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0], FPart::Lit("x=".into()));
    let FPart::Expr {
        conversion, spec, ..
    } = &parts[1]
    else {
        panic!()
    };
    assert_eq!(*conversion, Some('r'));
    assert_eq!(spec.len(), 2);
    assert_eq!(parts[2], FPart::Lit(" {lit}\n".into()));
    // Self-documenting expressions.
    let ExprKind::FString(parts) = expr("f'{x=}'") else {
        panic!()
    };
    assert_eq!(parts[0], FPart::Lit("x=".into()));
    assert!(err("f'{}'").contains("empty expression"));
    assert!(err("f'}'").contains("single '}'"));
    assert!(err("'a' b'b'").contains("mix bytes"));
}

#[test]
fn imports() {
    let body = parse("import a.b as c, d\nfrom e.f import g, h as i\nfrom j import (k,\n  l,)\n");
    assert!(
        matches!(&body[0].kind, StmtKind::Import(names) if names.len() == 2 && names[0].name == "a.b")
    );
    assert!(
        matches!(&body[1].kind, StmtKind::ImportFrom { module, names } if module == "e.f" && names.len() == 2)
    );
    assert!(matches!(&body[2].kind, StmtKind::ImportFrom { names, .. } if names.len() == 2));
    assert!(err("from . import x").contains("relative imports"));
    assert!(err("from x import *").contains("import *"));
}

#[test]
fn unsupported_features_say_so() {
    assert!(err("async def f(): pass").contains("not supported"));
    assert!(err("x = await y").contains("not supported"));
    assert!(err("a @ b").contains("matrix"));
    assert!(err("try:\n    pass\nexcept* E:\n    pass").contains("except*"));
}

#[test]
fn errors_have_positions() {
    let e = parse_module("x = 1\ny = (2,\n").unwrap_err();
    assert_eq!(e.pos.line, 3);
    let e = parse_module("if x:\npass\n").unwrap_err();
    assert!(e.msg.contains("indented block"));
    assert_eq!(e.pos.line, 2);
}

#[test]
fn one_line_blocks_and_semicolons() {
    let body = parse("if x: a = 1; b = 2\nwhile y: pass\n");
    let StmtKind::If { body: inner, .. } = &body[0].kind else {
        panic!()
    };
    assert_eq!(inner.len(), 2);
}

#[test]
fn nesting_limits() {
    // The parser and compiler recurse once per level; in a debug build their frames are
    // large.
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(check_nesting_limits)
        .unwrap()
        .join()
        .unwrap();
}

fn check_nesting_limits() {
    // CPython's: 200 open brackets, 100 indentation levels, two nested format specs.
    assert!(parse_module(&format!("x = {}1{}", "(".repeat(200), ")".repeat(200))).is_ok());
    assert!(err(&format!("x = {}1{}", "[".repeat(201), "]".repeat(201))).contains("parentheses"));
    let ifs = |n: usize| {
        (0..n)
            .map(|i| format!("{}if x:\n", " ".repeat(i)))
            .collect::<String>()
    };
    assert!(parse_module(&format!("{}{}pass\n", ifs(99), " ".repeat(99))).is_ok());
    assert!(err(&format!("{}{}pass\n", ifs(100), " ".repeat(100))).contains("indentation"));
    assert!(parse_module("f'{x:{y:{z}}}'").is_ok());
    assert!(err("f'{x:{y:{z:{w}}}}'").contains("nested too deeply"));

    // Chains nest the tree without nesting the source; each shape is fine a little under
    // the limit and refused a little over it.
    let shapes: [fn(usize) -> String; 9] = [
        |n| format!("x = 1{}", " + 1".repeat(n)),
        |n| format!("x = a{}", ".b".repeat(n)),
        |n| format!("x = f{}", "()".repeat(n)),
        |n| format!("x = a{}", "[0]".repeat(n)),
        |n| format!("x = {}1", "not ".repeat(n)),
        |n| format!("x = {}1", "- ".repeat(n)),
        |n| format!("x = {}1", "1 if c else ".repeat(n)),
        |n| format!("f = {}1", "lambda: ".repeat(n)),
        |n| format!("if x:\n pass\n{}", "elif x:\n pass\n".repeat(n)),
    ];
    for shape in shapes {
        let deep = shape(1100);
        assert!(err(&deep).contains("too many nested"), "{}", &deep[..30]);
        crate::compiler::compile(&shape(900), "<test>").unwrap();
    }
    // Siblings don't add up: only their depth counts.
    let wide = format!("x = [{}]", "a.b.c + 1, ".repeat(5000));
    assert!(parse_module(&wide).is_ok());
}

#[test]
fn editor_tokens_have_spans_and_stop_at_errors() {
    use super::{Pos, Tok, tokens};
    let (toks, err) = tokens("x = 'a'\nif y:\n    z\n", Pos { line: 1, col: 1 });
    assert!(err.is_none());
    let spans: Vec<_> = toks
        .iter()
        .filter(|t| !matches!(t.tok, Tok::Newline | Tok::Indent | Tok::Dedent | Tok::Eof))
        .map(|t| (t.start.line, t.start.col, t.end.line, t.end.col))
        .collect();
    assert_eq!(
        spans,
        [
            (1, 1, 1, 2),
            (1, 3, 1, 4),
            (1, 5, 1, 8),
            (2, 1, 2, 3),
            (2, 4, 2, 5),
            (2, 5, 2, 6),
            (3, 5, 3, 6)
        ]
    );
    // A string left open while typing: the tokens before it, and the error.
    let (toks, err) = tokens("print(\"hel\nx = 1\n", Pos { line: 1, col: 1 });
    assert_eq!(toks.len(), 2);
    let err = err.unwrap();
    assert_eq!((err.pos.line, err.pos.col), (1, 7));
    // Lexing can start part-way into a file.
    let (toks, _) = tokens("y", Pos { line: 5, col: 3 });
    assert_eq!(
        (toks[0].start, toks[0].end),
        (Pos { line: 5, col: 3 }, Pos { line: 5, col: 4 })
    );
}

#[test]
fn completion_names_cover_builtins_and_native_modules() {
    let names = crate::vm::builtin_names();
    for n in [
        "print",
        "len",
        "open",
        "range",
        "int",
        "ValueError",
        "input",
        "sorted",
        "map",
    ] {
        assert!(names.contains(&n), "{n} missing from {names:?}");
    }
    assert!(names.iter().all(|n| !n.starts_with('_')));
    let modules = crate::vm::native_modules();
    let math = &modules.iter().find(|(m, _)| *m == "math").unwrap().1;
    assert!(math.contains(&"sqrt") && math.contains(&"pi"));
    assert!(modules.iter().all(|(m, _)| *m != "host"));
    let methods = crate::vm::builtin_methods();
    let str_methods = &methods.iter().find(|(c, _)| *c == "str").unwrap().1;
    assert!(str_methods.contains(&"split") && str_methods.contains(&"join"));
}
