//! Embeds every file under `rom/` into the binary as the read-only ROM (see `src/rom.rs`).

use std::fmt::Write;
use std::path::Path;

fn collect(dir: &Path, rel: &str, out: &mut Vec<(String, String)>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|e| e.unwrap())
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry
            .file_name()
            .into_string()
            .expect("ROM file names are UTF-8");
        let sub = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        let path = entry.path();
        if path.is_dir() {
            collect(&path, &sub, out);
        } else {
            out.push((sub, path.canonicalize().unwrap().display().to_string()));
        }
    }
}

fn main() {
    let rom = Path::new(env!("CARGO_MANIFEST_DIR")).join("rom");
    println!("cargo:rerun-if-changed={}", rom.display());
    let mut files = Vec::new();
    if rom.is_dir() {
        collect(&rom, "", &mut files);
    }
    for (_, path) in &files {
        println!("cargo:rerun-if-changed={path}");
    }
    let mut code = String::from(
        "/// Every ROM file: its path under `/rom` and its contents, sorted by path.\n",
    );
    code.push_str("pub static FILES: &[(&str, &str)] = &[\n");
    for (rel, path) in &files {
        writeln!(code, "    ({rel:?}, include_str!({path:?})),").unwrap();
    }
    code.push_str("];\n");
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("rom_files.rs");
    std::fs::write(out, code).unwrap();
}
