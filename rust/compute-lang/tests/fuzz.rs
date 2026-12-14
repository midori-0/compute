//! Feeds the compiler and interpreter programs they were never meant to see: the test
//! programs with random spans deleted, duplicated or replaced, and random token soup.
//! Whatever the input, compiling must return a result (usually a `SyntaxError`) and
//! running must end in an outcome, never a panic or a crash. Programs come from untrusted
//! players, and the interpreter trusts the compiler's bytecode.
//!
//! The inputs are pseudo-random but fixed, so a failure always reproduces. Set
//! `COMPUTE_FUZZ_ITERATIONS` to search longer (and `COMPUTE_FUZZ_SEED` to search
//! elsewhere). An abort can't be caught, so `COMPUTE_FUZZ_LAST=<file>` saves each input
//! there before trying it.

use std::path::Path;

use compute_lang::{ModuleLoader, ModuleSource, Outcome, Vm};

/// xorshift64*: small, fast and good enough to pick mutations.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

struct NoModules;

impl ModuleLoader for NoModules {
    fn load(&mut self, _name: &str) -> Option<ModuleSource> {
        None
    }
}

const TOKENS: &[&str] = &[
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    ":",
    ",",
    ".",
    ";",
    "=",
    "+",
    "-",
    "*",
    "**",
    "/",
    "//",
    "%",
    "<",
    ">",
    "==",
    "!=",
    "<=",
    ">=",
    "&",
    "|",
    "^",
    "~",
    "<<",
    ">>",
    ":=",
    "->",
    "@",
    "...",
    "\n",
    "\n    ",
    "\n        ",
    " ",
    "x",
    "y",
    "f",
    "self",
    "0",
    "1",
    "-1",
    "2.5",
    "1e308",
    "9223372036854775807",
    "'s'",
    "\"t\"",
    "b'b'",
    "f'{x}'",
    "f'{x!r:>{y}}'",
    "'''",
    "\\",
    "if",
    "elif",
    "else",
    "while",
    "for",
    "in",
    "not",
    "and",
    "or",
    "is",
    "def",
    "return",
    "lambda",
    "class",
    "try",
    "except",
    "finally",
    "raise",
    "from",
    "with",
    "as",
    "yield",
    "global",
    "nonlocal",
    "del",
    "pass",
    "break",
    "continue",
    "import",
    "assert",
    "None",
    "True",
    "False",
    "async",
    "await",
    "#",
    "print",
    "len",
    "range",
    "list",
    "dict",
    "set",
    "tuple",
    "str",
    "bytes",
    "slice",
    "round",
    "pow",
    "ascii",
    "zip",
    "sorted",
    "super",
    "append",
    "extend",
    "pop",
    "get",
    "keys",
    "values",
    "items",
    "format",
    "ljust",
    "join",
    "find",
    "ValueError",
    "TypeError",
    "__init__",
    "__iter__",
    "__next__",
    "__getattr__",
    "__eq__",
    "__repr__",
];

fn mutate(rng: &mut Rng, src: &str) -> String {
    let mut chars: Vec<char> = src.chars().collect();
    for _ in 0..1 + rng.below(4) {
        let at = rng.below(chars.len() + 1);
        let len = rng.below(40).min(chars.len() - at);
        match rng.below(4) {
            0 => {
                chars.drain(at..at + len);
            }
            1 => {
                let span: Vec<char> = chars[at..at + len].to_vec();
                let to = rng.below(chars.len() + 1);
                chars.splice(to..to, span);
            }
            2 => {
                let token = TOKENS[rng.below(TOKENS.len())];
                chars.splice(at..at, token.chars());
            }
            _ => {
                let c = char::from_u32(rng.below(0x80) as u32).unwrap_or('?');
                if at < chars.len() {
                    chars[at] = c;
                }
            }
        }
    }
    chars.into_iter().collect()
}

fn soup(rng: &mut Rng) -> String {
    (0..rng.below(80))
        .map(|_| TOKENS[rng.below(TOKENS.len())])
        .collect::<Vec<_>>()
        .join(" ")
}

/// Compiles and runs `src` with a small heap and a fuel limit, ignoring what it does.
fn try_program(src: &str) {
    let mut vm = Vm::with_options(1 << 20, Box::new(NoModules));
    if vm.start(src, "fuzz.py").is_err() {
        return;
    }
    for _ in 0..20 {
        match vm.run(5_000) {
            Outcome::OutOfFuel => {}
            Outcome::Finished | Outcome::Error(_) | Outcome::HostCall(_) => return,
        }
        vm.take_output();
    }
}

#[test]
fn mangled_programs_never_crash() {
    let env = |name: &str, default: u64| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let iterations = env("COMPUTE_FUZZ_ITERATIONS", 2_000);
    let mut rng = Rng(env("COMPUTE_FUZZ_SEED", 0x5EED_C0DE).max(1));
    let last = std::env::var_os("COMPUTE_FUZZ_LAST");

    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");
    let mut corpus: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "py"))
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect();
    corpus.sort();
    assert!(!corpus.is_empty());

    // Match the production VM worker thread's 8 MiB stack so stack-overflow regressions
    // surface here too.
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            for i in 0..iterations {
                let src = if i % 4 == 3 {
                    soup(&mut rng)
                } else {
                    let original = &corpus[rng.below(corpus.len())];
                    mutate(&mut rng, original)
                };
                if let Some(path) = &last {
                    std::fs::write(path, &src).unwrap();
                }
                let result = std::panic::catch_unwind(|| try_program(&src));
                assert!(result.is_ok(), "iteration {i} crashed on:\n{src}");
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn wire_decode_never_panics_on_garbage() {
    let valid = compute_lang::wire::encode(
        &compute_lang::compiler::compile("def f(x):\n    return [x + 1, 'hi']\n", "a.py").unwrap(),
    );
    let mut rng = Rng(0xC0DE_FEED_1234_5678);
    for i in 0..5_000 {
        let mut bytes = if i % 2 == 0 {
            valid.clone()
        } else {
            let n = rng.below(128);
            (0..n).map(|_| rng.next() as u8).collect()
        };
        for _ in 0..1 + rng.below(4) {
            if bytes.is_empty() {
                break;
            }
            let at = rng.below(bytes.len());
            match rng.below(3) {
                0 => bytes[at] = rng.next() as u8,
                1 => bytes.truncate(at),
                _ => bytes.insert(at, rng.next() as u8),
            }
        }
        let _ = compute_lang::wire::decode(&bytes);
    }
}
