//! `fs.*`: the computer's files. Each call's work blocks, so [`run`] carries it out on
//! tokio's blocking threads.

use compute_lang::{HostReply, HostValue};

use super::{Args, CallResult, error};
use crate::computer::{Computer, blocking};
use crate::fs::{Fs, FsError};

/// A filesystem call's work.
type Op = fn(&mut Fs, Args, usize) -> Result<HostValue, HostReply>;

/// Carries out `op` on the computer's files, on a blocking thread, moving `args` without
/// cloning large write buffers.
pub(super) async fn run(c: &mut Computer, args: Vec<HostValue>, op: Op) -> CallResult {
    let Some(mut fs) = c.fs.take() else {
        return Err(error("OSError", "the filesystem is unavailable"));
    };
    let limit = c.config.memory_limit;
    let (fs, result) = blocking(move || {
        let result = op(&mut fs, Args(&args), limit);
        (fs, result)
    })
    .await;
    c.fs = Some(fs);
    result.map(Some)
}

fn fs_err(e: FsError) -> HostReply {
    let (exception, message) = e.exception();
    error(exception, &message)
}

/// `read(path, binary)`: the file's bytes, or its text, capped by the VM's memory limit
/// before reading into host RAM.
pub(super) fn read(fs: &mut Fs, a: Args, memory_limit: usize) -> Result<HostValue, HostReply> {
    let data = match fs
        .read_checked_limit(a.str(0)?, memory_limit as u64)
        .map_err(fs_err)?
    {
        Ok(data) => data,
        Err(_) => return Err(error("MemoryError", "file is too large to fit in memory")),
    };
    if a.bool(1)? {
        return Ok(HostValue::Bytes(data));
    }
    String::from_utf8(data)
        .map(HostValue::Str)
        .map_err(|_| error("ValueError", "file is not valid UTF-8 text"))
}

/// `write(path, data, append)`, with `data` text or bytes.
pub(super) fn write(fs: &mut Fs, a: Args, _: usize) -> Result<HostValue, HostReply> {
    let data = match a.0.get(1) {
        Some(HostValue::Str(s)) => s.as_bytes(),
        Some(HostValue::Bytes(b)) => b.as_slice(),
        _ => return Err(error("TypeError", "write() needs str or bytes")),
    };
    fs.write(a.str(0)?, data, a.bool(2)?).map_err(fs_err)?;
    Ok(HostValue::None)
}

pub(super) fn listdir(fs: &mut Fs, a: Args, _: usize) -> Result<HostValue, HostReply> {
    let names = fs.list(a.str(0)?).map_err(fs_err)?;
    Ok(HostValue::List(
        names.into_iter().map(HostValue::Str).collect(),
    ))
}

pub(super) fn exists(fs: &mut Fs, a: Args, _: usize) -> Result<HostValue, HostReply> {
    Ok(HostValue::Bool(fs.exists(a.str(0)?).map_err(fs_err)?))
}

pub(super) fn isdir(fs: &mut Fs, a: Args, _: usize) -> Result<HostValue, HostReply> {
    Ok(HostValue::Bool(fs.is_dir(a.str(0)?).map_err(fs_err)?))
}

pub(super) fn makedirs(fs: &mut Fs, a: Args, _: usize) -> Result<HostValue, HostReply> {
    fs.mkdir(a.str(0)?).map_err(fs_err)?;
    Ok(HostValue::None)
}

pub(super) fn remove(fs: &mut Fs, a: Args, _: usize) -> Result<HostValue, HostReply> {
    fs.delete(a.str(0)?).map_err(fs_err)?;
    Ok(HostValue::None)
}

pub(super) fn rename(fs: &mut Fs, a: Args, _: usize) -> Result<HostValue, HostReply> {
    fs.rename(a.str(0)?, a.str(1)?).map_err(fs_err)?;
    Ok(HostValue::None)
}

pub(super) fn copy(fs: &mut Fs, a: Args, _: usize) -> Result<HostValue, HostReply> {
    fs.copy(a.str(0)?, a.str(1)?).map_err(fs_err)?;
    Ok(HostValue::None)
}

pub(super) fn getcwd(fs: &mut Fs, _: Args, _: usize) -> Result<HostValue, HostReply> {
    Ok(HostValue::Str(fs.cwd()))
}

pub(super) fn chdir(fs: &mut Fs, a: Args, _: usize) -> Result<HostValue, HostReply> {
    fs.chdir(a.str(0)?).map_err(fs_err)?;
    Ok(HostValue::None)
}

pub(super) fn getsize(fs: &mut Fs, a: Args, _: usize) -> Result<HostValue, HostReply> {
    Ok(HostValue::Int(fs.size(a.str(0)?).map_err(fs_err)? as i64))
}

pub(super) fn free(fs: &mut Fs, _: Args, _: usize) -> Result<HostValue, HostReply> {
    Ok(HostValue::Int(fs.free() as i64))
}

/// `usage(path)`: what the disk or disc holding `path` uses and can hold, `[used, capacity]`.
pub(super) fn usage(fs: &mut Fs, a: Args, _: usize) -> Result<HostValue, HostReply> {
    let (used, capacity) = fs.usage_of(a.str(0)?).map_err(fs_err)?;
    Ok(HostValue::List(vec![
        HostValue::Int(used as i64),
        HostValue::Int(capacity as i64),
    ]))
}
