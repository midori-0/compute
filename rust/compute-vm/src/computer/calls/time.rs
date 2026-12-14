//! `time.*`: wall-clock time, time since the computer booted, and sleeping.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use compute_lang::HostValue;
use tokio::time::Instant;

use super::{Args, CallResult, error};
use crate::computer::{Computer, Wait};

pub(super) fn time() -> CallResult {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    Ok(Some(HostValue::Float(now)))
}

pub(super) fn time_ns() -> CallResult {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos().min(i64::MAX as u128) as i64)
        .unwrap_or(0);
    Ok(Some(HostValue::Int(now)))
}

pub(super) fn monotonic(c: &Computer) -> CallResult {
    Ok(Some(HostValue::Float(c.boot_time.elapsed().as_secs_f64())))
}

pub(super) fn monotonic_ns(c: &Computer) -> CallResult {
    let ns = c.boot_time.elapsed().as_nanos().min(i64::MAX as u128) as i64;
    Ok(Some(HostValue::Int(ns)))
}

pub(super) fn sleep(c: &mut Computer, a: Args) -> CallResult {
    let secs = a.float(0)?;
    if secs.is_nan() || secs < 0.0 {
        return Err(error("ValueError", "sleep length must be non-negative"));
    }
    let secs = secs.min(1e9);
    c.wait = Wait::Sleep(Instant::now() + Duration::from_secs_f64(secs));
    Ok(None)
}
