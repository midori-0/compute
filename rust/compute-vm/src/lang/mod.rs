//! The language service: highlighting, errors and completion for the Handheld
//! Programmer's editor, from the real ComputePy lexer, parser and compiler.
//!
//! It is this same binary, run by the client as `compute-vm --language-service`, and
//! reached over the same shared-memory bridge as the VM. It never runs inside the JVM, so a
//! bug in it can't crash the game: the client restarts it, and the editor works without
//! it meanwhile.

mod complete;
mod diagnostics;
mod highlight;
mod library;
mod text;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use compute_protocol::msg::{self, Value};
use compute_protocol::ring::Record;
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::bridge::Outgoing;
use text::Text;

/// The most text analysed at once. The editor's files are at most 64 KB; this only stops
/// a runaway request from tying up a thread.
const MAX_TEXT: usize = 1 << 20;
/// Cap on encoded highlight token bytes so `ANALYSIS` always fits inside the ring's
/// maximum payload (leaving ample room for diagnostics and framing).
const MAX_TOKEN_BYTES: usize = 200 * 1024;
/// Cap on encoded diagnostic message bytes per `ANALYSIS` reply.
const MAX_DIAGNOSTICS_BYTES: usize = 32 * 1024;

/// What the editor needs to draw a version of its text.
pub struct Analysis {
    pub tokens: Vec<u8>,
    pub diagnostics: Vec<diagnostics::Diagnostic>,
}

pub fn analyze(src: &str) -> Analysis {
    let text = Text::new(src);
    let lexing = highlight::lex(&text);
    let spans = highlight::highlight(&text, &lexing);
    Analysis {
        tokens: highlight::encode_capped(&spans, MAX_TOKEN_BYTES),
        diagnostics: diagnostics::check(&text, &lexing.tokens),
    }
}

/// Completions at an editor position: the column where the completed word starts, and
/// the items, best first.
pub fn completions(
    src: &str,
    line: u32,
    col: u32,
    modules: &[String],
) -> (u32, Vec<library::Member>) {
    let text = Text::new(src);
    let lexing = highlight::lex(&text);
    let at = text.index_of_editor_pos(line, col);
    let c = complete::complete(&text, &lexing.tokens, at, modules);
    (text.editor_pos(c.start).1, c.items)
}

pub struct Service {
    out: mpsc::Sender<Outgoing>,
    compute: Handle,
    /// Each document's newest version asked for, so older ones still waiting are skipped.
    latest: Arc<Mutex<HashMap<u32, u32>>>,
}

impl Service {
    pub fn new(out: mpsc::Sender<Outgoing>, compute: Handle) -> Service {
        Service {
            out,
            compute,
            latest: Arc::default(),
        }
    }

    /// Handles one message from the editor.
    pub fn handle(&mut self, record: Record, payload: &[u8]) {
        let (doc, call) = (record.computer, record.call);
        match (record.kind, Value::decode(payload)) {
            (msg::ANALYZE, Ok(Value::Str(src))) if src.len() <= MAX_TEXT => {
                self.latest
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(doc, call);
                let latest = self.latest.clone();
                let current = {
                    let latest = latest.clone();
                    move || {
                        latest.lock().unwrap_or_else(|e| e.into_inner()).get(&doc) == Some(&call)
                    }
                };
                let out = self.out.clone();
                self.compute.spawn(async move {
                    if !current() {
                        return;
                    }
                    let a = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        analyze(&src)
                    })) {
                        Ok(a) => a,
                        Err(_) => {
                            eprintln!("language service: panic while analyzing doc {doc} v{call}");
                            return;
                        }
                    };
                    // The editor ignores answers for older text; don't send one at all.
                    {
                        let mut map = latest.lock().unwrap_or_else(|e| e.into_inner());
                        if map.get(&doc) != Some(&call) {
                            return;
                        }
                        // Evict once finished so closed documents don't accumulate in `latest`.
                        map.remove(&doc);
                    }
                    let mut diag_bytes = 0usize;
                    let mut diagnostics = Vec::new();
                    for d in a.diagnostics {
                        let est = d.message.len() + 64;
                        if diag_bytes + est > MAX_DIAGNOSTICS_BYTES {
                            break;
                        }
                        diag_bytes += est;
                        diagnostics.push(Value::List(vec![
                            Value::Int(d.line.into()),
                            Value::Int(d.col.into()),
                            Value::Int(d.end_line.into()),
                            Value::Int(d.end_col.into()),
                            Value::Str(d.message),
                        ]));
                    }
                    let payload =
                        Value::List(vec![Value::Bytes(a.tokens), Value::List(diagnostics)]);
                    send(&out, msg::ANALYSIS, doc, call, payload).await;
                });
            }
            (msg::COMPLETE, Ok(Value::List(items))) => {
                let [
                    Value::Str(src),
                    Value::Int(line),
                    Value::Int(col),
                    Value::List(modules),
                ] = items.as_slice()
                else {
                    eprintln!("language service: malformed completion request");
                    return;
                };
                if src.len() > MAX_TEXT {
                    return;
                }
                let (src, line, col) = (
                    src.clone(),
                    (*line).clamp(0, u32::MAX as i64) as u32,
                    (*col).clamp(0, u32::MAX as i64) as u32,
                );
                let modules: Vec<String> = modules
                    .iter()
                    .filter_map(|m| m.as_str().map(String::from))
                    .collect();
                let out = self.out.clone();
                self.compute.spawn(async move {
                    let (start, items) =
                        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            completions(&src, line, col, &modules)
                        })) {
                            Ok(res) => res,
                            Err(_) => {
                                eprintln!(
                                    "language service: panic while completing doc {doc} call {call}"
                                );
                                return;
                            }
                        };
                    let items = items
                        .into_iter()
                        .map(|m| {
                            Value::List(vec![
                                Value::Str(m.name),
                                Value::Int(m.kind),
                                Value::Str(m.detail),
                                Value::Str(m.doc),
                            ])
                        })
                        .collect();
                    let payload = Value::List(vec![Value::Int(start.into()), Value::List(items)]);
                    send(&out, msg::COMPLETIONS, doc, call, payload).await;
                });
            }
            (kind, _) => eprintln!("language service: ignoring a message of kind {kind}"),
        }
    }
}

async fn send(out: &mpsc::Sender<Outgoing>, kind: u16, doc: u32, call: u32, payload: Value) {
    let record = Record {
        kind,
        computer: doc,
        call,
    };
    // Fails only while the service shuts down, when nothing can be sent anyway.
    let _ = out
        .send(Outgoing {
            record,
            payload: payload.encode(),
        })
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    async fn next(rx: &mut mpsc::Receiver<Outgoing>) -> Outgoing {
        tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .unwrap()
            .unwrap()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn answers_analysis_and_completion_requests() {
        let (out, mut rx) = mpsc::channel(16);
        let mut service = Service::new(out, Handle::current());
        let record = |kind, call| Record {
            kind,
            computer: 7,
            call,
        };
        service.handle(
            record(msg::ANALYZE, 3),
            &Value::str("from events import *\n").encode(),
        );
        let m = next(&mut rx).await;
        assert_eq!(
            (m.record.kind, m.record.computer, m.record.call),
            (msg::ANALYSIS, 7, 3)
        );
        let Value::List(parts) = Value::decode(&m.payload).unwrap() else {
            panic!()
        };
        let Value::List(diagnostics) = &parts[1] else {
            panic!()
        };
        assert_eq!(diagnostics.len(), 1);
        let request = Value::List(vec![
            Value::str("import screen\nscreen.te"),
            Value::Int(1),
            Value::Int(9),
            Value::List(vec![]),
        ]);
        service.handle(record(msg::COMPLETE, 4), &request.encode());
        let m = next(&mut rx).await;
        assert_eq!(m.record.kind, msg::COMPLETIONS);
        let Value::List(parts) = Value::decode(&m.payload).unwrap() else {
            panic!()
        };
        assert_eq!(parts[0], Value::Int(7));
        let Value::List(items) = &parts[1] else {
            panic!()
        };
        assert!(matches!(&items[0], Value::List(i) if i[0] == Value::str("text")));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn skips_versions_already_replaced_and_ignores_garbage() {
        let (out, mut rx) = mpsc::channel(64);
        let mut service = Service::new(out, Handle::current());
        // Garbage of every kind is ignored without an answer.
        for (kind, payload) in [
            (msg::ANALYZE, vec![9u8, 9]),
            (msg::ANALYZE, Value::Int(3).encode()),
            (msg::COMPLETE, Value::List(vec![Value::str("x")]).encode()),
            (999, Vec::new()),
        ] {
            service.handle(
                Record {
                    kind,
                    computer: 1,
                    call: 1,
                },
                &payload,
            );
        }
        // Many versions in a row: the newest is always answered, and never an older one
        // after it.
        for v in 1..=50u32 {
            let text = "x = 1\n".repeat(2000) + &format!("v = {v}\n");
            service.handle(
                Record {
                    kind: msg::ANALYZE,
                    computer: 2,
                    call: v,
                },
                &Value::Str(text).encode(),
            );
        }
        let mut seen = Vec::new();
        loop {
            let m = next(&mut rx).await;
            assert_eq!(m.record.computer, 2);
            seen.push(m.record.call);
            if m.record.call == 50 {
                break;
            }
        }
        assert!(seen.windows(2).all(|w| w[0] < w[1]), "{seen:?}");
        assert!(rx.try_recv().is_err());
    }
}
