//! Compiles the builtins prelude ahead of time, so a VM starts without parsing it.
//!
//! The front end has no dependencies beyond its own modules, so the build script
//! compiles those sources directly.

#![allow(dead_code)]

#[path = "src/bytecode.rs"]
mod bytecode;
#[path = "src/compiler/mod.rs"]
mod compiler;
#[path = "src/syntax/mod.rs"]
mod syntax;
#[path = "src/wire.rs"]
mod wire;

fn main() {
    for path in [
        "src/bytecode.rs",
        "src/compiler",
        "src/syntax",
        "src/wire.rs",
        "src/vm/builtins/prelude.py",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    let src = std::fs::read_to_string("src/vm/builtins/prelude.py").expect("read the prelude");
    // Its definitions are built when first used, like any module's. The source they are
    // built from is part of the program, so it is left out here and added when loaded.
    let code = compiler::compile_lazy(bytecode::Source::Shared(src.as_str().into()), "<prelude>")
        .expect("the prelude compiles");
    let mut code = std::sync::Arc::into_inner(code).unwrap();
    code.source = None;
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("prelude.bin");
    std::fs::write(out, wire::encode(&code)).expect("write the compiled prelude");
}
