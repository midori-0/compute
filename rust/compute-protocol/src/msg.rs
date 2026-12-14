//! Message kinds carried by the rings, and the encodings of their payloads.
//!
//! Every record names its computer in the record header ([`crate::ring::Record`]); calls
//! that expect a reply also carry a call ID there. Payloads are either one encoded
//! [`Value`] or, for screen updates, the binary layout in [`screen`].

/// JVM → VM: start a computer, or restart it if it is already running. Payload:
/// `[root: str, width: int, height: int, line_height: int, memory_limit: int,
/// disk_capacity: int, label: str | None, mod_version: str, device_limit: int, devices]`.
/// `root` is the computer's filesystem directory; `width` and `height` are the screen's
/// size in pixels and `line_height` the default text line height, all set by the
/// computer's tier, as is `device_limit`, the most devices it may use. `devices` is the
/// list of devices it can reach, as in [`DEVICES`], so a program sees them from its first
/// instruction.
pub const START: u16 = 1;
/// JVM → VM: stop a computer and forget it. No payload.
pub const STOP: u16 = 2;
/// JVM → VM: queue an event. Payload: `[name: str, *args]`.
pub const EVENT: u16 = 3;
/// JVM → VM: the result of a [`CALL`]. Payload: the result value.
pub const REPLY: u16 = 4;
/// JVM → VM: a [`CALL`] failed. Payload: `[exception: str, message: str]`.
pub const REPLY_ERROR: u16 = 5;
/// JVM → VM: send the computer's whole screen in the next update. No payload.
pub const RESYNC: u16 = 6;
/// JVM → VM: the devices the computer can reach changed, or the disc in a drive did.
/// Payload: `[count: int, [[name: str, types: [str], block: str, disc], ...]]`, where
/// `count` is how many devices the network has and the list is every one of them, or empty
/// when `count` is over the computer's limit. `block` is the ID of the block the device is,
/// such as `minecraft:chest`. `disc` is None but for a drive holding a data or ROM disc:
/// `[root: str, capacity: int, read_only: bool]`, the directory holding its files, which the
/// VM mounts at `/discs/<name>`. A monitor's entry has a fifth element, `[wall: int,
/// width: int, height: int, blocks_wide: int, blocks_high: int, line_height: int]`: the ID
/// of the wall it is part of, the wall's size in pixels and in blocks, and the default
/// height of its text. The VM works out what was added and removed.
pub const DEVICES: u16 = 7;
/// JVM → VM: a heartbeat, or a benchmark's probe. The VM answers at once with [`PONG`],
/// carrying the same computer ID, call ID and payload, from the thread that reads the
/// ring: an answer shows that the bridge itself is alive, and how fast it is.
pub const PING: u16 = 8;
/// JVM → VM: who is looking at a monitor wall. The record's computer ID is the
/// wall's ID. Payload: `[viewers: int, keyframe: bool]`: how many players look at it now,
/// and whether one just started, who needs the whole picture. While nobody looks, the VM
/// sends nothing for the wall.
pub const MONITOR_VIEW: u16 = 9;
/// JVM → VM: a monitor wall was broken or changed shape, which gives it a new ID: its
/// picture can go. The record's computer ID is the wall's ID. No payload. Minecraft never
/// gives a gone wall's ID to another while the VM runs, so the VM ignores drawing on it
/// from a program that hasn't yet heard of the change.
pub const MONITOR_GONE: u16 = 10;

/// JVM → VM: a request of Minecraft's own on the files of a volume (a computer's disk or
/// a data disc), such as the Handheld Programmer loading and saving files. The VM serves
/// it under the same rules as programs' file calls. The record's computer ID is unused
/// (0); its call ID is the request's. Payload: `[root: str, capacity: int, read_only:
/// bool, rom: bool, op: str, *args]`, where `root` is the volume's absolute directory and
/// `capacity` its cap in bytes (it updates the cap of a volume already open). With `rom`,
/// the volume is seen as a computer's programs see it, with the read-only ROM at `/rom`
/// (a Link Card's computer); without, as a disc. Answered with [`FILES_REPLY`] or
/// [`FILES_ERROR`] and the same call ID.
///
/// | `op` | Arguments | Result |
/// |------|-----------|--------|
/// | `tree` | `max: int` | `[[[path: str, is_dir: bool, size: int], ...], truncated: bool]`: every entry, depth first in name order, at most `max` |
/// | `read` | `path: str, max: int` | `bytes`; a file larger than `max` bytes is refused |
/// | `write` | `path: str, data: bytes` | `None`; replaces the file atomically, creating its directories |
/// | `mkdir` | `path: str` | `None` |
/// | `rename` | `from: str, to: str` | `None` |
/// | `delete` | `path: str` | `None`; a directory goes with everything in it |
/// | `usage` | — | `None` (the reply carries the volume's use) |
///
/// Kinds 16 to 31 are kept for this branch of the protocol, so they don't collide with
/// kinds added for devices.
pub const FILES: u16 = 16;

/// JVM → language service: analyse a document's text for highlighting and errors. The
/// record's computer ID names the document and its call ID is the text's version, both
/// chosen by Minecraft. Payload: `str`, the whole text. Answered with [`ANALYSIS`]. A
/// newer version of the same document may make the service skip an older one.
///
/// The language service is `compute-vm --language-service`, which the client runs for
/// the Handheld Programmer's editor (see [`lang`]).
pub const ANALYZE: u16 = 17;
/// JVM → language service: complete the word at a position. The record's computer ID
/// names the document and its call ID is the request's. Payload: `[text: str, line: int,
/// column: int, modules: [str]]`, where the position is 0-based in UTF-16 code units and
/// `modules` names other modules the document could import (the disc's own files).
/// Answered with [`COMPLETIONS`].
pub const COMPLETE: u16 = 18;

/// JVM → VM: the computer's links to Link Cards, sent after [`START`] and
/// whenever they change. Payload: `[linking_on: bool, cards: [int]]`, the IDs of the cards
/// linked to the computer. The ROM program `link` shows and changes them.
pub const LINKS: u16 = 19;
/// JVM → VM: run a program as if its name had been typed at the terminal's prompt (a
/// Handheld Programmer's Run). Payload: `path: str`. Ignored unless the terminal is at its
/// prompt, or the computer is still starting (then it runs once the prompt is reached).
pub const RUN: u16 = 20;
/// JVM → VM: stop the running program at once, however it is written (a Handheld
/// Programmer's Stop). The computer goes back to the terminal's prompt. No payload.
/// Ignored at the prompt.
pub const STOP_PROGRAM: u16 = 21;
/// JVM → VM: how much memory and CPU the computer uses, for the admin commands. No
/// payload. Answered with [`STATS_REPLY`] and the same call ID, also for a computer the VM
/// doesn't run.
pub const STATS: u16 = 22;

/// VM → JVM: screen changes. Payload: see [`screen`].
pub const SCREEN: u16 = 64;
/// The largest [`SCREEN`] payload. The rings must be able to carry it.
pub const MAX_SCREEN_UPDATE: usize = 256 * 1024;
/// VM → JVM: the computer's power state changed. Payload: `[state: int, message: str]`
/// with a `STATE_*` code.
pub const STATE: u16 = 65;
/// VM → JVM: a call that must run in Minecraft, usually on the server thread. Payload:
/// `[name: str, *args]`. Answered with [`REPLY`] or [`REPLY_ERROR`] and the same call ID.
///
/// Device calls are named `<type>.<method>`, such as `inventory.move`, and their first
/// argument is the device's name.
///
/// A call named `batch` runs several calls in order, all at once on the server thread, so
/// no other computer's calls come between them. Payload: `["batch",
/// stop_on_error: bool, [[name: str, *args], ...]]`. Its [`REPLY`] is the result of each
/// call that ran, in order, `[true, value]` or `[false, exception: str, message: str]`.
/// The calls with no result didn't run: those after the first failure, with
/// `stop_on_error`, or those after the results reached [`MAX_BATCH_REPLY`]. A batch
/// refused as a whole gets a [`REPLY_ERROR`].
pub const CALL: u16 = 66;
/// The most bytes a batch's results may take. A call whose result would take them past it
/// fails instead, though it ran, and the calls after it don't run. The rings must be able
/// to carry it.
pub const MAX_BATCH_REPLY: usize = 256 * 1024;
/// VM → JVM: the program changed the computer's label. Payload: `str | None`.
pub const LABEL: u16 = 67;
/// VM → JVM: the program stopped waiting for the [`CALL`] with this call ID (it timed out
/// or was interrupted). A call that hasn't started yet must not run; one that has may
/// finish, and its reply is ignored. No payload.
pub const CANCEL: u16 = 68;
/// VM → JVM: the answer to a [`PING`], with its computer ID, call ID and payload.
pub const PONG: u16 = 69;
/// VM → JVM: changes to a monitor wall's picture, for the players looking at it. The
/// record's computer ID is the wall's ID. Payload: as [`SCREEN`]'s (see [`screen`]).
pub const MONITOR: u16 = 70;
/// VM → JVM: a [`FILES`] request succeeded. Payload: `[result, used: int, capacity:
/// int]`: its result, then what the volume uses and its capacity, in bytes.
pub const FILES_REPLY: u16 = 80;
/// VM → JVM: a [`FILES`] request failed. Payload: `[exception: str, message: str]`, as
/// the same failure would raise in a program, such as `["OSError", "Out of space"]`.
pub const FILES_ERROR: u16 = 81;
/// Language service → JVM: the analysis of one version of a document, with the record's
/// computer and call IDs of its [`ANALYZE`]. Payload: `[tokens: bytes, diagnostics:
/// [[line: int, column: int, end_line: int, end_column: int, message: str], ...]]`. See
/// [`lang`] for the tokens' encoding; positions are 0-based in UTF-16 code units.
pub const ANALYSIS: u16 = 82;
/// Language service → JVM: completions, with the record's computer and call IDs of its
/// [`COMPLETE`]. Payload: `[start: int, items: [[label: str, kind: int, detail: str,
/// doc: str], ...]]`: the completion replaces the line from column `start` to the
/// requested position. Items come best first; kinds are [`lang`]'s `ITEM_*`.
pub const COMPLETIONS: u16 = 83;

/// VM → JVM: what the computer is running changed. Payload: `str | None`, the running
/// program's path, or `None` at the terminal's prompt. Not sent while the computer starts.
pub const PROGRAM: u16 = 84;
/// VM → JVM: the program `link` turned linking on or off. Payload: `bool`.
pub const LINK_SET: u16 = 85;
/// VM → JVM: the program `link` removed a card's link. Payload: `int`, the card's ID.
pub const LINK_REMOVE: u16 = 86;
/// VM → JVM: the answer to a [`STATS`], with its computer and call IDs. Payload:
/// `[memory_used: int, memory_peak: int, memory_limit: int, cpu: int, window: int]`, or
/// `None` for a computer the VM doesn't run. Memory is in bytes, the peak since the
/// computer last started. `cpu` is how many nanoseconds it ran in the last `window`
/// nanoseconds: the last minute, or less for a computer started more recently.
pub const STATS_REPLY: u16 = 87;

/// The computer is off: its program ended or it was shut down.
pub const STATE_OFF: i64 = 0;
pub const STATE_RUNNING: i64 = 1;
/// The VM couldn't run the computer at all, for example because its filesystem is
/// unusable. The message says why.
pub const STATE_CRASHED: i64 = 2;

/// A value in a payload.
///
/// Encoding: one tag byte, then
///
/// | Tag | Value | Followed by |
/// |----:|-------|-------------|
/// | 0 | `None` | — |
/// | 1 | `False` | — |
/// | 2 | `True` | — |
/// | 3 | int | `i64` |
/// | 4 | float | `f64` |
/// | 5 | str | `u32` byte length, UTF-8 |
/// | 6 | bytes | `u32` length, bytes |
/// | 7 | list | `u32` count, values |
/// | 8 | dict | `u32` count, key and value pairs |
///
/// All numbers are little-endian.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Bytes(Vec<u8>),
    List(Vec<Value>),
    Dict(Vec<(Value, Value)>),
}

/// Lists and dicts nested deeper than this are rejected when decoding.
pub const MAX_DEPTH: usize = 64;

impl Value {
    pub fn str(s: impl Into<String>) -> Value {
        Value::Str(s.into())
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        out
    }

    /// Encodes `self` into `out` iteratively (never overflows the Rust call stack even on
    /// deeply nested values). Use [`Value::try_encode_into`] to reject values exceeding
    /// [`MAX_DEPTH`] or 32-bit container lengths.
    pub fn encode_into(&self, out: &mut Vec<u8>) {
        let mut stack: Vec<&Value> = vec![self];
        while let Some(cur) = stack.pop() {
            match cur {
                Value::None => out.push(0),
                Value::Bool(false) => out.push(1),
                Value::Bool(true) => out.push(2),
                Value::Int(i) => {
                    out.push(3);
                    out.extend_from_slice(&i.to_le_bytes());
                }
                Value::Float(f) => {
                    out.push(4);
                    out.extend_from_slice(&f.to_le_bytes());
                }
                Value::Str(s) => {
                    out.push(5);
                    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
                    out.extend_from_slice(s.as_bytes());
                }
                Value::Bytes(b) => {
                    out.push(6);
                    out.extend_from_slice(&(b.len() as u32).to_le_bytes());
                    out.extend_from_slice(b);
                }
                Value::List(items) => {
                    out.push(7);
                    out.extend_from_slice(&(items.len() as u32).to_le_bytes());
                    for v in items.iter().rev() {
                        stack.push(v);
                    }
                }
                Value::Dict(pairs) => {
                    out.push(8);
                    out.extend_from_slice(&(pairs.len() as u32).to_le_bytes());
                    for (k, v) in pairs.iter().rev() {
                        stack.push(v);
                        stack.push(k);
                    }
                }
            }
        }
    }

    /// Encodes `self`, rejecting nesting deeper than [`MAX_DEPTH`] or lengths past `u32::MAX`.
    pub fn try_encode_into(&self, out: &mut Vec<u8>) -> Result<(), DecodeError> {
        let start = out.len();
        let mut stack: Vec<(&Value, usize)> = vec![(self, 0)];
        while let Some((cur, depth)) = stack.pop() {
            if depth > MAX_DEPTH {
                out.truncate(start);
                return Err(DecodeError);
            }
            match cur {
                Value::None => out.push(0),
                Value::Bool(false) => out.push(1),
                Value::Bool(true) => out.push(2),
                Value::Int(i) => {
                    out.push(3);
                    out.extend_from_slice(&i.to_le_bytes());
                }
                Value::Float(f) => {
                    out.push(4);
                    out.extend_from_slice(&f.to_le_bytes());
                }
                Value::Str(s) => {
                    let n = u32::try_from(s.len()).map_err(|_| {
                        out.truncate(start);
                        DecodeError
                    })?;
                    out.push(5);
                    out.extend_from_slice(&n.to_le_bytes());
                    out.extend_from_slice(s.as_bytes());
                }
                Value::Bytes(b) => {
                    let n = u32::try_from(b.len()).map_err(|_| {
                        out.truncate(start);
                        DecodeError
                    })?;
                    out.push(6);
                    out.extend_from_slice(&n.to_le_bytes());
                    out.extend_from_slice(b);
                }
                Value::List(items) => {
                    let n = u32::try_from(items.len()).map_err(|_| {
                        out.truncate(start);
                        DecodeError
                    })?;
                    out.push(7);
                    out.extend_from_slice(&n.to_le_bytes());
                    for v in items.iter().rev() {
                        stack.push((v, depth + 1));
                    }
                }
                Value::Dict(pairs) => {
                    let n = u32::try_from(pairs.len()).map_err(|_| {
                        out.truncate(start);
                        DecodeError
                    })?;
                    out.push(8);
                    out.extend_from_slice(&n.to_le_bytes());
                    for (k, v) in pairs.iter().rev() {
                        stack.push((v, depth + 1));
                        stack.push((k, depth + 1));
                    }
                }
            }
        }
        Ok(())
    }

    /// Decodes one value that must use all of `bytes`.
    pub fn decode(bytes: &[u8]) -> Result<Value, DecodeError> {
        let mut r = Reader { bytes, pos: 0 };
        let v = r.value(0)?;
        if r.pos != bytes.len() {
            return Err(DecodeError);
        }
        Ok(v)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }
}

/// A payload that isn't a valid encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeError;

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "malformed message payload")
    }
}

impl std::error::Error for DecodeError {}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], DecodeError> {
        let end = self.pos.checked_add(n).ok_or(DecodeError)?;
        let s = self.bytes.get(self.pos..end).ok_or(DecodeError)?;
        self.pos = end;
        Ok(s)
    }

    fn u32(&mut self) -> Result<usize, DecodeError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()) as usize)
    }

    fn value(&mut self, depth: usize) -> Result<Value, DecodeError> {
        if depth > MAX_DEPTH {
            return Err(DecodeError);
        }
        Ok(match self.take(1)?[0] {
            0 => Value::None,
            1 => Value::Bool(false),
            2 => Value::Bool(true),
            3 => Value::Int(i64::from_le_bytes(self.take(8)?.try_into().unwrap())),
            4 => Value::Float(f64::from_le_bytes(self.take(8)?.try_into().unwrap())),
            5 => {
                let n = self.u32()?;
                Value::Str(String::from_utf8(self.take(n)?.to_vec()).map_err(|_| DecodeError)?)
            }
            6 => {
                let n = self.u32()?;
                Value::Bytes(self.take(n)?.to_vec())
            }
            7 => {
                let n = self.u32()?;
                // Every value takes at least one byte, which bounds the allocation.
                if n > self.bytes.len() - self.pos {
                    return Err(DecodeError);
                }
                let mut items = Vec::with_capacity(n);
                for _ in 0..n {
                    items.push(self.value(depth + 1)?);
                }
                Value::List(items)
            }
            8 => {
                let n = self.u32()?;
                if n > (self.bytes.len() - self.pos) / 2 {
                    return Err(DecodeError);
                }
                let mut pairs = Vec::with_capacity(n);
                for _ in 0..n {
                    let k = self.value(depth + 1)?;
                    let v = self.value(depth + 1)?;
                    pairs.push((k, v));
                }
                Value::Dict(pairs)
            }
            _ => return Err(DecodeError),
        })
    }
}

/// The [`SCREEN`] payload: a list of operations that bring the viewer's copy of a screen
/// up to date, applied in order.
///
/// A screen is a pixel layer (24-bit RGB, the tier's resolution) plus pieces of text that
/// the client draws with Minecraft's font. Draw order is kept per text piece: each one
/// carries a mask over its bounds of the pixels drawn after it. The client draws the
/// pixels, then each text piece from oldest to newest, each followed by the pixels in its
/// mask, so later drawing wins wherever text and pixels overlap.
///
/// The payload starts with the screen's width and height (`u16` each), then operations,
/// each a one-byte code followed by its fields. Numbers are little-endian; colours are
/// three bytes, R G B.
///
/// | Code | Operation | Fields |
/// |-----:|-----------|--------|
/// | [`screen::RESET`] | forget everything; the screen is black with no text | — |
/// | [`screen::SCROLL`] | move the text up by `dy` pixels (down if negative), drop text that leaves the screen, and clear every text piece's mask; pixels don't move | `i16 dy` |
/// | [`screen::PIXELS`] | replace a rectangle of pixels | `u16 x, y, w, h`, then `w × h` colours, row by row |
/// | [`screen::RUNS`] | replace a rectangle of pixels, run-length encoded | `u16 x, y, w, h, u32 n`, then `n` bytes of runs: each a count (LEB128, at least 1) and a colour, covering the `w × h` pixels row by row |
/// | [`screen::TEXT`] | add a text piece | `u32 id, i16 x, i16 y, u16 line_height, colour, u16 byte length, UTF-8` |
/// | [`screen::REMOVE`] | remove a text piece | `u32 id` |
/// | [`screen::MASK`] | replace a text piece's mask | `u32 id, u16 w, u16 h`, then `w × h` bits, row by row, least significant bit first |
/// | [`screen::CURSOR`] | set the text cursor | `i16 x, i16 y, u16 line_height, colour, u8 visible` |
///
/// A text piece's position is the top-left corner of its line, in screen pixels, and
/// `line_height` is the height of one line of text in screen pixels. Its bounds are the
/// rectangle at its position whose width is the text's measured width and whose height is
/// `line_height`. Its mask covers only the bounds' columns inside the screen: column 0 of
/// the mask is column `max(0, -x)` of the bounds, and `w` is how many columns are inside.
///
/// The VM sends pixels as PIXELS or RUNS, whichever is smaller, and only those that differ
/// from what the viewer already has.
///
/// An update can take several messages, each at most [`MAX_SCREEN_UPDATE`] bytes and each
/// starting with the screen's size; applied in order, they are the same as one.
pub mod screen {
    /// The largest width or height a screen can have. With it, every operation fits in a
    /// [`super::MAX_SCREEN_UPDATE`]-byte message: the largest is a text piece's mask, at
    /// most a whole screen's worth of bits.
    pub const MAX_SIZE: usize = 1024;

    pub const RESET: u8 = 0;
    pub const SCROLL: u8 = 1;
    pub const PIXELS: u8 = 2;
    pub const TEXT: u8 = 3;
    pub const REMOVE: u8 = 4;
    pub const MASK: u8 = 5;
    pub const CURSOR: u8 = 6;
    pub const RUNS: u8 = 7;
}

/// The language service's encodings.
///
/// [`super::ANALYSIS`]'s tokens are a run of highlighted spans, each on one line, in
/// order: four LEB128 unsigned integers, then nothing more:
///
/// | Field | Meaning |
/// |-------|---------|
/// | `line_delta` | lines since the previous span's (its line, for the first) |
/// | `column` | the span's start: since the previous span's start on the same line, or from the line's start on a new line |
/// | `length` | in UTF-16 code units |
/// | `kind` | one of the `TOKEN_*` values |
///
/// Text with no span is plain.
pub mod lang {
    pub const TOKEN_NAME: u8 = 0;
    pub const TOKEN_KEYWORD: u8 = 1;
    pub const TOKEN_STRING: u8 = 2;
    pub const TOKEN_NUMBER: u8 = 3;
    pub const TOKEN_COMMENT: u8 = 4;
    pub const TOKEN_FUNCTION: u8 = 5;
    pub const TOKEN_CLASS: u8 = 6;
    pub const TOKEN_BUILTIN: u8 = 7;
    pub const TOKEN_SELF: u8 = 8;
    pub const TOKEN_MODULE: u8 = 9;
    pub const TOKEN_CONSTANT: u8 = 10;
    pub const TOKEN_PUNCTUATION: u8 = 11;
    pub const TOKEN_DECORATOR: u8 = 12;
    /// Text the lexer couldn't read, such as a stray `$`.
    pub const TOKEN_INVALID: u8 = 13;

    pub const ITEM_KEYWORD: i64 = 0;
    pub const ITEM_VARIABLE: i64 = 1;
    pub const ITEM_FUNCTION: i64 = 2;
    pub const ITEM_CLASS: i64 = 3;
    pub const ITEM_MODULE: i64 = 4;
    pub const ITEM_METHOD: i64 = 5;
    pub const ITEM_ATTRIBUTE: i64 = 6;
    pub const ITEM_CONSTANT: i64 = 7;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip() {
        let v = Value::List(vec![
            Value::None,
            Value::Bool(true),
            Value::Bool(false),
            Value::Int(-5),
            Value::Float(1.5),
            Value::str("héllo"),
            Value::Bytes(vec![0, 255]),
            Value::Dict(vec![(Value::str("k"), Value::List(vec![]))]),
        ]);
        assert_eq!(Value::decode(&v.encode()), Ok(v));
    }

    #[test]
    fn rejects_malformed() {
        assert_eq!(Value::decode(&[]), Err(DecodeError));
        assert_eq!(Value::decode(&[9]), Err(DecodeError));
        assert_eq!(Value::decode(&[0, 0]), Err(DecodeError));
        assert_eq!(Value::decode(&[5, 10, 0, 0, 0, b'a']), Err(DecodeError));
        assert_eq!(Value::decode(&[7, 255, 255, 255, 255]), Err(DecodeError));
        let mut deep = [7, 1, 0, 0, 0].repeat(MAX_DEPTH + 2);
        deep.push(0);
        assert_eq!(Value::decode(&deep), Err(DecodeError));
    }

    #[test]
    fn decoding_garbage_never_panics() {
        // Mutations of a valid encoding, plus random bytes: decoding returns, and anything
        // it accepts encodes back to the same bytes.
        let valid = Value::List(vec![
            Value::Int(7),
            Value::str("key"),
            Value::Dict(vec![(Value::str("a"), Value::Bytes(vec![1, 2, 3]))]),
            Value::Float(-0.5),
            Value::List(vec![Value::None, Value::Bool(true)]),
        ])
        .encode();
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for i in 0..20_000 {
            let mut bytes = if i % 2 == 0 {
                valid.clone()
            } else {
                (0..next() % 64).map(|_| next() as u8).collect()
            };
            for _ in 0..1 + next() % 4 {
                if bytes.is_empty() {
                    break;
                }
                let at = (next() % bytes.len() as u64) as usize;
                match next() % 3 {
                    0 => bytes[at] = next() as u8,
                    1 => bytes.truncate(at),
                    _ => bytes.insert(at, next() as u8),
                }
            }
            if let Ok(v) = Value::decode(&bytes) {
                assert_eq!(v.encode(), bytes, "{bytes:?}");
            }
        }
    }

    #[test]
    fn try_encode_enforces_max_depth_and_encode_is_iterative() {
        let mut deep = Value::Int(1);
        for _ in 0..(MAX_DEPTH + 10) {
            deep = Value::List(vec![deep]);
        }
        let mut out = Vec::new();
        assert_eq!(deep.try_encode_into(&mut out), Err(DecodeError));

        // Iterative encode_into must not overflow the stack even on deep trees.
        let mut very_deep = Value::None;
        for _ in 0..2_000 {
            very_deep = Value::List(vec![very_deep]);
        }
        let encoded = very_deep.encode();
        assert_eq!(encoded.len(), 2_000 * 5 + 1);
    }
}
