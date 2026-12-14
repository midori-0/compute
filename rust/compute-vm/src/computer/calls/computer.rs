//! `computer.*`: the computer's ID, version and label, shutting down and rebooting.

use compute_lang::HostValue;
use compute_protocol::msg::{self, Value};

use super::{Args, CallResult, done, error};
use crate::computer::{Computer, Wait};

pub(super) fn id(c: &Computer) -> CallResult {
    Ok(Some(HostValue::Int(c.id as i64)))
}

pub(super) fn version(c: &Computer) -> CallResult {
    Ok(Some(HostValue::Str(c.config.version.clone())))
}

pub(super) fn label(c: &Computer) -> CallResult {
    Ok(Some(match &c.config.label {
        Some(l) => HostValue::Str(l.clone()),
        None => HostValue::None,
    }))
}

/// Sets the label, or removes it with None, and tells Minecraft.
pub(super) async fn set_label(c: &mut Computer, a: Args<'_>) -> CallResult {
    let label = match a.0.first() {
        Some(HostValue::None) => None,
        _ => Some(a.str(0)?.to_string()),
    };
    if label.as_ref().is_some_and(|l| l.chars().count() > 32) {
        return Err(error("ValueError", "labels are at most 32 characters"));
    }
    c.config.label = label.clone();
    let payload = label.map_or(Value::None, Value::Str).encode();
    c.send(msg::LABEL, 0, payload).await;
    done()
}

pub(super) async fn shutdown(c: &mut Computer) -> CallResult {
    c.power_off("").await;
    Ok(None)
}

pub(super) fn reboot(c: &mut Computer) -> CallResult {
    c.reboot = true;
    c.wait = Wait::Off;
    Ok(None)
}
