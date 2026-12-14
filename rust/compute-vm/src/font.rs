//! Text measurement. Text is drawn by the client with Minecraft's font, which the VM never
//! sees, so the VM measures text with the advance widths of the vanilla font. A resource
//! pack that replaces the font can make these measurements slightly off.

/// Height of one line of Minecraft text in font units; widths below use the same units.
pub const LINE_UNITS: u32 = 9;

/// Advance width of `c` in font units, including the one-unit gap after the glyph.
pub fn advance(c: char) -> u32 {
    match c {
        '!' | '\'' | ',' | '.' | ':' | ';' | 'i' | '|' => 2,
        '`' | 'l' => 3,
        ' ' | '"' | '(' | ')' | '*' | 'I' | '[' | ']' | 't' | '{' | '}' => 4,
        '<' | '>' | 'f' | 'k' => 5,
        '@' | '~' => 7,
        // Other printable ASCII is 6 wide. Characters beyond ASCII vary in the real font;
        // 6 is the common width.
        _ => 6,
    }
}

/// Width of `text` in font units.
pub fn width_units(text: &str) -> u32 {
    text.chars()
        .fold(0u32, |acc, c| acc.saturating_add(advance(c)))
}

/// Width in screen pixels of `units` font units at a line height of `line_height` pixels,
/// rounded up so the text's bounds always contain it.
pub fn units_to_pixels(units: u32, line_height: u32) -> u32 {
    ((units as u64 * line_height as u64).div_ceil(LINE_UNITS as u64)).min(u32::MAX as u64) as u32
}

/// Width of `text` in screen pixels at a line height of `line_height` pixels.
pub fn width(text: &str, line_height: u32) -> u32 {
    units_to_pixels(width_units(text), line_height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures() {
        assert_eq!(width_units("Hi!"), 6 + 2 + 2);
        assert_eq!(width("Hi!", 9), 10);
        assert_eq!(width("Hi!", 6), 7);
        assert_eq!(width("", 12), 0);
        assert_eq!(units_to_pixels(u32::MAX, 1024), u32::MAX);
        assert_eq!(units_to_pixels(u32::MAX, 9), u32::MAX);
    }
}
