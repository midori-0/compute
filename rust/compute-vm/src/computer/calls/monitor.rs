//! `monitor.*`: drawing on monitor walls. Each call names a monitor device
//! first. The rest of its arguments, and what it does, are those of the `screen.*` call of
//! the same name, on the wall's picture rather than the computer's screen.
//!
//! The picture is shared by every computer on the wall's network, so drawing locks it. What
//! a computer changed is sent with its own screen's changes (see `Computer::flush_screen`).

use std::sync::Arc;

use compute_lang::{HostReply, HostValue};

use super::{Args, CallResult, error};
use crate::computer::{Computer, Wall};
use crate::font;
use crate::monitors::SharedMonitor;
use crate::screen::{BLACK, Screen};

/// The wall of the monitor device named by argument 0.
fn wall(c: &Computer, a: Args<'_>) -> Result<Wall, HostReply> {
    let name = a.str(0)?;
    c.check_device_limit()?;
    let Some(device) = c.devices.get(name) else {
        return Err(error("DeviceError", &format!("no device named '{name}'")));
    };
    device.monitor.ok_or_else(|| {
        error(
            "AttributeError",
            &format!("'{name}' isn't a monitor device"),
        )
    })
}

/// The picture of `wall`.
fn picture(c: &mut Computer, wall: Wall) -> SharedMonitor {
    if let Some(picture) = c.monitors.get(wall.id) {
        return picture;
    }
    // The wall changed shape a moment ago and this computer hasn't heard yet. Until it
    // does, its program draws on a picture of its own that nobody sees, rather than fail.
    match &c.detached {
        Some((id, picture)) if *id == wall.id => picture.clone(),
        _ => c.detached.insert((wall.id, Arc::default())).1.clone(),
    }
}

/// Runs `call`, a `screen.*` call, on the picture of the monitor named by argument 0, with
/// the arguments after it.
pub(super) async fn draw(
    c: &mut Computer,
    a: Args<'_>,
    call: impl FnOnce(&mut Screen, Args<'_>) -> CallResult,
) -> CallResult {
    let wall = wall(c, a)?;
    let picture = picture(c, wall);
    let result = {
        let mut monitor = picture.lock().await;
        let screen = monitor.screen(wall.width, wall.height, wall.line_height);
        call(screen, Args(&a.0[1..]))
    };
    c.touched.insert(wall.id, picture);
    result
}

/// `monitor.size(name)`: `[width, height, blocks_wide, blocks_high]`, the wall's size in
/// pixels and in blocks.
pub(super) fn size(c: &Computer, a: Args<'_>) -> CallResult {
    let w = wall(c, a)?;
    let size = [w.width, w.height, w.blocks_wide, w.blocks_high];
    Ok(Some(HostValue::List(
        size.into_iter().map(|n| HostValue::Int(n as i64)).collect(),
    )))
}

/// Returns an already-existing picture for `wall` (either shared or detached) without
/// allocating one.
fn existing_picture(c: &Computer, wall: Wall) -> Option<SharedMonitor> {
    if let Some(pic) = c.monitors.get_existing(wall.id) {
        return Some(pic);
    }
    c.detached
        .as_ref()
        .and_then(|(id, pic)| (*id == wall.id).then(|| pic.clone()))
}

/// `monitor.get_pixel(name, x, y)`: reads a pixel without allocating a screen or marking
/// the wall touched if nothing has been drawn yet.
pub(super) async fn get_pixel(c: &mut Computer, a: Args<'_>) -> CallResult {
    let wall = wall(c, a)?;
    let (x, y) = (a.i32(1)?, a.i32(2)?);
    if let Some(pic) = existing_picture(c, wall) {
        let monitor = pic.lock().await;
        if let Some(screen) = monitor.screen_ref() {
            return Ok(Some(
                screen
                    .pixel(x, y)
                    .map_or(HostValue::None, |c| HostValue::Int(c as i64)),
            ));
        }
    }
    let in_bounds = (0..wall.width as i32).contains(&x) && (0..wall.height as i32).contains(&y);
    Ok(Some(if in_bounds {
        HostValue::Int(BLACK as i64)
    } else {
        HostValue::None
    }))
}

/// `monitor.measure(name, text)`: measures text width without allocating a screen or
/// marking the wall touched.
pub(super) async fn measure(c: &mut Computer, a: Args<'_>) -> CallResult {
    let wall = wall(c, a)?;
    let text = a.str(1)?;
    let lh = if let Some(pic) = existing_picture(c, wall) {
        let monitor = pic.lock().await;
        monitor
            .screen_ref()
            .map_or(wall.line_height, Screen::line_height)
    } else {
        wall.line_height
    };
    let w = font::width(text, lh);
    Ok(Some(HostValue::Int(w as i64)))
}

/// `monitor.viewers(name)`: how many players look at the wall now.
pub(super) async fn viewers(c: &mut Computer, a: Args<'_>) -> CallResult {
    let wall = wall(c, a)?;
    let viewers = match c.monitors.get_existing(wall.id) {
        Some(pic) => pic.lock().await.viewers,
        None => 0,
    };
    Ok(Some(HostValue::Int(viewers as i64)))
}
