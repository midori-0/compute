//! Raising, unwinding and reporting exceptions.

use crate::heap::TypeId;
use crate::value::Value;

use super::builtins::{self, cls};
use super::object::*;
use super::{Action, ErrorReport, Exc, R, Vm};

impl Vm {
    /// Creates an exception of builtin class `class` with message `msg`. Never fails: if
    /// memory runs out, the preallocated `MemoryError` is returned instead.
    pub(crate) fn exc(&mut self, class: u32, msg: impl Into<String>) -> Exc {
        let msg = msg.into();
        let made = (|| {
            let m = self.new_str(&msg)?;
            self.new_exception_instance(class, &[m])
        })();
        Exc(made.unwrap_or(self.memory_error))
    }

    pub(crate) fn exc_type_id(&self, class: u32) -> TypeId {
        self.exc_types[&class]
    }

    /// An instance of builtin exception class `class` with the given args.
    pub(crate) fn new_exception_instance(&mut self, class: u32, args: &[Value]) -> R<Value> {
        let ty = self.exc_type_id(class);
        let args = self.new_tuple(args)?;
        let e = self.alloc(ty, EXC_FIELDS.len())?;
        self.heap.init_values(
            e,
            0,
            &[args, Value::NONE, Value::NONE, Value::NONE, Value::FALSE],
        );
        Ok(Value::heap(e))
    }

    /// Whether `v` is an exception instance (of a builtin or user exception class).
    pub(crate) fn is_exception(&self, v: Value) -> bool {
        self.kind_of(v) == Some(Kind::Instance) && self.class_is_exception(self.class_of(v))
    }

    pub(crate) fn class_is_exception(&self, class: Value) -> bool {
        self.is_subclass(class, Value::static_obj(cls::BASE_EXCEPTION))
    }

    /// Whether exception `e` is an instance of builtin class `class`.
    pub(crate) fn exc_matches(&self, e: Value, class: u32) -> bool {
        self.is_subclass(self.class_of(e), Value::static_obj(class))
    }

    /// Records that `e` passed through frame `depth` (running `code_idx`) at `line`.
    fn add_traceback(&mut self, e: Value, code_idx: u32, line: u32, depth: usize) {
        if self.kind_of(e) != Some(Kind::Instance) || e == self.memory_error {
            return;
        }
        let tb = self.field(e, EXC_TRACEBACK);
        let tb = if tb.is_none() {
            match self.new_list(&[]) {
                Ok(l) => {
                    self.set_field(e, EXC_TRACEBACK, l);
                    l
                }
                Err(_) => return,
            }
        } else {
            tb
        };
        let n = self.list_len(tb);
        if n > 0 {
            let last = self.list_get(tb, n - 1);
            // A re-raise in the same frame doesn't add a line.
            if self.tuple_get(last, 0).as_small_int() == Some(code_idx as i64)
                && self.tuple_get(last, 2).as_small_int() == Some(depth as i64)
            {
                return;
            }
        }
        if let Ok(entry) =
            self.new_tuple(&[int(code_idx as i64), int(line as i64), int(depth as i64)])
        {
            let _ = self.list_push(tb, entry);
        }
    }

    /// Finds a handler for `exc`, popping frames as needed. Returns the exception back if
    /// nothing handles it.
    pub(crate) fn unwind(&mut self, exc: Exc) -> Result<(), Exc> {
        let mut e = exc.0;
        loop {
            let Some(frame) = self.frames.last() else {
                return Err(Exc(e));
            };
            let ip = (frame.ip as usize).saturating_sub(1);
            let code = self.frame_code(frame);
            let line = code.line_of(ip);
            let (code_idx, depth) = (frame.code_idx(), self.frames.len());
            self.add_traceback(e, code_idx, line, depth);

            let frame = self.frames.last_mut().unwrap();
            if let Some(h) = code.handler_for(ip) {
                frame.ip = h.handler;
                let base = frame.base as usize;
                self.write_loc(base + h.reg as usize, e);
                // The registers above the handler's are the protected code's temporaries,
                // dead now. Cleared, they no longer keep garbage from being collected, such
                // as what a program lets go of to recover from a MemoryError.
                for r in h.reg as usize + 1..code.nregs as usize {
                    self.write_loc(base + r, Value::NONE);
                }
                return Ok(());
            }

            let (frame, extra) = self.pop_frame();
            self.drop_handling();
            if !extra.generator.is_none() {
                self.mark_generator_finished(extra.generator);
                if self.exc_matches(e, cls::STOP_ITERATION) {
                    let replacement = self
                        .exc(cls::RUNTIME_ERROR, "generator raised StopIteration")
                        .0;
                    if self.is_exception(replacement) {
                        self.set_field(replacement, EXC_CAUSE, e);
                        self.set_field(replacement, EXC_SUPPRESS_CONTEXT, Value::TRUE);
                    }
                    e = replacement;
                }
                continue;
            }
            match extra.action {
                // The loop ends: carry on after the `ForIter`.
                Action::ForIterNext { .. } if self.exc_matches(e, cls::STOP_ITERATION) => {
                    return Ok(());
                }
                Action::SendNext { exit } if self.exc_matches(e, cls::STOP_ITERATION) => {
                    let value = self.stop_iteration_value(e);
                    self.write_loc(frame.ret_dst as usize, value);
                    self.frames.last_mut().unwrap().ip = exit;
                    return Ok(());
                }
                Action::Import(module) => {
                    let name = self
                        .string(self.field(module, MOD_NAME))
                        .unwrap_or_default();
                    self.modules.remove(&name);
                }
                Action::Init { then, .. } if then > 0 => {
                    self.deferred[then as usize - 1] = None;
                }
                Action::Define { pending, then } => {
                    if then > 0 {
                        self.deferred[then as usize - 1] = None;
                    }
                    let (dict, name) = (
                        self.field(pending, PENDING_DICT),
                        self.field(pending, PENDING_NAME),
                    );
                    // Unless something else was bound meanwhile. Should this fail for
                    // memory, the name is just left unbound.
                    if self.dict_get_str(dict, name).is_none() {
                        let _ = self.table_set(dict, name, pending);
                    }
                }
                Action::Finish => return Err(Exc(e)),
                _ => {}
            }
        }
    }

    pub(crate) fn stop_iteration_value(&self, e: Value) -> Value {
        let args = self.field(e, EXC_ARGS);
        if self.tuple_len(args) > 0 {
            self.tuple_get(args, 0)
        } else {
            Value::NONE
        }
    }

    /// The exception currently being handled, searching outwards through the frames.
    pub(crate) fn handled_exception(&self) -> Option<Value> {
        self.handling.last().map(|&(_, e)| e)
    }

    /// Prepares `v` for raising: instantiates a class if needed, checks it's an exception,
    /// and sets its context. Returns `Ok(None)` if a user class must be instantiated first
    /// (a call was started that raises its result).
    pub(crate) fn prepare_raise(&mut self, v: Value, cause: Value) -> R<Option<Value>> {
        let e = if self.kind_of(v) == Some(Kind::Class) || builtins::is_exception_class_value(v) {
            if !self.class_is_exception(v) {
                return Err(self.exc(cls::TYPE_ERROR, "exceptions must derive from BaseException"));
            }
            if let Some(idx) = v.as_static() {
                self.new_exception_instance(idx, &[])?
            } else {
                self.call(v, Vec::new(), Vec::new(), Action::Raise { cause })?;
                return Ok(None);
            }
        } else if self.is_exception(v) {
            v
        } else {
            return Err(self.exc(cls::TYPE_ERROR, "exceptions must derive from BaseException"));
        };
        if self.attach_cause_and_context(e, cause)? {
            Ok(Some(e))
        } else {
            Ok(None)
        }
    }

    /// Attaches `cause` and the active `__context__` to `e`. Returns `Ok(true)` if `e` is
    /// ready to raise now, or `Ok(false)` if a user exception class `cause` must be
    /// instantiated first (a call was started that will attach the cause and raise `e`).
    pub(crate) fn attach_cause_and_context(&mut self, e: Value, cause: Value) -> R<bool> {
        if let Some(ctx) = self.handled_exception()
            && ctx != e
            && self.field(e, EXC_CONTEXT).is_none()
        {
            self.set_field(e, EXC_CONTEXT, ctx);
        }
        if !cause.is_unbound() {
            let cause = if cause.is_none() || self.is_exception(cause) {
                cause
            } else if let Some(idx) = cause
                .as_static()
                .filter(|&i| builtins::is_exception_class(i))
            {
                self.new_exception_instance(idx, &[])?
            } else if self.kind_of(cause) == Some(Kind::Class) && self.class_is_exception(cause) {
                self.call(cause, Vec::new(), Vec::new(), Action::RaiseCause { exc: e })?;
                return Ok(false);
            } else {
                return Err(self.exc(
                    cls::TYPE_ERROR,
                    "exception causes must derive from BaseException",
                ));
            };
            self.set_field(e, EXC_CAUSE, cause);
            self.set_field(e, EXC_SUPPRESS_CONTEXT, Value::TRUE);
        }
        Ok(true)
    }

    /// Builds a user-facing report for an uncaught exception.
    pub(crate) fn report(&mut self, exc: Exc) -> ErrorReport {
        let e = exc.0;
        if e == self.memory_error {
            return ErrorReport {
                type_name: "MemoryError".into(),
                message: "out of memory".into(),
                traceback: Vec::new(),
            };
        }
        let type_name = self.type_name(e);
        let message = self.exception_message(e);
        let traceback = self.frames_of(e);
        ErrorReport {
            type_name,
            message,
            traceback,
        }
    }

    /// The `(file, line, function)` steps exception `e` passed through, outermost first.
    pub(crate) fn frames_of(&self, e: Value) -> Vec<(String, u32, String)> {
        let mut frames = Vec::new();
        let tb = self.field(e, EXC_TRACEBACK);
        if !tb.is_none() {
            for entry in self.list_items(tb).into_iter().rev() {
                let code_idx = self.tuple_get(entry, 0).as_small_int().unwrap() as usize;
                let line = self.tuple_get(entry, 1).as_small_int().unwrap() as u32;
                let code = &self.codes[code_idx];
                // Builtins written in ComputePy are an implementation detail.
                if &*code.filename != "<prelude>" {
                    frames.push((code.filename.to_string(), line, code.name.clone()));
                }
            }
        }
        frames
    }

    /// `str(e)` for an exception, using only builtin formatting.
    pub(crate) fn exception_message(&mut self, e: Value) -> String {
        let args = self.field(e, EXC_ARGS);
        match self.tuple_len(args) {
            0 => String::new(),
            1 => {
                let a = self.tuple_get(args, 0);
                if self.exc_matches(e, cls::KEY_ERROR) {
                    self.repr_or_placeholder(a)
                } else {
                    self.str_or_placeholder(a)
                }
            }
            _ => self.repr_or_placeholder(args),
        }
    }
}
