//! Native modules: `math`, `computer`, `host` and `_traceback`, and the host-answered
//! builtin `input`.

use crate::value::Value;

use super::super::Vm;
use super::*;

pub(super) fn register(b: &mut Builder) {
    for (name, f) in [
        ("sqrt", math_sqrt as NativeFn),
        ("floor", math_floor),
        ("ceil", math_ceil),
        ("trunc", math_trunc),
        ("fabs", math_fabs),
        ("sin", math_sin),
        ("cos", math_cos),
        ("tan", math_tan),
        ("asin", math_asin),
        ("acos", math_acos),
        ("atan", math_atan),
        ("atan2", math_atan2),
        ("exp", math_exp),
        ("log", math_log),
        ("log2", math_log2),
        ("log10", math_log10),
        ("pow", math_pow),
        ("hypot", math_hypot),
        ("degrees", math_degrees),
        ("radians", math_radians),
        ("isnan", math_isnan),
        ("isinf", math_isinf),
        ("isfinite", math_isfinite),
        ("isclose", math_isclose),
        ("gcd", math_gcd),
    ] {
        b.module_fn("math", name, f);
    }
    b.module_fn("computer", "memory_used", computer_memory_used);
    b.module_fn("computer", "memory_limit", computer_memory_limit);
    b.module_fn("computer", "memory_peak", computer_memory_peak);
    b.module_fn("computer", "run", computer_run);
    b.module_fn("computer", "id", computer_id);
    b.module_fn("computer", "version", computer_version);
    b.module_fn("computer", "label", computer_label);
    b.module_fn("computer", "set_label", computer_set_label);
    b.module_fn("computer", "shutdown", computer_shutdown);
    b.module_fn("computer", "reboot", computer_reboot);
    b.module_fn("host", "call", host_call);
    b.module_fn("_traceback", "frames", traceback_frames);
    b.module_fn("_traceback", "current", traceback_current);
    b.global("input", input);
}

/// Constants added to native modules when they are imported.
pub(crate) fn module_constants(name: &str) -> Vec<(&'static str, Value)> {
    match name {
        "math" => vec![
            ("pi", Value::float(std::f64::consts::PI)),
            ("e", Value::float(std::f64::consts::E)),
            ("tau", Value::float(std::f64::consts::TAU)),
            ("inf", Value::float(f64::INFINITY)),
            ("nan", Value::float(f64::NAN)),
        ],
        _ => Vec::new(),
    }
}

fn unary(
    vm: &mut Vm,
    args: &[Value],
    kwargs: &[(Value, Value)],
    name: &str,
    f: fn(f64) -> f64,
    domain: fn(f64) -> bool,
) -> NResult {
    arity(vm, name, args, kwargs, 1, 1)?;
    let x = float_arg(vm, args[0], &format!("{name}() argument"))?;
    if !domain(x) {
        return Err(value_error(vm, "math domain error"));
    }
    Ok(Value::float(f(x)))
}

fn any_value(_: f64) -> bool {
    true
}

fn to_int(
    vm: &mut Vm,
    args: &[Value],
    kwargs: &[(Value, Value)],
    name: &str,
    f: fn(f64) -> f64,
) -> NResult {
    arity(vm, name, args, kwargs, 1, 1)?;
    if let Some(i) = vm.int_of(args[0]).filter(|_| !args[0].is_float()) {
        return Ok(vm.new_int(i)?);
    }
    let x = float_arg(vm, args[0], &format!("{name}() argument"))?;
    let i = vm.float_to_i64(f(x))?;
    Ok(vm.new_int(i)?)
}

fn math_sqrt(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    unary(vm, a, k, "sqrt", f64::sqrt, |x| x >= 0.0)
}
fn math_floor(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    to_int(vm, a, k, "floor", f64::floor)
}
fn math_ceil(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    to_int(vm, a, k, "ceil", f64::ceil)
}
fn math_trunc(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    to_int(vm, a, k, "trunc", f64::trunc)
}
fn math_fabs(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    unary(vm, a, k, "fabs", f64::abs, any_value)
}
fn math_sin(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    unary(vm, a, k, "sin", f64::sin, f64::is_finite)
}
fn math_cos(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    unary(vm, a, k, "cos", f64::cos, f64::is_finite)
}
fn math_tan(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    unary(vm, a, k, "tan", f64::tan, f64::is_finite)
}
fn math_asin(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    unary(vm, a, k, "asin", f64::asin, |x| (-1.0..=1.0).contains(&x))
}
fn math_acos(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    unary(vm, a, k, "acos", f64::acos, |x| (-1.0..=1.0).contains(&x))
}
fn math_atan(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    unary(vm, a, k, "atan", f64::atan, any_value)
}
fn math_exp(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    unary(vm, a, k, "exp", f64::exp, any_value)
}
fn math_log2(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    unary(vm, a, k, "log2", f64::log2, |x| x > 0.0)
}
fn math_log10(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    unary(vm, a, k, "log10", f64::log10, |x| x > 0.0)
}
fn math_degrees(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    unary(vm, a, k, "degrees", f64::to_degrees, any_value)
}
fn math_radians(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    unary(vm, a, k, "radians", f64::to_radians, any_value)
}

fn math_log(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "log", args, kwargs, 1, 2)?;
    let x = float_arg(vm, args[0], "log() argument")?;
    if x <= 0.0 {
        return Err(value_error(vm, "math domain error"));
    }
    match args.get(1) {
        Some(&b) => {
            let b = float_arg(vm, b, "log() base")?;
            if b <= 0.0 || b == 1.0 {
                return Err(value_error(vm, "math domain error"));
            }
            Ok(Value::float(x.ln() / b.ln()))
        }
        None => Ok(Value::float(x.ln())),
    }
}

fn two(
    vm: &mut Vm,
    args: &[Value],
    kwargs: &[(Value, Value)],
    name: &str,
) -> Result<(f64, f64), Ctrl> {
    arity(vm, name, args, kwargs, 2, 2)?;
    Ok((float_arg(vm, args[0], name)?, float_arg(vm, args[1], name)?))
}

fn math_atan2(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let (y, x) = two(vm, args, kwargs, "atan2")?;
    Ok(Value::float(y.atan2(x)))
}

fn math_pow(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let (x, y) = two(vm, args, kwargs, "pow")?;
    if x < 0.0 && y.fract() != 0.0 || x == 0.0 && y < 0.0 {
        return Err(value_error(vm, "math domain error"));
    }
    Ok(Value::float(x.powf(y)))
}

fn math_hypot(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "hypot", args, kwargs, 0, usize::MAX)?;
    let mut sum = 0.0;
    for &a in args {
        let x = float_arg(vm, a, "hypot() argument")?;
        sum += x * x;
    }
    Ok(Value::float(sum.sqrt()))
}

fn math_isnan(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    arity(vm, "isnan", a, k, 1, 1)?;
    Ok(Value::bool(
        float_arg(vm, a[0], "isnan() argument")?.is_nan(),
    ))
}

fn math_isinf(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    arity(vm, "isinf", a, k, 1, 1)?;
    Ok(Value::bool(
        float_arg(vm, a[0], "isinf() argument")?.is_infinite(),
    ))
}

fn math_isfinite(vm: &mut Vm, a: &[Value], k: &[(Value, Value)]) -> NResult {
    arity(vm, "isfinite", a, k, 1, 1)?;
    Ok(Value::bool(
        float_arg(vm, a[0], "isfinite() argument")?.is_finite(),
    ))
}

fn math_isclose(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    let opts = arity_kw(vm, "isclose", args, kwargs, 2, 2, &["rel_tol", "abs_tol"])?;
    let (a, b) = (
        float_arg(vm, args[0], "isclose")?,
        float_arg(vm, args[1], "isclose")?,
    );
    let rel = match opts[0] {
        Some(v) => float_arg(vm, v, "rel_tol")?,
        None => 1e-9,
    };
    let abs = match opts[1] {
        Some(v) => float_arg(vm, v, "abs_tol")?,
        None => 0.0,
    };
    Ok(Value::bool(
        a == b || (a - b).abs() <= (rel * a.abs().max(b.abs())).max(abs),
    ))
}

fn math_gcd(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "gcd", args, kwargs, 0, usize::MAX)?;
    let mut g: u64 = 0;
    for &a in args {
        let mut x = int_arg(vm, a, "gcd() argument")?.unsigned_abs();
        while x != 0 {
            (g, x) = (x, g % x);
        }
    }
    let Ok(g) = i64::try_from(g) else {
        return Err(Ctrl::Raise(vm.overflow()));
    };
    Ok(vm.new_int(g)?)
}

fn computer_memory_used(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "memory_used", args, kwargs, 0, 0)?;
    let n = vm.heap.stats().used_bytes;
    Ok(vm.new_int(n as i64)?)
}

fn computer_memory_limit(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "memory_limit", args, kwargs, 0, 0)?;
    let n = vm.heap.limit();
    Ok(vm.new_int(n as i64)?)
}

fn computer_memory_peak(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "memory_peak", args, kwargs, 0, 0)?;
    let n = vm.heap.stats().peak_bytes;
    Ok(vm.new_int(n as i64)?)
}

/// `host.call(name, *args)`: suspends the program until the host answers.
fn host_call(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "host.call", args, kwargs, 1, usize::MAX)?;
    let name = str_arg(vm, args[0], "host.call() name")?;
    let mut host_args = Vec::with_capacity(args.len() - 1);
    for &a in &args[1..] {
        host_args.push(vm.value_to_host(a)?);
    }
    Err(Ctrl::Host(HostRequest {
        name,
        args: host_args,
    }))
}

/// `_traceback.frames(e)`: the `(file, line, function)` steps exception `e` passed through,
/// outermost first. The ROM's `traceback` module formats them; only the VM knows them.
fn traceback_frames(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "_traceback.frames", args, kwargs, 1, 1)?;
    if !vm.is_exception(args[0]) {
        return Err(Ctrl::Raise(
            vm.exc(cls::TYPE_ERROR, "_traceback.frames() takes an exception"),
        ));
    }
    let mut out = Vec::new();
    for (file, line, function) in vm.frames_of(args[0]) {
        let file = vm.new_str(&file)?;
        let line = vm.new_int(line as i64)?;
        let function = vm.new_str(&function)?;
        out.push(vm.new_tuple(&[file, line, function])?);
    }
    Ok(vm.new_list(&out)?)
}

/// `_traceback.current()`: the exception being handled, or None, like CPython's
/// `sys.exception()`.
fn traceback_current(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "_traceback.current", args, kwargs, 0, 0)?;
    Ok(vm.handled_exception().unwrap_or(Value::NONE))
}

/// `computer.run(source, filename, argv=[])`: runs `source` as a fresh `__main__` module
/// whose global `argv` is `argv`, and returns `None` when it finishes. Exceptions it doesn't
/// catch propagate to the caller. This is how the shell runs programs.
fn computer_run(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "computer.run", args, kwargs, 2, 3)?;
    let source = str_arg(vm, args[0], "computer.run() source")?;
    let filename = str_arg(vm, args[1], "computer.run() filename")?;
    let code = match vm.compile_program(&source, &filename) {
        Ok(code) => code,
        Err(e) => {
            let msg = format!("{} (file \"{filename}\", line {})", e.msg, e.pos.line);
            return Err(Ctrl::Raise(vm.exc(cls::SYNTAX_ERROR, msg)));
        }
    };
    let module = vm.new_module("__main__")?;
    let globals = vm.module_dict(module);
    let argv = match args.get(2) {
        Some(&a) => a,
        None => vm.new_list(&[])?,
    };
    let key = vm.intern("argv")?;
    vm.table_set(globals, key, argv)?;
    let idx = vm.load_code(&code)?;
    let func = vm.new_function(idx, globals, Value::NONE, Value::NONE, Value::NONE)?;
    Err(Ctrl::Call {
        callable: func,
        args: Vec::new(),
        action: None,
    })
}

/// `input(prompt="")`: the host prints the prompt, lets the user edit a line, and returns it.
fn input(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    arity(vm, "input", args, kwargs, 0, 1)?;
    let prompt = match args.first() {
        Some(&p) => str_arg(vm, p, "input() prompt")?,
        None => String::new(),
    };
    Err(Ctrl::Host(HostRequest {
        name: "input".into(),
        args: vec![HostValue::Str(prompt)],
    }))
}

/// Asks the host to carry out `name` with the given arguments.
fn forward(
    vm: &mut Vm,
    name: &str,
    args: &[Value],
    kwargs: &[(Value, Value)],
    min: usize,
    max: usize,
) -> NResult {
    arity(vm, name, args, kwargs, min, max)?;
    let mut host_args = Vec::with_capacity(args.len());
    for &a in args {
        host_args.push(vm.value_to_host(a)?);
    }
    Err(Ctrl::Host(HostRequest {
        name: name.to_string(),
        args: host_args,
    }))
}

fn computer_id(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    forward(vm, "computer.id", args, kwargs, 0, 0)
}

fn computer_version(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    forward(vm, "computer.version", args, kwargs, 0, 0)
}

fn computer_label(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    forward(vm, "computer.label", args, kwargs, 0, 0)
}

fn computer_set_label(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    forward(vm, "computer.set_label", args, kwargs, 1, 1)
}

fn computer_shutdown(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    forward(vm, "computer.shutdown", args, kwargs, 0, 0)
}

fn computer_reboot(vm: &mut Vm, args: &[Value], kwargs: &[(Value, Value)]) -> NResult {
    forward(vm, "computer.reboot", args, kwargs, 0, 0)
}
