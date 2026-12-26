use crate::is_simple;
use unicode_bidi::{Direction, get_base_direction};

pub const TAB_SPACES: f32 = 4.0;
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Align {
    #[default]
    Start,
    Middle,
    End,
}

impl Align {
    pub fn share(self, from_right: bool) -> f32 {
        match (self, from_right) {
            (Self::Middle, _) => 0.5,
            (Self::Start, false) | (Self::End, true) => 0.0,
            _ => 1.0,
        }
    }
}

const OPENING: &str = "([{〈《「『【〔（［｛“‘";
const CLOSING: &str =
    ")]}〉》」』】〕）］｝”’、。，．：；！？,.:;!?ー々ぁぃぅぇぉっゃゅょァィゥェォッャュョ゙゚…";

pub fn is_hidden(letter: char) -> bool {
    letter.is_control() || matches!(letter, '\u{ad}' | '\u{200b}' | '\u{2060}' | '\u{feff}')
}

pub fn reads_from_right(text: &str) -> bool {
    !is_simple(text) && get_base_direction(text) == Direction::Rtl
}

pub fn next_line(text: &str, room: f32, mut width: impl FnMut(&str) -> f32) -> (usize, usize) {
    let (mut pen, mut start) = (0.0, 0);
    while start < text.len() {
        let end = start + word_end(&text[start..]);
        let solid = text[start..end].trim_end_matches(is_space).len() + start;
        let mut reached = pen + width(&text[start..solid]);
        if reached > room {
            reached = width(&text[..solid]);
        }
        if reached > room {
            if start > 0 {
                return (text[..start].trim_end_matches(is_space).len(), start);
            }
            if is_simple(&text[..solid]) {
                let cut = split(&text[..solid], room, &mut width);
                return (cut, if cut == solid { end } else { cut });
            }
            return (solid, end);
        }
        pen = reached + width(&text[solid..end]);
        start = end;
    }
    (text.trim_end_matches(is_space).len(), text.len())
}

pub fn cut(text: &str, room: f32, mut width: impl FnMut(&str) -> f32) -> usize {
    let (mut fits, mut over) = (0, text.len());
    loop {
        let half = usize::midpoint(fits, over);
        let is_end = |end: &usize| text.is_char_boundary(*end);
        let above = (half.max(fits + 1)..over).find(is_end);
        let Some(middle) = above.or_else(|| (fits + 1..half).rfind(is_end)) else {
            break;
        };
        if width(&text[..middle]) <= room {
            fits = middle;
        } else {
            over = middle;
        }
    }
    text[..fits].trim_end_matches(is_space).len()
}

fn is_space(letter: char) -> bool {
    matches!(letter, ' ' | '\t' | '\r' | '\u{200b}' | '\u{3000}')
}

fn is_wide(letter: char) -> bool {
    matches!(u32::from(letter), 0x2e80..=0x9fff | 0xac00..=0xd7af | 0xf900..=0xfaff | 0xff00..=0xffef | 0x20000..=0x3ffff)
}

fn breaks(before: Option<char>, last: char, next: char) -> bool {
    if is_space(next) {
        return false;
    }
    if is_space(last) {
        return true;
    }
    if matches!(last, '-' | '–' | '—') {
        return next.is_alphabetic() && before.is_some_and(char::is_alphanumeric);
    }
    (is_wide(last) || is_wide(next)) && !OPENING.contains(last) && !CLOSING.contains(next)
}

fn word_end(text: &str) -> usize {
    let (mut before, mut last) = (None, None);
    for (index, next) in text.char_indices() {
        if last.is_some_and(|last| breaks(before, last, next)) {
            return index;
        }
        (before, last) = (last, Some(next));
    }
    text.len()
}

fn split(word: &str, room: f32, width: &mut impl FnMut(&str) -> f32) -> usize {
    let mut pen = 0.0;
    for (index, letter) in word.char_indices() {
        pen += width(&word[index..index + letter.len_utf8()]);
        if pen > room && index > 0 {
            return index;
        }
    }
    word.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(mut text: &str, room: f32) -> Vec<&str> {
        let mut lines = Vec::new();
        while !text.is_empty() {
            let (shown, next) = next_line(text, room, |part| part.chars().count() as f32);
            assert!(next > 0);
            lines.push(&text[..shown]);
            text = &text[next..];
        }
        lines
    }

    #[test]
    fn words_move_to_the_next_line_whole() {
        assert_eq!(lines("one two  three", 7.0), ["one two", "three"]);
        assert_eq!(lines("one two", 6.9), ["one", "two"]);
        assert_eq!(lines("a well-known -5 b", 7.0), ["a well-", "known", "-5 b"]);
        assert_eq!(lines("ten\u{a0}km far", 6.0), ["ten\u{a0}km", "far"]);
        assert_eq!(lines("  in ", 9.0), ["  in"]);
    }

    #[test]
    fn a_word_longer_than_the_line_is_split() {
        assert_eq!(lines("a abcdefgh b", 3.0), ["a", "abc", "def", "gh", "b"]);
        assert_eq!(lines("abc", 0.0), ["a", "b", "c"]);
        assert_eq!(lines("سلام عليكم", 2.0), ["سلام", "عليكم"]);
    }

    #[test]
    fn chinese_breaks_anywhere_but_before_its_full_stop() {
        assert_eq!(lines("你好世界。再见", 4.0), ["你好世", "界。再见"]);
    }

    #[test]
    fn pairs_that_move_together_do_not_break_a_line_that_fits() {
        let width = |part: &str| part.len() as f32 - if part.contains(" A") { 0.5 } else { 0.0 };
        assert_eq!(next_line("To A", 3.5, width), (4, 4));
    }

    #[test]
    fn the_longest_part_that_fits_is_kept() {
        let width = |part: &str| part.chars().count() as f32;
        for (room, wanted) in [(0.0, ""), (1.0, "п"), (4.0, "привет"), (99.0, "привет мир")] {
            let end = cut("привет мир!", room, width);
            let wanted: String = wanted.chars().take(room as usize).collect();
            assert_eq!(&"привет мир!"[..end], wanted);
        }
        assert_eq!(cut("one two", 4.0, width), 3);
        assert_eq!(cut("", 4.0, width), 0);
        let wide = "你好世界再见朋友";
        assert!((0..8).all(|count| cut(wide, count as f32, width) == count * 3));
    }

    #[test]
    fn the_first_strong_letter_gives_the_direction() {
        assert!(reads_from_right("12 سلام abc"));
        assert!(!reads_from_right("abc سلام") && !reads_from_right("12"));
    }
}
