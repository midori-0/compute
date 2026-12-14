//! The line editor behind `input()`: the host edits the line from key events itself, so a
//! program waiting for input costs nothing until Enter is pressed.

use compute_lang::HostValue;

use crate::font;
use crate::screen::Screen;

/// GLFW key codes, which Minecraft passes through unchanged.
pub mod keys {
    pub const ENTER: i64 = 257;
    pub const TAB: i64 = 258;
    pub const BACKSPACE: i64 = 259;
    pub const DELETE: i64 = 261;
    pub const RIGHT: i64 = 262;
    pub const LEFT: i64 = 263;
    pub const DOWN: i64 = 264;
    pub const UP: i64 = 265;
    pub const HOME: i64 = 268;
    pub const END: i64 = 269;
    pub const KP_ENTER: i64 = 335;
}

/// Colour of the suggested rest of a line.
const SUGGESTION_COLOR: u32 = 0x808080;

/// Lines longer than this are cut off.
const MAX_LINE: usize = 4096;

pub struct LineEditor {
    buf: Vec<char>,
    pos: usize,
    x0: i32,
    y0: i32,
    scroll: usize,
    /// Which history entry is shown: `history.len()` means the line being typed.
    history_index: usize,
    /// The line being typed, kept while browsing history.
    draft: Vec<char>,
    /// The text piece showing the line, replaced on every redraw.
    piece: Option<u32>,
    /// Completions to suggest, in order of preference.
    suggestions: Vec<String>,
    /// The text piece showing the suggested rest of the line.
    ghost: Option<u32>,
    /// Set once Enter is pressed: no more suggestions are shown.
    done: bool,
}

impl LineEditor {
    /// Prints `prompt` and starts editing a line after it. While the cursor is at the end
    /// of the line, the rest of the first suggestion that extends it is shown in grey, and
    /// Tab accepts it.
    pub fn start(
        screen: &mut Screen,
        prompt: &str,
        history: &[String],
        suggestions: Vec<String>,
    ) -> LineEditor {
        // Ignoring the error: if the screen is full of text the prompt just doesn't show.
        let _ = screen.print(prompt);
        if screen.cursor_x >= screen.width() as i32 {
            screen.newline();
        }
        screen.set_cursor_visible(true);
        let mut editor = LineEditor {
            buf: Vec::new(),
            pos: 0,
            x0: screen.cursor_x.max(0),
            y0: screen.cursor_y,
            scroll: 0,
            history_index: history.len(),
            draft: Vec::new(),
            piece: None,
            suggestions,
            ghost: None,
            done: false,
        };
        editor.render(screen);
        editor
    }

    /// Handles one event. Returns the finished line when Enter is pressed.
    pub fn handle(
        &mut self,
        event: &HostValue,
        term: &mut Screen,
        history: &[String],
    ) -> Option<String> {
        let HostValue::List(items) = event else {
            return None;
        };
        match (items.first(), items.get(1)) {
            (Some(HostValue::Str(name)), Some(HostValue::Str(text)))
                if name == "char" || name == "paste" =>
            {
                for c in text.chars().filter(|c| !c.is_control()) {
                    if self.buf.len() < MAX_LINE {
                        self.buf.insert(self.pos, c);
                        self.pos += 1;
                    }
                }
            }
            (Some(HostValue::Str(name)), Some(&HostValue::Int(key))) if name == "key" => {
                match key {
                    keys::ENTER | keys::KP_ENTER => {
                        self.pos = self.buf.len();
                        self.done = true;
                        self.render(term);
                        term.set_cursor_visible(false);
                        term.newline();
                        return Some(self.buf.iter().collect());
                    }
                    keys::BACKSPACE if self.pos > 0 => {
                        self.pos -= 1;
                        self.buf.remove(self.pos);
                    }
                    keys::DELETE if self.pos < self.buf.len() => {
                        self.buf.remove(self.pos);
                    }
                    keys::TAB => {
                        let s = self.suggestion()?;
                        self.buf = s.chars().collect();
                        self.pos = self.buf.len();
                    }
                    keys::LEFT => self.pos = self.pos.saturating_sub(1),
                    keys::RIGHT => self.pos = (self.pos + 1).min(self.buf.len()),
                    keys::HOME => self.pos = 0,
                    keys::END => self.pos = self.buf.len(),
                    keys::UP if self.history_index > 0 => {
                        if self.history_index == history.len() {
                            self.draft = std::mem::take(&mut self.buf);
                        }
                        self.history_index -= 1;
                        self.buf = history[self.history_index].chars().collect();
                        self.pos = self.buf.len();
                    }
                    keys::DOWN if self.history_index < history.len() => {
                        self.history_index += 1;
                        self.buf = if self.history_index == history.len() {
                            std::mem::take(&mut self.draft)
                        } else {
                            history[self.history_index].chars().collect()
                        };
                        self.pos = self.buf.len();
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
        self.render(term);
        None
    }

    /// Stops editing without a line: what was typed (and any suggestion) is removed and
    /// the cursor goes back to just after the prompt, so something else can be written
    /// there in its place.
    pub fn cancel(&mut self, screen: &mut Screen) {
        self.done = true;
        for id in [self.piece.take(), self.ghost.take()].into_iter().flatten() {
            screen.remove_text(id);
        }
        screen.set_cursor(self.x0, self.y0);
        screen.set_cursor_visible(false);
    }

    /// Swaps in new suggestions, as when the files they name changed while the line was
    /// being typed, and shows the line with them.
    pub fn set_suggestions(&mut self, suggestions: Vec<String>, screen: &mut Screen) {
        self.suggestions = suggestions;
        self.render(screen);
    }

    /// The first suggestion that extends the line, while the cursor is at its end.
    fn suggestion(&self) -> Option<String> {
        if self.done || self.buf.is_empty() || self.pos != self.buf.len() {
            return None;
        }
        let typed: String = self.buf.iter().collect();
        self.suggestions
            .iter()
            .find(|s| s.len() > typed.len() && s.starts_with(&typed))
            .cloned()
    }

    /// Redraws the line: replaces its text with the part that fits, scrolled horizontally
    /// so the cursor stays in view, followed by any suggestion in grey.
    fn render(&mut self, screen: &mut Screen) {
        let lh = screen.line_height();
        let avail = (screen.width() as i32 - self.x0).max(1) as u32;
        self.scroll = self.scroll.min(self.pos);
        // Leave a pixel for the cursor after the last character, tracking font units
        // incrementally in O(N) without intermediate String allocations.
        let mut pos_units = self.buf[self.scroll..self.pos]
            .iter()
            .fold(0u32, |acc, &c| acc.saturating_add(font::advance(c)));
        while self.scroll < self.pos
            && font::units_to_pixels(pos_units, lh).saturating_add(1) > avail
        {
            pos_units = pos_units.saturating_sub(font::advance(self.buf[self.scroll]));
            self.scroll += 1;
        }
        let mut end = self.scroll;
        let mut vis_units = 0u32;
        while end < self.buf.len() {
            let next_units = vis_units.saturating_add(font::advance(self.buf[end]));
            if font::units_to_pixels(next_units, lh) > avail {
                break;
            }
            vis_units = next_units;
            end += 1;
        }
        let visible: String = self.buf[self.scroll..end].iter().collect();
        // Replace only the line's own text, so whatever is drawn behind it stays visible.
        if let Some(id) = self.piece.take() {
            screen.remove_text(id);
        }
        self.piece = screen
            .draw_text_piece(self.x0, self.y0, &visible)
            .ok()
            .flatten();
        let cursor = self
            .x0
            .saturating_add(font::units_to_pixels(pos_units, lh) as i32);
        screen.set_cursor(cursor, self.y0);
        if let Some(id) = self.ghost.take() {
            screen.remove_text(id);
        }
        if let Some(s) = self.suggestion() {
            let rest: String = s.chars().skip(self.buf.len()).collect();
            let color = std::mem::replace(&mut screen.color, SUGGESTION_COLOR);
            self.ghost = screen
                .draw_text_piece(cursor, self.y0, &rest)
                .ok()
                .flatten();
            screen.color = color;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(s: &str) -> HostValue {
        HostValue::List(vec![
            HostValue::Str("char".into()),
            HostValue::Str(s.into()),
        ])
    }

    fn key(k: i64) -> HostValue {
        HostValue::List(vec![
            HostValue::Str("key".into()),
            HostValue::Int(k),
            HostValue::Bool(false),
        ])
    }

    #[test]
    fn edits_and_finishes() {
        let mut t = Screen::new(200, 30, 9);
        let mut e = LineEditor::start(&mut t, "> ", &[], vec![]);
        for s in ["a", "c"] {
            assert_eq!(e.handle(&ch(s), &mut t, &[]), None);
        }
        e.handle(&key(keys::LEFT), &mut t, &[]);
        e.handle(&ch("b"), &mut t, &[]);
        assert_eq!(t.texts().last().unwrap().2, "abc");
        e.handle(&key(keys::BACKSPACE), &mut t, &[]);
        assert_eq!(e.handle(&key(keys::ENTER), &mut t, &[]), Some("ac".into()));
        assert_eq!((t.cursor_x, t.cursor_y), (0, 9));
    }

    #[test]
    fn history() {
        let mut t = Screen::new(200, 30, 9);
        let h = vec!["one".to_string(), "two".to_string()];
        let mut e = LineEditor::start(&mut t, "", &h, vec![]);
        e.handle(&ch("x"), &mut t, &h);
        e.handle(&key(keys::UP), &mut t, &h);
        e.handle(&key(keys::UP), &mut t, &h);
        assert_eq!(t.texts().last().unwrap().2, "one");
        e.handle(&key(keys::DOWN), &mut t, &h);
        e.handle(&key(keys::DOWN), &mut t, &h);
        assert_eq!(e.handle(&key(keys::ENTER), &mut t, &h), Some("x".into()));
    }

    #[test]
    fn editing_keeps_the_pixels_behind_the_line() {
        let mut t = Screen::new(200, 30, 9);
        t.fill_rect(0, 0, 200, 30, 0x336699);
        let mut e = LineEditor::start(&mut t, "> ", &[], vec![]);
        for s in ["a", "b", "c"] {
            e.handle(&ch(s), &mut t, &[]);
        }
        e.handle(&key(keys::BACKSPACE), &mut t, &[]);
        assert_eq!(t.pixel(50, 4), Some(0x336699));
        let texts: Vec<&str> = t.texts().iter().map(|t| t.2).collect();
        assert_eq!(texts, ["> ", "ab"]);
    }

    #[test]
    fn suggests_and_completes_with_tab() {
        let mut t = Screen::new(200, 30, 9);
        let names = vec!["snake".to_string(), "sort".to_string()];
        let mut e = LineEditor::start(&mut t, "> ", &[], names);
        e.handle(&ch("so"), &mut t, &[]);
        assert_eq!(t.texts().last().unwrap().2, "rt");
        e.handle(&ch("x"), &mut t, &[]);
        assert!(t.texts().iter().all(|t| t.2 != "rt"));
        e.handle(&key(keys::BACKSPACE), &mut t, &[]);
        e.handle(&key(keys::TAB), &mut t, &[]);
        assert_eq!(
            e.handle(&key(keys::ENTER), &mut t, &[]),
            Some("sort".into())
        );
        let texts: Vec<&str> = t.texts().iter().map(|t| t.2).collect();
        assert_eq!(texts, ["> ", "sort"]);
    }

    #[test]
    fn long_lines_scroll() {
        let mut t = Screen::new(20, 9, 9);
        let mut e = LineEditor::start(&mut t, "", &[], vec![]);
        e.handle(&ch("abcdefg"), &mut t, &[]);
        // 20 px fit "efg" (6 + 5 + 6 px) with room for the cursor.
        assert_eq!(t.texts().last().unwrap().2, "efg");
        assert_eq!(t.cursor_x, 17);
    }
}
