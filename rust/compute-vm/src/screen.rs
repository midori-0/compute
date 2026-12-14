//! A computer's screen: a 24-bit pixel layer plus pieces of text that the client draws with
//! Minecraft's font, combined in draw order (see [`compute_protocol::msg::screen`]).
//!
//! The screen also acts as the console: [`Screen::print`] writes text at a cursor, wraps it
//! by measured width, and scrolls text and pixels together when it reaches the bottom.
//!
//! Draw order is kept per text piece: each piece has a mask over its bounds marking the
//! pixels drawn after it. A piece whose whole mask is set can no longer be seen anywhere,
//! so it is dropped; that keeps the number of pieces bounded by what is actually visible.
//!
//! Updates carry only the [`TILE`]-pixel tiles whose pixels differ from what viewers
//! already have, so a program that redraws everything each frame sends only what changed.

use std::collections::HashSet;

use compute_protocol::msg::{self, screen as op};

use crate::font;

pub const WHITE: u32 = 0xFFFFFF;
pub const BLACK: u32 = 0x000000;

/// The most text pieces a screen holds at once; drawing more raises an error.
pub const MAX_TEXTS: usize = 4096;
/// The longest text piece, in bytes.
pub const MAX_TEXT_LEN: usize = 4096;
/// Cap on worst-case occlusion mask storage across all text pieces on one screen (4 MiB),
/// preventing 4096 full-height pieces on a 1024×1024 monitor from amplifying to 512 MiB.
const MAX_MASK_BUDGET: usize = 4 * 1024 * 1024;
pub use compute_protocol::msg::screen::MAX_SIZE;

/// Pixels are compared and sent in tiles this many pixels square, on a grid fixed to the
/// screen. Smaller tiles send less around a change but cost more per operation.
const TILE: usize = 8;

const _: () = assert!(9 + MAX_SIZE * MAX_SIZE / 8 + 4 <= msg::MAX_SCREEN_UPDATE);
// A row of tiles, the most one pixel operation covers.
const _: () = assert!(13 + TILE * MAX_SIZE * 3 + 4 <= msg::MAX_SCREEN_UPDATE);
const _: () = assert!(16 + MAX_TEXT_LEN + 4 <= msg::MAX_SCREEN_UPDATE);

#[derive(Debug, PartialEq, Eq)]
pub struct TooMuchText;

/// Pixel buffer that stays zero-allocation while the screen is a single solid colour
/// (such as an idle or text-only console), materializing a full grid only on partial draws.
#[derive(Clone, PartialEq, Eq)]
enum PixelBuf {
    Solid(u32),
    Grid(Box<[u32]>),
}

impl PixelBuf {
    #[inline]
    fn get(&self, i: usize) -> u32 {
        match self {
            PixelBuf::Solid(c) => *c,
            PixelBuf::Grid(g) => g[i],
        }
    }

    fn grid_mut(&mut self, len: usize) -> &mut [u32] {
        if let PixelBuf::Solid(c) = *self {
            *self = PixelBuf::Grid(vec![c; len].into_boxed_slice());
        }
        match self {
            PixelBuf::Grid(g) => g,
            PixelBuf::Solid(_) => unreachable!(),
        }
    }

    fn fill(&mut self, color: u32) {
        *self = PixelBuf::Solid(color);
    }

    fn row_any_ne(&self, start: usize, end: usize, color: u32) -> bool {
        match self {
            PixelBuf::Solid(c) => *c != color && start < end,
            PixelBuf::Grid(g) => g[start..end].iter().any(|&p| p != color),
        }
    }

    fn row_ne(&self, other: &PixelBuf, start: usize, end: usize) -> bool {
        match (self, other) {
            (PixelBuf::Solid(a), PixelBuf::Solid(b)) => a != b && start < end,
            (PixelBuf::Solid(a), PixelBuf::Grid(g)) => g[start..end].iter().any(|&p| p != *a),
            (PixelBuf::Grid(g), PixelBuf::Solid(b)) => g[start..end].iter().any(|&p| p != *b),
            (PixelBuf::Grid(a), PixelBuf::Grid(b)) => a[start..end] != b[start..end],
        }
    }
}

/// Sets bits `start..start + count` in `mask`, returning how many were newly set.
fn set_bit_range(mask: &mut [u64], start: usize, count: usize) -> u32 {
    if count == 0 {
        return 0;
    }
    let end = start + count;
    let first_word = start / 64;
    let last_word = (end - 1) / 64;
    let first_shift = start % 64;
    let last_bits = ((end - 1) % 64) + 1;
    let last_mask = if last_bits == 64 {
        u64::MAX
    } else {
        (1u64 << last_bits) - 1
    };
    if first_word == last_word {
        let bits = (u64::MAX << first_shift) & last_mask;
        let old = mask[first_word];
        mask[first_word] = old | bits;
        return (!old & bits).count_ones();
    }
    let mut added = 0u32;
    let head_bits = u64::MAX << first_shift;
    let old = mask[first_word];
    mask[first_word] = old | head_bits;
    added += (!old & head_bits).count_ones();
    for w in &mut mask[first_word + 1..last_word] {
        let old = *w;
        *w = u64::MAX;
        added += (!old).count_ones();
    }
    let old = mask[last_word];
    mask[last_word] = old | last_mask;
    added += (!old & last_mask).count_ones();
    added
}

struct Text {
    id: u32,
    x: i32,
    y: i32,
    line_height: u32,
    color: u32,
    text: String,
    /// Measured width in pixels.
    w: u32,
    /// The mask covers the bounds' columns `mx..mx + mw`: those inside the screen, the only
    /// ones that can be drawn over. That keeps it no wider than the screen.
    mx: u32,
    mw: u32,
    /// One bit per pixel of those columns, row by row: set if drawn after this text.
    /// Lazily allocated on the first partial occlusion (empty while `covered == 0`).
    mask: Vec<u64>,
    covered: u32,
    mask_dirty: bool,
}

impl Text {
    fn area(&self) -> u32 {
        self.mw.saturating_mul(self.line_height)
    }

    fn mask_bytes_potential(&self) -> usize {
        (self.area() as usize).div_ceil(64) * 8
    }

    /// Marks the screen-clipped rectangle `tx0..tx1` by `ty0..ty1` in the mask (word-wise),
    /// returning whether the entire text is now hidden.
    fn cover_rect(&mut self, tx0: i64, ty0: i64, tx1: i64, ty1: i64) -> bool {
        let count = (tx1 - tx0) as u32;
        let rows = (ty1 - ty0) as u32;
        if count == 0 || rows == 0 {
            return false;
        }
        // Fast path: if the rectangle covers every visible column and every row of this
        // piece, drop it without ever allocating a mask.
        if count == self.mw && rows == self.line_height {
            self.covered = self.area();
            return true;
        }
        if self.mask.is_empty() {
            self.mask = vec![0u64; (self.area() as usize).div_ceil(64)];
        }
        let bx0 = ((tx0 - self.x as i64) as u32) - self.mx;
        let by0 = (ty0 - self.y as i64) as u32;
        let mut added = 0u32;
        for dy in 0..rows {
            let start = ((by0 + dy) * self.mw + bx0) as usize;
            added += set_bit_range(&mut self.mask, start, count as usize);
        }
        if added > 0 {
            self.covered += added;
            self.mask_dirty = true;
        }
        self.covered == self.area()
    }

    /// Grows the bounds to `w` pixels wide on a `screen_width`-pixel screen, keeping any
    /// mask bits already set.
    fn resize(&mut self, w: u32, screen_width: usize) {
        let (_, mw) = mask_columns(self.x, w, screen_width);
        if !self.mask.is_empty() {
            let mut mask = vec![0u64; (mw.saturating_mul(self.line_height) as usize).div_ceil(64)];
            for by in 0..self.line_height {
                for bx in 0..self.mw.min(mw) {
                    let i = (by * self.mw + bx) as usize;
                    if self.mask[i / 64] & (1 << (i % 64)) != 0 {
                        let j = (by * mw + bx) as usize;
                        mask[j / 64] |= 1 << (j % 64);
                    }
                }
            }
            self.mask = mask;
            self.mask_dirty = true;
        }
        self.w = w;
        self.mw = mw;
    }
}

/// The columns of a text's bounds, at `x` and `w` pixels wide, that are inside a
/// `screen_width`-pixel screen: `(first, count)`.
fn mask_columns(x: i32, w: u32, screen_width: usize) -> (u32, u32) {
    let first = x.min(0).unsigned_abs();
    let end = (x as i64 + w as i64).clamp(0, screen_width as i64) as u32;
    (first, end.saturating_sub(x.max(0) as u32))
}

/// A change waiting to be sent, in the order it happened.
enum Pending {
    Scroll(i32),
    /// A text piece as it was when added (later appends update it in place).
    Text {
        id: u32,
        x: i32,
        y: i32,
        line_height: u32,
        color: u32,
        text: String,
    },
    Remove(u32),
}

/// A pixel rectangle, `x0..x1` by `y0..y1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

impl Rect {
    fn union(self, o: Rect) -> Rect {
        Rect {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }
}

pub struct Screen {
    width: usize,
    height: usize,
    pixels: PixelBuf,
    /// The pixels as viewers have them, from the updates encoded so far.
    sent: PixelBuf,
    /// Oldest first, which is the order the client draws them in.
    texts: Vec<Text>,
    /// Sum of worst-case mask sizes across `texts`, bounded by [`MAX_MASK_BUDGET`].
    mask_budget_used: usize,
    next_id: u32,
    /// Colour of text drawn from now on.
    pub color: u32,
    /// Height in pixels of a line of text drawn from now on.
    line_height: u32,
    pub cursor_x: i32,
    pub cursor_y: i32,
    cursor_visible: bool,
    pending: Vec<Pending>,
    /// Pixels drawn since the last update; changes outside it come only from `clear`.
    dirty: Option<Rect>,
    cursor_dirty: bool,
    /// Set by [`Screen::clear`] until the next update: the text pieces viewers have that it
    /// removed. The update either starts afresh with RESET or removes just these, whichever
    /// leaves fewer pixels to send.
    cleared: Option<Vec<u32>>,
}

impl Screen {
    pub fn new(width: usize, height: usize, line_height: u32) -> Screen {
        let width = width.clamp(1, MAX_SIZE);
        let height = height.clamp(1, MAX_SIZE);
        Screen {
            width,
            height,
            pixels: PixelBuf::Solid(BLACK),
            sent: PixelBuf::Solid(BLACK),
            texts: Vec::new(),
            mask_budget_used: 0,
            next_id: 1,
            color: WHITE,
            line_height: line_height.clamp(1, height as u32),
            cursor_x: 0,
            cursor_y: 0,
            cursor_visible: false,
            pending: Vec::new(),
            dirty: None,
            cursor_dirty: true,
            // Viewers may still show an earlier screen: the first update starts afresh.
            cleared: Some(Vec::new()),
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn line_height(&self) -> u32 {
        self.line_height
    }

    pub fn set_line_height(&mut self, h: u32) {
        self.line_height = h.clamp(1, self.height as u32);
    }

    #[cfg(test)]
    pub fn text_count(&self) -> usize {
        self.texts.len()
    }

    pub fn set_cursor(&mut self, x: i32, y: i32) {
        self.cursor_x = x;
        self.cursor_y = y;
        self.cursor_dirty = true;
    }

    pub fn set_cursor_visible(&mut self, visible: bool) {
        self.cursor_visible = visible;
        self.cursor_dirty = true;
    }

    pub fn is_dirty(&self) -> bool {
        !self.pending.is_empty()
            || self.cleared.is_some()
            || self.dirty.is_some()
            || self.cursor_dirty
            || self.texts.iter().any(|t| t.mask_dirty)
    }

    /// Drops the changes since the last update, for a screen nobody is looking at: its next
    /// update must be whole (`encode(true)`), as it no longer follows from what viewers had.
    pub fn forget_changes(&mut self) {
        self.pending.clear();
        self.dirty = None;
        self.cursor_dirty = false;
        self.cleared = None;
        for t in &mut self.texts {
            t.mask_dirty = false;
        }
    }

    // ---- pixels ----

    pub fn pixel(&self, x: i32, y: i32) -> Option<u32> {
        self.index(x, y).map(|i| self.pixels.get(i))
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        if (0..self.width as i32).contains(&x) && (0..self.height as i32).contains(&y) {
            Some(y as usize * self.width + x as usize)
        } else {
            None
        }
    }

    /// Clips a rectangle to the screen; `None` if nothing is left.
    fn clip(&self, x: i64, y: i64, w: i64, h: i64) -> Option<Rect> {
        let x0 = x.clamp(0, self.width as i64) as usize;
        let y0 = y.clamp(0, self.height as i64) as usize;
        let x1 = x.saturating_add(w).clamp(0, self.width as i64) as usize;
        let y1 = y.saturating_add(h).clamp(0, self.height as i64) as usize;
        (x0 < x1 && y0 < y1).then_some(Rect { x0, y0, x1, y1 })
    }

    pub fn set_pixel(&mut self, x: i32, y: i32, color: u32) {
        self.fill_rect(x, y, 1, 1, color);
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let Some(r) = self.clip(x as i64, y as i64, w as i64, h as i64) else {
            return;
        };
        let color = color & 0xFF_FFFF;
        if r.x0 == 0 && r.y0 == 0 && r.x1 == self.width && r.y1 == self.height {
            self.pixels.fill(color);
        } else if self.pixels != PixelBuf::Solid(color) {
            let pixels = self.pixels.grid_mut(self.width * self.height);
            for row in r.y0..r.y1 {
                pixels[row * self.width + r.x0..row * self.width + r.x1].fill(color);
            }
        }
        self.drawn(r);
    }

    /// Copies `w × h` pixels of RGB bytes (row by row) to `(x, y)`, clipping at the edges.
    pub fn blit(&mut self, x: i32, y: i32, w: u32, h: u32, rgb: &[u8]) -> Result<(), String> {
        if rgb.len() as u64 != w as u64 * h as u64 * 3 {
            return Err(format!(
                "expected {} bytes of RGB for {w}x{h} pixels, got {}",
                w as u64 * h as u64 * 3,
                rgb.len()
            ));
        }
        let Some(r) = self.clip(x as i64, y as i64, w as i64, h as i64) else {
            return Ok(());
        };
        let pixels = self.pixels.grid_mut(self.width * self.height);
        for row in r.y0..r.y1 {
            let sy = (row as i64 - y as i64) as usize;
            for col in r.x0..r.x1 {
                let sx = (col as i64 - x as i64) as usize;
                let s = (sy * w as usize + sx) * 3;
                pixels[row * self.width + col] =
                    (rgb[s] as u32) << 16 | (rgb[s + 1] as u32) << 8 | rgb[s + 2] as u32;
            }
        }
        self.drawn(r);
        Ok(())
    }

    /// Removes all text, leaving the pixels as they are, and moves the console cursor to the
    /// top-left corner.
    pub fn clear_text(&mut self) {
        if !self.texts.is_empty() {
            let removed: HashSet<u32> = self.texts.drain(..).map(|t| t.id).collect();
            self.mask_budget_used = 0;
            self.remove_ids_from_pending(removed);
        }
        self.set_cursor(0, 0);
    }

    /// Fills the whole screen with `color` and removes all text.
    pub fn clear(&mut self, color: u32) {
        // The pieces viewers have are removed by the next update, unless it starts afresh.
        // Those still to be sent are dropped here. Scrolls and removals stay pending, since
        // a scroll also drops, without a message, the pieces it moves off the screen.
        let unsent: HashSet<u32> = self
            .pending
            .iter()
            .filter_map(|p| match p {
                Pending::Text { id, .. } => Some(*id),
                _ => None,
            })
            .collect();
        let shown = self
            .texts
            .iter()
            .map(|t| t.id)
            .filter(|id| !unsent.contains(id));
        self.cleared.get_or_insert_with(Vec::new).extend(shown);
        self.pending.retain(|p| !matches!(p, Pending::Text { .. }));
        self.pixels.fill(color & 0xFF_FFFF);
        self.texts.clear();
        self.mask_budget_used = 0;
        self.dirty = None;
        self.cursor_dirty = true;
    }

    /// Updates `pending` after removing all text pieces in `removed` in one O(N) pass:
    /// pieces never sent are simply dropped from `pending`; sent pieces get `Pending::Remove`.
    fn remove_ids_from_pending(&mut self, mut removed: HashSet<u32>) {
        if removed.is_empty() {
            return;
        }
        self.pending
            .retain(|p| !matches!(p, Pending::Text { id, .. } if removed.remove(id)));
        for id in removed {
            self.pending.push(Pending::Remove(id));
        }
    }

    /// Records that the pixels in `r` were drawn: marks them in the masks of the text under
    /// them, and drops text that is now hidden everywhere.
    fn drawn(&mut self, r: Rect) {
        self.dirty = Some(self.dirty.map_or(r, |d| d.union(r)));
        let mut hidden = HashSet::new();
        for t in &mut self.texts {
            let tx0 = (t.x as i64).max(r.x0 as i64);
            let ty0 = (t.y as i64).max(r.y0 as i64);
            let tx1 = (t.x as i64 + t.w as i64).min(r.x1 as i64);
            let ty1 = (t.y as i64 + t.line_height as i64).min(r.y1 as i64);
            if tx0 >= tx1 || ty0 >= ty1 {
                continue;
            }
            if t.cover_rect(tx0, ty0, tx1, ty1) {
                hidden.insert(t.id);
            }
        }
        if !hidden.is_empty() {
            self.texts.retain(|t| !hidden.contains(&t.id));
            self.mask_budget_used = self.texts.iter().map(Text::mask_bytes_potential).sum();
            self.remove_ids_from_pending(hidden);
        }
    }

    // ---- text ----

    /// Draws `text` with its line's top-left corner at `(x, y)`, in the current colour and
    /// line height. Returns the text's width in pixels.
    pub fn draw_text(&mut self, x: i32, y: i32, text: &str) -> Result<u32, TooMuchText> {
        self.draw(x, y, text, true).map(|(w, _)| w)
    }

    /// Like [`Screen::draw_text`], but always as a piece of its own, which can later be
    /// removed with [`Screen::remove_text`]. Returns the piece's ID, or `None` for empty text.
    pub fn draw_text_piece(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
    ) -> Result<Option<u32>, TooMuchText> {
        self.draw(x, y, text, false).map(|(_, id)| id)
    }

    /// Draws text, appending to the newest piece if `merge` allows and it continues it.
    /// Returns the width, and the ID of the piece if a new one was made.
    fn draw(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        merge: bool,
    ) -> Result<(u32, Option<u32>), TooMuchText> {
        if text.is_empty() {
            return Ok((0, None));
        }
        if text.len() > MAX_TEXT_LEN {
            return Err(TooMuchText);
        }
        let text = sanitize(text);
        let w = font::width(&text, self.line_height);
        // Append to the newest piece when this continues it exactly and it hasn't been
        // sent yet; console output then stays one piece per line.
        let lh = self.line_height;
        let color = self.color;
        if merge && let Some(last) = self.texts.last_mut() {
            let last_id = last.id;
            let continues = last.y == y
                && last.line_height == lh
                && last.color == color
                && last.covered == 0
                && (last.x as i64 + last.w as i64) == x as i64
                && last.text.len() + text.len() <= MAX_TEXT_LEN;
            let unsent = self.pending.iter_mut().rev().find_map(|p| match p {
                Pending::Text { id, text, .. } if *id == last_id => Some(text),
                _ => None,
            });
            if continues && let Some(pending_text) = unsent {
                let old_potential = last.mask_bytes_potential();
                let new_w = font::units_to_pixels(
                    font::width_units(&last.text).saturating_add(font::width_units(&text)),
                    lh,
                );
                let (_, new_mw) = mask_columns(last.x, new_w, self.width);
                let new_potential = (new_mw.saturating_mul(lh) as usize).div_ceil(64) * 8;
                if self.mask_budget_used - old_potential + new_potential > MAX_MASK_BUDGET {
                    return Err(TooMuchText);
                }
                last.text.push_str(&text);
                pending_text.push_str(&text);
                last.resize(new_w, self.width);
                self.mask_budget_used = self.mask_budget_used - old_potential + new_potential;
                return Ok((w, None));
            }
        }
        if self.texts.len() >= MAX_TEXTS {
            return Err(TooMuchText);
        }
        let (mx, mw) = mask_columns(x, w, self.width);
        let potential = (mw.saturating_mul(lh) as usize).div_ceil(64) * 8;
        if self.mask_budget_used + potential > MAX_MASK_BUDGET {
            return Err(TooMuchText);
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.texts.push(Text {
            id,
            x,
            y,
            line_height: lh,
            color,
            text: text.clone(),
            w,
            mx,
            mw,
            mask: Vec::new(),
            covered: 0,
            mask_dirty: false,
        });
        self.mask_budget_used += potential;
        self.pending.push(Pending::Text {
            id,
            x,
            y,
            line_height: lh,
            color,
            text,
        });
        Ok((w, Some(id)))
    }

    /// Removes a text piece; nothing happens if it no longer exists.
    pub fn remove_text(&mut self, id: u32) {
        if let Some(pos) = self.texts.iter().position(|t| t.id == id) {
            let removed = self.texts.remove(pos);
            self.mask_budget_used = self
                .mask_budget_used
                .saturating_sub(removed.mask_bytes_potential());
        }
        // A piece added and removed before anyone saw it needs no messages at all.
        let unsent = self
            .pending
            .iter()
            .position(|p| matches!(p, Pending::Text { id: i, .. } if *i == id));
        match unsent {
            Some(i) => {
                self.pending.remove(i);
            }
            None => self.pending.push(Pending::Remove(id)),
        }
    }

    /// Moves the text up by `dy` pixels (down if negative); the pixels stay where they are.
    /// Text that leaves the screen entirely is removed. Moved text lands on top of the
    /// pixels where it now is, so its record of pixels drawn after it starts afresh.
    pub fn scroll(&mut self, dy: i32) {
        if dy == 0 {
            return;
        }
        for t in &mut self.texts {
            t.y = t.y.saturating_sub(dy);
            t.mask = Vec::new();
            t.covered = 0;
            // The client clears its masks on the scroll too, so nothing needs sending.
            t.mask_dirty = false;
        }
        let height = self.height as i64;
        // Both sides drop these without a message (the client applies the same rule).
        self.texts
            .retain(|t| (t.y as i64 + t.line_height as i64) > 0 && (t.y as i64) < height);
        self.mask_budget_used = self.texts.iter().map(Text::mask_bytes_potential).sum();
        // Scrolls one way add up, but not a scroll back: text that left the screen is gone.
        match self.pending.last_mut() {
            Some(Pending::Scroll(s)) if (*s > 0) == (dy > 0) => *s = s.saturating_add(dy),
            _ => self.pending.push(Pending::Scroll(dy)),
        }
    }

    // ---- console ----

    /// Writes `text` at the cursor like a console: wraps at the right edge by measured
    /// width, honours `\n` and `\r`, and scrolls when a line would pass the bottom.
    pub fn print(&mut self, text: &str) -> Result<(), TooMuchText> {
        let mut run = String::new();
        let mut run_units = 0u32;
        let mut run_x = self.cursor_x;
        let lh = self.line_height;
        let width = self.width as i64;
        for c in text.chars() {
            match c {
                '\n' => {
                    self.flush_run(&mut run, run_x)?;
                    self.newline();
                    run_x = 0;
                    run_units = 0;
                }
                '\r' => {
                    self.flush_run(&mut run, run_x)?;
                    self.cursor_x = 0;
                    run_x = 0;
                    run_units = 0;
                }
                c => {
                    let c = if c == '\t' { ' ' } else { c };
                    let sanitized = if c.is_control() { '?' } else { c };
                    let adv = font::advance(sanitized);
                    let next_units = run_units.saturating_add(adv);
                    let fits = run_x as i64 + font::units_to_pixels(next_units, lh) as i64 <= width;
                    if !(fits || (run.is_empty() && run_x <= 0)) {
                        self.flush_run(&mut run, run_x)?;
                        self.newline();
                        run_x = 0;
                        run_units = adv;
                        run.push(c);
                    } else {
                        run_units = next_units;
                        run.push(c);
                    }
                }
            }
        }
        self.flush_run(&mut run, run_x)?;
        self.cursor_dirty = true;
        Ok(())
    }

    fn flush_run(&mut self, run: &mut String, x: i32) -> Result<(), TooMuchText> {
        if run.is_empty() {
            return Ok(());
        }
        self.make_line_visible();
        let w = self.draw_text(x, self.cursor_y, run)?;
        self.cursor_x = x.saturating_add(w.min(i32::MAX as u32) as i32);
        run.clear();
        Ok(())
    }

    /// Scrolls so that a line at the cursor fits on the screen.
    fn make_line_visible(&mut self) {
        let lh = self.line_height as i64;
        if self.cursor_y < 0 {
            self.cursor_y = 0;
        }
        let overflow =
            (self.cursor_y as i64 + lh - self.height as i64).clamp(0, i32::MAX as i64) as i32;
        if overflow > 0 {
            self.scroll(overflow);
            self.cursor_y = self.cursor_y.saturating_sub(overflow);
        }
    }

    /// Moves the cursor to the start of the next line, scrolling if needed.
    pub fn newline(&mut self) {
        self.cursor_x = 0;
        self.cursor_y = self.cursor_y.saturating_add(self.line_height as i32);
        self.make_line_visible();
        self.cursor_dirty = true;
    }

    // ---- updates ----

    /// Encodes the changes since the last call (or, with `full`, the whole screen) as
    /// [`compute_protocol::msg::SCREEN`] payloads of at most [`msg::MAX_SCREEN_UPDATE`]
    /// bytes, to be sent in order. Returns none if nothing changed.
    pub fn encode(&mut self, full: bool) -> Vec<Vec<u8>> {
        if !full && !self.is_dirty() {
            return Vec::new();
        }
        let mut out = Update::new(self.width, self.height);
        let whole = Rect {
            x0: 0,
            y0: 0,
            x1: self.width,
            y1: self.height,
        };
        let cleared = self.cleared.take();
        // The tiles to send, and whether viewers start from black (RESET) or from what
        // they have. After a clear either works: what was drawn since decides.
        let (reset, tiles) = if full {
            (true, self.changed_tiles(whole, true))
        } else if cleared.is_some() {
            self.changed_tiles_cleared()
        } else {
            let tiles = match self.dirty {
                Some(r) => self.changed_tiles(r, false),
                None => Vec::new(),
            };
            (false, tiles)
        };
        if reset {
            out.op(1).push(op::RESET);
            self.sent.fill(BLACK);
        } else {
            for id in cleared.into_iter().flatten() {
                remove_op(&mut out, id);
            }
        }
        if full {
            for t in &self.texts {
                encode_text(&mut out, t.id, t.x, t.y, t.line_height, t.color, &t.text);
            }
            for t in &mut self.texts {
                t.mask_dirty = t.covered > 0;
            }
        } else {
            for p in &self.pending {
                match p {
                    Pending::Scroll(dy) => {
                        // Scrolls beyond the screen are the same as a full-screen scroll.
                        let dy = (*dy).clamp(-(self.height as i32), self.height as i32);
                        let o = out.op(3);
                        o.push(op::SCROLL);
                        o.extend_from_slice(&(dy as i16).to_le_bytes());
                    }
                    Pending::Text {
                        id,
                        x,
                        y,
                        line_height,
                        color,
                        text,
                    } => encode_text(&mut out, *id, *x, *y, *line_height, *color, text),
                    Pending::Remove(id) => remove_op(&mut out, *id),
                }
            }
        }
        self.encode_tiles(&mut out, &tiles);
        for t in &mut self.texts {
            if !t.mask_dirty {
                continue;
            }
            t.mask_dirty = false;
            let bytes = (t.area() as usize).div_ceil(8);
            let o = out.op(9 + bytes);
            o.push(op::MASK);
            o.extend_from_slice(&t.id.to_le_bytes());
            o.extend_from_slice(&(t.mw as u16).to_le_bytes());
            o.extend_from_slice(&(t.line_height as u16).to_le_bytes());
            for i in 0..bytes {
                let word = t.mask.get(i / 8).copied().unwrap_or(0);
                o.push((word >> ((i % 8) * 8)) as u8);
            }
        }
        if full || self.cursor_dirty {
            let o = out.op(11);
            o.push(op::CURSOR);
            o.extend_from_slice(&clamp16(self.cursor_x).to_le_bytes());
            o.extend_from_slice(&clamp16(self.cursor_y).to_le_bytes());
            o.extend_from_slice(&(self.line_height as u16).to_le_bytes());
            push_rgb(o, self.color);
            o.push(u8::from(self.cursor_visible));
        }
        self.pending.clear();
        self.dirty = None;
        self.cursor_dirty = false;
        out.finish()
    }

    /// Decides between RESET (diffing against black) and incremental diffing against `sent`
    /// after `clear`, in a single pass over the screen.
    fn changed_tiles_cleared(&self) -> (bool, Vec<bool>) {
        let across = self.width.div_ceil(TILE);
        let down = self.height.div_ceil(TILE);
        let n = across * down;
        if self.pixels == PixelBuf::Solid(BLACK) {
            return (true, vec![false; n]);
        }
        if self.pixels == self.sent {
            return (false, vec![false; n]);
        }
        let mut from_black = vec![false; n];
        let mut from_sent = vec![false; n];
        let mut black_count = 0usize;
        let mut sent_count = 0usize;
        for ty in 0..down {
            for y in ty * TILE..((ty + 1) * TILE).min(self.height) {
                let row = y * self.width;
                for tx in 0..across {
                    let idx = ty * across + tx;
                    let need_black = !from_black[idx];
                    let need_sent = !from_sent[idx];
                    if !need_black && !need_sent {
                        continue;
                    }
                    let start = row + tx * TILE;
                    let end = row + ((tx + 1) * TILE).min(self.width);
                    if need_black && self.pixels.row_any_ne(start, end, BLACK) {
                        from_black[idx] = true;
                        black_count += 1;
                    }
                    if need_sent && self.pixels.row_ne(&self.sent, start, end) {
                        from_sent[idx] = true;
                        sent_count += 1;
                    }
                }
            }
        }
        if black_count <= sent_count {
            (true, from_black)
        } else {
            (false, from_sent)
        }
    }

    /// The screen's tiles, row by row, marking those in `r` whose pixels differ from black
    /// (`from_black`) or from what viewers have.
    fn changed_tiles(&self, r: Rect, from_black: bool) -> Vec<bool> {
        let across = self.width.div_ceil(TILE);
        let mut tiles = vec![false; across * self.height.div_ceil(TILE)];
        if from_black && self.pixels == PixelBuf::Solid(BLACK) {
            return tiles;
        }
        if !from_black && self.pixels == self.sent {
            return tiles;
        }
        for ty in r.y0 / TILE..r.y1.div_ceil(TILE) {
            for y in ty * TILE..((ty + 1) * TILE).min(self.height) {
                let row = y * self.width;
                for tx in r.x0 / TILE..r.x1.div_ceil(TILE) {
                    let tile = &mut tiles[ty * across + tx];
                    if *tile {
                        continue;
                    }
                    let start = row + tx * TILE;
                    let end = row + ((tx + 1) * TILE).min(self.width);
                    *tile = if from_black {
                        self.pixels.row_any_ne(start, end, BLACK)
                    } else {
                        self.pixels.row_ne(&self.sent, start, end)
                    };
                }
            }
        }
        tiles
    }

    /// Encodes the marked tiles, joining neighbours in a row of tiles into one operation,
    /// and records that viewers now have them.
    fn encode_tiles(&mut self, out: &mut Update, tiles: &[bool]) {
        if tiles.is_empty() {
            return;
        }
        let across = self.width.div_ceil(TILE);
        let all_marked = tiles.iter().all(|&b| b);
        for (ty, row) in tiles.chunks(across.max(1)).enumerate() {
            let mut tx = 0;
            while tx < row.len() {
                if !row[tx] {
                    tx += 1;
                    continue;
                }
                let first = tx;
                while tx < row.len() && row[tx] {
                    tx += 1;
                }
                let r = Rect {
                    x0: first * TILE,
                    y0: ty * TILE,
                    x1: (tx * TILE).min(self.width),
                    y1: ((ty + 1) * TILE).min(self.height),
                };
                self.encode_rect(out, r);
                if !all_marked || !matches!(self.pixels, PixelBuf::Solid(_)) {
                    let total = self.width * self.height;
                    match &self.pixels {
                        PixelBuf::Solid(c) => {
                            let c = *c;
                            if self.sent != PixelBuf::Solid(c) {
                                let dst = self.sent.grid_mut(total);
                                for y in r.y0..r.y1 {
                                    dst[y * self.width + r.x0..y * self.width + r.x1].fill(c);
                                }
                            }
                        }
                        PixelBuf::Grid(src) => {
                            let dst = self.sent.grid_mut(total);
                            for y in r.y0..r.y1 {
                                let cols = y * self.width + r.x0..y * self.width + r.x1;
                                dst[cols.clone()].copy_from_slice(&src[cols]);
                            }
                        }
                    }
                }
            }
        }
        if all_marked && let PixelBuf::Solid(c) = self.pixels {
            self.sent = PixelBuf::Solid(c);
        }
    }

    /// Encodes the pixels in `r`, which fit in one message, as runs of one colour or as
    /// they are, whichever is smaller.
    fn encode_rect(&self, out: &mut Update, r: Rect) {
        let (w, h) = (r.x1 - r.x0, r.y1 - r.y0);
        let head = |o: &mut Vec<u8>, code: u8| {
            o.push(code);
            for v in [r.x0, r.y0, w, h] {
                o.extend_from_slice(&(v as u16).to_le_bytes());
            }
        };
        if let PixelBuf::Solid(c) = self.pixels {
            let mut runs = Vec::with_capacity(8);
            push_run(&mut runs, c, w * h);
            if 13 + runs.len() < 9 + w * h * 3 {
                let o = out.op(13 + runs.len());
                head(o, op::RUNS);
                o.extend_from_slice(&(runs.len() as u32).to_le_bytes());
                o.extend_from_slice(&runs);
            } else {
                let o = out.op(9 + w * h * 3);
                head(o, op::PIXELS);
                for _ in 0..w * h {
                    push_rgb(o, c);
                }
            }
            return;
        }
        let PixelBuf::Grid(ref grid) = self.pixels else {
            unreachable!()
        };
        let rows = || (r.y0..r.y1).map(|y| &grid[y * self.width + r.x0..y * self.width + r.x1]);
        let mut runs = Vec::new();
        let mut run: Option<(u32, usize)> = None;
        for &p in rows().flatten() {
            match &mut run {
                Some((color, n)) if *color == p => *n += 1,
                _ => {
                    if let Some((color, n)) = run {
                        push_run(&mut runs, color, n);
                    }
                    run = Some((p, 1));
                }
            }
        }
        if let Some((color, n)) = run {
            push_run(&mut runs, color, n);
        }
        if 13 + runs.len() < 9 + w * h * 3 {
            let o = out.op(13 + runs.len());
            head(o, op::RUNS);
            o.extend_from_slice(&(runs.len() as u32).to_le_bytes());
            o.extend_from_slice(&runs);
        } else {
            let o = out.op(9 + w * h * 3);
            head(o, op::PIXELS);
            for &p in rows().flatten() {
                push_rgb(o, p);
            }
        }
    }

    /// Materializes `pixels` into a `Vec<u32>`, for tests.
    #[cfg(test)]
    fn pixels_vec(&self) -> Vec<u32> {
        match &self.pixels {
            PixelBuf::Solid(c) => vec![*c; self.width * self.height],
            PixelBuf::Grid(g) => g.to_vec(),
        }
    }

    /// The text pieces as `(x, y, text)`, oldest first, for tests.
    #[cfg(test)]
    pub fn texts(&self) -> Vec<(i32, i32, &str)> {
        self.texts
            .iter()
            .map(|t| (t.x, t.y, t.text.as_str()))
            .collect()
    }
}

fn clamp16(v: i32) -> i16 {
    v.clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

fn push_rgb(out: &mut Vec<u8>, c: u32) {
    out.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]);
}

/// A run of `n` pixels of `color`: `n` as LEB128, then the colour.
fn push_run(out: &mut Vec<u8>, color: u32, mut n: usize) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
    push_rgb(out, color);
}

fn remove_op(out: &mut Update, id: u32) {
    let o = out.op(5);
    o.push(op::REMOVE);
    o.extend_from_slice(&id.to_le_bytes());
}

/// A screen update being encoded, split into messages between operations. The viewer
/// applies them in order, which is the same as applying them as one.
struct Update {
    /// Every message starts with the screen's size.
    size: [u8; 4],
    done: Vec<Vec<u8>>,
    current: Vec<u8>,
}

impl Update {
    fn new(width: usize, height: usize) -> Update {
        let mut size = [0; 4];
        size[..2].copy_from_slice(&(width as u16).to_le_bytes());
        size[2..].copy_from_slice(&(height as u16).to_le_bytes());
        Update {
            size,
            done: Vec::new(),
            current: size.to_vec(),
        }
    }

    /// Where to write an operation of `len` bytes: the current message, or a new one if
    /// it would overflow.
    fn op(&mut self, len: usize) -> &mut Vec<u8> {
        debug_assert!(4 + len <= msg::MAX_SCREEN_UPDATE);
        if self.current.len() + len > msg::MAX_SCREEN_UPDATE {
            let next = self.size.to_vec();
            self.done.push(std::mem::replace(&mut self.current, next));
        }
        &mut self.current
    }

    fn finish(mut self) -> Vec<Vec<u8>> {
        self.done.push(self.current);
        self.done
    }
}

fn encode_text(out: &mut Update, id: u32, x: i32, y: i32, lh: u32, color: u32, text: &str) {
    let out = out.op(16 + text.len());
    out.push(op::TEXT);
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&clamp16(x).to_le_bytes());
    out.extend_from_slice(&clamp16(y).to_le_bytes());
    out.extend_from_slice(&(lh as u16).to_le_bytes());
    push_rgb(out, color);
    out.extend_from_slice(&(text.len() as u16).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
}

/// Control characters are shown as `?`.
fn sanitize(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// A viewer's copy of a screen, built from updates as the client builds it, for tests.
#[cfg(test)]
pub(crate) mod viewer {
    use super::op;

    #[derive(Default)]
    pub(crate) struct Viewer {
        pub width: usize,
        pub height: usize,
        pub pixels: Vec<u32>,
        /// `(id, text, y, line height)`, oldest first.
        pub texts: Vec<(u32, String, i32, i32)>,
    }

    impl Viewer {
        /// Applies one message of an update. Panics if it is malformed.
        pub fn apply(&mut self, m: &[u8]) {
            let u16_at = |i: usize| u16::from_le_bytes([m[i], m[i + 1]]) as usize;
            let u32_at = |i: usize| u32::from_le_bytes([m[i], m[i + 1], m[i + 2], m[i + 3]]);
            let rgb = |i: usize| u32::from_be_bytes([0, m[i], m[i + 1], m[i + 2]]);
            let (w, h) = (u16_at(0), u16_at(2));
            if (w, h) != (self.width, self.height) {
                *self = Viewer {
                    width: w,
                    height: h,
                    pixels: vec![0; w * h],
                    texts: Vec::new(),
                };
            }
            let mut i = 4;
            while i < m.len() {
                let code = m[i];
                i += 1;
                match code {
                    op::RESET => {
                        self.pixels.fill(0);
                        self.texts.clear();
                    }
                    op::SCROLL => {
                        let dy = i16::from_le_bytes([m[i], m[i + 1]]) as i32;
                        for t in &mut self.texts {
                            t.2 -= dy;
                        }
                        self.texts.retain(|t| t.2 + t.3 > 0 && t.2 < h as i32);
                        i += 2;
                    }
                    op::PIXELS | op::RUNS => {
                        let (x, y, rw, rh) =
                            (u16_at(i), u16_at(i + 2), u16_at(i + 4), u16_at(i + 6));
                        assert!(x + rw <= w && y + rh <= h, "pixels outside the screen");
                        let at = |k: usize| (y + k / rw) * w + x + k % rw;
                        if code == op::PIXELS {
                            i += 8;
                            for k in 0..rw * rh {
                                self.pixels[at(k)] = rgb(i + k * 3);
                            }
                            i += rw * rh * 3;
                        } else {
                            let end = i + 12 + u32_at(i + 8) as usize;
                            i += 12;
                            let mut k = 0;
                            while i < end {
                                let (mut n, mut shift) = (0, 0);
                                loop {
                                    let b = m[i];
                                    i += 1;
                                    n |= ((b & 0x7F) as usize) << shift;
                                    shift += 7;
                                    if b & 0x80 == 0 {
                                        break;
                                    }
                                }
                                assert!(n >= 1);
                                let color = rgb(i);
                                i += 3;
                                for _ in 0..n {
                                    self.pixels[at(k)] = color;
                                    k += 1;
                                }
                            }
                            assert_eq!(
                                (i, k),
                                (end, rw * rh),
                                "runs must cover the rectangle exactly"
                            );
                        }
                    }
                    op::TEXT => {
                        let len = u16_at(i + 13);
                        let text = String::from_utf8(m[i + 15..i + 15 + len].to_vec()).unwrap();
                        let y = i16::from_le_bytes([m[i + 6], m[i + 7]]) as i32;
                        self.texts.push((u32_at(i), text, y, u16_at(i + 8) as i32));
                        i += 15 + len;
                    }
                    op::REMOVE => {
                        let id = u32_at(i);
                        self.texts.retain(|t| t.0 != id);
                        i += 4;
                    }
                    op::MASK => i += 8 + (u16_at(i + 4) * u16_at(i + 6)).div_ceil(8),
                    op::CURSOR => i += 10,
                    c => panic!("unknown op {c}"),
                }
            }
            assert_eq!(i, m.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The only message of an update.
    fn one(mut update: Vec<Vec<u8>>) -> Vec<u8> {
        assert_eq!(update.len(), 1);
        update.remove(0)
    }

    #[test]
    fn console_wraps_and_scrolls_text_but_not_pixels() {
        // 9 px lines on a 30x18 screen: two lines.
        let mut s = Screen::new(30, 18, 9);
        s.set_pixel(0, 9, 0xFF0000);
        s.print("hello world again").unwrap();
        // "hello " is 28 px and "world" 27 px, so each fills a line; " again" wraps onto a
        // third, scrolling everything up one line and dropping "hello ".
        assert_eq!(s.texts(), [(0, 0, "world"), (0, 9, " again")]);
        // Only the text scrolled: the red pixel stayed on row 9.
        assert_eq!(s.pixel(0, 9), Some(0xFF0000));
        assert_eq!(s.pixel(0, 0), Some(BLACK));
    }

    #[test]
    fn pixels_drawn_over_text_hide_it_once_it_is_fully_covered() {
        let mut s = Screen::new(64, 32, 9);
        s.draw_text(0, 0, "Hi").unwrap();
        s.encode(false);
        s.fill_rect(0, 0, 2, 2, WHITE);
        assert_eq!(s.text_count(), 1);
        s.fill_rect(0, 0, 64, 9, BLACK);
        assert_eq!(s.text_count(), 0);
        let frame = one(s.encode(false));
        assert!(frame.contains(&op::REMOVE));
    }

    #[test]
    fn text_added_and_hidden_between_updates_sends_nothing() {
        let mut s = Screen::new(64, 32, 9);
        s.encode(false);
        for i in 0..10_000 {
            s.fill_rect(0, 0, 40, 9, BLACK);
            s.draw_text(0, 0, &i.to_string()).unwrap();
        }
        assert_eq!(s.text_count(), 1);
        let frame = one(s.encode(false));
        assert!(frame.len() < 2000, "frame is {} bytes", frame.len());
    }

    #[test]
    fn console_output_on_one_line_stays_one_piece() {
        let mut s = Screen::new(200, 50, 9);
        s.print("ab").unwrap();
        s.print("cd").unwrap();
        assert_eq!(s.texts(), [(0, 0, "abcd")]);
        assert_eq!(s.cursor_x, font::width("abcd", 9) as i32);
    }

    #[test]
    fn too_much_text_is_an_error() {
        let mut s = Screen::new(64, 32, 9);
        for i in 0..MAX_TEXTS {
            s.draw_text((i % 2) as i32 * 3, 0, "x").unwrap();
            // Break merging by changing colour each time.
            s.color = i as u32;
        }
        assert_eq!(s.draw_text(0, 0, "x"), Err(TooMuchText));
    }

    #[test]
    fn clear_text_keeps_pixels() {
        let mut s = Screen::new(64, 32, 9);
        s.fill_rect(0, 0, 4, 4, 0x123456);
        s.draw_text(0, 0, "sent").unwrap();
        s.encode(false);
        s.print("unsent").unwrap();
        s.clear_text();
        assert_eq!(s.text_count(), 0);
        assert_eq!(s.pixel(1, 1), Some(0x123456));
        assert_eq!((s.cursor_x, s.cursor_y), (0, 0));
        // Only the piece the client already has needs a removal.
        let frame = one(s.encode(false));
        assert_eq!(frame.iter().filter(|&&b| b == op::REMOVE).count(), 1);
        assert!(!frame.contains(&op::TEXT));
    }

    #[test]
    fn full_update_describes_everything() {
        let mut s = Screen::new(4, 2, 2);
        s.fill_rect(0, 0, 1, 1, 0x010203);
        s.draw_text(1, 0, "a").unwrap();
        s.encode(false);
        let full = one(s.encode(true));
        assert_eq!(&full[..5], &[4, 0, 2, 0, op::RESET]);
        let mut v = viewer::Viewer::default();
        v.apply(&full);
        assert_eq!(v.pixels, s.pixels_vec());
        assert_eq!(v.texts, [(1, "a".to_string(), 0, 2)]);
        assert!(s.encode(false).is_empty());
    }

    /// A small random number generator, so the tests repeat exactly.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }
    }

    #[test]
    fn updates_keep_a_viewer_in_step() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let mut s = Screen::new(77, 45, 9);
        let mut v = viewer::Viewer::default();
        let mut joined = viewer::Viewer::default();
        for round in 0..400 {
            for _ in 0..rng.below(6) {
                // Few colours, so that redrawing often repeats what viewers have.
                let color = [BLACK, WHITE, 0x336699][rng.below(3) as usize];
                let (x, y) = (rng.below(90) as i32 - 6, rng.below(56) as i32 - 6);
                match rng.below(9) {
                    0 => s.clear([BLACK, BLACK, 0x336699][rng.below(3) as usize]),
                    1 => s.clear_text(),
                    2 => s.scroll(rng.below(20) as i32 - 5),
                    3 | 4 => {
                        let _ = s.draw_text(x, y, ["ab", "x", "hello"][rng.below(3) as usize]);
                    }
                    5 => {
                        let (w, h) = (rng.below(12) as u32 + 1, rng.below(12) as u32 + 1);
                        let rgb: Vec<u8> =
                            (0..w * h * 3).map(|_| rng.below(2) as u8 * 255).collect();
                        s.blit(x, y, w, h, &rgb).unwrap();
                    }
                    _ => s.fill_rect(x, y, rng.below(40) as i32, rng.below(30) as i32, color),
                }
            }
            for m in s.encode(false) {
                v.apply(&m);
            }
            assert_eq!(v.pixels, s.pixels_vec(), "round {round}");
            let ids: Vec<u32> = s.texts.iter().map(|t| t.id).collect();
            assert_eq!(
                v.texts.iter().map(|t| t.0).collect::<Vec<_>>(),
                ids,
                "round {round}"
            );
            // A viewer joining now gets everything at once.
            if round % 50 == 0 {
                for m in s.encode(true) {
                    joined.apply(&m);
                    v.apply(&m);
                }
                assert_eq!(joined.pixels, s.pixels_vec());
            }
        }
    }

    #[test]
    fn text_scrolled_off_stays_gone_when_scrolled_back() {
        let mut s = Screen::new(64, 32, 9);
        let mut v = viewer::Viewer::default();
        s.draw_text(0, 3, "up").unwrap();
        v.apply(&one(s.encode(false)));
        s.scroll(12);
        s.scroll(-12);
        v.apply(&one(s.encode(false)));
        assert_eq!(s.text_count(), 0);
        assert!(v.texts.is_empty(), "{:?}", v.texts);
    }

    #[test]
    fn redrawing_the_same_frame_sends_no_pixels() {
        let mut s = Screen::new(320, 180, 6);
        let frame = |s: &mut Screen| {
            s.clear(BLACK);
            for i in 0..50 {
                s.fill_rect(i * 6, i * 3, 4, 4, 0x20 * (i as u32 % 8));
            }
            s.fill_rect(10, 150, 300, 20, 0x404040);
        };
        frame(&mut s);
        s.encode(false);
        frame(&mut s);
        let update = one(s.encode(false));
        // Only the cursor, which `clear` always resends.
        assert_eq!(update.len(), 4 + 11, "{update:?}");
    }

    #[test]
    fn scattered_dots_on_black_are_small() {
        let mut s = Screen::new(320, 180, 6);
        s.encode(false);
        let mut rng = Rng(42);
        for _ in 0..3 {
            s.clear(BLACK);
            for _ in 0..200 {
                s.fill_rect(rng.below(320) as i32, rng.below(180) as i32, 2, 2, 0x88CCFF);
            }
            let size: usize = s.encode(false).iter().map(Vec::len).sum();
            // As raw pixels, the rectangle around them all is about 170 KB.
            assert!(size < 12_000, "{size} bytes");
        }
    }

    #[test]
    fn a_large_update_is_split_between_operations() {
        // Thousands of long text pieces: far more than one message holds.
        let mut s = Screen::new(256, 144, 6);
        let line = "x".repeat(MAX_TEXT_LEN);
        for i in 0..1000 {
            s.color = i;
            s.draw_text(0, (i % 144) as i32, &line).unwrap();
        }
        for full in [false, true] {
            let update = s.encode(full);
            assert!(update.len() > 1);
            let mut texts = 0;
            for m in &update {
                assert!(m.len() <= msg::MAX_SCREEN_UPDATE);
                assert_eq!(&m[..4], &[0, 1, 144, 0]);
                // Every message holds whole operations: walk them.
                let mut i = 4;
                while i < m.len() {
                    i += match m[i] {
                        op::RESET => 1,
                        op::PIXELS => {
                            let (w, h) = (
                                m[i + 5] as usize | (m[i + 6] as usize) << 8,
                                m[i + 7] as usize | (m[i + 8] as usize) << 8,
                            );
                            9 + w * h * 3
                        }
                        op::RUNS => {
                            13 + u32::from_le_bytes([m[i + 9], m[i + 10], m[i + 11], m[i + 12]])
                                as usize
                        }
                        op::TEXT => {
                            texts += 1;
                            16 + (m[i + 14] as usize | (m[i + 15] as usize) << 8)
                        }
                        op::CURSOR => 11,
                        c => panic!("unexpected op {c}"),
                    };
                }
                assert_eq!(i, m.len());
            }
            assert_eq!(texts, 1000);
        }
    }

    #[test]
    fn masks_cover_only_the_screen() {
        let mut s = Screen::new(64, 32, 9);
        // Wider than the screen, and starting off its left edge.
        s.draw_text(-10, 0, &"x".repeat(50)).unwrap();
        s.encode(false);
        s.fill_rect(0, 0, 1, 1, WHITE);
        let frame = one(s.encode(false));
        let mask = frame.iter().position(|&b| b == op::MASK).unwrap();
        // u32 id, then the mask's width: the 64 columns on the screen.
        assert_eq!(&frame[mask + 5..mask + 9], &[64, 0, 9, 0]);
        // The pixel drawn is screen column 0: mask column 0.
        assert_eq!(frame[mask + 9] & 1, 1);
        // Covering everything on the screen hides it.
        s.fill_rect(0, 0, 64, 9, BLACK);
        assert_eq!(s.text_count(), 0);
    }

    #[test]
    fn pixel_buf_stays_solid_until_partial_draw_and_recollapses_on_clear() {
        let mut s = Screen::new(256, 144, 6);
        assert!(matches!(s.pixels, PixelBuf::Solid(BLACK)));
        s.draw_text(0, 0, "hello").unwrap();
        assert!(matches!(s.pixels, PixelBuf::Solid(BLACK)));
        s.set_pixel(5, 5, WHITE);
        assert!(matches!(s.pixels, PixelBuf::Grid(_)));
        s.clear(0x112233);
        assert!(matches!(s.pixels, PixelBuf::Solid(0x112233)));
    }

    #[test]
    fn mask_budget_caps_worst_case_text_occlusion_memory() {
        let mut s = Screen::new(MAX_SIZE, MAX_SIZE, MAX_SIZE as u32);
        let wide = "W".repeat(200);
        let mut hit_limit = false;
        for _ in 0..MAX_TEXTS {
            if s.draw_text(0, 0, &wide).is_err() {
                hit_limit = true;
                break;
            }
        }
        assert!(hit_limit, "expected MAX_MASK_BUDGET to cap huge texts");
    }

    #[test]
    fn extreme_coordinates_do_not_overflow() {
        let mut s = Screen::new(64, 32, 6);
        s.fill_rect(i32::MIN, i32::MIN, i32::MAX, i32::MAX, WHITE);
        s.fill_rect(i32::MAX - 1, i32::MAX - 1, 100, 100, WHITE);
        s.draw_text(i32::MAX - 1, i32::MAX - 1, "hi").unwrap();
        s.draw_text(i32::MIN + 1, i32::MIN + 1, "lo").unwrap();
        s.scroll(i32::MAX);
        s.scroll(i32::MIN);
        let _ = s.encode(false);
    }
}
