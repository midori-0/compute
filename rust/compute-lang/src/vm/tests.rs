//! End-to-end tests: run ComputePy programs and check what they print.

use super::*;

/// Runs `src` to completion and returns its output, or the error report.
pub(crate) fn run(src: &str) -> Result<String, String> {
    let mut vm = Vm::new();
    vm.start(src, "<test>").map_err(|e| e.to_string())?;
    match vm.run(u64::MAX) {
        Outcome::Finished => Ok(vm.take_output()),
        Outcome::Error(e) => Err(format!("{}{e}", vm.take_output())),
        other => panic!("unexpected outcome {other:?}"),
    }
}

#[track_caller]
fn check(src: &str, expected: &str) {
    match run(src) {
        Ok(out) => assert_eq!(out, expected, "program:\n{src}"),
        Err(e) => panic!("program failed:\n{src}\n---\n{e}"),
    }
}

#[test]
fn hello() {
    check("print('hello', 1 + 2)", "hello 3\n");
}

fn error_of(src: &str) -> String {
    match run(src) {
        Ok(out) => panic!("expected an error, got output:\n{out}"),
        Err(e) => e,
    }
}

#[test]
fn undeclared_attributes_are_rejected() {
    let src = "\
class P:
    label: str
    def __init__(self):
        self.x = 1
    def later(self):
        self.y = 2
p = P()
p.later()
p.label = 'declared by annotation'
print(p.x, p.y, p.label)
p.z = 3
";
    let e = error_of(src);
    assert!(e.starts_with("1 2 declared by annotation\n"), "{e}");
    assert!(
        e.contains("AttributeError: 'P' object has no attribute 'z'"),
        "{e}"
    );
    assert!(e.contains("fixed set of attributes"), "{e}");
}

#[test]
fn subclasses_extend_the_layout() {
    check(
        "class A:\n    def __init__(self):\n        self.a = 1\nclass B(A):\n    def __init__(self):\n        super().__init__()\n        self.b = 2\nb = B()\nprint(b.a, b.b)\n",
        "1 2\n",
    );
}

#[test]
fn integers_are_64_bit() {
    check(
        "print(2 ** 62, -(2 ** 62) * 2, 9223372036854775807)",
        "4611686018427387904 -9223372036854775808 9223372036854775807\n",
    );
    assert!(error_of("x = 2 ** 63").contains("OverflowError"));
    assert!(error_of("x = 9223372036854775807 + 1").contains("OverflowError"));
    check(
        "try:\n    x = 2 ** 64\nexcept OverflowError:\n    print('caught')\n",
        "caught\n",
    );
}

#[test]
fn subset_restrictions_are_reported() {
    // A class is built, and checked, when it is first used.
    assert!(
        error_of("class A:\n    def __hash__(self):\n        return 1\nA\n")
            .contains("custom __hash__ is not supported")
    );
    assert!(
        error_of("class A(list):\n    pass\nA\n")
            .contains("can't inherit from the built-in type 'list'")
    );
    assert!(error_of("class A(B, C):\n    pass\n").contains("at most one base class"));
    assert!(error_of("async def f():\n    pass\n").contains("not supported"));
    assert!(
        error_of("class A:\n    def __eq__(self, o):\n        return True\n{A(): 1}\n")
            .contains("unhashable type")
    );
}

#[test]
fn uncaught_errors_have_tracebacks() {
    let e = error_of("def f():\n    return g()\ndef g():\n    return 1 / 0\nf()\n");
    assert_eq!(
        e,
        "Traceback (most recent call last):\n  File \"<test>\", line 5, in <module>\n  File \"<test>\", line 2, in f\n  File \"<test>\", line 4, in g\nZeroDivisionError: division by zero"
    );
    let e = error_of("x = (1,\n");
    assert!(e.starts_with("Traceback"), "{e}");
    assert!(e.contains("SyntaxError"), "{e}");
}

#[test]
fn the_traceback_helper_gives_frames_and_the_handled_exception() {
    check(
        "import _traceback\ndef f():\n    1 / 0\ntry:\n    f()\nexcept ZeroDivisionError as e:\n    print(_traceback.frames(e))\n    print(_traceback.current() is e)\nprint(_traceback.current(), _traceback.frames(ValueError()))\n",
        "[('<test>', 5, '<module>'), ('<test>', 3, 'f')]\nTrue\nNone []\n",
    );
    assert!(error_of("import _traceback\n_traceback.frames(1)\n").contains("TypeError"));
}

#[test]
fn recursion_is_limited() {
    assert!(error_of("def f(n):\n    return f(n + 1)\nf(0)\n").contains("RecursionError"));
    check(
        "def f(n):\n    return f(n + 1)\ntry:\n    f(0)\nexcept RecursionError:\n    print('stopped')\n",
        "stopped\n",
    );
}

#[test]
fn infinite_loops_are_preempted() {
    let mut vm = Vm::new();
    vm.start("n = 0\nwhile True:\n    n += 1\n", "<test>")
        .unwrap();
    for _ in 0..10 {
        assert!(matches!(vm.run(1000), Outcome::OutOfFuel));
    }
}

#[test]
fn host_calls_suspend_and_resume() {
    let mut vm = Vm::new();
    vm.start(
        "import host\nr = host.call('device.read', 7, [1, 'a'], {'k': True})\nprint('got', r)\ntry:\n    host.call('slow')\nexcept TimeoutError as e:\n    print('timeout:', e)\n",
        "<test>",
    )
    .unwrap();
    let Outcome::HostCall(req) = vm.run(u64::MAX) else {
        panic!()
    };
    assert_eq!(req.name, "device.read");
    assert_eq!(
        req.args,
        vec![
            HostValue::Int(7),
            HostValue::List(vec![HostValue::Int(1), HostValue::Str("a".into())]),
            HostValue::Dict(vec![(HostValue::Str("k".into()), HostValue::Bool(true))]),
        ]
    );
    vm.resume(HostReply::Value(HostValue::List(vec![
        HostValue::Float(1.5),
        HostValue::None,
    ])));
    let Outcome::HostCall(req) = vm.run(u64::MAX) else {
        panic!()
    };
    assert_eq!(req.name, "slow");
    vm.resume(HostReply::Error {
        exception: "TimeoutError".into(),
        message: "host did not reply in 5s".into(),
    });
    assert!(matches!(vm.run(u64::MAX), Outcome::Finished));
    assert_eq!(
        vm.take_output(),
        "got [1.5, None]\ntimeout: host did not reply in 5s\n"
    );
}

#[test]
fn uncaught_host_errors_are_reported() {
    let mut vm = Vm::new();
    vm.start("import host\nhost.call('x')\n", "<test>").unwrap();
    assert!(matches!(vm.run(u64::MAX), Outcome::HostCall(_)));
    vm.resume(HostReply::Error {
        exception: "HostUnavailableError".into(),
        message: "connection lost".into(),
    });
    match vm.run(u64::MAX) {
        Outcome::Error(e) => assert_eq!(
            e.to_string(),
            "Traceback (most recent call last):\n  File \"<test>\", line 2, in <module>\nHostUnavailableError: connection lost"
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn memory_limit_raises_catchable_memory_error() {
    let mut vm = Vm::with_options(1 << 20, Box::new(NoModules));
    vm.start(
        "import computer\nhoard = []\ntry:\n    while True:\n        hoard.append('x' * 1000)\nexcept MemoryError:\n    n = len(hoard)\n    hoard = None\n    print('stopped after', n > 100, 'used <= limit:', computer.memory_used() <= computer.memory_limit())\nprint('still running', [i for i in range(100)][-1])\n",
        "<test>",
    )
    .unwrap();
    assert!(
        matches!(vm.run(u64::MAX), Outcome::Finished),
        "{}",
        vm.take_output()
    );
    assert_eq!(
        vm.take_output(),
        "stopped after True used <= limit: True\nstill running 99\n"
    );
    let stats = vm.memory_stats();
    assert!(stats.peak_bytes <= stats.limit_bytes, "{stats:?}");
}

#[test]
fn huge_format_widths_and_precisions_are_memory_errors() {
    // These used to build their padding or digits outside the heap first: a width near
    // 2**63 aborted the whole process.
    check(
        "for f in ['{:9223372036854775807x}', '{:.99999999999f}', '%99999999999d', '%.99999999999f']:\n    try:\n        (f.format(1) if '{' in f else f % 1)\n    except MemoryError:\n        print('MemoryError')\nprint('%.2s|%.99999999999s' % ('abc', 'xy'))\n",
        "MemoryError\nMemoryError\nMemoryError\nMemoryError\nab|xy\n",
    );
}

#[test]
fn garbage_is_collected_under_a_small_limit() {
    // Allocates far more than the limit in total, but little at once.
    let mut vm = Vm::with_options(1 << 20, Box::new(NoModules));
    vm.start(
        "total = 0\nfor i in range(20000):\n    row = [str(i)] * 20\n    d = {'k': row, 'n': i}\n    total += len(d['k'])\nprint(total)\n",
        "<test>",
    )
    .unwrap();
    assert!(matches!(vm.run(u64::MAX), Outcome::Finished));
    assert_eq!(vm.take_output(), "400000\n");
    assert!(vm.memory_stats().collections > 5, "{:?}", vm.memory_stats());
}

#[test]
fn suspended_generators_survive_collection() {
    let mut vm = Vm::with_options(1 << 20, Box::new(NoModules));
    vm.start(
        "def g(n):\n    data = [str(n)] * 50\n    yield data[0]\n    yield len(data)\ngens = [g(i) for i in range(200)]\nfirst = [next(x) for x in gens]\njunk = 0\nfor i in range(5000):\n    junk += len([i] * 30)\nprint(first[-1], sum(next(x) for x in gens), junk)\n",
        "<test>",
    )
    .unwrap();
    assert!(matches!(vm.run(u64::MAX), Outcome::Finished));
    assert_eq!(vm.take_output(), "199 10000 150000\n");
    assert!(vm.memory_stats().collections > 0);
}

#[test]
fn raising_the_limit_takes_effect() {
    let mut vm = Vm::with_options(1 << 20, Box::new(NoModules));
    vm.start("big = 'x' * 2000000\nprint(len(big))\n", "<test>")
        .unwrap();
    assert!(matches!(vm.run(u64::MAX), Outcome::Error(_)));
    let mut vm = Vm::with_options(1 << 20, Box::new(NoModules));
    vm.set_memory_limit(8 << 20);
    vm.start("big = 'x' * 2000000\nprint(len(big))\n", "<test>")
        .unwrap();
    assert!(matches!(vm.run(u64::MAX), Outcome::Finished));
    assert_eq!(vm.take_output(), "2000000\n");
}

#[test]
fn a_new_frame_does_not_inherit_freed_temporaries() {
    // `f` leaves its bytes in a high register. The first pause collects them while that
    // register is above the running frames, then `g` is entered over the same window and
    // leaves that register unwritten until after the second pause.
    let mut vm = Vm::new();
    vm.start(
        "import host\ndef f():\n    return [0, 0, 0, 0, 0, 0, 0, b'x' * 100000][0]\ndef g():\n    host.call('pause')\n    return [1, 2, 3, 4, 5, 6, 7, 8, 9, 10][0]\nf()\nhost.call('pause')\nprint(g())\n",
        "<test>",
    )
    .unwrap();
    for _ in 0..2 {
        assert!(matches!(vm.run(u64::MAX), Outcome::HostCall(_)));
        vm.collect_garbage();
        for v in &vm.stack[..vm.frame_top()] {
            if let Some(r) = v.as_ref() {
                vm.heap.type_of(r); // Checks the object is still allocated.
            }
        }
        vm.resume(HostReply::Value(HostValue::None));
    }
    assert!(matches!(vm.run(u64::MAX), Outcome::Finished));
    assert_eq!(vm.take_output(), "1\n");
}

/// Modules for the tests below, by name.
struct Modules(&'static [(&'static str, &'static str)]);

impl ModuleLoader for Modules {
    fn load(&mut self, name: &str) -> Option<ModuleSource> {
        let &(_, source) = self.0.iter().find(|(n, _)| *n == name)?;
        Some(ModuleSource {
            source: source.into(),
            filename: format!("{name}.py"),
        })
    }
}

#[test]
fn definitions_are_built_when_first_used() {
    check(
        "\
print('start')
n = 5
def f(x=n):
    return x
class A:
    print('building A')
class B(A):
    print('building B')
class Unused:
    print('never built')
n = 10
print(f())
B()
A()
",
        "start\n10\nbuilding A\nbuilding B\n",
    );
}

#[test]
fn bindings_replace_definitions_in_order() {
    check(
        "\
def f():
    return 'function'
f = 'replaced'
print(f)
g = 'replaced'
def g():
    return 'function'
print(g())
",
        "replaced\nfunction\n",
    );
}

#[test]
fn a_cached_global_rebound_to_a_definition_is_built() {
    check(
        "\
def get():
    return x
x = 1
print(get())
def x():
    return 'built'
print(get()())
",
        "1\nbuilt\n",
    );
}

#[test]
fn a_failed_definition_stays_pending() {
    check(
        "\
calls = []
def flaky(f):
    calls.append(1)
    if len(calls) == 1:
        raise ValueError('first try')
    return f
@flaky
def g():
    return 'built'
try:
    g()
except ValueError as e:
    print('failed', e)
print(g(), len(calls))
",
        "failed first try\nbuilt 2\n",
    );
}

#[test]
fn a_definition_cannot_use_itself() {
    check(
        "\
class A:
    me = A
try:
    A
except NameError as e:
    print(e)
",
        "name 'A' is not defined\n",
    );
}

#[test]
fn definition_errors_trace_through_the_definition_and_its_use() {
    let e = error_of("class A:\n    x = 1 / 0\ndef use():\n    return A\nuse()\n");
    assert_eq!(
        e,
        "Traceback (most recent call last):\n  File \"<test>\", line 5, in <module>\n  File \"<test>\", line 4, in use\n  File \"<test>\", line 1, in <module>\n  File \"<test>\", line 2, in A\nZeroDivisionError: division by zero"
    );
}

#[test]
fn module_definitions_are_built_by_any_use() {
    let mut vm = Vm::with_options(
        DEFAULT_MEMORY_LIMIT,
        Box::new(Modules(&[(
            "lib",
            "print('lib runs')\ndef f():\n    return 'f'\nclass C:\n    print('building C')\nclass D:\n    print('never built')\n",
        )])),
    );
    vm.start(
        "import lib\nprint('imported')\nprint(lib.f())\nfrom lib import C\nprint(hasattr(lib, 'C'), getattr(lib, 'f')(), getattr(lib, 'E', 'no E'))\n",
        "<test>",
    )
    .unwrap();
    assert!(matches!(vm.run(u64::MAX), Outcome::Finished));
    assert_eq!(
        vm.take_output(),
        "lib runs\nimported\nf\nbuilding C\nTrue f no E\n"
    );
}

/// Like [`Modules`], but with each module's source copied, as a computer's own files are.
struct OwnModules(&'static [(&'static str, &'static str)]);

impl ModuleLoader for OwnModules {
    fn load(&mut self, name: &str) -> Option<ModuleSource> {
        let mut source = Modules(self.0).load(name)?;
        source.source = source.source.into_owned().into();
        Some(source)
    }
}

#[test]
fn static_modules_are_shared_by_every_vm_and_charged_to_none() {
    static LIB: &[(&str, &str)] = &[("lib", "def f():\n    return [1, 2]\nclass A:\n    pass\n")];
    let run = |loader: Box<dyn ModuleLoader>| {
        let mut vm = Vm::with_options(1 << 20, loader);
        vm.start("import lib\nx = lib.f()\n", "<test>").unwrap();
        assert!(matches!(vm.run(u64::MAX), Outcome::Finished));
        vm.collect_garbage();
        vm
    };
    let (a, b) = (run(Box::new(Modules(LIB))), run(Box::new(Modules(LIB))));
    let own = run(Box::new(OwnModules(LIB)));
    let lib = |vm: &Vm| -> Vec<Arc<Code>> {
        let codes = vm.codes.iter().filter(|c| &*c.filename == "lib.py");
        codes.cloned().collect()
    };
    // The module, f's definition and f itself.
    assert_eq!(lib(&a).len(), 3);
    for ((x, y), z) in lib(&a).iter().zip(lib(&b)).zip(lib(&own)) {
        assert!(Arc::ptr_eq(x, &y) && x.shared && !z.shared, "{}", x.name);
    }
    // A VM pays for what it makes from shared code, as for its own, but not for the code.
    let code: usize = lib(&own).iter().map(|c| c.approx_bytes()).sum();
    assert_eq!(
        a.memory_stats().used_bytes + code,
        own.memory_stats().used_bytes
    );
}

#[test]
fn a_program_shares_its_code_only_when_run_from_the_programs_own_text() {
    struct Rom;
    impl ModuleLoader for Rom {
        fn load(&mut self, _name: &str) -> Option<ModuleSource> {
            None
        }
        fn static_source(&self, filename: &str) -> Option<&'static str> {
            (filename == "/rom/p.py").then_some("print('from the rom')\n")
        }
    }
    for (text, shared) in [
        ("print('from the rom')\n", true),
        ("print('changed')\n", false),
    ] {
        let mut vm = Vm::with_options(1 << 20, Box::new(Rom));
        let src = format!("import computer\ncomputer.run({text:?}, '/rom/p.py')\n");
        vm.start(&src, "<test>").unwrap();
        assert!(matches!(vm.run(u64::MAX), Outcome::Finished));
        let printed = &text["print('".len()..text.len() - "')\n".len()];
        assert_eq!(vm.take_output(), format!("{printed}\n"));
        let p = vm
            .codes
            .iter()
            .find(|c| &*c.filename == "/rom/p.py")
            .unwrap();
        assert_eq!(p.shared, shared, "{text}");
    }
}

#[test]
fn a_fresh_vm_holds_little() {
    // The prelude's helpers are built when first used, so a program that uses none of
    // them leaves them pending.
    let mut vm = Vm::new();
    vm.start("x = 1\n", "<test>").unwrap();
    assert!(matches!(vm.run(u64::MAX), Outcome::Finished));
    vm.collect_garbage();
    let used = vm.memory_stats().used_bytes;
    assert!(used < 96 * 1024, "{used} bytes");
}

#[test]
fn computer_run_lets_go_of_the_programs_source() {
    // The caller waits for the program, but holds its source only in the call's dead
    // registers, as the ROM's terminal does.
    let mut vm = Vm::new();
    let src = "import computer\n\
               def source():\n    return '#' + 'x' * 200000 + '\\ninput()\\n'\n\
               computer.run(source(), 'p.py')\n";
    vm.start(src, "<test>").unwrap();
    assert!(matches!(vm.run(u64::MAX), Outcome::HostCall(_)));
    vm.collect_garbage();
    let used = vm.memory_stats().used_bytes;
    assert!(used < 150 * 1024, "{used} bytes");
}

#[test]
fn unused_definitions_cost_almost_no_memory() {
    let src: String = (0..100)
        .map(|i| format!("def f{i}(a, b):\n    return [a + b * {i} for _ in range(3)]\n"))
        .collect();
    let used = |lazy: bool, src: &str| {
        let mut vm = Vm::new();
        if lazy {
            vm.start(src, "<test>").unwrap();
        } else {
            let code = crate::compiler::compile(src, "<test>").unwrap();
            vm.start_code(&code).unwrap();
        }
        assert!(matches!(vm.run(u64::MAX), Outcome::Finished));
        vm.memory_stats().used_bytes
    };
    let base = used(true, "");
    let (lazy, eager) = (used(true, &src) - base, used(false, &src) - base);
    assert!(lazy * 4 < eager, "lazy {lazy} bytes, eager {eager} bytes");
}

#[test]
fn unbound_builtin_methods_reject_wrong_receiver_types() {
    let src = "\
cases = [
    (list.append, (1, 2)),
    (list.extend, ('abc', [1])),
    (list.pop, (1,)),
    (list.sort, (1,)),
    (dict.get, (1, 'a')),
    (dict.keys, ([],)),
    (dict.update, (1, {})),
    (str.upper, (1,)),
    (str.format, (1,)),
    (str.join, (1, ['a'])),
    (bytes.find, (1, b'a')),
    (bytes.join, ('', [b'a'])),
    (set.add, (1, 2)),
    (set.union, (1, {2})),
    (tuple.count, ([1], 1)),
]
for fn_, args in cases:
    try:
        fn_(*args)
        assert False, f'expected TypeError for {fn_}'
    except TypeError:
        pass
print('ok')
";
    let mut vm = Vm::new();
    vm.start(src, "<test>").unwrap();
    match vm.run(u64::MAX) {
        Outcome::Finished => {}
        other => panic!("expected Finished, got {other:?}"),
    }
    assert_eq!(vm.take_output(), "ok\n");

    // Walrus inside a comprehension in a class body is a SyntaxError (PEP 572 / CPython).
    assert!(
        crate::compiler::compile("class Bad:\n    v = [y := x for x in range(3)]\n", "<test>")
            .is_err()
    );
}

#[test]
fn recursion_cycles_and_host_conversion_are_safe() {
    let src = "\
# Cyclic list/dict/views repr & equality
a = []
a.append(a)
assert repr(a) == '[[...]]'
d = {}
d['self'] = d
assert '...' in repr(d)
assert '...' in repr(d.values())
assert '...' in repr(d.items())
assert a == a

# Deeply nested lists/tuples for eq, order, hash
t = ()
for _ in range(400):
    t = (t,)
try:
    hash(t)
except RecursionError:
    pass

x = []
y = []
cx, cy = x, y
for _ in range(400):
    nx, ny = [], []
    cx.append(nx)
    cy.append(ny)
    cx, cy = nx, ny
for op in (lambda: x == y, lambda: x < y):
    try:
        op()
    except RecursionError:
        pass

# Deeply nested exception class tuple in isinstance / issubclass / except
et = (ValueError,)
for _ in range(400):
    et = (et,)
try:
    isinstance(ValueError(), et)
except RecursionError:
    pass
try:
    issubclass(ValueError, et)
except RecursionError:
    pass
try:
    try:
        raise ValueError('x')
    except et:
        pass
except RecursionError:
    pass
print('ok')
";
    let mut vm = Vm::new();
    vm.start(src, "<test>").unwrap();
    match vm.run(u64::MAX) {
        Outcome::Finished => {}
        other => panic!("expected Finished, got {other:?}"),
    }
    assert_eq!(vm.take_output(), "ok\n");

    // Cyclic and deeply nested host.call values must raise a Python error, never overflow.
    for host_src in [
        "import host\na = []\na.append(a)\nhost.call('echo', a)\n",
        "import host\na = []\nc = a\nfor _ in range(100):\n    n = []\n    c.append(n)\n    c = n\nhost.call('echo', a)\n",
    ] {
        let mut vm = Vm::new();
        vm.start(host_src, "<test>").unwrap();
        assert!(matches!(vm.run(u64::MAX), Outcome::Error(_)));
    }
}

#[test]
fn string_width_format_repeat_and_fuel_bounds_are_enforced() {
    let src = "\
assert ([] * (1 << 62)) == []
assert ('' * (1 << 62)) == ''
assert (b'' * (1 << 62)) == b''
for fn_ in [
    lambda: 'a'.ljust(1 << 62),
    lambda: 'a'.rjust(1 << 62),
    lambda: 'a'.center(1 << 62),
    lambda: '%999999999d' % 1,
    lambda: '{:999999999}'.format('a'),
]:
    try:
        fn_()
        assert False
    except (MemoryError, OverflowError, ValueError):
        pass
print('ok')
";
    let mut vm = Vm::new();
    vm.start(src, "<test>").unwrap();
    match vm.run(u64::MAX) {
        Outcome::Finished => {}
        other => panic!("expected Finished, got {other:?}"),
    }
    assert_eq!(vm.take_output(), "ok\n");

    // Huge lazy iterator passed to list() must yield OutOfFuel instead of hanging.
    let mut vm = Vm::new();
    vm.start("list(zip(range(10**9), range(10**9)))\n", "<test>")
        .unwrap();
    assert!(matches!(vm.run(1_000), Outcome::OutOfFuel));
}

#[test]
fn arithmetic_bytes_compiler_and_exception_regressions() {
    let src = "\
# i64::MIN literal, range membership and slicing near i64 bounds
assert -9223372036854775808 == -(1 << 62) - (1 << 62)
assert (1 << 62) in range(-(1 << 62), (1 << 62) + 1, 1)
assert [1, 2, 3][-9223372036854775808:(1 << 62):1] == [1, 2, 3]

# Exact float/int comparison past 2^53 and 2^63
big = 1 << 53
assert big == float(big)
assert (big + 1) != float(big)
assert (big + 1) > float(big)
assert float(big) < (big + 1)
assert (1 << 62) < 1e20

# round(int, ndigits), pow(x, 0, 1), ascii()
assert round(1234, -2) == 1200
assert round(1250, -2) == 1200
assert round(1350, -2) == 1400
assert round(5, 2) == 5
assert pow(5, 0, 1) == 0
assert ascii('héllo') == \"'h\\\\xe9llo'\"

# bytes.find with start/end, bytes.join, out-of-range byte membership
assert b'hello world'.find(b'o', 5, 8) == 7
assert b'abc'.find(b'b', 2) == -1
assert b','.join([b'a', b'b']) == b'a,b'
for bad in (-1, 256):
    try:
        _ = bad in b'abc'
        assert False
    except ValueError:
        pass

# Closure inside a class method & walrus in module/function comprehension
class Box:
    base = 10
    def make(self, n):
        return (lambda: n + self.base)()

assert Box().make(5) == 15
_ = [last_mod := i for i in range(4)]
assert last_mod == 3
def fn_walrus():
    _ = [last_fn := i for i in range(3)]
    return last_fn
assert fn_walrus() == 2

# raise X from UserCause preserves __cause__
class CustomCause(Exception):
    pass
try:
    try:
        raise CustomCause('root')
    except CustomCause as c:
        raise ValueError('top') from c
except ValueError as e:
    assert isinstance(e.__cause__, CustomCause)
print('ok')
";
    let mut vm = Vm::new();
    vm.start(src, "<test>").unwrap();
    match vm.run(u64::MAX) {
        Outcome::Finished => {}
        other => panic!("expected Finished, got {other:?}"),
    }
    assert_eq!(vm.take_output(), "ok\n");

    // Walrus inside a comprehension in a class body is a SyntaxError (PEP 572 / CPython).
    assert!(
        crate::compiler::compile("class Bad:\n    v = [y := x for x in range(3)]\n", "<test>")
            .is_err()
    );
}

#[test]
fn instantiate_preserves_host_call_action_in_init() {
    let mut vm = Vm::new();
    vm.start(
        "import host\nclass C:\n    def __init__(self):\n        self.v = host.call('ping', 42)\nc = C()\nprint(c.v)\n",
        "<test>",
    )
    .unwrap();
    match vm.run(u64::MAX) {
        Outcome::HostCall(req) => {
            assert_eq!(req.name, "ping");
            assert_eq!(req.args, vec![HostValue::Int(42)]);
        }
        other => panic!("expected HostCall, got {other:?}"),
    }
    vm.resume(HostReply::Value(HostValue::Int(99)));
    assert!(matches!(vm.run(u64::MAX), Outcome::Finished));
    assert_eq!(vm.take_output(), "99\n");
}

#[test]
fn compiler_caps_flat_with_chained_comprehensions_and_finally_blowup() {
    // 500 flat `with` items compile iteratively without overflowing the stack; >1000 hit MAX_DEPTH.
    let ok_with = format!(
        "with {}:\n    pass\n",
        (0..500).map(|_| "x").collect::<Vec<_>>().join(", ")
    );
    assert!(crate::compiler::compile(&ok_with, "<test>").is_ok());

    let many_with = format!(
        "with {}:\n    pass\n",
        (0..1050).map(|_| "x").collect::<Vec<_>>().join(", ")
    );
    assert!(crate::compiler::compile(&many_with, "<test>").is_err());

    let many_comp = format!(
        "[0 {}]\n",
        (0..1050)
            .map(|i| format!("for x{i} in a"))
            .collect::<Vec<_>>()
            .join(" ")
    );
    assert!(crate::compiler::compile(&many_comp, "<test>").is_err());

    // Exponential try/finally duplication (each finally adds a conditional return) must
    // hit the op budget instead of OOMing.
    let mut finally_bomb = String::from("def f(c):\n");
    for d in 0..22 {
        let ind = "    ".repeat(d + 1);
        finally_bomb.push_str(&format!("{ind}try:\n"));
    }
    finally_bomb.push_str(&format!("{}return 1\n", "    ".repeat(23)));
    for d in (0..22).rev() {
        let ind = "    ".repeat(d + 1);
        finally_bomb.push_str(&format!(
            "{ind}finally:\n{ind}    if c:\n{ind}        return {d}\n"
        ));
    }
    assert!(crate::compiler::compile(&finally_bomb, "<test>").is_err());
}

#[test]
fn dynamic_classes_are_reclaimed_and_vm_can_be_interrupted() {
    // Creating thousands of transient classes must reclaim type IDs and stay small.
    let mut vm = Vm::with_options(2 << 20, Box::new(Modules(&[])));
    vm.start(
        "for i in range(5000):\n    class C:\n        x = i\nprint('ok')\n",
        "<test>",
    )
    .unwrap();
    assert!(matches!(vm.run(u64::MAX), Outcome::Finished));
    assert_eq!(vm.take_output(), "ok\n");
    vm.collect_garbage();
    assert!(vm.memory_stats().used_bytes < 512 * 1024);

    // Vm::interrupt breaks an infinite CPU loop cleanly with a catchable exception.
    let mut vm = Vm::new();
    vm.start(
        "try:\n    while True:\n        pass\nexcept KeyboardInterrupt:\n    print('caught')\n",
        "<test>",
    )
    .unwrap();
    assert!(matches!(vm.run(1_000), Outcome::OutOfFuel));
    vm.interrupt("KeyboardInterrupt", "");
    assert!(matches!(vm.run(10_000), Outcome::Finished));
    assert_eq!(vm.take_output(), "caught\n");
}
