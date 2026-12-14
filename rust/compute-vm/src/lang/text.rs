//! Positions in a document: the lexer counts lines and characters from 1, the editor
//! counts lines from 0 and columns in UTF-16 code units (as Java strings do).

use compute_lang::syntax::Pos;

pub struct Text<'a> {
    pub src: &'a str,
    pub chars: Vec<char>,
    /// The character index of each line's first character.
    line_starts: Vec<usize>,
    /// Each character's byte offset in `src`, and one past the end.
    bytes: Vec<usize>,
    /// Each character's UTF-16 column within its line, and one past the end.
    col16: Vec<u32>,
}

impl<'a> Text<'a> {
    pub fn new(src: &'a str) -> Text<'a> {
        let mut chars = Vec::with_capacity(src.len());
        let mut bytes = Vec::with_capacity(src.len() + 1);
        let mut col16 = Vec::with_capacity(src.len() + 1);
        let mut line_starts = vec![0];
        let mut col = 0u32;
        for (b, c) in src.char_indices() {
            chars.push(c);
            bytes.push(b);
            col16.push(col);
            if c == '\n' {
                line_starts.push(chars.len());
                col = 0;
            } else {
                col += c.len_utf16() as u32;
            }
        }
        bytes.push(src.len());
        col16.push(col);
        Text {
            src,
            chars,
            line_starts,
            bytes,
            col16,
        }
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    /// The character index of a lexer position, clamped to the text.
    pub fn index(&self, pos: Pos) -> usize {
        let line = (pos.line.max(1) as usize - 1).min(self.line_starts.len() - 1);
        (self.line_starts[line] + pos.col.max(1) as usize - 1).min(self.len())
    }

    /// The lexer position of a character index.
    pub fn lexer_pos(&self, index: usize) -> Pos {
        let line = self.line_of(index);
        Pos {
            line: line as u32 + 1,
            col: (index - self.line_starts[line]) as u32 + 1,
        }
    }

    /// The 0-based line holding a character index.
    pub fn line_of(&self, index: usize) -> usize {
        self.line_starts.partition_point(|&s| s <= index) - 1
    }

    /// A character index as the editor sees it: its line and UTF-16 column.
    pub fn editor_pos(&self, index: usize) -> (u32, u32) {
        let index = index.min(self.len());
        let line = self.line_of(index);
        // A line's end is the newline itself, at the column after the line's text.
        (line as u32, self.col16[index])
    }

    /// The character index of an editor position, clamped to its line.
    pub fn index_of_editor_pos(&self, line: u32, col16: u32) -> usize {
        let line = (line as usize).min(self.line_starts.len() - 1);
        let mut i = self.line_starts[line];
        let end = self.line_end(i);
        while i < end && self.col16[i] < col16 {
            i += 1;
        }
        i
    }

    /// The index of the newline ending the line that holds `index`, or the text's end.
    pub fn line_end(&self, index: usize) -> usize {
        let line = self.line_of(index.min(self.len()));
        match self.line_starts.get(line + 1) {
            Some(&next) => next - 1,
            None => self.len(),
        }
    }

    pub fn line_start(&self, index: usize) -> usize {
        self.line_starts[self.line_of(index.min(self.len()))]
    }

    pub fn byte(&self, index: usize) -> usize {
        self.bytes[index.min(self.len())]
    }

    /// The source between two character indices.
    pub fn slice(&self, start: usize, end: usize) -> &'a str {
        &self.src[self.byte(start)..self.byte(end.max(start))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_positions_both_ways() {
        let t = Text::new("ab\n😀x\n");
        assert_eq!(t.index(Pos { line: 2, col: 2 }), 4);
        assert_eq!(t.editor_pos(4), (1, 2));
        assert_eq!(t.index_of_editor_pos(1, 2), 4);
        assert_eq!(t.index_of_editor_pos(1, 99), 5);
        assert_eq!(t.index_of_editor_pos(9, 0), 6);
        assert_eq!(t.line_end(0), 2);
        assert_eq!(t.lexer_pos(4), Pos { line: 2, col: 2 });
        assert_eq!(t.slice(3, 5), "😀x");
    }
}
