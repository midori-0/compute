//! Code compiled from text that is part of the program, such as the ROM and the builtins
//! prelude. It is compiled once per process and shared by every VM, so no VM is charged
//! for it, only for what it makes from it (see `Vm::load_code`). The text
//! never changes, so the same text always compiles to the same code, and how much there
//! is is bounded by the program.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use crate::bytecode::{Code, Const, Source};
use crate::compiler;
use crate::syntax::SyntaxError;

type Codes<K> = LazyLock<Mutex<HashMap<K, Arc<Code>>>>;

/// Modules by their text's address and length, and the file name they were compiled as.
static MODULES: Codes<(usize, usize, String)> = LazyLock::new(Default::default);
/// Built pending definitions, by their module's code (its `uid`) and their index in it.
static DEFINITIONS: Codes<(u32, usize)> = LazyLock::new(Default::default);

/// `text` compiled as the module in `filename` (see `compiler::compile_lazy`).
pub(crate) fn module(text: &'static str, filename: &str) -> Result<Arc<Code>, SyntaxError> {
    let key = (text.as_ptr() as usize, text.len(), filename.to_string());
    if let Some(code) = lock(&MODULES).get(&key) {
        return Ok(code.clone());
    }
    // Compiled without holding the lock, so VMs compiling different modules don't wait on
    // each other. Should two compile the same one at once, the first to finish is kept.
    let code = mark(compiler::compile_lazy(Source::Static(text), filename)?);
    Ok(lock(&MODULES).entry(key).or_insert(code).clone())
}

/// Pending definition `i` of shared module code `module` (see
/// `compiler::compile_definition`).
pub(crate) fn definition(module: &Code, i: usize) -> Result<Arc<Code>, SyntaxError> {
    debug_assert!(module.shared);
    let key = (module.uid, i);
    if let Some(code) = lock(&DEFINITIONS).get(&key) {
        return Ok(code.clone());
    }
    let code = mark(compiler::compile_definition(module, i)?);
    Ok(lock(&DEFINITIONS).entry(key).or_insert(code).clone())
}

/// Marks newly made `code`, and the code inside it, as shared.
pub(crate) fn mark(code: Arc<Code>) -> Arc<Code> {
    let mut code = Arc::into_inner(code).expect("new code is not in use yet");
    code.shared = true;
    for c in &mut code.consts {
        if let Const::Code(_) = c {
            let Const::Code(inner) = std::mem::replace(c, Const::None) else {
                unreachable!()
            };
            *c = Const::Code(mark(inner));
        }
    }
    Arc::new(code)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // The maps are only ever inserted into, so one a panic left behind is still sound.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
