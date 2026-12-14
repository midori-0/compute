//! `event.*`: the computer's queue of events (keys, devices, ...).

use compute_lang::HostValue;

use super::CallResult;
use crate::computer::{Computer, Wait};

/// The next event, or None at once if there is none.
pub(super) fn poll(c: &mut Computer) -> CallResult {
    Ok(Some(c.events.pop_front().unwrap_or(HostValue::None)))
}

/// The next event, waiting for one if there is none.
pub(super) fn pull(c: &mut Computer) -> CallResult {
    match c.events.pop_front() {
        Some(event) => Ok(Some(event)),
        None => {
            c.wait = Wait::Event;
            Ok(None)
        }
    }
}
