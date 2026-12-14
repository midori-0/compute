//! Runs every program in `tests/programs/` and compares its output with the `.expected`
//! file next to it. The expected outputs were produced by CPython, so these tests check
//! that ComputePy behaves like Python.
//!
//! Each program is also run with a budget of one instruction per `run()` call, to check
//! that pausing between any two instructions doesn't change the result, and with a 1 MiB
//! heap so the collector runs many times while the program is mid-flight.

use std::path::{Path, PathBuf};

use compute_lang::{ModuleLoader, ModuleSource, Outcome, Vm};

struct DirLoader(PathBuf);

impl ModuleLoader for DirLoader {
    fn load(&mut self, name: &str) -> Option<ModuleSource> {
        let path = self.0.join(name.replace('.', "/")).with_extension("py");
        let source = std::fs::read_to_string(&path).ok()?;
        Some(ModuleSource {
            source: source.into(),
            filename: path.file_name().unwrap().to_string_lossy().into_owned(),
        })
    }
}

fn run(path: &Path, fuel: u64, memory: usize) -> String {
    let source = std::fs::read_to_string(path).unwrap();
    let mut vm = Vm::with_options(
        memory,
        Box::new(DirLoader(path.parent().unwrap().to_path_buf())),
    );
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    if let Err(e) = vm.start(&source, &name) {
        return format!("{e}\n");
    }
    let mut out = String::new();
    loop {
        let outcome = vm.run(fuel);
        out.push_str(&vm.take_output());
        match outcome {
            Outcome::OutOfFuel => {}
            Outcome::Finished => return out,
            Outcome::Error(e) => return format!("{out}{e}\n"),
            Outcome::HostCall(req) => panic!("unexpected host call {req:?}"),
        }
    }
}

#[test]
fn programs_match_cpython() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs");
    let mut programs: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.extension().is_some_and(|e| e == "py") && p.with_extension("expected").exists()
        })
        .collect();
    programs.sort();
    assert!(!programs.is_empty());
    let mut failures = Vec::new();
    for p in &programs {
        let expected = std::fs::read_to_string(p.with_extension("expected")).unwrap();
        // Normal run; pausing after every instruction; and pausing often with a small heap so
        // collections happen in the middle of everything.
        for (fuel, memory) in [(u64::MAX, 64 << 20), (1, 64 << 20), (7, 1 << 20)] {
            let got = run(p, fuel, memory);
            if got != expected {
                failures.push(format!(
                    "{} (fuel per run: {fuel}, memory: {memory})\n--- got ---\n{got}\n--- expected ---\n{expected}",
                    p.display()
                ));
                break;
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} program(s) differ from CPython:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}
