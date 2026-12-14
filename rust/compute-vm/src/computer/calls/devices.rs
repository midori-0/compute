//! `devices.list`, `devices.get`, `device.call`, `device.batch` and `computer.call`: the
//! devices on the computer's cable network, and calling their methods and the computer
//! block's own, which Minecraft runs, one at a time or in batches.

use std::time::Duration;

use compute_lang::HostValue;
use compute_protocol::msg::{self, Value};
use tokio::time::Instant;

use super::{Args, CallResult, error};
use crate::computer::{Computer, Wait, from_host};

/// How long a device call waits for Minecraft unless the program says otherwise.
const DEVICE_CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest timeout a program may give a device call.
const MAX_DEVICE_CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// The largest encoded CALL a program may send; its arguments are what can make it big.
const MAX_CALL_PAYLOAD: usize = 64 * 1024;

/// Every device: `[[name, types, block], ...]`.
pub(super) fn list(c: &Computer) -> CallResult {
    c.check_device_limit()?;
    let list = c.devices.list.iter().map(|d| {
        let types = d.types.iter().cloned().map(HostValue::Str).collect();
        HostValue::List(vec![
            HostValue::Str(d.name.clone()),
            HostValue::List(types),
            HostValue::Str(d.block.clone()),
        ])
    });
    Ok(Some(HostValue::List(list.collect())))
}

/// `devices.get(name)`: that device's `[types, block]` as they are now, or None while no
/// device has the name or the computer is over its device limit. Handles read it to stay
/// current as a device changes form, without listing every device.
pub(super) fn get(c: &Computer, a: Args<'_>) -> CallResult {
    let name = a.str(0)?;
    if c.devices.count > c.config.device_limit {
        return Ok(Some(HostValue::None));
    }
    Ok(Some(c.devices.get(name).map_or(HostValue::None, |d| {
        let types = d.types.iter().cloned().map(HostValue::Str).collect();
        HostValue::List(vec![
            HostValue::List(types),
            HostValue::Str(d.block.clone()),
        ])
    })))
}

/// `device.call(device, timeout, method, *args)`: a device method, run by Minecraft.
/// `timeout` is in seconds, or None for the default.
pub(super) async fn call(c: &mut Computer, a: Args<'_>) -> CallResult {
    let device = a.str(0)?;
    c.check_device_limit()?;
    if c.devices.get(device).is_none() {
        return Err(error("DeviceError", &format!("no device named '{device}'")));
    }
    let timeout = timeout(&a, 1)?;
    let mut payload = vec![Value::str(a.str(2)?), Value::str(device)];
    payload.extend(a.0[3..].iter().map(from_host));
    send_call(c, payload, timeout, "the call's arguments are too large").await
}

/// `device.batch(timeout, stop_on_error, calls)`: runs `calls`, each `[method, *args]` as
/// `device.call` or `computer.call` would send it, together in Minecraft.
/// Minecraft checks each call as it runs, so one that fails fails alone.
pub(super) async fn batch(c: &mut Computer, a: Args<'_>) -> CallResult {
    let timeout = timeout(&a, 0)?;
    let stop_on_error = a.bool(1)?;
    let HostValue::List(calls) = a.get(2)? else {
        return Err(error("TypeError", "a batch's calls are a list"));
    };
    if !calls
        .iter()
        .all(|call| matches!(call, HostValue::List(items) if matches!(items.first(), Some(HostValue::Str(_)))))
    {
        return Err(error(
            "TypeError",
            "each call in a batch is a list that starts with its method's name",
        ));
    }
    let calls = calls.iter().map(from_host).collect();
    let payload = vec![
        Value::str("batch"),
        Value::Bool(stop_on_error),
        Value::List(calls),
    ];
    send_call(
        c,
        payload,
        timeout,
        "the batch is too large to send, so it needs splitting",
    )
    .await
}

/// `computer.call(timeout, method, *args)`: a method of the computer's own block, such as
/// its redstone sides, run by Minecraft like a device call.
pub(super) async fn computer_call(c: &mut Computer, a: Args<'_>) -> CallResult {
    let timeout = timeout(&a, 0)?;
    let mut payload = vec![Value::str(a.str(1)?)];
    payload.extend(a.0[2..].iter().map(from_host));
    send_call(c, payload, timeout, "the call's arguments are too large").await
}

/// Argument `i`: a timeout in seconds, or None for the default.
fn timeout(a: &Args<'_>, i: usize) -> Result<Duration, compute_lang::HostReply> {
    match a.get(i)? {
        HostValue::None => Ok(DEVICE_CALL_TIMEOUT),
        _ => {
            let secs = a.float(i)?;
            let max = MAX_DEVICE_CALL_TIMEOUT.as_secs_f64();
            if !(secs > 0.0 && secs <= max) {
                return Err(error(
                    "ValueError",
                    &format!("timeout must be more than 0 and at most {max} seconds"),
                ));
            }
            Ok(Duration::from_secs_f64(secs))
        }
    }
}

/// Sends a CALL to Minecraft and waits for its reply, up to `timeout`. A payload too
/// large to send fails with `too_large`.
async fn send_call(
    c: &mut Computer,
    payload: Vec<Value>,
    timeout: Duration,
    too_large: &str,
) -> CallResult {
    let mut encoded = Vec::new();
    if Value::List(payload).try_encode_into(&mut encoded).is_err() {
        return Err(error(
            "ValueError",
            "the call's arguments are nested too deeply",
        ));
    }
    if encoded.len() > MAX_CALL_PAYLOAD {
        return Err(error("ValueError", too_large));
    }
    c.last_call = c.last_call.wrapping_add(1).max(1);
    let call = c.last_call;
    c.send(msg::CALL, call, encoded).await;
    c.wait = Wait::Reply {
        call,
        until: Instant::now() + timeout,
        timeout,
    };
    Ok(None)
}
