//! `computepy`: runs a ComputePy program from the command line, outside Minecraft.
//!
//! ```text
//! computepy [--memory BYTES] [--slice INSTRUCTIONS] [--stats] [--dis] program.py
//! ```
//!
//! `--dis` prints the compiled register bytecode instead of running the program.
//!
//! Modules are imported from the program's directory (`import a.b` loads `a/b.py`).
//! Host calls made with `host.call(name, ...)` are answered by a tiny built-in host:
//! `echo` returns its first argument, `sleep` sleeps for the given seconds, and anything
//! else raises `RuntimeError`.

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use compute_lang::{HostReply, HostValue, ModuleLoader, ModuleSource, Outcome, Vm};

struct DirLoader(PathBuf);

impl ModuleLoader for DirLoader {
    fn load(&mut self, name: &str) -> Option<ModuleSource> {
        let path = self.0.join(name.replace('.', "/")).with_extension("py");
        let source = std::fs::read_to_string(&path).ok()?;
        Some(ModuleSource {
            source: source.into(),
            filename: path.display().to_string(),
        })
    }
}

fn answer(name: &str, args: &[HostValue]) -> HostReply {
    match (name, args) {
        ("echo", [v, ..]) => HostReply::Value(v.clone()),
        ("sleep", [HostValue::Float(s)]) => {
            std::thread::sleep(Duration::from_secs_f64(s.max(0.0)));
            HostReply::Value(HostValue::None)
        }
        ("sleep", [HostValue::Int(s)]) => {
            std::thread::sleep(Duration::from_secs((*s).max(0) as u64));
            HostReply::Value(HostValue::None)
        }
        _ => HostReply::Error {
            exception: "RuntimeError".into(),
            message: format!("unknown host call '{name}'"),
        },
    }
}

fn main() -> ExitCode {
    let mut memory = 16usize << 20;
    let mut slice = 10_000u64;
    let mut stats = false;
    let mut dis = false;
    let mut file = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--memory" => {
                memory = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .expect("--memory BYTES")
            }
            "--slice" => {
                slice = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .expect("--slice INSTRUCTIONS")
            }
            "--stats" => stats = true,
            "--dis" => dis = true,
            _ => file = Some(PathBuf::from(a)),
        }
    }
    let Some(file) = file else {
        eprintln!(
            "usage: computepy [--memory BYTES] [--slice INSTRUCTIONS] [--stats] [--dis] program.py"
        );
        return ExitCode::from(64);
    };
    let source = match std::fs::read_to_string(&file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read {}: {e}", file.display());
            return ExitCode::from(66);
        }
    };
    if dis {
        return match compute_lang::compiler::compile(&source, &file.display().to_string()) {
            Ok(code) => {
                print_code(&code);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::from(1)
            }
        };
    }
    let dir = file.parent().map(PathBuf::from).unwrap_or_default();
    let mut vm = Vm::with_options(memory, Box::new(DirLoader(dir)));
    if let Err(e) = vm.start(&source, &file.display().to_string()) {
        eprintln!("{e}");
        return ExitCode::from(1);
    }
    let started = Instant::now();
    let mut slices = 0u64;
    let code = loop {
        let outcome = vm.run(slice);
        slices += 1;
        print!("{}", vm.take_output());
        let _ = std::io::stdout().flush();
        match outcome {
            Outcome::OutOfFuel => {}
            Outcome::Finished => break ExitCode::SUCCESS,
            Outcome::HostCall(req) => vm.resume(answer(&req.name, &req.args)),
            Outcome::Error(e) => {
                eprintln!("{e}");
                break ExitCode::from(1);
            }
        }
    };
    if stats {
        let m = vm.memory_stats();
        eprintln!(
            "time {:?}, {slices} slices, memory used {} B (peak {} B, limit {} B), objects {}, spans {}, fragmentation {:.1}%, collections {}",
            started.elapsed(),
            m.used_bytes,
            m.peak_bytes,
            m.limit_bytes,
            m.objects,
            m.spans,
            m.fragmentation() * 100.0,
            m.collections
        );
    }
    code
}

/// Prints a code object's instructions, then those of the code it contains.
fn print_code(code: &compute_lang::bytecode::Code) {
    println!(
        "{} ({} locals {:?}, {} registers)",
        code.qualname,
        code.varnames.len(),
        code.varnames,
        code.nregs
    );
    for (i, op) in code.instructions.iter().enumerate() {
        println!("  {i:4}  {op:?}");
    }
    for e in &code.exc_table {
        println!(
            "  except {}..{} -> {} (r{})",
            e.start, e.end, e.handler, e.reg
        );
    }
    println!();
    for c in &code.consts {
        if let compute_lang::bytecode::Const::Code(inner) = c {
            print_code(inner);
        }
    }
}
