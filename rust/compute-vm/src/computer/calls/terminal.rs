//! `input` and `program`: the line the user types, and what the ROM's boot and terminal
//! report is running, for Handheld Programmers.

use compute_lang::HostValue;
use compute_protocol::msg::{self, Value};

use super::{Args, CallResult, done};
use crate::computer::{Computer, Program, Wait, run_request};
use crate::input::LineEditor;

/// `input(prompt, suggestions=None, refresh=None)`: edits a line on the screen.
/// Suggestions, used by the ROM terminal, complete what is typed. With `refresh`, a stamp
/// from `fs.stamp` taken before the suggestions were found, a key pressed after the
/// computer's files changed since returns None instead, so the caller can find its
/// suggestions again. Calling input again then carries on with the same line.
pub(super) fn input(c: &mut Computer, a: Args) -> CallResult {
    let prompt = a.str(0)?;
    let suspended = c.suspended_input.take();
    if c.program == Program::Terminal
        && let Some(path) = c.pending_run.take()
    {
        match suspended {
            Some(mut editor) => editor.cancel(&mut c.screen),
            None => c.print(prompt),
        }
        return Ok(Some(run_request(path)));
    }
    let suggestions = match a.0.get(1) {
        Some(HostValue::List(items)) => items
            .iter()
            .filter_map(|v| match v {
                HostValue::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    c.prompt_files = match a.0.get(2) {
        Some(HostValue::List(stamp)) => match stamp.as_slice() {
            [HostValue::Int(a), HostValue::Int(b), HostValue::Int(c)] => {
                Some([*a as u64, *b as u64, *c as u64])
            }
            _ => None,
        },
        _ => None,
    };
    let mut editor = match suspended {
        Some(mut editor) => {
            editor.set_suggestions(suggestions, &mut c.screen);
            editor
        }
        None => LineEditor::start(&mut c.screen, prompt, &c.history, suggestions),
    };
    // Keys pressed before input() was called go to the line first, once the caller has
    // the files as they are now.
    if !c.events.is_empty() && c.files_changed() {
        c.suspended_input = Some(editor);
        return Ok(Some(HostValue::None));
    }
    while let Some(event) = c.events.pop_front() {
        if let Some(line) = editor.handle(&event, &mut c.screen, &c.history) {
            c.remember(&line);
            return Ok(Some(HostValue::Str(line)));
        }
    }
    c.wait = Wait::Input(editor);
    Ok(None)
}

/// `fs.stamp()`: how far the computer's files have changed, for `input`'s `refresh`.
pub(super) fn files_stamp(c: &Computer) -> CallResult {
    let stamp = c.fs.as_ref().map_or([0; 3], |fs| fs.changes());
    Ok(Some(HostValue::List(
        stamp
            .into_iter()
            .map(|n| HostValue::Int(n as i64))
            .collect(),
    )))
}

/// `program(path)`: what runs now, a path, or None at the terminal's prompt. Only the ROM's
/// boot and terminal call it.
pub(super) async fn program(c: &mut Computer, a: Args<'_>) -> CallResult {
    let program = match a.0.first() {
        Some(HostValue::None) => Program::Terminal,
        _ => Program::Running(a.str(0)?.to_string()),
    };
    if program != c.program {
        let payload = match &program {
            Program::Running(path) => Value::str(path.as_str()),
            _ => Value::None,
        };
        if matches!(program, Program::Running(_)) {
            // Something else runs first (such as /startup.py): no prompt is coming.
            c.pending_run = None;
        }
        c.program = program;
        // What the program printed goes out first, so a viewer sees it end.
        c.flush_screen(true).await;
        c.send(msg::PROGRAM, 0, payload.encode()).await;
    }
    done()
}
