//! `screen.*`: drawing, text and the console cursor. These calls touch only the screen.

use compute_lang::HostValue;

use super::{Args, CallResult, done, error};
use crate::screen::Screen;

pub(super) fn size(s: &Screen) -> CallResult {
    Ok(Some(HostValue::List(vec![
        HostValue::Int(s.width() as i64),
        HostValue::Int(s.height() as i64),
    ])))
}

pub(super) fn clear(s: &mut Screen, a: Args) -> CallResult {
    s.clear(a.color(0)?);
    done()
}

pub(super) fn pixel(s: &mut Screen, a: Args) -> CallResult {
    s.set_pixel(a.i32(0)?, a.i32(1)?, a.color(2)?);
    done()
}

pub(super) fn get_pixel(s: &Screen, a: Args) -> CallResult {
    match s.pixel(a.i32(0)?, a.i32(1)?) {
        Some(c) => Ok(Some(HostValue::Int(c as i64))),
        None => Err(error("IndexError", "pixel outside the screen")),
    }
}

pub(super) fn rect(s: &mut Screen, a: Args) -> CallResult {
    let (x, y, w, h) = (a.i32(0)?, a.i32(1)?, a.i32(2)?, a.i32(3)?);
    s.fill_rect(x, y, w, h, a.color(4)?);
    done()
}

pub(super) fn blit(s: &mut Screen, a: Args) -> CallResult {
    let (w, h) = (a.i32(2)?, a.i32(3)?);
    if w < 0 || h < 0 {
        return Err(error("ValueError", "width and height must not be negative"));
    }
    s.blit(a.i32(0)?, a.i32(1)?, w as u32, h as u32, a.bytes(4)?)
        .map_err(|m| error("ValueError", &m))?;
    done()
}

pub(super) fn text(s: &mut Screen, a: Args) -> CallResult {
    let w = s
        .draw_text(a.i32(0)?, a.i32(1)?, a.str(2)?)
        .map_err(|_| error("MemoryError", "too much text on the screen"))?;
    Ok(Some(HostValue::Int(w as i64)))
}

pub(super) fn measure(s: &Screen, a: Args) -> CallResult {
    let w = crate::font::width(a.str(0)?, s.line_height());
    Ok(Some(HostValue::Int(w as i64)))
}

pub(super) fn set_text_color(s: &mut Screen, a: Args) -> CallResult {
    s.color = a.color(0)?;
    done()
}

pub(super) fn set_text_scale(s: &mut Screen, a: Args) -> CallResult {
    let h = a.int(0)?;
    if h < 1 {
        return Err(error("ValueError", "text scale must be at least 1"));
    }
    s.set_line_height(h.min(u32::MAX as i64) as u32);
    done()
}

pub(super) fn clear_text(s: &mut Screen) -> CallResult {
    s.clear_text();
    done()
}

pub(super) fn set_cursor(s: &mut Screen, a: Args) -> CallResult {
    s.set_cursor(a.i32(0)?, a.i32(1)?);
    done()
}

pub(super) fn get_cursor(s: &Screen) -> CallResult {
    Ok(Some(HostValue::List(vec![
        HostValue::Int(s.cursor_x as i64),
        HostValue::Int(s.cursor_y as i64),
    ])))
}

pub(super) fn scroll(s: &mut Screen, a: Args) -> CallResult {
    s.scroll(a.i32(0)?);
    done()
}
